//! What mechanical annotations and standard parts draw where the drawing
//! holds no picture of them: after an edit, or made here.

use super::{vec3, Line};
use crate::entities::proxy_graphics::{Decoded, ProxyPolyline, ProxyStyle, ProxyText};
use document::classes::mechanical::{
    Balloon, BalloonStyle, BomRow, CurveShape, DataEntry, Datum, DetailSymbol, HolePoint, Leader, Note, PartReference, PartsList,
    SectionSymbol, StandardPart, ToleranceFrame, ViewLabel, WeldSymbol,
};
use document::classes::record::AecRecord;
use document::classes::ToolsetEntity;
use document::types::Handle;
use document::Document;
use glam::{DVec2, DVec3};
use std::f64::consts::TAU;
use std::sync::Arc;

/// The pieces a full circle is drawn in.
const PIECES: f64 = 64.0;
/// The size of arrows and texts where no standard gives one.
const TEXT: f64 = 3.5;
const ARROW: f64 = 3.5;
/// Half the cross that marks a part.
const CROSS: f64 = 1.75;

/// The record of an object of the drawing. Some fields depend on what the
/// drawing as a whole says of its version.
fn record(document: &Document, handle: Handle) -> Option<AecRecord> {
    document.native_record(handle).ok()
}

/// The kinds this module draws.
pub(super) fn is_known(class: &str) -> bool {
    matches!(
        class,
        "STDPART2D"
            | "ACMPARTREF"
            | "ACMBALLOON"
            | "ACMPARTLIST"
            | "ACMDATUMID"
            | "ACMFCFRAME"
            | "ACMWELDSYM"
            | "AMDTNOTE"
            | "AMDTSECTIONSYM"
            | "AMDTDETAILSYM"
            | "AMDTSECTIONSYMLABEL"
            | "AMDTDETAILSYMLABEL"
            | "ACAMGHOLECHARTPOINT"
    )
}

#[derive(Default)]
struct Sheet {
    lines: Vec<Line>,
    texts: Vec<ProxyText>,
    /// The font of the next texts; empty for that of the drawing.
    font: &'static str,
}

impl Sheet {
    fn line(&mut self, points: impl IntoIterator<Item = DVec3>) {
        self.lines.push(points.into_iter().map(|p| p.to_array()).collect());
    }

    fn arc(&mut self, center: DVec3, normal: DVec3, start: DVec3, radius: f64, sweep: f64) {
        let across = normal.cross(start);
        let steps = (PIECES * sweep.abs() / TAU).ceil().clamp(1.0, PIECES);
        self.line((0..=steps as usize).map(|k| {
            let (sin, cos) = (sweep * k as f64 / steps).sin_cos();
            center + (start * cos + across * sin) * radius
        }));
    }

    fn circle(&mut self, center: DVec3, radius: f64) {
        self.arc(center, DVec3::Z, DVec3::X, radius, TAU);
    }

    /// The lines of `text` one below the other, its box held at `align`.
    fn text(&mut self, at: DVec3, height: f64, along: DVec3, align: [f32; 2], text: &str) {
        let lines: Vec<&str> = text.lines().collect();
        let along = along.truncate().try_normalize().unwrap_or(DVec2::X);
        let down = -along.perp() * height * 1.6;
        let above = (lines.len() as f64 - 1.0) * f64::from(1.0 - align[1]);
        for (k, line) in lines.iter().enumerate().filter(|(_, line)| !line.trim().is_empty()) {
            let at = at + (down * (k as f64 - if align[1] >= 1.0 { 0.0 } else { above })).extend(0.0);
            self.texts.push(ProxyText {
                position: at.to_array(),
                height,
                rotation: along.to_angle(),
                width_factor: 1.0,
                oblique: 0.0,
                text: (*line).to_string(),
                font: self.font.to_string(),
                typeface: None,
                style: ProxyStyle::default(),
                align: align.map(Into::into),
            });
        }
    }

    /// An arrowhead with its tip at `tip`, pointing along `way`.
    fn arrow(&mut self, tip: DVec3, way: DVec3, size: f64) {
        let side = DVec3::new(-way.y, way.x, 0.0) * (size / 6.0);
        let foot = tip - way * size;
        self.line([foot + side, tip, foot - side, foot + side]);
    }

