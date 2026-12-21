//! A Quick Profile chart on paper: the chart is a list of [`Mark`]s (lines,
//! dots and text in points, y down from the top of the page), written here
//! as a one-page vector PDF or as SVG (which the application turns into a
//! picture).

use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};

/// How a text sits on its point across: its start, middle or end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// One thing drawn. Colours are RGBA from 0 to 1; on paper a colour with
/// alpha below 1 is mixed with white.
#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    Line { points: Vec<[f32; 2]>, color: [f32; 4], width: f32 },
    Dot { at: [f32; 2], radius: f32, color: [f32; 4] },
    /// `at` is the middle of the text's height.
    Text { at: [f32; 2], text: String, size: f32, color: [f32; 4], align: Align },
}

impl Mark {
    /// The same mark moved by `by`.
    pub fn moved(mut self, by: [f32; 2]) -> Mark {
        let shift = |p: &mut [f32; 2]| {
            p[0] += by[0];
            p[1] += by[1];
        };
        match &mut self {
            Mark::Line { points, .. } => points.iter_mut().for_each(shift),
            Mark::Dot { at, .. } | Mark::Text { at, .. } => shift(at),
        }
        self
    }
}

/// Paper sizes, landscape, in points.
pub const A4: [f32; 2] = [842.0, 595.0];
pub const A3: [f32; 2] = [1191.0, 842.0];

/// About how wide `text` is in Helvetica (or Arial) of `size`.
pub fn text_width(text: &str, size: f32) -> f32 {
    text.chars().map(|c| if c == ' ' { 0.28 } else if c.is_ascii_uppercase() { 0.67 } else { 0.55 }).sum::<f32>() * size
}

fn on_white(c: [f32; 4]) -> [f32; 3] {
    let mix = |v: f32| (v * c[3] + 1.0 - c[3]).clamp(0.0, 1.0);
    [mix(c[0]), mix(c[1]), mix(c[2])]
}

/// `text` in WinAnsi, the encoding of the PDF's standard font; what it
/// cannot write becomes `?`.
fn win_ansi(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '−' | '–' => out.push(b'-'),
            '→' => out.extend_from_slice(b"->"),
            '•' => out.push(0x95),
            c if (c as u32) < 0x80 || (0xA0..=0xFF).contains(&(c as u32)) => out.push(c as u32 as u8),
            _ => out.push(b'?'),
        }
    }
    out
}

