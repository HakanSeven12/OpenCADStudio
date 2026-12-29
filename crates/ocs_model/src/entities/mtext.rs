use document::entities::{AttachmentPoint, DrawingDirection, MText, MTextColumnData};
use document::xdata::XDataValue;
use document::{Document, EntityType, Handle};

use crate::entities::annotative::annotation_flag;
use crate::entities::common::{
    edit_angle_prop as edit_angle, edit_prop as edit, num_prop as num_row, oriented_triangle_grip,
    ro_prop as ro, square_grip, triangle_grip,
};
use crate::entities::mtext_columns::{clamp_mtext_column_count, scale_columns, MTextColumns};
use crate::entities::mtext_plane::{leveled, on_the_level, own_plane, read_along, reading_angle};
use crate::entities::mtext_run::{measure, RunFormat};
use crate::entities::multileader_plane::dvec;
use crate::entities::text_support::{
    layout_mtext_as_stored, resolve_dxf_special_chars, resolve_mtext_style, GlyphBox,
    MTextRenderOpts, MTextVAnchor,
};
use crate::entities::traits::{Grippable, PropertyEditable, RenderConvertible, Transformable};
use crate::entities::transform::EntityTransform;
use crate::display::render_entity::{RenderEntity, RenderObject, TextPlane, TextShape, TextStroke};
use crate::entities::object::{GripApply, GripDef, PropSection, PropValue, Property};
use crate::display::wire_model::SnapHint;
use crate::t;
use crate::text::signs::spelled;
use crate::text::ttf_glyph::is_rtl_char;

/// Whether the text stands in one column, which is how an ordinary text may be
/// stored: the column is its box, as wide as that.
fn is_one_column(columns: &MTextColumnData) -> bool {
    columns.column_type != 0 && columns.column_count <= 1
}

/// Whether the width of the box was changed and its only column left as it was,
/// which other readers wrap the text at. A text that had annotation scales is
/// not one of these: its box may keep another width by itself, and the lines go
/// by the column (measured).
pub fn is_column_left_behind(t: &MText) -> bool {
    let (column, width) = (t.column_data.width, t.rectangle_width);
    is_one_column(&t.column_data)
        && (column - width).abs() > 1e-6 * column.abs().max(width.abs())
        && annotation_flag(&t.common.extended_data).is_none()
}

/// The columns the text is laid out in, if any: they have a width.
fn columns_in_use(t: &MText) -> Option<&MTextColumnData> {
    let columns = &t.column_data;
    let used = columns.column_type != 0 && columns.width > 0.0 && !is_column_left_behind(t);
    used.then_some(columns)
}

/// The width the text is defined with.
pub fn defined_width(t: &MText) -> f64 {
    match columns_in_use(t) {
        Some(column) if is_one_column(column) => column.width,
        _ => t.rectangle_width.max(0.0),
    }
}

/// Give the box of the text a width, and its column with it when it is one.
/// Lines that do not wrap have no column.
pub fn set_width(t: &mut MText, width: f64) {
    t.rectangle_width = width;
    if !is_one_column(&t.column_data) {
        return;
    }
    if width > 0.0 {
        t.column_data.width = width;
    } else {
        t.column_data = MTextColumnData::new();
    }
}

/// Write the column of a text whose box was changed alone as the text is drawn:
/// as wide as the box, and as high as it takes.
pub fn take_column_along(t: &mut MText) {
    set_width(t, t.rectangle_width);
    t.column_data.heights.fill(0.0);
}

/// Give a text the columns of the one it was transformed from, at its size: the
/// codec's transforms size the letters and the box alone.
pub fn carry_columns(t: &mut MText, height: f64, columns: &MTextColumnData) {
    t.column_data.clone_from(columns);
    if height > 0.0 && t.height != height {
        scale_columns(&mut t.column_data, t.height / height);
    }
}

/// The blocks of the `ACAD` extended data that keep the columns of a text in the
/// formats up to release 2013: how they are, and the texts that hold them from
/// the second one on.
const COLUMN_INFO: &str = "ACAD_MTEXT_COLUMN_INFO";
const LINKED_COLUMNS: &str = "ACAD_MTEXT_COLUMNS";

/// The values of one of these blocks of `t`, without its two ends.
fn stored_block<'a>(t: &'a MText, name: &'static str) -> impl Iterator<Item = &'a XDataValue> {
    let is = move |value: &XDataValue, end: &str| {
        let parts = |s: &str| s.strip_prefix(name).and_then(|s| s.strip_prefix('_')) == Some(end);
        matches!(value, XDataValue::String(s) if parts(s))
    };
    let records = t.common.extended_data.records().iter();
    records
        .filter(|record| record.application_name == "ACAD")
        .flat_map(|record| &record.values)
        .skip_while(move |value| !is(value, "BEGIN"))
        .skip(1)
        .take_while(move |value| !is(value, "END"))
}

/// The texts that hold the further columns of `t`: up to release 2013 each
/// column is stored as a text of its own, and the first one names the others. A
/// column without one is null.
fn linked_columns(t: &MText) -> impl Iterator<Item = Handle> + '_ {
    stored_block(t, LINKED_COLUMNS).filter_map(|value| match value {
        XDataValue::Handle(handle) => Some(*handle),
        _ => None,
    })
}

/// Each of the [`linked_columns`] stands in its place as wide as its column, and
/// repeats the columns of the whole, which its own lines do not flow through:
/// it is read as the ordinary text it is. Run when a drawing is opened; one that
/// is left alone is still saved as it came.
pub fn settle_linked_columns(document: &mut Document) {
    let mut linked: Vec<Handle> = Vec::new();
    for entity in document.entities() {
        let EntityType::MText(t) = entity else {
            continue;
        };
        let first = linked.len();
        linked.extend(linked_columns(t));
        if linked.len() > first {
            linked.push(t.common.handle);
        }
    }
    for handle in linked {
        let Some(EntityType::MText(t)) = document.get_entity(handle) else {
            continue;
        };
        let record = t.common.raw_record.clone();
        if let Some(EntityType::MText(t)) = document.get_entity_mut(handle) {
            t.column_data = MTextColumnData::new();
            t.common.raw_record = record;
        }
    }
}

/// Whether the texts that hold the columns of `first` still stand as they were
/// stored, one step apart, so that they make its columns when they are read.
fn still_make_columns(first: &MText, document: &Document) -> bool {
    let info: Vec<_> = stored_block(first, COLUMN_INFO).collect();
    let stored = |code: i16| {
        info.windows(2).find_map(|pair| match pair {
            [XDataValue::Integer16(c), XDataValue::Real(v)] if *c == code => Some(*v),
            _ => None,
        })
    };
    let (Some(width), Some(gutter)) = (stored(48), stored(49)) else {
        return false;
    };
    let is_one_more = |(i, handle): (usize, Handle)| {
        if handle.is_null() {
            return true;
        }
        let Some(EntityType::MText(t)) = document.get_entity(handle) else {
            return false;
        };
        let by = (width + gutter) * (i + 1) as f64;
        let (from, to) = (first.insertion_point, t.insertion_point);
        let slack = 1e-6 * by.abs() + 1e-9 * (from.length() + to.length());
        ((to - from).length() - by.abs()).abs() <= slack
            && t.column_data.column_type == 0
            && (t.height, t.rotation) == (first.height, first.rotation)
            && t.rectangle_width == first.rectangle_width
            && t.attachment_point == first.attachment_point
    };
    first.column_data.column_type == 0 && linked_columns(first).enumerate().all(is_one_more)
}

