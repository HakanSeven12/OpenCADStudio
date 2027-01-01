//! The selection as SVG for the system clipboard, so other programs paste
//! it as editable paths: each object's outline as a stroked path in its
//! colour, its text as `<text>`, one drawing unit to one millimetre, Y pointing up as drawn.
//!
//! The coordinates are written in CSS pixels, SVG's own user unit, with the
//! size in millimetres: drawing programs take the user unit as a pixel when
//! they paste, and read the size from `width` and `height` otherwise. Both
//! give one drawing unit as one millimetre.

use std::fmt::Write;

pub use crate::sys::clipboard_svg::{strokes_extent, Label, Stroke};
use crate::output::svg_export::{svg_font_family, xml_escape};
use crate::sys::clipboard_svg::CAP_RATIO;
use crate::scene::{Scene, WireModel};
use document::Handle;

/// CSS pixels (1/96 in) in a millimetre: SVG user units per drawing unit.
const PX_PER_MM: f64 = 96.0 / 25.4;

fn point(wire: &WireModel, index: usize) -> [f64; 2] {
    let high = wire.points[index];
    let low = wire.points_low.get(index).unwrap_or([0.0; 3]);
    [
        f64::from(high[0]) + f64::from(low[0]),
        f64::from(high[1]) + f64::from(low[1]),
    ]
}

/// The outlines of `handles`, empty when they draw nothing.
pub fn selection_strokes(scene: &Scene, handles: &[Handle]) -> Vec<Stroke> {
    let wanted: rustc_hash::FxHashSet<Handle> = handles.iter().copied().collect();
    let crate::scene::WireSet { wires: all, points } = scene.entity_wires_arc();
    let mut out = Vec::new();
    let mut expanded = Vec::new();
    for wire in all.iter().filter(|wire| {
        Scene::handle_from_wire_name(&wire.name).is_some_and(|h| wanted.contains(&h))
    }) {
        // Expanded members inherit their stub's handle, so select before
        // expanding to avoid cloning and translating unrelated block copies.
        if wire.stub().is_some() {
            crate::scene::model::instance_model::expand_stub_into(wire, &mut expanded);
            out.extend(expanded.iter().filter_map(stroke));
            expanded.clear();
        } else {
            out.extend(stroke(wire));
        }
    }
    out.extend(
        handles
            .iter()
            .filter_map(|handle| points.row(handle))
            .filter_map(|row| stroke(&points.wire(row))),
    );
    out
}

/// The outlines of `handles` as an SVG document, `None` when they draw
/// nothing.
pub fn selection_svg(scene: &Scene, handles: &[Handle]) -> Option<String> {
    strokes_svg(&selection_strokes(scene, handles))
}

pub fn wires_svg(wires: &[&WireModel]) -> Option<String> {
    strokes_svg(&wires.iter().filter_map(|wire| stroke(wire)).collect::<Vec<_>>())
}

fn stroke(wire: &WireModel) -> Option<Stroke> {
    let mut runs: Vec<Vec<[f64; 2]>> = Vec::new();
    // A circle, arc, ellipse, spline or a polyline's arcs go on as their
    // curves, as a plot draws them, not as the screen's chords (#5027,
    // #5488).
    let curves: Vec<Vec<[f64; 2]>> = crate::output::plot::wire_curve_spans(wire, 1.0)
        .map(|spans| {
            // A polyline's pieces each start a curve of their own.
            let mut curves: Vec<Vec<[f64; 2]>> = Vec::new();
            for (index, [start, c1, c2, end]) in spans.iter().enumerate() {
                if index == 0 || spans[index - 1][3] != *start {
                    curves.push(vec![[start.x, start.y]]);
                }
                if let Some(curve) = curves.last_mut() {
                    curve.extend([[c1.x, c1.y], [c2.x, c2.y], [end.x, end.y]]);
                }
            }
            curves
        })
        .unwrap_or_default();
    let chords = if curves.is_empty() { wire.points.len() } else { 0 };
    let mut pen_down = false;
    for index in 0..chords {
        let [x, y] = point(wire, index);
        if !x.is_finite() || !y.is_finite() {
            pen_down = false;
            continue;
        }
        if !pen_down {
            runs.push(Vec::new());
        }
        if let Some(run) = runs.last_mut() {
            run.push([x, y]);
        }
        pen_down = true;
    }
    // Text draws as glyphs, not wire points.
    let labels: Vec<Label> = wire
        .searchable_text
        .iter()
        .filter(|run| {
            !run.text.is_empty()
                && run.height > 0.0
                && run.height.is_finite()
                && run.origin[0].is_finite()
                && run.origin[1].is_finite()
        })
        .map(|run| Label {
            text: run.text.clone(),
            origin: [run.origin[0], run.origin[1]],
            height: f64::from(run.height),
            width: f64::from(run.adv_width).max(0.0),
            rotation: f64::from(run.rotation),
            font: svg_font_family(&run.font)
                .trim_end_matches("sans-serif")
                .trim_end_matches(", ")
                .to_owned(),
            bold: run.bold,
            rgb: paper_rgb(run.color),
        })
        .collect();
    if runs.is_empty() && curves.is_empty() && labels.is_empty() {
        return None;
    }
    Some(Stroke {
        runs,
        curves,
        rgb: paper_rgb(wire.color),
        labels,
    })
}

/// `color` as drawn on paper: drawn light on the dark canvas, white reads
/// as black there.
fn paper_rgb([r, g, b, _]: [f32; 4]) -> [u8; 3] {
    let (r, g, b) = if r > 0.9 && g > 0.9 && b > 0.9 {
        (0.0, 0.0, 0.0)
    } else {
        (r, g, b)
    };
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [byte(r), byte(g), byte(b)]
}