/// The marks on one page `size` points wide and high, as a PDF.
pub fn pdf(marks: &[Mark], size: [f32; 2]) -> Result<Vec<u8>, String> {
    let [w, h] = size;
    let mut doc = Document::with_version("1.5");
    let pages = doc.new_object_id();
    let font = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
    let resources = doc.add_object(dictionary! { "Font" => dictionary! { "F1" => font } });
    let n = |v: f32| Object::Real(v);
    let rgb = |c: [f32; 4]| on_white(c).iter().map(|v| Object::Real(*v)).collect::<Vec<_>>();
    let mut ops = vec![Operation::new("J", vec![1.into()]), Operation::new("j", vec![1.into()])];
    for mark in marks {
        match mark {
            Mark::Line { points, color, width } => {
                let Some((first, rest)) = points.split_first() else { continue };
                if rest.is_empty() {
                    continue;
                }
                ops.push(Operation::new("RG", rgb(*color)));
                ops.push(Operation::new("w", vec![n(*width)]));
                ops.push(Operation::new("m", vec![n(first[0]), n(h - first[1])]));
                for p in rest {
                    ops.push(Operation::new("l", vec![n(p[0]), n(h - p[1])]));
                }
                ops.push(Operation::new("S", vec![]));
            }
            Mark::Dot { at, radius, color } => {
                // A circle of four Bézier quarters.
                let (x, y, r) = (at[0], h - at[1], *radius);
                let k = 0.5523 * r;
                ops.push(Operation::new("rg", rgb(*color)));
                ops.push(Operation::new("m", vec![n(x + r), n(y)]));
                for [a, b, c, d, e, f] in [[x + r, y + k, x + k, y + r, x, y + r], [x - k, y + r, x - r, y + k, x - r, y], [x - r, y - k, x - k, y - r, x, y - r], [x + k, y - r, x + r, y - k, x + r, y]] {
                    ops.push(Operation::new("c", vec![n(a), n(b), n(c), n(d), n(e), n(f)]));
                }
                ops.push(Operation::new("f", vec![]));
            }
            Mark::Text { at, text, size, color, align } => {
                let wide = text_width(text, *size);
                let x = at[0] - match align {
                    Align::Left => 0.0,
                    Align::Center => wide / 2.0,
                    Align::Right => wide,
                };
                ops.push(Operation::new("BT", vec![]));
                ops.push(Operation::new("Tf", vec!["F1".into(), n(*size)]));
                ops.push(Operation::new("rg", rgb(*color)));
                ops.push(Operation::new("Td", vec![n(x), n(h - at[1] - 0.35 * size)]));
                ops.push(Operation::new("Tj", vec![Object::string_literal(win_ansi(text))]));
                ops.push(Operation::new("ET", vec![]));
            }
        }
    }
    let content = Content { operations: ops }.encode().map_err(|e| e.to_string())?;
    let contents = doc.add_object(Stream::new(dictionary! {}, content));
    let page = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages,
        "Contents" => contents,
        "Resources" => resources,
        "MediaBox" => vec![0.into(), 0.into(), n(w), n(h)],
    });
    doc.objects.insert(pages, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }));
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// The marks on a white page `size` wide and high, as SVG.
pub fn svg(marks: &[Mark], size: [f32; 2]) -> String {
    use std::fmt::Write;
    let colour = |c: [f32; 4]| {
        let [r, g, b] = on_white(c).map(|v| (v * 255.0).round() as u8);
        format!("#{r:02x}{g:02x}{b:02x}")
    };
    let escape = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let [w, h] = size;
    let mut out = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\"><rect width=\"{w}\" height=\"{h}\" fill=\"#ffffff\"/>");
    for mark in marks {
        let _ = match mark {
            Mark::Line { points, color, width } => {
                let pts: Vec<String> = points.iter().map(|p| format!("{:.2},{:.2}", p[0], p[1])).collect();
                write!(out, "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{width}\" stroke-linejoin=\"round\" stroke-linecap=\"round\"/>", pts.join(" "), colour(*color))
            }
            Mark::Dot { at, radius, color } => write!(out, "<circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{radius}\" fill=\"{}\"/>", at[0], at[1], colour(*color)),
            Mark::Text { at, text, size, color, align } => {
                let anchor = match align {
                    Align::Left => "start",
                    Align::Center => "middle",
                    Align::Right => "end",
                };
                write!(out, "<text x=\"{:.2}\" y=\"{:.2}\" font-family=\"Arial, Helvetica, sans-serif\" font-size=\"{size}\" fill=\"{}\" text-anchor=\"{anchor}\">{}</text>", at[0], at[1] + 0.35 * size, colour(*color), escape(text))
            }
        };
    }
    out.push_str("</svg>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks() -> Vec<Mark> {
        vec![
            Mark::Line { points: vec![[10.0, 10.0], [100.0, 50.0]], color: [0.0, 0.0, 1.0, 1.0], width: 1.5 },
            Mark::Dot { at: [50.0, 50.0], radius: 2.0, color: [0.0, 0.0, 0.0, 0.5] },
            Mark::Text { at: [20.0, 80.0], text: "Design A−B <1>".into(), size: 10.0, color: [0.0, 0.0, 0.0, 1.0], align: Align::Center },
        ]
    }

    #[test]
    fn a_pdf_page_of_the_marks() {
        let bytes = pdf(&marks(), A4).unwrap();
        assert!(bytes.starts_with(b"%PDF-1.5"));
        let doc = Document::load_mem(&bytes).unwrap();
        let pages = doc.get_pages();
        assert_eq!(pages.len(), 1);
        let page = *pages.values().next().unwrap();
        let ops = Content::decode(&doc.get_page_content(page)).unwrap().operations;
        let find = |name: &str| ops.iter().filter(|o| o.operator == name).map(|o| o.operands.iter().map(|v| v.as_float().unwrap_or(f32::NAN)).collect::<Vec<f32>>()).collect::<Vec<_>>();
        // Drawn as vectors, y up from the bottom of the page.
        assert_eq!(find("m")[0], [10.0, 585.0]);
        assert_eq!(find("l")[0], [100.0, 545.0]);
        assert_eq!(find("c").len(), 4);
        let shown: Vec<&Object> = ops.iter().filter(|o| o.operator == "Tj").map(|o| &o.operands[0]).collect();
        assert_eq!(shown[0].as_str().unwrap(), b"Design A-B <1>");
        // Half black on white is grey.
        assert_eq!(find("rg")[0], [0.5, 0.5, 0.5]);
    }

    #[test]
    fn svg_of_the_marks() {
        let s = svg(&marks(), [200.0, 100.0]);
        assert!(s.contains("points=\"10.00,10.00 100.00,50.00\"") && s.contains("stroke=\"#0000ff\""));
        assert!(s.contains("text-anchor=\"middle\">Design A−B &lt;1&gt;</text>"));
        assert!(s.contains("fill=\"#808080\""));
    }

    #[test]
    fn marks_move_together() {
        let moved: Vec<Mark> = marks().into_iter().map(|m| m.moved([5.0, -5.0])).collect();
        assert_eq!(moved[0], Mark::Line { points: vec![[15.0, 5.0], [105.0, 45.0]], color: [0.0, 0.0, 1.0, 1.0], width: 1.5 });
    }
}