/// Take the columns that the extended data of a text keeps for the older
/// formats out of it where they no longer hold: the writer puts those the text
/// has now in their place. The texts that make the columns of another one stay
/// as they were stored until one of them is copied alone, moved, resized or
/// erased; then each is an ordinary text for every reader, as it is here. A text
/// left as its file had it is not touched. Run before a drawing is saved.
pub fn drop_stale_columns(document: &mut Document) {
    let has_block = |t: &MText| {
        [COLUMN_INFO, LINKED_COLUMNS].iter().any(|name| stored_block(t, name).next().is_some())
    };
    let texts = || {
        document.entities().filter_map(|entity| match entity {
            EntityType::MText(t) if has_block(t) => Some(&**t),
            _ => None,
        })
    };
    let mut linked = rustc_hash::FxHashSet::default();
    for first in texts().filter(|t| linked_columns(t).next().is_some()) {
        let others = || linked_columns(first).filter(|handle| !handle.is_null());
        if others().all(|handle| !linked.contains(&handle)) && still_make_columns(first, document) {
            linked.extend(others());
            linked.insert(first.common.handle);
        }
    }
    let holds = |t: &MText| {
        linked.contains(&t.common.handle)
            || t.column_data.column_type != 0 && t.common.raw_record.is_some()
    };
    let stale: Vec<Handle> = texts().filter(|t| !holds(t)).map(|t| t.common.handle).collect();
    let acad = document.app_ids.get("ACAD").map(|app| app.handle.value());
    for handle in stale {
        if let Some(EntityType::MText(t)) = document.get_entity_mut(handle) {
            for name in [COLUMN_INFO, LINKED_COLUMNS] {
                drop_block(t, name);
            }
            // The bytes it was read from would be written instead.
            let read = &mut t.common.extended_data.raw_dwg_eed;
            read.retain(|(app, _)| Some(*app) != acad);
        }
    }
}

fn drop_block(t: &mut MText, name: &'static str) {
    let held = stored_block(t, name).count();
    let begin = format!("{name}_BEGIN");
    let opens = |value: &XDataValue| matches!(value, XDataValue::String(s) if *s == begin);
    let Some(mut record) = t.common.extended_data.remove_record("ACAD") else {
        return;
    };
    if let Some(at) = record.values.iter().position(opens) {
        let end = (at + held + 2).min(record.values.len());
        record.values.drain(at..end);
    }
    if !record.values.is_empty() {
        t.common.extended_data.add_record(record);
    }
}

/// The width of the box the text is drawn in when it takes `columns`.
pub fn box_width(t: &MText, columns: usize) -> f64 {
    match columns_in_use(t) {
        Some(c) => c.width * columns as f64 + c.gutter * columns.saturating_sub(1) as f64,
        None => t.rectangle_width.max(0.0),
    }
}

/// `t` holding as many dynamic columns as its text takes: the count it is
/// stored with only remembers how many they were. `None` when it is right.
pub fn with_drawn_columns(t: &MText, document: &document::Document) -> Option<MText> {
    columns_in_use(t).filter(|columns| columns.column_type == 2)?;
    settled(t, layout_of(t, document, false).columns)
}

fn settled(t: &MText, columns: usize) -> Option<MText> {
    let stored = columns_in_use(t)?;
    let columns = columns as i32;
    if stored.column_type != 2 || clamp_mtext_column_count(stored.column_count) == columns {
        return None;
    }
    let mut settled = t.clone();
    if columns == 1 {
        settled.rectangle_width = stored.width;
    }
    settled.column_data.column_count = columns;
    Some(settled)
}

/// The entity's `column_data` as the layout's column description.
///
/// `column_type` 0 means the MTEXT never opted into columns, so ignore whatever
/// stale width/count sit alongside it.
fn columns_of(t: &MText) -> MTextColumns {
    let Some(c) = columns_in_use(t) else {
        return MTextColumns::default();
    };
    let count = clamp_mtext_column_count(c.column_count) as usize;
    MTextColumns {
        dynamic: c.column_type == 2,
        count,
        width: c.width as f32,
        gutter: c.gutter as f32,
        flow_reversed: c.flow_reversed,
        auto_height: c.auto_height,
        heights: c
            .heights
            .iter()
            .take(count)
            .map(|height| *height as f32)
            .collect(),
    }
}

/// Combined attachment point shown as a single justify dropdown value.
fn attachment_str(a: &AttachmentPoint) -> &'static str {
    match a {
        AttachmentPoint::TopLeft => "Top left",
        AttachmentPoint::TopCenter => "Top center",
        AttachmentPoint::TopRight => "Top right",
        AttachmentPoint::MiddleLeft => "Middle left",
        AttachmentPoint::MiddleCenter => "Middle center",
        AttachmentPoint::MiddleRight => "Middle right",
        AttachmentPoint::BottomLeft => "Bottom left",
        AttachmentPoint::BottomCenter => "Bottom center",
        AttachmentPoint::BottomRight => "Bottom right",
    }
}

fn attachment_from_justify(value: &str) -> Option<AttachmentPoint> {
    Some(match value {
        "Top left" => AttachmentPoint::TopLeft,
        "Top center" => AttachmentPoint::TopCenter,
        "Top right" => AttachmentPoint::TopRight,
        "Middle left" => AttachmentPoint::MiddleLeft,
        "Middle center" => AttachmentPoint::MiddleCenter,
        "Middle right" => AttachmentPoint::MiddleRight,
        "Bottom left" => AttachmentPoint::BottomLeft,
        "Bottom center" => AttachmentPoint::BottomCenter,
        "Bottom right" => AttachmentPoint::BottomRight,
        _ => return None,
    })
}

fn drawing_dir_str(d: &DrawingDirection) -> &'static str {
    match d {
        DrawingDirection::LeftToRight => "Left to right",
        DrawingDirection::TopToBottom => "Top to bottom",
        DrawingDirection::ByStyle => "By style",
    }
}

/// The text MTEXT lays out: its stored value, except that the spaces between
/// a field's value and a right-to-left word right after it read with that
/// word — the reference draws `שלום 0 עולם` with no gap after the field
/// (the spaces end up after the word), while plain text keeps the gap.
fn display_text(t: &MText, document: &document::Document) -> String {
    use crate::entities::text_support::is_rtl_char;
    let value = &t.value;
    if !value.chars().any(is_rtl_char) {
        return value.clone();
    }
    let Some(spans) = document::fields::field_spans(document, t.common.handle, value) else {
        return value.clone();
    };
    let mut out = value.clone();
    for span in spans.iter().rev() {
        let rest = &out[span.end..];
        let gap = rest.len() - rest.trim_start_matches(' ').len();
        let after = &rest[gap..];
        if gap == 0 || !after.chars().next().is_some_and(is_rtl_char) {
            continue;
        }
        let word = after.find([' ', '\\']).unwrap_or(after.len());
        let moved = format!("{}{}{}", &after[..word], &rest[..gap], &after[word..]);
        out.replace_range(span.end.., &moved);
    }
    out
}

thread_local! {
    static BREAK_LONG_WORDS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static EDITOR_LAYOUT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `f` with MTEXT drawn from the layout [`glyph_boxes`] gives the caret:
/// the blanks a column of vertical text ends with keep their cells, where a
/// finished drawing drops them.
pub fn laid_out_for_editor<R>(f: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            EDITOR_LAYOUT.set(self.0);
        }
    }
    let _restore = Restore(EDITOR_LAYOUT.replace(true));
    f()
}

