//! Labels: the styles they are written in and how one is placed.

use super::*;

/// A label style as drawn: its layer, text components and tick blocks.
pub(super) struct LabelStyle {
    pub(super) layer: Option<u32>,
    pub(super) components: Vec<LabelText>,
    /// The text color of each component (by block when the style leaves it to the
    /// defaults; none at all for a style drawn component by component).
    pub(super) colors: Vec<ProxyColor>,
    /// `(block record handle, plotted size)` of each tick component.
    pub(super) ticks: Vec<(u64, f64)>,
    /// `(plotted length, angle to the anchor's direction)` of each line
    /// component.
    pub(super) lines: Vec<(f64, f64)>,
    /// Shown line components, whether or not their length is read.
    pub(super) shown_lines: usize,
    /// The font of the style's own text style; none: the drawing's
    /// Standard (`label_font`).
    pub(super) font: Option<String>,
}

/// A label's own line components draw on the label's layer.
pub(super) fn label_line_style(layer: Option<u32>) -> ProxyStyle {
    ProxyStyle {
        layer,
        color: ProxyColor::ByLayer,
        linetype: LT_BYLAYER,
        ..ProxyStyle::default()
    }
}

/// Lines of a tick block placed at `at`, turned by `angle` and scaled to
/// `size` drawing units, on the label's layer.
pub(super) fn tick(out: &mut Decoded, document: &document::Document, layer: Option<u32>, block: u64, at: Vector2, angle: f64, size: f64) {
    let Some(record) = document.block_records.iter().find(|b| b.handle.value() == block) else {
        return;
    };
    // The tick block is scaled so its larger extent is `size`.
    let mut low = [f64::MAX; 2];
    let mut high = [f64::MIN; 2];
    let mut grow = |x: f64, y: f64, r: f64| {
        low = [low[0].min(x - r), low[1].min(y - r)];
        high = [high[0].max(x + r), high[1].max(y + r)];
    };
    for entity in document.entities_in_block(&record.name) {
        match entity {
            EntityType::Line(l) => {
                grow(l.start.x, l.start.y, 0.0);
                grow(l.end.x, l.end.y, 0.0);
            }
            EntityType::Circle(c) => grow(c.center.x, c.center.y, c.radius),
            EntityType::LwPolyline(p) => p.vertices.iter().for_each(|v| grow(v.location.x, v.location.y, 0.0)),
            _ => {}
        }
    }
    let extent = (high[0] - low[0]).max(high[1] - low[1]);
    let size = if extent > 1e-12 { size / extent } else { size };
    let (sin, cos) = angle.sin_cos();
    let place = |x: f64, y: f64| [at.x + (x * cos - y * sin) * size, at.y + (x * sin + y * cos) * size, 0.0];
    let style = label_line_style(layer);
    for entity in document.entities_in_block(&record.name) {
        let points = match entity {
            EntityType::Line(l) => vec![place(l.start.x, l.start.y), place(l.end.x, l.end.y)],
            EntityType::Circle(c) => (0..=64)
                .map(|i| {
                    let a = i as f64 / 64.0 * std::f64::consts::TAU;
                    place(c.center.x + c.radius * a.cos(), c.center.y + c.radius * a.sin())
                })
                .collect(),
            EntityType::LwPolyline(p) => {
                let mut points: Vec<[f64; 3]> = p.vertices.iter().map(|v| place(v.location.x, v.location.y)).collect();
                if p.is_closed {
                    if let Some(first) = points.first().copied() {
                        points.push(first);
                    }
                }
                points
            }
            _ => continue,
        };
        styled(out, Some(style), points);
    }
}

pub(super) fn object_arch(document: &document::Document, handle: u64) -> Option<&ToolsetObject> {
    match document.objects.get(&Handle::new(handle))? {
        ObjectType::Civil(object) => Some(object),
        _ => None,
    }
}

/// Collector style among `handles`: its first reference is the label layer,
/// the rest its components.
pub(super) fn label_style(document: &document::Document, handles: &[u64]) -> Option<LabelStyle> {
    let style = handles
        .iter()
        .filter_map(|h| object_arch(document, *h))
        .find(|o| o.dxf_name == "AECC_LABEL_COLLECTOR_STYLE")?;
    Some(collector(document, style))
}