    /// Leaders that start `gap` from the annotation they lead away from.
    fn leaders(&mut self, leaders: &[Leader], gap: f64, size: f64) {
        for leader in leaders {
            for path in &leader.paths {
                let mut path: Vec<DVec3> = path.iter().copied().map(vec3).collect();
                path.dedup();
                let [first, second, ..] = path[..] else { continue };
                let gap = gap.max(leader.start_gap).min(first.distance(second));
                path[0] = first + (second - first).normalize_or_zero() * gap;
                if let [.., from, tip] = path[..] {
                    self.arrow(tip, (tip - from).normalize_or_zero(), size);
                }
                self.line(path);
            }
        }
    }

    fn done(self) -> Decoded {
        let polyline = |points| ProxyPolyline { points: Arc::new(points), style: ProxyStyle::default() };
        Decoded { polylines: self.lines.into_iter().map(polyline).collect(), texts: self.texts, ..Decoded::default() }
    }
}

/// The height a standard sets texts in.
fn text_height(document: &Document, standard: Option<Handle>) -> f64 {
    let height = standard.and_then(|standard| record(document, standard)?.real("text_height"));
    height.filter(|height| *height > 0.0).unwrap_or(TEXT)
}

/// `rule` with what stands for each name in it, as in `=<ITEM>`.
fn filled(rule: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let Some(mut rest) = rule.strip_prefix('=') else { return rule.to_string() };
    let mut text = String::new();
    while let Some((before, after)) = rest.split_once('<') {
        text.push_str(before);
        let Some((name, after)) = after.split_once('>') else { break };
        text.push_str(&value(name).unwrap_or_default());
        rest = after;
    }
    text + rest
}

/// What `name` is for the part of a row.
fn part_value(document: &Document, row: &BomRow, name: &str) -> Option<String> {
    if name.eq_ignore_ascii_case("ITEM") {
        return Some(row.item.clone());
    }
    let entry = DataEntry::of(&record(document, row.data_entry?)?)?;
    let known = entry.attributes.iter().find(|(known, _)| known.eq_ignore_ascii_case(name)).map(|(_, value)| value.clone());
    known.filter(|value| !value.is_empty()).or_else(|| {
        name.eq_ignore_ascii_case("QTY").then(|| entry.references.len().max(1).to_string())
    })
}