/// Runs `f` with MTEXT laid out as a table cell's text: a word wider than the
/// cell breaks inside, where an ordinary MTEXT lets it run past its width.
/// The cell editor's preview uses it, so a cell wraps while it is typed as
/// it does in the finished table.
pub fn laid_out_as_cell_text<R>(as_cell: bool, f: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            BREAK_LONG_WORDS.set(self.0);
        }
    }
    let _restore = Restore(BREAK_LONG_WORDS.replace(as_cell));
    f()
}

/// Per-visible-character world-space boxes for the MText editor's
/// click-to-select preview. Uses the exact same layout opts as `to_render`
/// so the boxes line up with the rendered glyphs.
pub fn glyph_boxes(t: &MText, document: &document::Document) -> Vec<GlyphBox> {
    layout_of(t, document, true).glyph_boxes
}

/// The MTEXT laid out as it is drawn: its sub-lines, their widths and the
/// first baseline, in the entity's own (pre-rotation) frame.
pub fn layout_of(
    t: &MText,
    document: &document::Document,
    want_glyph_boxes: bool,
) -> crate::entities::text_support::MTextLayout {
    let resolved_style = resolve_mtext_style(&t.style, document);
    let attach_h_anchor: f32 = match t.attachment_point {
        AttachmentPoint::TopCenter
        | AttachmentPoint::MiddleCenter
        | AttachmentPoint::BottomCenter => 0.5,
        AttachmentPoint::TopRight | AttachmentPoint::MiddleRight | AttachmentPoint::BottomRight => {
            1.0
        }
        _ => 0.0,
    };
    let v_anchor = match t.attachment_point {
        AttachmentPoint::TopLeft | AttachmentPoint::TopCenter | AttachmentPoint::TopRight => {
            MTextVAnchor::Top
        }
        AttachmentPoint::MiddleLeft
        | AttachmentPoint::MiddleCenter
        | AttachmentPoint::MiddleRight => MTextVAnchor::Middle,
        AttachmentPoint::BottomLeft
        | AttachmentPoint::BottomCenter
        | AttachmentPoint::BottomRight => MTextVAnchor::Bottom,
    };
    // A field shows its stored value: fields update on their evaluation
    // events (open, save, plot, regen, UPDATEFIELD), never on a redraw.
    let display = display_text(t, document);
    let opts = MTextRenderOpts {
        layer_color: crate::entities::text_support::layer_inline_color(&t.common.layer, document),
        value: &display,
        insertion: [
            t.insertion_point.x,
            t.insertion_point.y,
            t.insertion_point.z,
        ],
        height: t.height as f32,
        rect_w: t.rectangle_width as f32,
        rotation: t.rotation as f32,
        style: &resolved_style,
        attach_h_anchor,
        v_anchor,
        line_spacing_factor: t.line_spacing_factor as f32,
        exact_line_spacing: matches!(
            t.line_spacing_style,
            document::entities::LineSpacingStyle::Exactly
        ),
        rectangle_height: t.rectangle_height.unwrap_or(0.0) as f32,
        vertical_text: matches!(t.drawing_direction, DrawingDirection::TopToBottom)
            || matches!(t.drawing_direction, DrawingDirection::ByStyle)
                && resolved_style.is_vertical,
        want_glyph_boxes,
        break_long_words: BREAK_LONG_WORDS.get(),
        columns: columns_of(t),
    };
    layout_mtext_as_stored(&opts, &[t.extents_width])
}

fn to_render(t: &MText, document: &document::Document) -> RenderEntity {
    to_render_with_background(t, document).0
}

/// The text as it is drawn, and the boxes its background covers, along its lines
/// and up from them.
pub fn to_render_with_background(
    t: &MText,
    document: &document::Document,
) -> (RenderEntity, Vec<[f32; 4]>) {
    let insertion = glam::DVec3::new(
        t.insertion_point.x,
        t.insertion_point.y,
        t.insertion_point.z,
    );
    let leveled = leveled(t);
    let level = leveled.as_ref().map_or(t, |(level, _)| level);
    let mut layout = layout_of(level, document, EDITOR_LAYOUT.get());
    if let Some((level, plane)) = &leveled {
        for stroke in &mut layout.strokes {
            let [x, y] = stroke.origin;
            let origin = plane.to_world(glam::DVec3::new(x, y, level.insertion_point.z));
            stroke.plane = Some(TextPlane {
                origin: origin.into(),
                scale_origin: insertion.into(),
                x_axis: plane.x.into(),
                y_axis: plane.y.into(),
            });
        }
    }
    let drawn = RenderEntity {
        pick_tris: Vec::new(),
        object: RenderObject::Text(layout.strokes),
        snap_pts: vec![(insertion, SnapHint::Insertion)],
        tangent_geoms: vec![],
        key_vertices: vec![],
        fill_tris: vec![],
    };
    (drawn, layout.background)
}

/// The laid-out words of a line joined into one run each time they share a
/// format and stand whole spaces apart, so one text can stand for them. A
/// word a tab or a justified line moved elsewhere, and right-to-left words
/// (laid out in reading order from the right), stay runs of their own.
fn joined_runs(strokes: Vec<TextStroke>) -> Vec<TextStroke> {
    let mut joined: Vec<TextStroke> = Vec::new();
    // Where the last run's last word ends, from its first word's start.
    let mut end = 0.0_f64;
    for stroke in strokes {
        let Some(run) = stroke.run().filter(|run| !run.text.trim().is_empty()) else {
            continue;
        };
        let mut format = RunFormat::upright(&run.font, run.height, run.width_factor.abs());
        format.state.tracking = run.tracking;
        let width = |text: &str| f64::from(measure(&format, &resolve_dxf_special_chars(text)).advance);
        let own = width(&run.text);
        let last = joined.last_mut().and_then(|last| {
            let (origin, color, by_layer) = (last.origin, last.color, last.by_layer);
            let TextShape::Run(before) = &mut last.shape else {
                return None;
            };
            let same = color == stroke.color
                && by_layer == stroke.by_layer
                && before.aci == run.aci
                && before.font == run.font
                && before.bold == run.bold
                && [before.height, before.rotation, before.width_factor, before.oblique, before.tracking]
                    == [run.height, run.rotation, run.width_factor, run.oblique, run.tracking]
                && run.width_factor > 0.0
                && !before.text.chars().chain(run.text.chars()).any(is_rtl_char);
            let (sin, cos) = (run.rotation as f64).sin_cos();
            let (dx, dy) = (stroke.origin[0] - origin[0], stroke.origin[1] - origin[1]);
            let (along, across) = (dx * cos + dy * sin, dy * cos - dx * sin);
            let (gap, space) = (along - end, width(" "));
            let spaces = if space > 0.0 { (gap / space).round() } else { 0.0 };
            // The layout is worked out in f32, from the text's own corner.
            let near = run.height as f64 * 0.02;
            (same && across.abs() < near && spaces >= 0.0 && (gap - spaces * space).abs() < near)
                .then_some((before, along, spaces as usize))
        });
        match last {
            Some((before, along, spaces)) => {
                before.text.extend(std::iter::repeat_n(' ', spaces));
                before.text.push_str(&run.text);
                end = along + own;
            }
            None => {
                end = own;
                joined.push(stroke);
            }
        }
    }
    joined
}