pub(super) fn collector(document: &document::Document, style: &ToolsetObject) -> LabelStyle {
    let handles = style.decode().handles;
    // Layer 0 draws on the labelled object's layer, as in `component`.
    let layer = handles.iter().find_map(|h| {
        document
            .layers
            .iter()
            .position(|layer| layer.handle.value() == *h)
            .map(|i| (i as u32, document.layers.iter().nth(i).is_some_and(|l| l.name == "0")))
    }).and_then(|(i, zero)| (!zero).then_some(i));
    let mut seen = Vec::new();
    let components = handles
        .iter()
        .filter(|h| {
            let fresh = !seen.contains(*h);
            seen.push(**h);
            fresh
        })
        .filter_map(|h| {
            let o = object_arch(document, *h)?;
            let color = match o.label_text_component().and_then(|c| c.text_color) {
                Some(document::types::Color::Index(i)) => ProxyColor::Aci(i),
                Some(document::types::Color::Rgb { r, g, b }) => ProxyColor::Rgb(r, g, b),
                Some(document::types::Color::ByLayer) => ProxyColor::ByLayer,
                _ => ProxyColor::ByBlock,
            };
            Some((o.label_text()?, color))
        })
        .collect::<Vec<_>>();
    // A component whose height is not read takes its sibling's.
    let sibling = components.iter().find_map(|c| c.0.height);
    let (components, colors): (Vec<LabelText>, Vec<ProxyColor>) = components
        .into_iter()
        .filter(|c| c.0.visible)
        .map(|(mut c, color)| {
            c.height = c.height.or(sibling);
            (c, color)
        })
        .unzip();
    let mut seen = Vec::new();
    let ticks = handles
        .iter()
        .filter(|h| {
            let fresh = !seen.contains(*h);
            seen.push(**h);
            fresh
        })
        .filter_map(|h| object_arch(document, *h)?.label_tick())
        .collect();
    let mut seen = Vec::new();
    let lines = handles
        .iter()
        .filter(|h| {
            let fresh = !seen.contains(*h);
            seen.push(**h);
            fresh
        })
        .filter_map(|h| object_arch(document, *h).filter(|o| o.label_component_visible())?.label_line())
        .collect();
    let mut seen = Vec::new();
    let shown_lines = handles
        .iter()
        .filter(|h| {
            let fresh = !seen.contains(*h);
            seen.push(**h);
            fresh
        })
        .filter_map(|h| object_arch(document, *h))
        .filter(|o| o.dxf_name == "AECC_LABEL_RADIAL_LINE_STYLE" && o.label_component_visible())
        .count();
    // The style's text style, when it names one.
    let font = handles.iter().find_map(|h| document.text_styles.iter().find(|s| s.handle.value() == *h)).map(|s| s.font_file.clone());
    LabelStyle { layer, components, colors, ticks, lines, shown_lines, font }
}

/// Stroke font of Civil 3D label text: the drawing's Standard text style
/// font.
// ponytail: every component here uses Standard; read each text component's
// own style once its reference is decoded.
pub(super) fn label_font(document: &document::Document) -> String {
    document
        .text_styles
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case("Standard"))
        .map(|s| s.font_file.clone())
        .unwrap_or_default()
}

/// Drawing units per plotted unit. Civil 3D stores plotted sizes in the
/// drawing's unit (0.0025 = 2.5 mm in a metre drawing), so the drawing scale
/// is the ratio the current annotation scale is named after; a metre
/// drawing's "1:1000" is often stored converted as 1 = 1.
pub fn drawing_scale(document: &document::Document) -> f64 {
    let header = &document.header;
    header
        .current_annotation_scale
        .split_once([':', '/'])
        .and_then(|(paper, drawing)| {
            let (paper, drawing) = (paper.trim().parse::<f64>().ok()?, drawing.trim().parse::<f64>().ok()?);
            (paper > 0.0 && drawing > 0.0).then(|| drawing / paper)
        })
        .or_else(|| (header.annotation_scale_value > 1e-9).then(|| 1.0 / header.annotation_scale_value))
        .unwrap_or(1.0)
}

/// Label text without its MTEXT formatting: braces and `\X...;` codes
/// go, `\{`, `\}` and `\\` stay as the character.
pub(in crate::entities) fn unformatted(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '{' | '}' => {}
            '\\' => match chars.next() {
                Some(e @ ('{' | '}' | '\\')) => out.push(e),
                // `\U+015E`: a character by its code point.
                Some('U') if chars.clone().next() == Some('+') => {
                    chars.next();
                    let hex: String = chars.by_ref().take(4).collect();
                    out.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
                }
                Some('f' | 'F' | 'H' | 'W' | 'Q' | 'T' | 'A' | 'C' | 'c' | 'p') => {
                    chars.by_ref().find(|c| *c == ';');
                }
                _ => {}
            },
            _ => out.push(c),
        }
    }
    out
}

/// A component's lines with every field filled from `value`; `None` when a
/// field has no value for this label.
fn component_lines(component: &LabelText, value: &dyn Fn(u32, &[u32]) -> Option<String>) -> Option<Vec<String>> {
    written_lines(&component.content, value)
}

pub(super) fn written_lines(content: &[LabelPart], value: &dyn Fn(u32, &[u32]) -> Option<String>) -> Option<Vec<String>> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for part in content {
        match part {
            LabelPart::Text(text) => line.push_str(&unformatted(text)),
            LabelPart::NewLine => lines.push(std::mem::take(&mut line)),
            LabelPart::Field { property, options } => line.push_str(&value(*property, options)?),
        }
    }
    lines.push(line);
    Some(lines)
}