/// What an object of these kinds draws, in the coordinates of the drawing.
pub(super) fn drawn(data: &ToolsetEntity, handle: Handle, document: &Document) -> Option<Decoded> {
    let own = record(document, handle).or_else(|| data.native_record().ok())?;
    let mut sheet = Sheet::default();
    match data.dxf_name.as_str() {
        "STDPART2D" => standard_part(&mut sheet, &StandardPart::of(&own)?),
        "ACMPARTREF" => {
            let at = vec3(PartReference::of(&own)?.insertion);
            for way in [DVec3::new(CROSS, CROSS, 0.0), DVec3::new(CROSS, -CROSS, 0.0)] {
                sheet.line([at - way, at + way]);
            }
        }
        "ACMBALLOON" => balloon(&mut sheet, &Balloon::of(&own)?, document)?,
        "ACMPARTLIST" => parts_list(&mut sheet, &PartsList::of(&own)?, document)?,
        "ACMDATUMID" => {
            let datum = Datum::of(&own)?;
            let (at, height) = (vec3(datum.position), text_height(document, datum.standard) * datum.scale);
            let half = height * (0.5 + 0.35 * datum.text.chars().count().max(1) as f64);
            let [x, y] = [DVec3::X * half, DVec3::Y * height];
            sheet.line([at - x - y, at + x - y, at + x + y, at - x + y, at - x - y]);
            sheet.text(at, height, DVec3::X, [0.5, 0.5], &datum.text);
            sheet.leaders(&datum.leaders, height, ARROW * datum.scale);
        }
        "ACMFCFRAME" => tolerance_frame(&mut sheet, &ToleranceFrame::of(&own)?, document),
        "ACMWELDSYM" => weld(&mut sheet, &WeldSymbol::of(&own)?, document)?,
        "AMDTNOTE" => {
            let note = Note::of(&own)?;
            for text in &note.texts {
                let plain = crate::entities::civil::unformatted(&text.text.replace("\\P", "\n"));
                let (column, row) = ((text.attachment - 1).rem_euclid(3), (text.attachment - 1).div_euclid(3));
                let align = [column as f32 / 2.0, 1.0 - row.clamp(0, 2) as f32 / 2.0];
                sheet.text(vec3(text.insertion), text.text_height, vec3(text.x_axis), align, &plain);
            }
            sheet.leaders(&note.leaders, 0.0, ARROW);
        }
        "AMDTSECTIONSYM" => section(&mut sheet, &SectionSymbol::of(&own)?, document),
        "AMDTDETAILSYM" => {
            let detail = DetailSymbol::of(&own)?;
            let (center, height) = (vec3(detail.center), text_height(document, detail.standard) * detail.scale);
            sheet.circle(center, detail.radius);
            sheet.text(center + vec3(detail.name_offset), height, DVec3::X, [0.5, 0.5], &detail.name);
        }
        "AMDTSECTIONSYMLABEL" | "AMDTDETAILSYMLABEL" => {
            let label = ViewLabel::of(&own)?;
            let symbol = record(document, label.symbol?)?;
            let (name, standard) = match SectionSymbol::of(&symbol) {
                Some(section) => {
                    let first = section.names.first()?.0.clone();
                    let last = section.names.last()?.0.clone();
                    (format!("{first}-{}", if last.is_empty() { &first } else { &last }), section.standard)
                }
                None => {
                    let detail = DetailSymbol::of(&symbol)?;
                    (detail.name, detail.standard)
                }
            };
            sheet.text(vec3(label.position), text_height(document, standard) * label.scale, DVec3::X, [0.5, 0.5], &name);
        }
        "ACAMGHOLECHARTPOINT" => {
            let hole = HolePoint::of(&own)?;
            let name = hole.data.iter().map(|(_, text)| text).find(|text| !text.is_empty())?;
            let height = text_height(document, hole.standard);
            sheet.text(vec3(hole.insertion) + DVec3::new(height, height, 0.0), height, DVec3::X, [0.0, 0.0], name);
        }
        _ => return None,
    }
    Some(sheet.done())
}

fn standard_part(sheet: &mut Sheet, part: &StandardPart) {
    for curve in &part.curves {
        match &curve.shape {
            CurveShape::Line { start, end } => sheet.line([vec3(*start), vec3(*end)]),
            CurveShape::Centerline { start, end, overshoot } => {
                let (start, end) = (vec3(*start), vec3(*end));
                let past = (end - start).normalize_or_zero() * *overshoot;
                sheet.line([start - past, end + past]);
            }
            CurveShape::Circle { center, normal, radius } => {
                let normal = vec3(*normal).normalize_or(DVec3::Z);
                sheet.arc(vec3(*center), normal, normal.any_orthonormal_vector(), *radius, TAU);
            }
            CurveShape::Arc { center, normal, radius, start, end } => {
                let (normal, start, end) = (vec3(*normal), vec3(*start), vec3(*end));
                let turn = end.dot(normal.cross(start)).atan2(end.dot(start));
                sheet.arc(vec3(*center), normal, start, *radius, if turn <= 1e-12 { turn + TAU } else { turn });
            }
            CurveShape::Other(_) => {}
        }
    }
}