/// EXPLODE: one single-line TEXT per line and format, at the baseline
/// origin, height, rotation and width it was laid out with, so the result
/// sits where the MTEXT was drawn. Inline colours carry over, index colours
/// as indices. (#760, #5756)
pub fn explode_mtext(t: &MText, document: &document::Document) -> Vec<document::EntityType> {
    if let Some((level, _)) = leveled(t) {
        // A TEXT stores its place and its angle in its object coordinates.
        let mut lines = explode_mtext(&level, document);
        for line in &mut lines {
            if let EntityType::Text(text) = line {
                text.normal = t.normal;
            }
        }
        return lines;
    }
    let RenderObject::Text(strokes) = to_render(t, document).object else {
        return Vec::new();
    };
    joined_runs(strokes)
        .into_iter()
        .filter_map(|stroke| {
            let TextShape::Run(run) = stroke.shape else {
                return None;
            };
            let mut text = document::entities::Text::with_value(
                spelled(&resolve_dxf_special_chars(&run.text)),
                document::types::Vector3::new(
                    stroke.origin[0],
                    stroke.origin[1],
                    t.insertion_point.z,
                ),
            );
            text.common = t.common.clone();
            text.common.handle = document::Handle::NULL;
            if let Some(index) = run.aci {
                text.common.color = document::types::Color::Index(index);
            } else if let Some([r, g, b]) = stroke.color {
                let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                text.common.color = document::types::Color::Rgb {
                    r: byte(r),
                    g: byte(g),
                    b: byte(b),
                };
            }
            text.style = t.style.clone();
            text.height = run.height as f64;
            text.rotation = run.rotation as f64;
            text.width_factor = run.width_factor as f64;
            text.oblique_angle = run.oblique as f64;
            Some(document::EntityType::Text(Box::new(text)))
        })
        .collect()
}

/// The MTEXT's attachment anchors in the shared layout vocabulary.
fn attach_anchors(t: &MText) -> (f32, MTextVAnchor) {
    let h: f32 = match t.attachment_point {
        AttachmentPoint::TopCenter
        | AttachmentPoint::MiddleCenter
        | AttachmentPoint::BottomCenter => 0.5,
        AttachmentPoint::TopRight | AttachmentPoint::MiddleRight | AttachmentPoint::BottomRight => {
            1.0
        }
        _ => 0.0,
    };
    let v = match t.attachment_point {
        AttachmentPoint::TopLeft | AttachmentPoint::TopCenter | AttachmentPoint::TopRight => {
            MTextVAnchor::Top
        }
        AttachmentPoint::MiddleLeft
        | AttachmentPoint::MiddleCenter
        | AttachmentPoint::MiddleRight => MTextVAnchor::Middle,
        AttachmentPoint::BottomLeft
        | AttachmentPoint::BottomCenter
        | AttachmentPoint::BottomRight => MTextVAnchor::Bottom,
    };
    (h, v)
}

/// Flow axis + attachment-side factor, from the shared text-grip helper.
fn width_grip_axis(t: &MText) -> (glam::DVec3, f64) {
    let (h, v) = attach_anchors(t);
    crate::entities::text_support::flow_grip_axis(
        t.rotation,
        matches!(t.drawing_direction, DrawingDirection::TopToBottom),
        h,
        v,
    )
}

fn grips(t: &MText) -> Vec<GripDef> {
    if let Some((level, plane)) = leveled(t) {
        let mut stood = grips(&level);
        for grip in &mut stood {
            grip.world = plane.to_world(grip.world);
            grip.dir = grip.dir.map(|along| plane.vector_to_world(along));
        }
        return stood;
    }
    let p = glam::DVec3::new(
        t.insertion_point.x,
        t.insertion_point.y,
        t.insertion_point.z,
    );
    let (dir, k) = width_grip_axis(t);
    let column_count = clamp_mtext_column_count(t.column_data.column_count);
    let columns_active = column_count > 1 && columns_in_use(t).is_some();
    let width_grip = p + dir * (k * box_width(t, column_count as usize));
    let mut result = vec![
        square_grip(0, p),
        oriented_triangle_grip(1, width_grip, dir * k.signum()),
    ];

    let height = t
        .rectangle_height
        .or_else(|| t.column_data.heights.first().copied())
        .unwrap_or(0.0);
    if height > 0.0 && !(columns_active && t.column_data.auto_height) {
        let (sin, cos) = t.rotation.sin_cos();
        let down = glam::DVec3::new(sin, -cos, 0.0);
        let (_, vertical) = attach_anchors(t);
        let factor: f64 = match vertical {
            MTextVAnchor::Top => 1.0,
            MTextVAnchor::Middle => 0.5,
            MTextVAnchor::Bottom => -1.0,
        };
        result.push(oriented_triangle_grip(
            2,
            p + down * (factor * height),
            down * factor.signum(),
        ));
    }
    if columns_active {
        result.push(triangle_grip(3, p + dir * (k * t.column_data.width)));
        result.push(triangle_grip(
            4,
            p + dir * (k * (t.column_data.width + t.column_data.gutter)),
        ));
    }
    result
}

/// Text without a defined width or height, or whose drawn text runs past the
/// defined box (an unbreakable word, a large inline height), shows its width
/// and height grips on the box the text is drawn in. `None` when the stored
/// box already places them.
pub fn grips_on_drawn_box(t: &MText, document: &document::Document) -> Option<Vec<GripDef>> {
    let plain = t.column_data.column_type == 0;
    let defined_width = t.rectangle_width.max(0.0);
    let defined_height = t
        .rectangle_height
        .or_else(|| t.column_data.heights.first().copied())
        .unwrap_or(0.0)
        .max(0.0);
    let no_width = defined_width <= 0.0 && plain;
    let no_height = defined_height <= 0.0;
    let layout = layout_of(t, document, false);
    let settled = settled(t, layout.columns);
    let [min_x, min_y, max_x, max_y] = layout.local_bounds;
    if min_x > max_x || min_y > max_y {
        return None;
    }
    let drawn_width = f64::from(max_x - min_x);
    let drawn_height = f64::from(max_y - min_y);
    const SLACK: f64 = 1e-6;
    let grow_width = no_width || (plain && drawn_width > defined_width + SLACK);
    let grow_height = no_height || (plain && drawn_height > defined_height + SLACK);
    if !grow_width && !grow_height {
        return settled.as_ref().map(grips);
    }
    let mut drawn = settled.unwrap_or_else(|| t.clone());
    if grow_width {
        drawn.rectangle_width = drawn_width;
    }
    if grow_height {
        drawn.rectangle_height = Some(drawn_height);
    }
    Some(grips(&drawn))
}

fn columns_str(c: &MTextColumnData) -> &'static str {
    match c.column_type {
        1 => "Static",
        2 => "Dynamic",
        _ => "None",
    }
}