pub fn strokes_svg(strokes: &[Stroke]) -> Option<String> {
    let (min, max) = strokes_extent(strokes)?;
    let mut body = String::new();
    for stroke in strokes {
        let mut path = String::new();
        for curve in &stroke.curves {
            for (k, [x, y]) in curve.iter().enumerate() {
                let command = match k {
                    0 => "M",
                    k if k % 3 == 1 => "C",
                    _ => "",
                };
                let _ = write!(path, "{command}{} {} ", x * PX_PER_MM, -y * PX_PER_MM);
            }
        }
        for run in &stroke.runs {
            for (k, [x, y]) in run.iter().enumerate() {
                let _ = write!(
                    path,
                    "{}{} {} ",
                    if k == 0 { "M" } else { "L" },
                    x * PX_PER_MM,
                    -y * PX_PER_MM
                );
            }
        }
        if !path.is_empty() {
            let [r, g, b] = stroke.rgb;
            let _ = writeln!(
                body,
                r##"<path d="{}" stroke="#{r:02x}{g:02x}{b:02x}"/>"##,
                path.trim_end(),
            );
        }
        for label in &stroke.labels {
            let [r, g, b] = label.rgb;
            let (x, y) = (label.origin[0] * PX_PER_MM, -label.origin[1] * PX_PER_MM);
            let family = if label.font.is_empty() {
                "sans-serif".to_owned()
            } else {
                format!("{}, sans-serif", label.font)
            };
            let _ = writeln!(
                body,
                r##"<text x="{x}" y="{y}" font-size="{}" transform="rotate({} {x} {y})" font-family="{}"{} fill="#{r:02x}{g:02x}{b:02x}" stroke="none">{}</text>"##,
                label.height / CAP_RATIO * PX_PER_MM,
                -label.rotation.to_degrees(),
                xml_escape(&family),
                if label.bold { r#" font-weight="bold""# } else { "" },
                xml_escape(&label.text),
            );
        }
    }
    if body.is_empty() {
        return None;
    }
    let (width, height) = ((max[0] - min[0]).max(1e-6), (max[1] - min[1]).max(1e-6));
    Some(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}mm\" height=\"{height}mm\" viewBox=\"{} {} {} {}\">\n<g fill=\"none\" stroke-width=\"1\" stroke-linecap=\"round\" stroke-linejoin=\"round\" vector-effect=\"non-scaling-stroke\" style=\"vector-effect:non-scaling-stroke\">\n{body}</g>\n</svg>\n",
        min[0] * PX_PER_MM,
        -max[1] * PX_PER_MM,
        width * PX_PER_MM,
        height * PX_PER_MM,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_becomes_a_path_in_millimetres_with_y_up() {
        let mut wire = WireModel {
            color: [1.0, 0.0, 0.0, 1.0],
            ..WireModel::default()
        };
        wire.points = vec![[0.0, 0.0, 0.0], [10.0, 5.0, 0.0]].into();
        let svg = wires_svg(&[&wire]).unwrap();
        // 10 × 5 mm; the coordinates in CSS pixels, 96 to the inch.
        let px = |mm: f64| mm * (96.0 / 25.4);
        assert!(
            svg.contains(&format!(
                r#"width="10mm" height="5mm" viewBox="0 {} {} {}""#,
                -px(5.0),
                px(10.0),
                px(5.0)
            )),
            "{svg}"
        );
        assert!(
            svg.contains(&format!(
                r##"<path d="M0 -0 L{} {}" stroke="#ff0000"/>"##,
                px(10.0),
                -px(5.0)
            )),
            "{svg}"
        );
        // And reads back as geometry.
        assert!(crate::io::svg_import::read(svg.as_bytes(), [100.0, 100.0]).is_ok());
    }

    /// The size an SVG reader gets when it takes the user unit as a CSS
    /// pixel (1/96 in), as SVG does by default and as drawing programs do
    /// when they paste: `width` × `height` in millimetres.
    fn size_at_one_unit_per_px(svg: &str) -> [f64; 2] {
        let attribute = |name: &str| {
            let start = svg.find(&format!(" {name}=\"")).unwrap() + name.len() + 3;
            let end = start + svg[start..].find('"').unwrap();
            svg[start..end].to_owned()
        };
        let view_box: Vec<f64> = attribute("viewBox")
            .split_whitespace()
            .map(|v| v.parse().unwrap())
            .collect();
        let mm_per_px = 25.4 / 96.0;
        [view_box[2] * mm_per_px, view_box[3] * mm_per_px]
    }

    #[test]
    fn a_reader_taking_svg_units_as_pixels_gets_the_size_in_millimetres() {
        let mut wire = WireModel {
            color: [0.0, 0.0, 1.0, 1.0],
            ..WireModel::default()
        };
        wire.points = vec![
            [0.0, 0.0, 0.0],
            [60.0, 0.0, 0.0],
            [60.0, 40.0, 0.0],
            [0.0, 40.0, 0.0],
            [0.0, 0.0, 0.0],
        ].into();
        let svg = wires_svg(&[&wire]).unwrap();
        assert!(svg.contains(r#"width="60mm" height="40mm""#), "{svg}");
        let [width, height] = size_at_one_unit_per_px(&svg);
        assert!(
            (width - 60.0).abs() < 1e-6 && (height - 40.0).abs() < 1e-6,
            "a 60 × 40 mm drawing reads as {width:.3} × {height:.3} mm"
        );
    }
}
