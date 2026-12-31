//! WMFOUT: outlines as a placeable Windows metafile, the vector format word
//! processors take in. Written byte by byte, so every platform writes it.
//!
//! One drawing unit is one millimetre (scaled down when the extent does not
//! fit the format's 16-bit coordinates); colours are as on paper, so white
//! lines come out black.

use crate::sys::clipboard_svg::{strokes_extent, Stroke, CAP_RATIO};

/// The largest coordinate written; 16-bit signed, with room to spare.
const MAX_UNITS: f64 = 32000.0;
/// Logical units per inch in the placeable header (twips).
const UNITS_PER_INCH: u16 = 1440;
/// Line pieces per Bézier span.
const BEZIER_STEPS: usize = 16;

struct Records {
    bytes: Vec<u8>,
    max_words: u32,
}

impl Records {
    fn record(&mut self, function: u16, params: &[u8]) {
        debug_assert!(params.len().is_multiple_of(2));
        let words = 3 + (params.len() / 2) as u32;
        self.max_words = self.max_words.max(words);
        self.bytes.extend(words.to_le_bytes());
        self.bytes.extend(function.to_le_bytes());
        self.bytes.extend(params);
    }
}

fn words(values: &[i16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn colorref([r, g, b]: [u8; 3]) -> [u8; 4] {
    [r, g, b, 0]
}

/// `strokes` as a placeable WMF file, `None` when they draw nothing.
pub fn strokes_wmf(strokes: &[Stroke]) -> Option<Vec<u8>> {
    let (min, max) = strokes_extent(strokes)?;
    let span = (max[0] - min[0]).max(max[1] - min[1]).max(1e-9);
    let per_mm = f64::from(UNITS_PER_INCH) / 25.4;
    let scale = per_mm.min(MAX_UNITS / span);
    // Y down from the top edge, as the format draws.
    let to_device = |[x, y]: [f64; 2]| -> [i16; 2] {
        [
            ((x - min[0]) * scale).round() as i16,
            ((max[1] - y) * scale).round() as i16,
        ]
    };
    let width = ((max[0] - min[0]) * scale).round().max(1.0) as i16;
    let height = ((max[1] - min[1]) * scale).round().max(1.0) as i16;

    let mut out = Records {
        bytes: Vec::new(),
        max_words: 0,
    };
    out.record(0x020B, &words(&[0, 0])); // META_SETWINDOWORG (y, x)
    out.record(0x020C, &words(&[height, width])); // META_SETWINDOWEXT (y, x)
    out.record(0x0102, &words(&[1])); // META_SETBKMODE TRANSPARENT
    let mut drew = false;
    for stroke in strokes {
        let mut runs: Vec<Vec<[f64; 2]>> = stroke.runs.clone();
        for curve in stroke.curves.iter().filter(|c| c.len() >= 4 && c.len() % 3 == 1) {
            let mut run = vec![curve[0]];
            for span in curve[1..].chunks(3) {
                let p0 = *run.last().unwrap_or(&curve[0]);
                let [p1, p2, p3] = [span[0], span[1], span[2]];
                for k in 1..=BEZIER_STEPS {
                    let t = k as f64 / BEZIER_STEPS as f64;
                    let u = 1.0 - t;
                    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    run.push([
                        a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0],
                        a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1],
                    ]);
                }
            }
            runs.push(run);
        }
        let runs: Vec<_> = runs.into_iter().filter(|run| run.len() > 1).collect();
        if !runs.is_empty() {
            // META_CREATEPENINDIRECT: PS_SOLID, width 0 (one pixel).
            let mut pen = words(&[0, 0, 0]);
            pen.extend(colorref(stroke.rgb));
            out.record(0x02FA, &pen);
            out.record(0x012D, &words(&[0])); // META_SELECTOBJECT
            for run in &runs {
                // A record holds at most 16k points comfortably; split, sharing the joint.
                let points: Vec<[i16; 2]> = run.iter().copied().map(to_device).collect();
                let mut start = 0;
                while start + 1 < points.len() {
                    let end = (start + 8000).min(points.len());
                    let chunk = &points[start..end];
                    let mut params = words(&[chunk.len() as i16]);
                    params.extend(chunk.iter().flat_map(|p| words(p)));
                    out.record(0x0325, &params); // META_POLYLINE
                    start = end - 1;
                }
            }
            out.record(0x01F0, &words(&[0])); // META_DELETEOBJECT
            drew = true;
        }
        for label in &stroke.labels {
            let em = (label.height / CAP_RATIO * scale).round().clamp(1.0, MAX_UNITS) as i16;
            let tenths = (label.rotation.to_degrees() * 10.0).round() as i16;
            // META_CREATEFONTINDIRECT: height, width, escapement,
            // orientation, weight, then eight byte fields and the face name.
            let mut font = words(&[-em, 0, tenths, tenths, if label.bold { 700 } else { 400 }]);
            font.extend([0, 0, 0, 0, 0, 0, 0, 0]); // ANSI_CHARSET, default precision/quality
            let face = if label.font.is_empty() { "Arial" } else { &label.font };
            let mut name: Vec<u8> = face.bytes().filter(u8::is_ascii).take(31).collect();
            name.resize(32, 0);
            font.extend(name);
            out.record(0x02FB, &font);
            out.record(0x012D, &words(&[0])); // META_SELECTOBJECT
            out.record(0x012E, &words(&[24])); // META_SETTEXTALIGN TA_BASELINE | TA_LEFT
            out.record(0x0209, &colorref(label.rgb)); // META_SETTEXTCOLOR
            // ponytail: Latin-1 only (others become '?'); a per-label
            // charset and code page when non-Latin text needs it.
            let mut text: Vec<u8> = label
                .text
                .chars()
                .map(|c| u8::try_from(u32::from(c)).unwrap_or(b'?'))
                .take(i16::MAX as usize - 1)
                .collect();
            let length = text.len() as i16;
            if text.len() % 2 == 1 {
                text.push(0);
            }
            let [x, y] = to_device(label.origin);
            let mut params = words(&[y, x, length, 0]); // META_EXTTEXTOUT, no rectangle
            params.extend(text);
            out.record(0x0A32, &params);
            out.record(0x01F0, &words(&[0])); // META_DELETEOBJECT
            drew = true;
        }
    }
    if !drew {
        return None;
    }
    out.record(0x0000, &[]); // META_EOF

    // Placeable header, then META_HEADER.
    let mut file = Vec::with_capacity(40 + out.bytes.len());
    let placeable = words(&[
        0xCDD7_u16 as i16,
        0x9AC6_u16 as i16,
        0,
        0,
        0,
        width,
        height,
        UNITS_PER_INCH as i16,
        0,
        0,
    ]);
    let checksum = placeable
        .chunks(2)
        .fold(0_u16, |sum, w| sum ^ u16::from_le_bytes([w[0], w[1]]));
    file.extend(placeable);
    file.extend(checksum.to_le_bytes());
    let total_words = 9 + (out.bytes.len() / 2) as u32;
    file.extend(words(&[1, 9, 0x0300]));
    file.extend(total_words.to_le_bytes());
    file.extend(1_u16.to_le_bytes()); // one object at a time
    file.extend(out.max_words.to_le_bytes());
    file.extend(0_u16.to_le_bytes());
    file.extend(out.bytes);
    Some(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_a_placeable_metafile_with_a_polyline() {
        let stroke = Stroke {
            runs: vec![vec![[0.0, 0.0], [10.0, 5.0]]],
            curves: Vec::new(),
            rgb: [255, 0, 0],
            labels: Vec::new(),
        };
        let wmf = strokes_wmf(&[stroke]).unwrap();
        assert_eq!(&wmf[..4], &0x9AC6_CDD7_u32.to_le_bytes());
        let checksum = wmf[..20]
            .chunks(2)
            .fold(0_u16, |s, w| s ^ u16::from_le_bytes([w[0], w[1]]));
        assert_eq!(u16::from_le_bytes([wmf[20], wmf[21]]), checksum);
        // META_HEADER's size is the whole file after the placeable header.
        let size = u32::from_le_bytes(wmf[28..32].try_into().unwrap());
        assert_eq!(size as usize * 2, wmf.len() - 22);
        // Ends with META_EOF, holds a polyline.
        assert_eq!(&wmf[wmf.len() - 6..], &[3, 0, 0, 0, 0, 0]);
        assert!(wmf.windows(6).any(|w| w == [8, 0, 0, 0, 0x25, 0x03]));
    }

    #[test]
    fn the_metafile_reads_back_as_a_polyline_and_a_text() {
        let stroke = Stroke {
            runs: vec![vec![[0.0, 0.0], [10.0, 5.0]]],
            curves: vec![vec![[0.0, 0.0], [0.0, 5.0], [5.0, 5.0], [5.0, 0.0]]],
            rgb: [0, 0, 0],
            labels: vec![crate::sys::clipboard_svg::Label {
                text: "Hi".into(),
                origin: [1.0, 1.0],
                height: 2.5,
                width: 4.0,
                rotation: 0.0,
                font: String::new(),
                bold: false,
                rgb: [0, 0, 0],
            }],
        };
        let wmf = strokes_wmf(&[stroke]).unwrap();
        let picture = crate::io::wmf_import::read(&wmf, [100.0, 100.0]).unwrap();
        let kinds: Vec<_> = picture
            .entities
            .iter()
            .map(|e| matches!(e, document::EntityType::Text(_)))
            .collect();
        assert_eq!(kinds, [false, false, true], "{:?}", picture.entities.len());
    }
}