fn properties(t: &MText, text_style_names: &[String]) -> Vec<PropSection> {
    // Absolute line-space distance for single spacing (~1.66 * height) scaled
    // by the line-spacing factor.
    let line_space_distance = t.height * 1.666_666_666_666_667 * t.line_spacing_factor;
    let text_frame_on = (t.background_fill_flags & 0x10) != 0;
    // Dynamic columns size the text themselves: their defined width stays
    // read-only and their height too while it is automatic. Text without
    // columns edits both (measured).
    let col_type = t.column_data.column_type;
    let width_editable = col_type == 0;
    // Dynamic columns grey the defined height whatever their height flag
    // (measured: the default boxed text stores manual height 0 and still
    // shows it read-only).
    let height_editable = col_type != 2;
    vec![
        PropSection {
            title: t!("Text").into_owned(),
            props: vec![
                Property {
                    label: t!("Contents").into_owned(),
                    field: "content",
                    value: PropValue::PlainText(t.value.clone()),
                },
                Property {
                    label: t!("Style").into_owned(),
                    field: "style",
                    value: PropValue::Choice {
                        selected: if t.style.trim().is_empty() {
                            "Standard".into()
                        } else {
                            t.style.clone()
                        },
                        options: text_style_names.to_vec(),
                    },
                },
                ro(
                    t!("Annotative").as_ref(),
                    "annotative",
                    if t.is_annotative { "Yes" } else { "No" },
                ),
                Property {
                    label: t!("Justify").into_owned(),
                    field: "justify",
                    value: PropValue::Choice {
                        selected: attachment_str(&t.attachment_point).to_string(),
                        options: [
                            "Top left",
                            "Top center",
                            "Top right",
                            "Middle left",
                            "Middle center",
                            "Middle right",
                            "Bottom left",
                            "Bottom center",
                            "Bottom right",
                        ]
                        .into_iter()
                        .map(str::to_string)
                        .collect(),
                    },
                },
                Property {
                    label: t!("Direction").into_owned(),
                    field: "direction",
                    value: PropValue::Choice {
                        selected: drawing_dir_str(&t.drawing_direction).to_string(),
                        options: ["By style", "Left to right", "Top to bottom"]
                            .into_iter()
                            .map(str::to_string)
                            .collect(),
                    },
                },
                // Fixed by the style when the style says so — see Text.
                crate::entities::common::text_height_prop(
                    t!("Text height").as_ref(),
                    "height",
                    t.height,
                    &t.style,
                    true,
                ),
                edit_angle(t!("Rotation").as_ref(), "rotation", reading_angle(t).to_degrees()),
                edit(
                    t!("Line space factor").as_ref(),
                    "line_spacing",
                    t.line_spacing_factor,
                ),
                edit(
                    t!("Line space distance").as_ref(),
                    "line_space_distance",
                    line_space_distance,
                ),
                Property {
                    label: t!("Line space style").into_owned(),
                    field: "line_space_style",
                    value: PropValue::Choice {
                        selected: match t.line_spacing_style {
                            document::entities::LineSpacingStyle::Exactly => "Exactly",
                            _ => "At least",
                        }
                        .to_string(),
                        options: ["At least", "Exactly"]
                            .into_iter()
                            .map(str::to_string)
                            .collect(),
                    },
                },
                // Yes / No as the palette shows it; the colour and border
                // offset stay in the text editor's Background menu.
                Property {
                    label: t!("Background mask").into_owned(),
                    field: "background_mask",
                    value: PropValue::Choice {
                        selected: if t.background_fill_flags & 0x01 != 0 {
                            t!("Yes")
                        } else {
                            t!("No")
                        }
                        .into_owned(),
                        options: vec![t!("Yes").into_owned(), t!("No").into_owned()],
                    },
                },
                num_row(
                    t!("Defined width").as_ref(),
                    "rect_w",
                    defined_width(t),
                    width_editable,
                ),
                num_row(
                    t!("Defined height").as_ref(),
                    "rect_h",
                    t.rectangle_height.unwrap_or(0.0),
                    height_editable,
                ),
                Property {
                    label: t!("Columns").into_owned(),
                    field: "columns",
                    value: PropValue::Choice {
                        selected: columns_str(&t.column_data).to_string(),
                        options: ["None", "Static", "Dynamic"]
                            .into_iter()
                            .map(str::to_string)
                            .collect(),
                    },
                },
                Property {
                    label: t!("Text frame").into_owned(),
                    field: "text_frame",
                    value: PropValue::BoolToggle {
                        field: "text_frame",
                        value: text_frame_on,
                    },
                },
            ],
        },
        PropSection {
            title: t!("Geometry").into_owned(),
            props: vec![
                edit(t!("Position X").as_ref(), "ins_x", t.insertion_point.x),
                edit(t!("Position Y").as_ref(), "ins_y", t.insertion_point.y),
                edit(t!("Position Z").as_ref(), "ins_z", t.insertion_point.z),
            ],
        },
    ]
}

fn apply_geom_prop(t: &mut MText, field: &str, value: &str) {
    match field {
        "content" => {
            t.value = value.to_string();
            return;
        }
        "style" => {
            t.style = value.to_string();
            return;
        }
        "justify" => {
            if let Some(next) = attachment_from_justify(value) {
                t.attachment_point = next;
            }
            return;
        }
        "background_mask" => {
            let on = value == t!("Yes").as_ref() || value.eq_ignore_ascii_case("yes");
            if !on {
                t.background_fill_flags &= !0x03;
            } else if t.background_fill_flags & 0x01 == 0 {
                // Measured: turning the mask on uses the drawing background
                // colour (flags 3), a 1.5 border and the grey fill colour.
                // A text that kept the window's colour with its mask off (2)
                // keeps its border and colour and only gets the fill bit.
                let fresh = t.background_fill_flags & 0x02 == 0;
                t.background_fill_flags |= 0x03;
                if fresh {
                    if t.background_scale < 1.0 {
                        t.background_scale = 1.5;
                    }
                    t.background_color = document::types::Color::Rgb {
                        r: 200,
                        g: 200,
                        b: 200,
                    };
                }
            }
            return;
        }
        "text_frame" => {
            // Rendered as a checkbox (BoolToggle) → the toggle sends "toggle";
            // flip the frame bit. Accept explicit "On"/"Off" too for safety.
            match value {
                "toggle" => t.background_fill_flags ^= 0x10,
                "On" => t.background_fill_flags |= 0x10,
                _ => t.background_fill_flags &= !0x10,
            }
            return;
        }
        "direction" => {
            t.drawing_direction = match value {
                "Left to right" => DrawingDirection::LeftToRight,
                "Top to bottom" => DrawingDirection::TopToBottom,
                "By style" => DrawingDirection::ByStyle,
                _ => return,
            };
            return;
        }
        "line_space_style" => {
            t.line_spacing_style = match value {
                "Exactly" => document::entities::LineSpacingStyle::Exactly,
                "At least" => document::entities::LineSpacingStyle::AtLeast,
                _ => return,
            };
            return;
        }
        "columns" => {
            let new_type = match value {
                "Static" => 1,
                "Dynamic" => 2,
                _ => 0,
            };
            // Compute defaults before borrowing column_data mutably.
            let default_w = if t.rectangle_width > 0.0 {
                t.rectangle_width
            } else {
                t.height * 10.0
            };
            let default_gut = t.height;
            let cd = &mut t.column_data;
            // Turning columns on from none seeds a consistent layout so the
            // stored data isn't a half-set column definition; the count / width
            // / gutter rows refine it. Dynamic columns default to auto-height.
            if new_type != 0 && cd.column_type == 0 {
                if cd.column_count < 2 {
                    cd.column_count = 2;
                }
                if cd.width <= 0.0 {
                    cd.width = default_w;
                }
                if cd.gutter <= 0.0 {
                    cd.gutter = default_gut;
                }
                cd.auto_height = new_type == 2;
            }
            cd.column_type = new_type;
            return;
        }
        _ => {}
    }
    let kind = if field == "rotation" {
        crate::entities::common::PropKind::Angle
    } else {
        crate::entities::common::PropKind::Length
    };
    let Some(v) = crate::entities::common::parse_prop(value, kind) else {
        return;
    };
    match field {
        "ins_x" => t.insertion_point.x = v,
        "ins_y" => t.insertion_point.y = v,
        "ins_z" => t.insertion_point.z = v,
        "height" if v > 0.0 => t.height = v,
        "rect_h" if v >= 0.0 => t.rectangle_height = (v > 0.0).then_some(v),
        "rect_w" if v >= 0.0 => set_width(t, v),
        "rotation" => on_the_level(t, |level| level.rotation = v.to_radians()),
        "line_spacing" if (0.25..=4.0).contains(&v) => t.line_spacing_factor = v,
        // Editing the absolute distance back-solves the line-spacing factor so
        // the two stay consistent (distance = height × 5/3 × factor).
        "line_space_distance" if v > 0.0 => {
            let denom = t.height * 1.666_666_666_666_667;
            if denom > 0.0 {
                let factor = v / denom;
                if (0.25..=4.0).contains(&factor) {
                    t.line_spacing_factor = factor;
                }
            }
        }
        _ => {}
    }
}