fn balloon(sheet: &mut Sheet, balloon: &Balloon, document: &Document) -> Option<()> {
    /// Text with a line under it in place of a circle.
    const UNDERLINED: i32 = 7;
    let standard = record(document, balloon.standard?)?;
    let style = BalloonStyle::of(&standard)?;
    let rule = standard.object("balloon").and_then(|own| {
        Some(own.object("circular")?.object("pattern")?.text("text")?.to_string())
    });
    let (radius, height) = (style.radius() * balloon.scale, style.text_height * balloon.scale);
    let rows: Vec<BomRow> = balloon.rows.iter().filter_map(|row| BomRow::of(&record(document, *row)?)).collect();
    let first = vec3(balloon.position);
    for (k, row) in rows.iter().enumerate() {
        let center = first + DVec3::X * (2.0 * radius * k as f64);
        let said = rule.as_deref().map(|rule| filled(rule, |name| part_value(document, row, name)));
        sheet.text(center, height, DVec3::X, [0.5, 0.5], said.filter(|said| !said.is_empty()).as_deref().unwrap_or(&row.item));
        if style.kind == UNDERLINED {
            let (x, y) = (DVec3::X * radius, DVec3::Y * height);
            sheet.line([center - x - y, center + x - y]);
        } else {
            sheet.circle(center, radius);
        }
    }
    if rows.is_empty() {
        sheet.circle(first, radius);
    }
    sheet.leaders(&balloon.leaders, radius, ARROW * balloon.scale);
    Some(())
}

fn parts_list(sheet: &mut Sheet, list: &PartsList, document: &Document) -> Option<()> {
    let standard = record(document, list.standard?)?;
    let inner = |own: &AecRecord, name: &str| own.object(name).and_then(|text| text.text("text")).unwrap_or_default().to_string();
    let rules: Vec<(String, String)> = standard
        .all("column")
        .filter_map(|column| column.as_object())
        .map(|column| {
            // Without a rule a column shows what it is named after.
            let rule = Some(inner(column, "value")).filter(|rule| !rule.is_empty());
            (inner(column, "caption"), rule.unwrap_or_else(|| format!("=<{}>", inner(column, "name"))))
        })
        .collect();
    let style = standard.object("part_list")?;
    let (row_text, head_text) = (style.real("text_height")?, style.real("heading_text_height")?);
    let titled = !list.title.trim().is_empty();
    let count = list.rows.len() + 1 + usize::from(titled);
    let (x, y) = (vec3(list.x_axis) * list.scale, vec3(list.y_axis) * list.scale);
    let (foot, step) = (vec3(list.insertion) - x * list.width, list.height / count as f64);
    let at = |across: f64, up: f64| foot + x * across + y * up;
    for k in 0..=count {
        sheet.line([at(0.0, step * k as f64), at(list.width, step * k as f64)]);
    }
    let above = if titled { list.height - step } else { list.height };
    let mut write = |across: f64, up: f64, height: f64, align: f32, text: &str| {
        sheet.text(at(across, up), height * list.scale, x, [align, 0.5], text);
    };
    if titled {
        write(list.width / 2.0, list.height - step / 2.0, head_text, 0.5, &list.title);
    }
    let rows: Vec<Option<BomRow>> = list.rows.iter().map(|row| BomRow::of(&record(document, *row)?)).collect();
    let mut left = 0.0;
    let mut sides = vec![0.0];
    for (column, width) in &list.columns {
        let (caption, rule) = usize::try_from(*column).ok().and_then(|column| rules.get(column)).cloned().unwrap_or_default();
        write(left + width / 2.0, above - step / 2.0, head_text, 0.5, &caption);
        // The first row stands under the heading.
        for (k, row) in rows.iter().enumerate() {
            let Some(row) = row else { continue };
            let said = filled(&rule, |name| part_value(document, row, name));
            write(left + row_text / 2.0, above - step * (k as f64 + 1.5), row_text, 0.0, &said);
        }
        left += width;
        sides.push(left);
    }
    for across in sides {
        sheet.line([at(across, 0.0), at(across, above)]);
    }
    for across in [0.0, list.width] {
        sheet.line([at(across, 0.0), at(across, list.height)]);
    }
    Some(())
}