/// Angle past which label text is turned around to stay readable: text
/// reading between it and half a turn further reads the other way.
// ponytail: 110°, the value in this drawing's label styles; read each
// style's own once its field is decoded.
const READABILITY_BIAS: f64 = 110.0 * std::f64::consts::PI / 180.0;

/// MTEXT line spacing at the default factor, in text heights.
pub(super) const LINE_SPACING: f64 = 5.0 / 3.0;

/// Place a label's text components at `anchor`, in the frame of the
/// anchor's direction `frame` (radians): each component sits at its offset
/// along and across that direction, turned by its own rotation, held by its
/// attachment point and border gap, and turned around when it would read
/// upside down.
pub(super) fn place(
    out: &mut Decoded,
    document: &document::Document,
    style: &LabelStyle,
    anchor: Vector2,
    frame: f64,
    value: &dyn Fn(u32, &[u32]) -> Option<String>,
) {
    let scale = drawing_scale(document);
    let (fs, fc) = frame.sin_cos();
    // A label on its own layer is a block on that layer: a ByBlock component
    // takes the layer's colour, not the labelled object's (measured: a COGO
    // point's ByBlock elevation draws in its label layer's colour, like its
    // ByLayer number).
    let by_block = if style.layer.is_some() { ProxyColor::ByLayer } else { ProxyColor::ByBlock };
    for (k, component) in style.components.iter().enumerate() {
        let Some(lines) = component_lines(component, value) else {
            continue;
        };
        let lines: Vec<String> = lines.into_iter().map(|l| l.trim_end().to_string()).filter(|l| !l.trim().is_empty()).collect();
        if lines.is_empty() {
            continue;
        }
        let height = component.height.unwrap_or(DEFAULT_PLOTTED_HEIGHT) * scale;
        let (x, y) = (component.x_offset * scale, component.y_offset * scale);
        let mut at = anchor + Vector2::new(x * fc - y * fs, x * fs + y * fc);
        let mut angle = frame + component.rotation;
        // Fractions of the text box: 0 left / bottom, 1 right / top.
        let column = f64::from(component.attachment % 3) * 0.5;
        let row = 1.0 - f64::from(component.attachment / 3) * 0.5;
        let gap = component.gap * scale;
        let (u, v) = (Vector2::new(angle.cos(), angle.sin()), Vector2::new(-angle.sin(), angle.cos()));
        at = at + u * (gap * (1.0 - 2.0 * column)) + v * (gap * (1.0 - 2.0 * row));
        let (mut column, mut row) = (column, row);
        let reading = angle.rem_euclid(std::f64::consts::TAU);
        if reading > READABILITY_BIAS && reading <= READABILITY_BIAS + std::f64::consts::PI {
            // Same box, read from the other end.
            angle += std::f64::consts::PI;
            column = 1.0 - column;
            row = 1.0 - row;
        }
        let v = Vector2::new(-angle.sin(), angle.cos());
        let spacing = height * LINE_SPACING;
        let block = height + spacing * (lines.len() - 1) as f64;
        // Each line hangs from its own top; the block's top is where the
        // attachment point puts it.
        let top = at + v * (block * (1.0 - row));
        for (i, line_text) in lines.into_iter().enumerate() {
            let p = top - v * (spacing * i as f64);
            out.texts.push(ProxyText {
                position: [p.x, p.y, 0.0],
                height,
                rotation: angle,
                width_factor: 1.0,
                oblique: 0.0,
                text: line_text,
                font: style.font.clone().unwrap_or_else(|| label_font(document)),
                typeface: None,
                style: ProxyStyle {
                    layer: style.layer,
                    color: match style.colors.get(k).copied().unwrap_or(ProxyColor::ByBlock) {
                        ProxyColor::ByBlock => by_block,
                        color => color,
                    },
                    ..ProxyStyle::default()
                },
                align: [column, 1.0],
            });
        }
    }
}

pub(super) fn unit2(v: Vector2) -> Option<Vector2> {
    let l = v.x.hypot(v.y);
    (l > 1e-12).then(|| Vector2::new(v.x / l, v.y / l))
}

/// Point and unit direction at `distance` along a polyline.
pub(super) fn point_at(run: &[Vector2], distance: f64) -> Option<(Vector2, Vector2)> {
    // A station measured along the curves passes the end of their chords
    // by a little (about 1e-4 of the length); it still names the end.
    let end_tolerance = 1e-3 + 2e-4 * distance.abs();
    let mut left = distance;
    let mut last = None;
    for pair in run.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = a.distance(&b);
        if length <= 0.0 {
            continue;
        }
        let d = (b - a) * (1.0 / length);
        if left <= length {
            return Some((a + d * left, d));
        }
        left -= length;
        last = Some((b, d));
    }
    last.filter(|_| left <= end_tolerance)
}