fn apply_grip(t: &mut MText, grip_id: usize, apply: GripApply) {
    if let Some(plane) = own_plane(t).filter(|_| grip_id != 0) {
        let apply = match apply {
            GripApply::Absolute(at) => GripApply::Absolute(plane.to_local(at)),
            GripApply::Translate(by) => GripApply::Translate(plane.vector_to_local(by)),
        };
        return on_the_level(t, |level| apply_grip(level, grip_id, apply));
    }
    match (grip_id, apply) {
        (0, GripApply::Absolute(p)) => {
            t.insertion_point.x = p.x;
            t.insertion_point.y = p.y;
            t.insertion_point.z = p.z;
        }
        (0, GripApply::Translate(d)) => {
            t.insertion_point.x += d.x;
            t.insertion_point.y += d.y;
            t.insertion_point.z += d.z;
        }
        (1, GripApply::Absolute(p)) => {
            // Project onto the flow axis the grip is drawn on, undoing the
            // attachment-side factor so dragging the grip on either side of
            // the insertion widens the same box.
            let (dir, k) = width_grip_axis(t);
            let dx = p.x - t.insertion_point.x;
            let dy = p.y - t.insertion_point.y;
            let projected = dx * dir.x + dy * dir.y;
            let width = (projected / k).max(0.01);
            let column_count = clamp_mtext_column_count(t.column_data.column_count);
            if t.column_data.column_type != 0 && column_count > 1 {
                t.column_data.column_count = column_count;
                let gaps = (column_count - 1) as f64;
                t.column_data.width =
                    ((width - t.column_data.gutter * gaps) / column_count as f64).max(0.01);
            } else {
                set_width(t, width);
            }
        }
        (2, GripApply::Absolute(p)) => {
            let (sin, cos) = t.rotation.sin_cos();
            let down = glam::DVec3::new(sin, -cos, 0.0);
            let delta = glam::DVec3::new(
                p.x - t.insertion_point.x,
                p.y - t.insertion_point.y,
                p.z - t.insertion_point.z,
            );
            let (_, vertical) = attach_anchors(t);
            let factor = match vertical {
                MTextVAnchor::Top => 1.0,
                MTextVAnchor::Middle => 0.5,
                MTextVAnchor::Bottom => -1.0,
            };
            let height = (delta.dot(down) / factor).max(0.01);
            t.rectangle_height = Some(height);
            if t.column_data.column_type != 0 && !t.column_data.auto_height {
                let column_count = clamp_mtext_column_count(t.column_data.column_count);
                t.column_data.column_count = column_count;
                t.column_data.heights = vec![height; column_count as usize];
            }
        }
        (3, GripApply::Absolute(p)) => {
            let (dir, k) = width_grip_axis(t);
            let delta = glam::DVec3::new(p.x - t.insertion_point.x, p.y - t.insertion_point.y, 0.0);
            t.column_data.width = (delta.dot(dir) / k).max(0.01);
        }
        (4, GripApply::Absolute(p)) => {
            let (dir, k) = width_grip_axis(t);
            let delta = glam::DVec3::new(p.x - t.insertion_point.x, p.y - t.insertion_point.y, 0.0);
            t.column_data.gutter = (delta.dot(dir) / k - t.column_data.width).max(0.0);
        }
        _ => {}
    }
}

fn apply_transform(t: &mut MText, tr: &EntityTransform) {
    let (height, columns, normal) = (t.height, t.column_data.clone(), t.normal);
    crate::entities::transform::apply_ocs_entity_transform(t, tr, normal, |entity, p1, p2| {
        crate::entities::transform::reflect_xy_point(
            &mut entity.insertion_point.x,
            &mut entity.insertion_point.y,
            p1,
            p2,
        );
        let dx = p2.x - p1.x;
        let dy = p2.y - p1.y;
        let line_angle = dy.atan2(dx);
        entity.rotation = 2.0 * line_angle - entity.rotation;
        entity.dwg_x_direction = None;
    });
    if let Some(along) = t.dwg_x_direction {
        read_along(t, dvec(along));
    }
    carry_columns(t, height, &columns);
}

impl RenderConvertible for MText {
    fn to_render(&self, document: &document::Document) -> Option<RenderEntity> {
        Some(to_render(self, document))
    }
}

impl Grippable for MText {
    fn grips(&self) -> Vec<GripDef> {
        grips(self)
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        apply_grip(self, grip_id, apply);
    }

    fn grip_menu(&self, grip_id: usize) -> Vec<crate::entities::object::GripMenuItem> {
        use crate::entities::object::{GripMenuAction, GripMenuItem};
        if grip_id == 0 {
            // Insertion point
            vec![
                GripMenuItem {
                    label: "Stretch",
                    action: GripMenuAction::Stretch,
                },
                GripMenuItem {
                    label: "Move with Text",
                    action: GripMenuAction::MoveWithText,
                },
                GripMenuItem {
                    label: "Rotate",
                    action: GripMenuAction::RotateText,
                },
            ]
        } else {
            // Width grip
            vec![GripMenuItem {
                label: "Stretch",
                action: GripMenuAction::Stretch,
            }]
        }
    }

    fn apply_grip_menu(
        &mut self,
        _grip_id: usize,
        _action: crate::entities::object::GripMenuAction,
    ) {
        // Rotate needs a follow-up angle handled by
        // `apply_grip_menu_value`; Move-with-Text is the default drag.
    }

    fn grip_menu_value_prompt(
        &self,
        _grip_id: usize,
        action: crate::entities::object::GripMenuAction,
    ) -> Option<&'static str> {
        use crate::entities::object::GripMenuAction as A;
        match action {
            A::RotateText => Some("Rotation"),
            _ => None,
        }
    }

    fn apply_grip_menu_value(
        &mut self,
        _grip_id: usize,
        action: crate::entities::object::GripMenuAction,
        value: f64,
    ) {
        use crate::entities::object::GripMenuAction as A;
        if matches!(action, A::RotateText) {
            on_the_level(self, |level| level.rotation = value.to_radians());
        }
    }
}