/// The line of a section: its ends and turns, and an arrow at either end.
fn section(sheet: &mut Sheet, symbol: &SectionSymbol, document: &Document) {
    let points: Vec<DVec3> = symbol.points.iter().copied().map(vec3).collect();
    let size = ARROW * symbol.scale * 2.0;
    let [first, second, ..] = points[..] else { return };
    let last = points[points.len() - 1];
    let before = points[points.len() - 2];
    let (from, to) = ((second - first).normalize_or_zero(), (before - last).normalize_or_zero());
    // The view is on the side the names stand on.
    let named = symbol.names.iter().map(|(_, offset)| vec3(*offset)).find(|offset| offset.length() > 0.0);
    let side = named.map_or(-from.cross(DVec3::Z), |offset| (offset - from * offset.dot(from)).normalize_or(from.cross(DVec3::Z)));
    for (at, way) in [(first, from), (last, to)] {
        sheet.line([at + way * size, at, at + side * size]);
        sheet.arrow(at + side * size, side, size / 2.0);
    }
    for turn in points[1..points.len() - 1].iter().enumerate() {
        let (k, at) = (turn.0 + 1, *turn.1);
        let (back, on) = ((points[k - 1] - at).normalize_or_zero(), (points[k + 1] - at).normalize_or_zero());
        sheet.line([at + back * size, at, at + on * size]);
    }
    let height = text_height(document, symbol.standard) * symbol.scale;
    for (at, (name, offset)) in points.iter().zip(&symbol.names) {
        sheet.text(*at + vec3(*offset), height, DVec3::X, [0.5, 0.5], name);
    }
}

/// The rows of a tolerance frame, their ends in line on the left.
fn tolerance_frame(sheet: &mut Sheet, frame: &ToleranceFrame, document: &Document) {
    let height = text_height(document, frame.standard) * frame.scale;
    let mut at = vec3(frame.position);
    for row in &frame.rows {
        let mut box_of = |sheet: &mut Sheet, left: f64, width: f64, text: &str| {
            let (from, to) = (at + DVec3::X * left, at + DVec3::X * (left + width));
            let up = DVec3::Y * height;
            sheet.line([from - up, to - up, to + up, from + up, from - up]);
            sheet.text((from + to) / 2.0, height, DVec3::X, [0.5, 0.5], text);
        };
        // The font of the symbols has one for each letter.
        let symbol = match row.symbol {
            1 => "u",
            2 => "c",
            3 => "e",
            4 => "g",
            5 => "k",
            6 => "d",
            7 => "a",
            8 => "b",
            9 => "f",
            10 => "j",
            11 => "r",
            12 => "i",
            13 => "h",
            14 => "t",
            _ => "",
        };
        sheet.font = "gdt";
        box_of(sheet, 0.0, 2.0 * height, symbol);
        sheet.font = "";
        let mut left = 2.0 * height;
        for text in std::iter::once(&row.tolerance).chain(&row.datums).filter(|text| !text.is_empty()) {
            let width = height * (0.5 + 0.8 * text.chars().count() as f64);
            box_of(sheet, left, width, text);
            left += width;
        }
        at -= DVec3::Y * (2.0 * height);
    }
    sheet.leaders(&frame.leaders, 0.0, ARROW * frame.scale);
}

/// A fillet weld under its reference line, which runs away from the arrow.
fn weld(sheet: &mut Sheet, weld: &WeldSymbol, document: &Document) -> Option<()> {
    const FILLET: i32 = 6;
    (weld.kind == FILLET).then_some(())?;
    let height = text_height(document, weld.standard) * weld.scale;
    let at = vec3(weld.position);
    let arrow = weld.leaders.iter().flat_map(Leader::arrows).next().map_or(at - DVec3::X, vec3);
    let side = 2.0 * height;
    let text = if weld.size.is_empty() { 0.0 } else { height * (0.5 + 0.8 * weld.size.chars().count() as f64) };
    let length = 3.0 * side + text;
    // The size stands left of the weld whichever way the line runs.
    let left = if arrow.x > at.x { at - DVec3::X * length } else { at };
    sheet.line([left, left + DVec3::X * length]);
    let corner = left + DVec3::X * (side + text);
    sheet.line([corner, corner + DVec3::X * side, corner - DVec3::Y * side, corner]);
    sheet.text(corner - DVec3::new(height * 0.25, height, 0.0), height, DVec3::X, [1.0, 0.5], &weld.size);
    sheet.leaders(&weld.leaders, 0.0, ARROW * weld.scale);
    Some(())
}