impl PropertyEditable for MText {
    fn geometry_properties(&self, text_style_names: &[String]) -> Vec<PropSection> {
        properties(self, text_style_names)
    }

    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        apply_geom_prop(self, field, value);
    }
}

impl Transformable for MText {
    fn apply_transform(&mut self, t: &EntityTransform) {
        apply_transform(self, t);
    }
}

impl crate::entities::traits::TextContent for document::entities::MText {
    fn text_content(&self) -> Option<String> {
        Some(self.value.clone())
    }
    fn replace_text(&mut self, search: &str, rep: &str) {
        let search_lc = search.to_lowercase();
        if self.value.to_lowercase().contains(&search_lc) {
            self.value = self.value.replace(search, rep);
        }
    }
}

#[cfg(test)]
mod explode_tests {
    use super::*;
    use crate::entities::mtext_plane::reading_axes;
    use document::EntityType;
    use glam::DVec3;

    /// The texts EXPLODE makes of `content`, with where they start.
    fn exploded(content: &str, width: f64) -> Vec<(String, [f64; 2])> {
        let mut text = MText::with_value(content, document::types::Vector3::new(5000.0, 300.0, 0.0));
        text.height = 2.5;
        text.rotation = 0.4;
        text.rectangle_width = width;
        explode_mtext(&text, &document::Document::new())
            .into_iter()
            .map(|entity| match entity {
                EntityType::Text(t) => (t.value, [t.insertion_point.x, t.insertion_point.y]),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    fn values(content: &str, width: f64) -> Vec<String> {
        exploded(content, width).into_iter().map(|(value, _)| value).collect()
    }

    /// One text per line, not one per word (#5756).
    #[test]
    fn a_line_explodes_into_one_text() {
        assert_eq!(values("ESTANTES EMPLACADOS", 0.0), ["ESTANTES EMPLACADOS"]);
        assert_eq!(values("one two  three\\Pfour five", 0.0), ["one two  three", "four five"]);
        // A line the box breaks is a line of its own.
        let wrapped = values("alpha beta gamma delta", 25.0);
        assert!(wrapped.len() > 1, "{wrapped:?}");
        assert_eq!(wrapped.join(" "), "alpha beta gamma delta");
    }

    /// Another colour or height starts another text, where it was drawn.
    #[test]
    fn another_format_explodes_into_a_text_of_its_own() {
        let parts = exploded("red {\\C1;one two} rest of it", 0.0);
        let names: Vec<&str> = parts.iter().map(|(value, _)| value.as_str()).collect();
        assert_eq!(names, ["red", "one two", "rest of it"]);
        let along = |at: [f64; 2]| at[0] * 0.4_f64.cos() + at[1] * 0.4_f64.sin();
        assert!(parts.windows(2).all(|pair| along(pair[0].1) < along(pair[1].1)));
    }

    /// A line comes apart as the TEXT that shows the same characters, though a
    /// TEXT reads more percent signs than a paragraph and no backslash codes.
    #[test]
    fn an_exploded_line_shows_the_same_characters() {
        let line = values(r"50% %%c20 %%uA \{B\\L\}", 0.0);
        assert_eq!(line, [r"50%%% %%c20 %%%%%%uA {B\L}"]);
    }

    /// Where the letters of a group in a plane of its own are drawn.
    fn points_in_the_drawing(group: &TextStroke) -> Vec<DVec3> {
        let plane = group.plane.expect("a plane");
        let [origin, x, y] = [plane.origin, plane.x_axis, plane.y_axis].map(DVec3::from);
        let (strokes, fills) = group.outlines();
        let points = strokes.iter().flatten().chain(&fills);
        points.map(|&[u, v]| origin + x * f64::from(u) + y * f64::from(v)).collect()
    }

    /// The background of a text seen from behind lies with its lines, on the
    /// other side of the insertion point.
    #[test]
    fn the_background_of_a_mirrored_text_turns_with_it() {
        let document = document::Document::new();
        let mut text = MText::with_value("AB\\PC", document::types::Vector3::new(5.0, 3.0, 0.0));
        text.height = 2.5;
        text.rectangle_width = 20.0;
        let (_, plain) = to_render_with_background(&text, &document);
        text.normal = -text.normal;
        let (drawn, turned) = to_render_with_background(&text, &document);
        let [left, bottom, right, top] = plain[0].map(f64::from);
        assert!(top <= 1.0 && bottom < -2.5, "{plain:?}");
        assert_eq!(turned, plain);
        let (left, right) = (left - 1e-4, right + 1e-4);
        let (bottom, top) = (bottom - 1e-4, top + 1e-4);
        let [along, up] = reading_axes(&text);
        assert!(along.abs_diff_eq(DVec3::X, 1e-9) && up.abs_diff_eq(DVec3::NEG_Y, 1e-9));
        let RenderObject::Text(letters) = drawn.object else {
            panic!("a text renders as text")
        };
        let points: Vec<_> = letters.iter().flat_map(points_in_the_drawing).collect();
        assert!(points.len() > 10);
        for at in points {
            let at = at - DVec3::new(5.0, 3.0, 0.0);
            let (x, y) = (at.dot(along), at.dot(up));
            assert!(left <= x && x <= right && bottom <= y && y <= top, "{x} {y} in {plain:?}");
        }
    }
}

#[cfg(test)]
mod inline_bylayer_tests {
    use super::*;
    use crate::entities::text_support::{resolve_inline_color, InlineColor};

    #[test]
    fn inline_bylayer_run_takes_the_layer_colour() {
        // A cyan MTEXT on a yellow layer whose second run is `\C256;`
        // (ByLayer): that run is drawn in the layer's yellow. It used to keep
        // the entity's cyan.
        let mut document = document::Document::new();
        let mut layer = document::tables::Layer::new("TITLES");
        layer.color = document::types::Color::Index(2);
        document.layers.add(layer).unwrap();
        let mut t = MText::with_value(
            r"TITLE \P{\H0.5x;\C256;SCALE 1:250}",
            document::types::Vector3::new(0.0, 0.0, 0.0),
        );
        t.height = 4.0;
        t.common.layer = "TITLES".to_string();
        t.common.color = document::types::Color::Index(4);

        let RenderObject::Text(strokes) = to_render(&t, &document).object else {
            panic!("MTEXT renders as text")
        };
        let yellow = resolve_inline_color(&InlineColor::Aci(2), None);
        let runs: Vec<_> = strokes
            .iter()
            .filter_map(|s| s.run().map(|r| (r.text.clone(), s.color)))
            .collect();
        assert!(
            runs.iter()
                .any(|(text, c)| text.contains("SCALE") && *c == yellow),
            "{runs:?}"
        );
        assert!(
            runs.iter()
                .any(|(text, c)| text.contains("TITLE") && c.is_none()),
            "{runs:?}"
        );
    }
}

#[cfg(test)]
mod style_flag_tests {
    use super::*;

    /// A backward or upside down style turns a TEXT, never a paragraph.
    #[test]
    fn a_paragraph_reads_the_same_in_a_mirrored_style() {
        let drawn = |document: &document::Document| {
            let mut t = MText::with_value("AB\\PC", document::types::Vector3::new(4.0, 2.0, 0.0));
            t.height = 2.5;
            let RenderObject::Text(strokes) = to_render(&t, document).object else {
                panic!("MTEXT renders as text")
            };
            strokes
                .into_iter()
                .map(|s| (s.origin, s.outlines().0.into_owned()))
                .collect::<Vec<_>>()
        };
        let plain = drawn(&document::Document::new());
        let mut turned = document::Document::new();
        let style = turned.text_styles.get_mut("Standard").expect("Standard");
        (style.flags.backward, style.flags.upside_down) = (true, true);
        assert!(!plain.is_empty());
        assert_eq!(drawn(&turned), plain);
    }
}

#[cfg(test)]
mod drawn_box_grip_tests {
    use super::*;

    fn word(width: f64, height: Option<f64>) -> MText {
        let mut t = MText::with_value(
            r"{\H3;asdaasdasdasd\P}",
            document::types::Vector3::new(0.0, 0.0, 0.0),
        );
        t.height = 0.4;
        t.attachment_point = AttachmentPoint::TopLeft;
        t.rectangle_width = width;
        t.rectangle_height = height;
        t
    }

    #[test]
    fn grips_follow_an_unbreakable_word_wider_than_the_defined_box() {
        let document = document::Document::new();
        let t = word(2.0, Some(1.0));
        let bounds = layout_of(&t, &document, false).local_bounds;
        let drawn_width = f64::from(bounds[2] - bounds[0]);
        assert!(
            drawn_width > 4.0,
            "the word is wider than the box: {drawn_width}"
        );
        let grips = grips_on_drawn_box(&t, &document).expect("grips move to the drawn box");
        let width_grip = grips.iter().find(|g| g.id == 1).unwrap();
        assert!(
            (width_grip.world.x - drawn_width).abs() < 1e-3,
            "width grip {} sits on the drawn right edge {drawn_width}",
            width_grip.world.x
        );
    }

    #[test]
    fn a_box_that_contains_the_text_keeps_its_defined_grips() {
        let document = document::Document::new();
        assert!(grips_on_drawn_box(&word(500.0, Some(500.0)), &document).is_none());
    }
}

#[cfg(test)]
mod column_gutter_tests {
    use super::*;

    #[test]
    fn new_columns_are_a_text_height_apart_in_a_drawing_in_metres() {
        let mut t = MText::with_value("text", document::types::Vector3::new(0.0, 0.0, 0.0));
        t.height = 0.25;
        t.rectangle_width = 3.0;
        apply_geom_prop(&mut t, "columns", "Static");
        assert!((t.column_data.gutter - 0.25).abs() < 1e-9, "{}", t.column_data.gutter);
    }
}

#[cfg(test)]
mod turned_style_tests {
    use super::*;

    /// A style's Backward and Upside down settings leave an MTEXT as it is:
    /// its letters stay inside its box (#5661).
    #[test]
    fn a_backward_upside_down_style_leaves_an_mtext_in_its_box() {
        let mut document = document::Document::new();
        let mut t = MText::with_value("sghl", document::types::Vector3::ZERO);
        t.height = 2.5;
        t.rectangle_width = 50.0;
        t.rotation = 0.3;
        let plain = layout_of(&t, &document, false);
        for style in document.text_styles.iter_mut() {
            style.set_backward(true);
            style.set_upside_down(true);
        }
        let turned = layout_of(&t, &document, false);
        assert_eq!(turned.local_bounds, plain.local_bounds);
        assert!(turned.local_bounds[2] > turned.local_bounds[0].max(0.0));
    }
}

#[cfg(test)]
mod column_tests {
    use super::*;

    /// A text in one column 20 wide and as high as two of its lines.
    fn text(value: &str) -> MText {
        let mut t = MText::with_value(value, document::types::Vector3::new(0.0, 0.0, 0.0));
        t.height = 1.0;
        t.attachment_point = AttachmentPoint::TopLeft;
        t.rectangle_width = 20.0;
        t.column_data.column_type = 2;
        t.column_data.column_count = 1;
        t.column_data.width = 20.0;
        t.column_data.gutter = 5.0;
        t.column_data.heights = vec![3.5];
        t
    }

    fn width_grip(grips: &[GripDef]) -> f64 {
        grips.iter().find(|grip| grip.id == 1).unwrap().world.x
    }

    #[test]
    fn a_scaled_text_scales_its_columns() {
        let mut t = text("AB");
        let double = EntityTransform::Scale {
            center: glam::DVec3::ZERO,
            factor: 2.0,
        };
        apply_transform(&mut t, &double);
        let c = &t.column_data;
        assert_eq!((t.rectangle_width, c.width, c.gutter), (40.0, 40.0, 10.0));
        assert_eq!(c.heights, [7.0]);
    }

    #[test]
    fn a_text_in_one_column_keeps_it_as_wide_as_its_box() {
        let mut t = text("AB");
        let at = GripApply::Absolute(glam::DVec3::new(12.0, 0.0, 0.0));
        apply_grip(&mut t, 1, at);
        assert_eq!((t.rectangle_width, t.column_data.width), (12.0, 12.0));
        apply_geom_prop(&mut t, "rect_w", "15");
        assert_eq!((t.rectangle_width, t.column_data.width), (15.0, 15.0));
    }

    /// Lines go by the column, whatever the box of a text that had annotation
    /// scales says; in any other text the box was changed alone.
    #[test]
    fn a_column_and_a_box_of_two_widths() {
        let document = document::Document::new();
        let mut t = text("A B");
        t.rectangle_width = 1.0;
        let lines = |t: &MText| layout_of(t, &document, false).line_count;
        assert_eq!((defined_width(&t), box_width(&t, 1), lines(&t)), (1.0, 1.0, 2));

        let mut scaled = t.clone();
        let mut record = document::xdata::ExtendedDataRecord::new("AcadAnnotative");
        record.values.push(document::xdata::XDataValue::Integer16(0));
        scaled.common.extended_data.add_record(record);
        assert_eq!((defined_width(&scaled), box_width(&scaled, 1), lines(&scaled)), (20.0, 20.0, 1));

        take_column_along(&mut t);
        assert_eq!((t.column_data.width, t.column_data.heights[0]), (1.0, 0.0));
        assert!(!is_column_left_behind(&t));
        set_width(&mut t, 0.0);
        assert_eq!((t.column_data.column_type, lines(&t)), (0, 1));
    }

    #[test]
    fn the_grips_stand_on_the_columns_the_text_takes() {
        let document = document::Document::new();
        let grips = |t: &MText| grips_on_drawn_box(t, &document).unwrap_or_else(|| super::grips(t));
        assert_eq!(width_grip(&grips(&text("A\\PB"))), 20.0);

        let full = text("A\\PB\\PC");
        assert_eq!(width_grip(&grips(&full)), 45.0);
        // Dragged there, each of the two columns gives half.
        let mut drawn = with_drawn_columns(&full, &document).expect("it takes a second column");
        let at = GripApply::Absolute(glam::DVec3::new(35.0, 0.0, 0.0));
        apply_grip(&mut drawn, 1, at);
        assert_eq!(drawn.column_data.width, 15.0);
        assert_eq!(width_grip(&grips(&drawn)), 35.0);

        // Stored in two columns of which it fills one, it has that one's width.
        let mut short = text("A");
        short.column_data.column_count = 2;
        short.rectangle_width = 45.0;
        assert_eq!(width_grip(&grips(&short)), 20.0);
        // Columns without a width are none: the text keeps its box.
        short.column_data.width = 0.0;
        assert_eq!(width_grip(&grips(&short)), 45.0);
        assert!(with_drawn_columns(&short, &document).is_none());
    }
}
