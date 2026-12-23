mod cell_editor;
mod copied_cells;
mod grip_limits;
mod numbered_text;
mod like;
pub use copied_cells::CopiedCells;
pub use grip_limits::keep_grip_off_text;
pub use like::{insert_columns_like, insert_rows_like, row_like};
pub use cell_editor::{cell_picture, CellPicture};
use document::entities::Table;
use glam::Vec3;

use crate::entities::common::{ro_prop as ro, square_grip};
use crate::entities::text_support::{
    layout_mtext, MTextRenderOpts, MTextVAnchor, ResolvedTextStyle,
};
use crate::entities::traits::{Grippable, PropertyEditable, RenderConvertible, Transformable};
use crate::entities::transform::EntityTransform;
use crate::display::render_entity::{RenderEntity, RenderObject};
use crate::entities::object::{GripApply, GripDef, PropSection, PropValue, Property};
use crate::display::wire_model::SnapHint;
use crate::entities::transform;
use crate::t;
use crate::text::font_name::FontFiles;
use glam::DVec3;

/// Largest cell grid (rows × columns) the property editor may grow a
/// table to. Row/column counts are iteration counts for
/// `apply_geom_prop`'s grow loops, but the typed number may be anything up
/// to `MAX_TYPED_MAGNITUDE` (1e15) — an unclamped request kept pushing
/// rows/columns until the allocator failed.
pub const MAX_TABLE_CELLS: usize = 1_000_000;

thread_local! {
    static PROPERTY_CELL: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static PROPERTY_CELL_ACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static PROPERTY_CELL_RANGE: std::cell::Cell<Option<(usize, usize, usize, usize)>> =
        const { std::cell::Cell::new(None) };
}

/// The picked cell range the panel edits (None: the table itself is picked).
pub fn set_prop_cell_range(range: Option<(usize, usize, usize, usize)>) {
    PROPERTY_CELL_RANGE.with(|cell| cell.set(range));
}

pub fn prop_cell_range() -> Option<(usize, usize, usize, usize)> {
    PROPERTY_CELL_RANGE.with(std::cell::Cell::get)
}

/// The colours the cell rows of the panel list by name.
pub const CELL_COLOR_NAMES: [&str; 9] = [
    "ByBlock", "ByLayer", "Red", "Yellow", "Green", "Cyan", "Blue", "Magenta", "White",
];

pub fn cell_color_name(color: document::types::Color) -> String {
    use document::types::Color;
    match color {
        Color::ByBlock => "ByBlock".into(),
        Color::ByLayer => "ByLayer".into(),
        Color::Index(i @ 1..=7) => CELL_COLOR_NAMES[i as usize + 1].into(),
        Color::Index(i) => format!("Color {i}"),
        Color::Rgb { r, g, b } => format!("{r},{g},{b}"),
        Color::None => "None".into(),
    }
}

pub fn parse_cell_color(text: &str) -> Option<document::types::Color> {
    use document::types::Color;
    let text = text.trim();
    if let Some(index) = CELL_COLOR_NAMES
        .iter()
        .position(|name| name.eq_ignore_ascii_case(text))
    {
        return Some(match index {
            0 => Color::ByBlock,
            1 => Color::ByLayer,
            i => Color::Index((i - 1) as u8),
        });
    }
    if let Some(index) = text
        .strip_prefix("Color ")
        .and_then(|n| n.trim().parse::<u8>().ok())
    {
        return Some(Color::Index(index));
    }
    let parts: Vec<u8> = text
        .split(',')
        .filter_map(|p| p.trim().parse().ok())
        .collect();
    (parts.len() == 3).then(|| Color::Rgb {
        r: parts[0],
        g: parts[1],
        b: parts[2],
    })
}

/// The data format categories a cell lists, as (name, value data type,
/// unit type) — the value type and unit bits the file stores.
pub const CELL_DATA_CATEGORIES: [(&str, i32, i32); 9] = [
    ("Angle", 2, 2),
    ("Currency", 2, 16),
    ("Date", 8, 0),
    ("Decimal Number", 2, 0),
    ("General", 512, 0),
    ("Percentage", 2, 32),
    ("Point", 16, 0),
    ("Text", 4, 0),
    ("Whole Number", 1, 0),
];

pub fn cell_data_category(data_type: i32, unit_type: i32) -> &'static str {
    // A 3D point (32) is a point as the 2D one is.
    let data_type = if data_type == 32 { 16 } else { data_type };
    CELL_DATA_CATEGORIES
        .iter()
        .find(|(_, d, u)| *d == data_type && (*u == unit_type || *d != 2))
        .or_else(|| {
            CELL_DATA_CATEGORIES
                .iter()
                .find(|(_, d, _)| *d == data_type)
        })
        .map_or("General", |(name, _, _)| name)
}

pub fn set_prop_current_cell(index: usize) {
    PROPERTY_CELL.with(|cell| cell.set(index));
}

pub fn set_prop_current_cell_active(active: bool) {
    PROPERTY_CELL_ACTIVE.with(|cell| cell.set(active));
}

pub fn prop_current_cell() -> usize {
    PROPERTY_CELL.with(std::cell::Cell::get)
}

pub fn prop_current_cell_active() -> bool {
    PROPERTY_CELL_ACTIVE.with(std::cell::Cell::get)
}

pub fn v3(v: &document::types::Vector3) -> Vec3 {
    Vec3::new(v.x as f32, v.y as f32, v.z as f32)
}

pub fn table_axes(table: &Table) -> (Vec3, Vec3) {
    let h = v3(&table.horizontal_direction).normalize_or(Vec3::X);
    let normal = v3(&table.normal).normalize_or(Vec3::Z);
    let down = h.cross(normal).normalize_or(Vec3::NEG_Y);
    (h, down)
}

/// Whether any cells of the table are merged.
pub fn has_merged_cells(table: &Table) -> bool {
    !table.merged_ranges.is_empty()
        || table
            .rows
            .iter()
            .flat_map(|row| &row.cells)
            .any(|cell| cell.merge_width > 1 || cell.merge_height > 1)
}

pub fn merged_owner_and_span(
    table: &Table,
    row: usize,
    column: usize,
) -> Option<(usize, usize, usize, usize)> {
    for range in &table.merged_ranges {
        if range.contains(row, column) {
            return (row == range.top_row && column == range.left_col).then_some((
                range.top_row,
                range.left_col,
                range.bottom_row.min(table.rows.len().saturating_sub(1)),
                range.right_col.min(table.columns.len().saturating_sub(1)),
            ));
        }
    }

    for (owner_row, table_row) in table.rows.iter().enumerate() {
        for (owner_column, cell) in table_row.cells.iter().enumerate() {
            let row_end = owner_row
                .saturating_add(cell.merge_height.max(1) as usize - 1)
                .min(table.rows.len().saturating_sub(1));
            let column_end = owner_column
                .saturating_add(cell.merge_width.max(1) as usize - 1)
                .min(table.columns.len().saturating_sub(1));
            if row >= owner_row && row <= row_end && column >= owner_column && column <= column_end
            {
                return (row == owner_row && column == owner_column).then_some((
                    owner_row,
                    owner_column,
                    row_end,
                    column_end,
                ));
            }
        }
    }

    Some((row, column, row, column))
}

/// The cell style a cell draws with (0 Title, 1 Header, 2 Data): its own
/// cell style, else its column's, else its row's (ids 1/2/3 as the file
/// stores them), else the role of its row — title, header, then data.
pub fn cell_role_kind(
    table: &Table,
    title_suppressed: bool,
    header_suppressed: bool,
    row: usize,
    column: usize,
) -> u8 {
    let explicit = |id: i32| (1..=3).contains(&id).then(|| (id - 1) as u8);
    table
        .cell(row, column)
        .and_then(|cell| explicit(cell.style_id))
        .or_else(|| table.columns.get(column).and_then(|c| explicit(c.style_id)))
        .or_else(|| table.rows.get(row).and_then(|r| explicit(r.style_id)))
        .unwrap_or(match (title_suppressed, header_suppressed, row) {
            (false, _, 0) => 0,
            (false, false, 1) | (true, false, 0) => 1,
            _ => 2,
        })
}

/// The row role a row's index gives it, or its stored row style id.
pub fn row_role_kind(
    table: &Table,
    title_suppressed: bool,
    header_suppressed: bool,
    row: usize,
) -> u8 {
    table
        .rows
        .get(row)
        .and_then(|r| {
            (1..=3)
                .contains(&r.style_id)
                .then(|| (r.style_id - 1) as u8)
        })
        .unwrap_or(match (title_suppressed, header_suppressed, row) {
            (false, _, 0) => 0,
            (false, false, 1) | (true, false, 0) => 1,
            _ => 2,
        })
}

pub fn style_for_property<'a>(
    table: &'a Table,
    row: &'a document::entities::table::TableRow,
    column: usize,
    cell: &'a document::entities::table::TableCell,
    property: document::entities::table::CellStylePropertyFlags,
) -> Option<&'a document::entities::table::CellStyle> {
    // The cell's own overrides, as either layout (DXF or binary) states them.
    if let Some(style) = cell.style.as_ref().filter(|style| style.sets(property)) {
        return Some(style);
    }
    let column_style = table
        .columns
        .get(column)
        .and_then(|column| column.style.as_ref());
    // A column's style wins over its row's (measured with named cell styles
    // on both: the column's applies where they cross). Like the cell's, a
    // row's or column's overrides count in either layout: a scaled binary
    // table states each row's text height in the override word alone.
    [column_style, row.style.as_ref()]
        .into_iter()
        .flatten()
        .find(|style| style.sets(property))
        .or_else(|| {
            table
                .base_style
                .as_ref()
                .filter(|style| style.property_flags.contains(property))
        })
}

/// A cell's text height: the content's own format when it overrides it,
/// else the cell, row, column or table style that sets it, else the row's
/// cell style (`row_height`), else the content's value.
pub fn cell_text_height(
    table: &Table,
    row: &document::entities::table::TableRow,
    column: usize,
    cell: &document::entities::table::TableCell,
    content: &document::entities::table::CellContent,
    row_height: Option<f64>,
) -> Option<f64> {
    use document::entities::table::CellStylePropertyFlags as P;
    let set = |h: f64| (h > 1e-6).then_some(h);
    let own = content.sets(P::TEXT_HEIGHT);
    own.then(|| set(content.text_height))
        .flatten()
        .or_else(|| {
            style_for_property(table, row, column, cell, P::TEXT_HEIGHT)
                .and_then(|s| set(s.text_height))
        })
        .or_else(|| row_height.and_then(set))
        .or_else(|| set(content.text_height))
}

/// An inline height that sets the whole text: `\H<n>;...` or
/// `{\H<n>;...}` at the start, with no other height change after it.
/// The flag is true for a factor (`\H<n>x;`), false for an absolute height.
fn whole_text_inline_height_code(text: &str) -> Option<(f64, bool)> {
    let body = text.strip_prefix('{').unwrap_or(text);
    let rest = body.strip_prefix("\\H")?;
    let end = rest.find(';')?;
    let value = &rest[..end];
    if rest[end + 1..].contains("\\H") {
        return None;
    }
    let (number, factor) = match value.strip_suffix(['x', 'X']) {
        Some(number) => (number, true),
        None => (value, false),
    };
    let number = number.trim().parse::<f64>().ok().filter(|h| *h > 1e-6)?;
    Some((number, factor))
}

/// An absolute inline height that sets the whole text. A factor
/// (`\H<n>x;`) is not absolute and gives None.
#[cfg(test)]
fn whole_text_inline_height(text: &str) -> Option<f64> {
    whole_text_inline_height_code(text).and_then(|(height, factor)| (!factor).then_some(height))
}

/// The text without a whole-text inline height (see above), so a typed
/// height is not overruled by it.
fn strip_whole_text_inline_height(text: &str) -> Option<String> {
    whole_text_inline_height_code(text)?;
    let braced = text.starts_with('{');
    let body = if braced { &text[1..] } else { text };
    let after = &body[body.find(';')? + 1..];
    if braced {
        // `{\H2;abc}` -> `abc`; keep the text when the brace closes earlier.
        if let Some(inner) = after
            .strip_suffix('}')
            .filter(|inner| !inner.contains(['{', '}']))
        {
            return Some(inner.to_string());
        }
        return Some(format!("{{{after}"));
    }
    Some(after.to_string())
}

/// The height a cell's first content is drawn at, as the panel shows it: a
/// whole-text inline height (an absolute one, or a factor of the height the
/// style chain gives), else the content's format and the style chain.
/// `row_height` is the row's cell style height, used when nothing on the
/// cell sets one.
pub fn shown_cell_text_height(
    table: &Table,
    row: &document::entities::table::TableRow,
    column: usize,
    cell: &document::entities::table::TableCell,
    row_height: Option<f64>,
) -> Option<f64> {
    // An empty cell holds nothing yet: text typed into it takes the height
    // the style chain gives, so that is the height it shows.
    let blank = document::entities::table::CellContent::new();
    let content = cell.contents.first().unwrap_or(&blank);
    let base = || cell_text_height(table, row, column, cell, content, row_height);
    match whole_text_inline_height_code(cell.text_value()) {
        Some((height, false)) => Some(height),
        Some((factor, true)) => base().map(|base| base * factor),
        None => base(),
    }
}

/// The text height the Properties panel shows for a cell once the drawing
/// is known: `document_row_height` is the height of the table style's row
/// style for the cell's role (title, header or data).
pub fn panel_cell_text_height(
    table: &Table,
    row: &document::entities::table::TableRow,
    column: usize,
    cell: &document::entities::table::TableCell,
    document_row_height: Option<f64>,
) -> f64 {
    shown_cell_text_height(table, row, column, cell, document_row_height).unwrap_or(0.18)
}

/// A cell's text style: the content's own, else the cell, row, column or
/// table style that sets it (by handle, or by name for a cell override).
pub fn cell_text_style(
    document: &document::Document,
    table: &Table,
    row: &document::entities::table::TableRow,
    column: usize,
    cell: &document::entities::table::TableCell,
    content: Option<&document::entities::table::CellContent>,
) -> Option<document::Handle> {
    use document::entities::table::CellStylePropertyFlags as P;
    known_text_style(document, content.and_then(|c| c.text_style_handle)).or_else(|| {
        let style = style_for_property(table, row, column, cell, P::TEXT_STYLE)?;
        known_text_style(document, style.text_style_handle).or_else(|| {
            let name = style.text_style_name.trim();
            document
                .text_styles
                .iter()
                .find(|s| !name.is_empty() && s.name.eq_ignore_ascii_case(name))
                .map(|s| s.handle)
        })
    })
}

/// The text style a table style's row style names: its handle, else the
/// style of its name (a DXF file names it).
pub fn row_style_text_style(
    document: &document::Document,
    style: Option<&document::objects::RowCellStyle>,
) -> Option<document::Handle> {
    let style = style?;
    known_text_style(document, style.text_style_handle).or_else(|| {
        let name = style.text_style_name.trim();
        document
            .text_styles
            .iter()
            .find(|s| !name.is_empty() && s.name.eq_ignore_ascii_case(name))
            .map(|s| s.handle)
    })
}

/// The handle when it names a text style of the document. An imported table
/// can reference a handle that is not there; such a handle must not win over
/// the next stage of the chain.
fn known_text_style(
    document: &document::Document,
    handle: Option<document::Handle>,
) -> Option<document::Handle> {
    handle.filter(|h| document.text_styles.iter().any(|s| s.handle == *h))
}

/// The text style a table cell's text draws with: the content's own, else the
/// cell, row, column or table style that sets it, else the row style of the
/// table style, else the Standard style. Every stage counts only when its
/// handle (or name) resolves to a text style of the document, so a dangling
/// handle falls through to the next stage instead of the stroke font "txt".
/// `cell_override` also tries the handle on the cell's own style record,
/// between the style lookup and the row style.
pub fn cell_text_style_or_standard(
    document: &document::Document,
    table: &Table,
    row: &document::entities::table::TableRow,
    column: usize,
    cell: &document::entities::table::TableCell,
    content: Option<&document::entities::table::CellContent>,
    row_style: Option<&document::objects::RowCellStyle>,
    cell_override: bool,
) -> Option<document::Handle> {
    cell_text_style(document, table, row, column, cell, content)
        .or_else(|| {
            known_text_style(
                document,
                cell_override
                    .then(|| cell.style.as_ref().and_then(|s| s.text_style_handle))
                    .flatten(),
            )
        })
        .or_else(|| row_style_text_style(document, row_style))
        .or_else(|| {
            document
                .text_styles
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case("Standard"))
                .map(|s| s.handle)
        })
}

/// The face each text style draws with, resolved the way text of that style
/// resolves anywhere else (a .shx file on disk before the built-in stroke
/// font of its name), so a table's cells match the text of its picture.
pub fn table_style_fonts(
    document: &document::Document,
) -> rustc_hash::FxHashMap<document::Handle, String> {
    document
        .text_styles
        .iter()
        .map(|style| {
            let font =
                crate::entities::text_support::resolve_text_style(&style.name, document).font_name;
            (style.handle, font)
        })
        .collect()
}

pub fn style_for_border<'a>(
    table: &'a Table,
    row: &'a document::entities::table::TableRow,
    column: usize,
    cell: &'a document::entities::table::TableCell,
    edge: document::entities::table::CellEdgeFlags,
) -> Option<&'a document::entities::table::CellStyle> {
    let column_style = table
        .columns
        .get(column)
        .and_then(|column| column.style.as_ref());
    [
        cell.style.as_ref(),
        row.style.as_ref(),
        column_style,
        table.base_style.as_ref(),
    ]
    .into_iter()
    .flatten()
    .find(|style| style.applied_border_edges.contains(edge))
}

pub fn resolved_title_suppressed(
    table: &Table,
    table_style: Option<&document::objects::TableStyle>,
) -> bool {
    table
        .legacy_style_override
        .as_ref()
        .and_then(|style| style.title_suppressed)
        .or_else(|| table_style.map(|style| style.title_suppressed))
        .unwrap_or(false)
}

pub fn resolved_header_suppressed(
    table: &Table,
    table_style: Option<&document::objects::TableStyle>,
) -> bool {
    table
        .legacy_style_override
        .as_ref()
        .and_then(|style| style.header_suppressed)
        .or_else(|| table_style.map(|style| style.header_suppressed))
        .unwrap_or(false)
}

pub fn resolved_flow_up(
    table: &Table,
    table_style: Option<&document::objects::TableStyle>,
) -> bool {
    use document::entities::table::CellStylePropertyFlags;

    table
        .legacy_style_override
        .as_ref()
        .and_then(|style| style.flow_direction)
        .map(|flow| flow != 0)
        .or_else(|| {
            table.base_style.as_ref().and_then(|style| {
                style
                    .property_flags
                    .contains(CellStylePropertyFlags::FLOW_DIRECTION_BOTTOM_TO_TOP)
                    .then_some(true)
            })
        })
        .unwrap_or_else(|| {
            matches!(
                table_style.map(|style| style.flow_direction),
                Some(document::objects::TableFlowDirection::Up)
            )
        })
}

pub fn resolved_table_margins(
    table: &Table,
    table_style: Option<&document::objects::TableStyle>,
) -> (f64, f64) {
    let horizontal = table
        .legacy_style_override
        .as_ref()
        .and_then(|style| style.horizontal_cell_margin)
        .or_else(|| table_style.map(|style| style.horizontal_margin))
        .unwrap_or(0.0);
    let vertical = table
        .legacy_style_override
        .as_ref()
        .and_then(|style| style.vertical_cell_margin)
        .or_else(|| table_style.map(|style| style.vertical_margin))
        .unwrap_or(0.0);
    (horizontal, vertical)
}

/// The margin a cell's text keeps from a side that neither the cell nor
/// its cell style sets: the table's, as the table's stored picture keeps
/// it, and half the text height only where the table has none.
///
/// A table style made for text many times larger (1.524 margins for 4.572
/// text, on a table whose cells set 0.2) leaves no room in rows and columns
/// sized for that small text: fitted with it, every row would grow and every
/// word wrap at the first edit. Beyond twice the text height the margin
/// follows the text instead, at the third of it a standard style has.
pub fn side_margin<T>(table_margin: T, text_height: T) -> T
where
    T: Copy + Default + PartialOrd + From<u8> + std::ops::Div<Output = T>,
{
    if table_margin / T::from(2) > text_height {
        text_height / T::from(3)
    } else if table_margin > T::default() {
        table_margin
    } else {
        text_height / T::from(2)
    }
}

/// Whether a margin a cell, row, column or table sets for itself can be meant
/// for its text. One more than ten text heights wide is damaged data (a file
/// held 146 on 0.2 text); the cell then takes the margin of `side_margin`.
pub fn margin_in_scale(margin: impl Into<f64>, text_height: impl Into<f64>) -> bool {
    margin.into() <= 10.0 * text_height.into()
}

pub fn table_offsets(table: &Table, scale: f32) -> (Vec<f32>, Vec<f32>) {
    let mut columns = Vec::with_capacity(table.columns.len() + 1);
    columns.push(0.0);
    for column in &table.columns {
        columns.push(columns.last().copied().unwrap_or(0.0) + column.width as f32 * scale);
    }

    let mut rows = Vec::with_capacity(table.rows.len() + 1);
    rows.push(0.0);
    for row in &table.rows {
        rows.push(rows.last().copied().unwrap_or(0.0) + row.height as f32 * scale);
    }
    (columns, rows)
}

#[derive(Clone, Copy)]
pub struct TableBreakSegment {
    start_row: usize,
    end_row: usize,
    origin: Vec3,
}

/// The space between a broken table's fragments: the table's own, else five
/// and a half data text heights (what the table shows when it stores none).
pub fn resolved_break_spacing(table: &Table, document: &document::Document) -> f64 {
    if table.break_spacing > 0.0 {
        return table.break_spacing;
    }
    let data_height = if table.rows.len() > 2 {
        data_text_height(table, document)
    } else {
        0.18
    };
    5.5 * data_height
}

/// The text height of the table style's data cells (0.18 without a style).
pub fn data_text_height(table: &Table, document: &document::Document) -> f64 {
    table
        .table_style_handle
        .and_then(|handle| match document.objects.get(&handle) {
            Some(document::objects::ObjectType::TableStyle(style)) => Some(&**style),
            _ => None,
        })
        .map_or(0.18, |style| style.data_row_style.text_height)
}

pub fn table_break_segments(
    table: &Table,
    document: &document::Document,
    h: Vec3,
    down: Vec3,
    row_offsets: &[f32],
    scale: f32,
) -> Vec<TableBreakSegment> {
    use document::entities::table::BreakOptionFlags;

    let insertion = v3(&table.insertion_point);
    if table.rows.is_empty() {
        return Vec::new();
    }
    if !table
        .break_options
        .contains(BreakOptionFlags::ENABLE_BREAKS)
    {
        return vec![TableBreakSegment {
            start_row: 0,
            end_row: table.rows.len() - 1,
            origin: insertion,
        }];
    }

    let offset_to_world = |offset: &document::types::Vector3| insertion + v3(offset);
    let mut cached: Vec<_> = table
        .break_ranges
        .iter()
        .filter_map(|range| {
            let start = range.start_row.max(0) as usize;
            let end = range.end_row.max(0) as usize;
            (start <= end && end < table.rows.len()).then(|| TableBreakSegment {
                start_row: start,
                end_row: end,
                origin: {
                    let position = offset_to_world(&range.position);
                    if position.is_finite() {
                        position
                    } else {
                        insertion
                    }
                },
            })
        })
        .collect();
    cached.sort_by_key(|segment| segment.start_row);
    let cached_complete = cached.first().is_some_and(|segment| segment.start_row == 0)
        && cached
            .last()
            .is_some_and(|segment| segment.end_row + 1 == table.rows.len())
        && cached
            .windows(2)
            .all(|pair| pair[0].end_row + 1 == pair[1].start_row);
    if cached_complete {
        return cached;
    }

    let mut segments = Vec::new();
    let mut start_row = 0usize;
    let mut segment = 0usize;
    while start_row < table.rows.len() {
        let manual_heights = table
            .break_options
            .contains(BreakOptionFlags::ALLOW_MANUAL_HEIGHTS);
        let max_height = table
            .break_data
            .get(if manual_heights { segment } else { 0 })
            .map(|data| data.height as f32 * scale)
            .filter(|height| *height > 1e-6)
            .unwrap_or(f32::INFINITY);
        let start_offset = row_offsets.get(start_row).copied().unwrap_or(0.0);
        let mut end_row = start_row;
        while end_row + 1 < table.rows.len()
            && row_offsets[end_row + 2] - start_offset <= max_height
        {
            end_row += 1;
        }
        let manual_positions = table
            .break_options
            .contains(BreakOptionFlags::ALLOW_MANUAL_POSITIONS);
        let manual_origin = manual_positions
            .then(|| table.break_data.get(segment))
            .flatten()
            .map(|data| offset_to_world(&data.position))
            .filter(|position| position.is_finite());
        let origin = manual_origin.unwrap_or_else(|| {
            let spacing = resolved_break_spacing(table, document) as f32 * scale;
            let horizontal_step = table.total_width() as f32 * scale + spacing;
            let vertical_step = if max_height.is_finite() {
                max_height + spacing
            } else {
                table.total_height() as f32 * scale + spacing
            };
            match table.break_flow_direction {
                document::entities::table::BreakFlowDirection::Left => {
                    insertion - h * segment as f32 * horizontal_step
                }
                document::entities::table::BreakFlowDirection::Vertical => {
                    insertion + down * segment as f32 * vertical_step
                }
                document::entities::table::BreakFlowDirection::Right => {
                    insertion + h * segment as f32 * horizontal_step
                }
            }
        });
        segments.push(TableBreakSegment {
            start_row,
            end_row,
            origin,
        });
        start_row = end_row.saturating_add(1);
        segment = segment.saturating_add(1);
    }

    segments
}

pub fn break_frame_for_row(
    table: &Table,
    document: &document::Document,
    row: usize,
    h: Vec3,
    down: Vec3,
    row_offsets: &[f32],
    scale: f32,
) -> (Vec3, f32) {
    let insertion = v3(&table.insertion_point);
    if let Some(segment) = table_break_segments(table, document, h, down, row_offsets, scale)
        .into_iter()
        .find(|segment| row >= segment.start_row && row <= segment.end_row)
    {
        return (
            segment.origin,
            row_offsets.get(row).copied().unwrap_or(0.0)
                - row_offsets.get(segment.start_row).copied().unwrap_or(0.0),
        );
    }

    (insertion, row_offsets.get(row).copied().unwrap_or(0.0))
}

pub fn break_frames_for_row(
    table: &Table,
    document: &document::Document,
    row: usize,
    h: Vec3,
    down: Vec3,
    row_offsets: &[f32],
    scale: f32,
    top_label_rows: usize,
    bottom_label_rows: usize,
) -> Vec<(Vec3, f32)> {
    use document::entities::table::BreakOptionFlags;

    let segments = table_break_segments(table, document, h, down, row_offsets, scale);
    let Some((segment_index, segment)) = segments
        .iter()
        .enumerate()
        .find(|(_, segment)| row >= segment.start_row && row <= segment.end_row)
    else {
        return vec![break_frame_for_row(
            table,
            document,
            row,
            h,
            down,
            row_offsets,
            scale,
        )];
    };
    let repeat_top = table
        .break_options
        .contains(BreakOptionFlags::REPEAT_TOP_LABELS)
        && top_label_rows > 0;
    let repeat_bottom = table
        .break_options
        .contains(BreakOptionFlags::REPEAT_BOTTOM_LABELS)
        && bottom_label_rows > 0;
    let top_label_rows = top_label_rows.min(table.rows.len());
    let bottom_label_rows = bottom_label_rows.min(table.rows.len());
    let bottom_start = table.rows.len().saturating_sub(bottom_label_rows);
    let top_height = row_offsets.get(top_label_rows).copied().unwrap_or(0.0);
    let mut primary_top = row_offsets.get(row).copied().unwrap_or(0.0)
        - row_offsets.get(segment.start_row).copied().unwrap_or(0.0);
    if repeat_top && segment_index > 0 {
        primary_top += top_height;
    }
    let mut frames = vec![(segment.origin, primary_top)];

    if repeat_top && row < top_label_rows {
        for repeated_segment in segments.iter().skip(1) {
            frames.push((
                repeated_segment.origin,
                row_offsets.get(row).copied().unwrap_or(0.0),
            ));
        }
    }
    if repeat_bottom && row >= bottom_start {
        let label_offset = row_offsets.get(row).copied().unwrap_or(0.0)
            - row_offsets.get(bottom_start).copied().unwrap_or(0.0);
        for (index, repeated_segment) in segments
            .iter()
            .enumerate()
            .take(segments.len().saturating_sub(1))
        {
            let content_height = row_offsets
                .get(repeated_segment.end_row + 1)
                .copied()
                .unwrap_or(0.0)
                - row_offsets
                    .get(repeated_segment.start_row)
                    .copied()
                    .unwrap_or(0.0);
            let repeated_top = content_height
                + if repeat_top && index > 0 {
                    top_height
                } else {
                    0.0
                }
                + label_offset;
            frames.push((repeated_segment.origin, repeated_top));
        }
    }
    frames
}

pub fn format_cell_value(value: &document::entities::table::CellValue) -> String {
    let display = value.display();
    if !display.is_empty() {
        return display.to_string();
    }
    use document::entities::table::CellValueType;
    match value.value_type {
        CellValueType::Long => format!("{}", value.numeric_value as i64),
        CellValueType::Double | CellValueType::Date => format!("{}", value.numeric_value),
        CellValueType::Point2D => {
            format!("{}, {}", value.point_value.x, value.point_value.y)
        }
        CellValueType::Point3D => format!(
            "{}, {}, {}",
            value.point_value.x, value.point_value.y, value.point_value.z
        ),
        CellValueType::Handle => value
            .handle_value
            .map(|handle| format!("{:X}", handle.value()))
            .unwrap_or_default(),
        _ => String::new(),
    }
}

pub fn table_cell_reference(reference: &str) -> Option<(usize, usize)> {
    let reference = reference.trim();
    let split = reference
        .char_indices()
        .find(|(_, ch)| ch.is_ascii_digit())?
        .0;
    let (letters, digits) = reference.split_at(split);
    if letters.is_empty() || digits.is_empty() {
        return None;
    }
    let mut column = 0usize;
    for ch in letters.chars() {
        if !ch.is_ascii_alphabetic() {
            return None;
        }
        column = column
            .checked_mul(26)?
            .checked_add(ch.to_ascii_uppercase() as usize - 'A' as usize + 1)?;
    }
    let row = digits.parse::<usize>().ok()?.checked_sub(1)?;
    Some((row, column.checked_sub(1)?))
}

/// A cell as an arithmetic operand: a blank cell is 0, text that is not a
/// number makes the whole expression fail (the cell keeps its literal text).
pub fn formula_cell_number(table: &Table, reference: &str) -> Option<f64> {
    let (row, column) = table_cell_reference(reference)?;
    let text = table
        .cell(row, column)
        .map(|cell| cell.text_value().trim())
        .unwrap_or("");
    if text.is_empty() {
        Some(0.0)
    } else {
        text.parse::<f64>().ok()
    }
}

/// The numeric cells a `SUM(A1:B2)` style range contributes. The walk is
/// clamped to the table: a range can name any `usize`
/// (`A1:A18446744073709551615`), and `cell()` would return None for every
/// out-of-bounds index anyway, so stopping at the last real row and column
/// collects the same values without an unbounded loop on the render path.
pub fn formula_range_values(table: &Table, first: &str, last: &str) -> Option<Vec<f64>> {
    let (r1, c1) = table_cell_reference(first)?;
    let (r2, c2) = table_cell_reference(last)?;
    let row_end = r1.max(r2).min(table.rows.len().saturating_sub(1));
    let col_end = c1.max(c2).min(table.columns.len().saturating_sub(1));
    let mut values = Vec::new();
    for row in r1.min(r2)..=row_end {
        for column in c1.min(c2)..=col_end {
            if let Some(value) = table
                .cell(row, column)
                .and_then(|cell| cell.text_value().trim().parse::<f64>().ok())
            {
                values.push(value);
            }
        }
    }
    Some(values)
}

/// Evaluates the arithmetic half of a table formula using `ocs_expr`:
/// numbers, cell references, `+ - * / ^`, parentheses and the aggregate
/// functions. A returned `None` means the body is not a well-formed
/// expression, so the cell keeps its literal text.
fn evaluate_table_formula_body(table: &Table, body: &str) -> Option<f64> {
    struct TableFormulaEnv<'a> {
        table: &'a Table,
    }

    impl ocs_expr::ScalarEnv for TableFormulaEnv<'_> {
        type Error = ();

        fn resolve_ident(&mut self, name: &str, _span: std::ops::Range<usize>) -> Result<f64, ()> {
            formula_cell_number(self.table, name).ok_or(())
        }

        fn eval_call(
            &mut self,
            name: &str,
            args: &[ocs_expr::Expr],
            _span: std::ops::Range<usize>,
        ) -> Result<f64, ()> {
            let (first, last) = match args {
                [ocs_expr::Expr {
                    kind: ocs_expr::ExprKind::Range(first, last),
                    ..
                }] => (first.as_str(), last.as_str()),
                [ocs_expr::Expr {
                    kind: ocs_expr::ExprKind::Ident(cell),
                    ..
                }] => (cell.as_str(), cell.as_str()),
                _ => return Err(()),
            };
            let values = formula_range_values(self.table, first, last).ok_or(())?;
            match name.to_ascii_uppercase().as_str() {
                "SUM" => Ok(values.iter().sum()),
                "AVERAGE" | "AVG" if !values.is_empty() => {
                    Ok(values.iter().sum::<f64>() / values.len() as f64)
                }
                "COUNT" => Ok(values.len() as f64),
                "MIN" if !values.is_empty() => {
                    Ok(values.iter().copied().fold(f64::INFINITY, f64::min))
                }
                "MAX" if !values.is_empty() => {
                    Ok(values.iter().copied().fold(f64::NEG_INFINITY, f64::max))
                }
                _ => Err(()),
            }
        }

        fn unsupported(&mut self, _expr: &ocs_expr::Expr) {}
    }

    let expr = ocs_expr::parse_expr(body, ocs_expr::ParseOptions::TABLE).ok()?;
    ocs_expr::eval_scalar(&expr, &mut TableFormulaEnv { table }).ok()
}

pub fn evaluate_table_formula(table: &Table, expression: &str) -> Option<String> {
    let body = expression.trim().strip_prefix('=')?.trim();
    // A formula that read a deleted cell shows the error a spreadsheet shows.
    if body.contains("#REF!") {
        return Some("#REF!".to_string());
    }
    if let Some((row, column)) = table_cell_reference(body) {
        return table
            .cell(row, column)
            .map(|cell| cell.text_value().to_string());
    }
    evaluate_table_formula_body(table, body).map(|value| value.to_string())
}

pub fn fallback_content_centers(
    bounds: [f32; 4],
    sizes: &[(f32, f32)],
    layout: document::entities::table::ContentLayoutFlags,
    alignment: i32,
    horizontal_spacing: f32,
    vertical_spacing: f32,
) -> Vec<(f32, f32)> {
    if sizes.is_empty() {
        return Vec::new();
    }
    let [left, top, right, bottom] = bounds;
    let inner_width = (right - left).max(0.0);
    let horiz = ((alignment - 1).rem_euclid(3)) + 1;
    let vert = ((alignment - 1) / 3) + 1;
    let mut rows: Vec<Vec<usize>> = Vec::new();
    if layout.contains(document::entities::table::ContentLayoutFlags::STACKED_VERTICAL) {
        for index in 0..sizes.len() {
            rows.push(vec![index]);
        }
    } else if layout.contains(document::entities::table::ContentLayoutFlags::STACKED_HORIZONTAL) {
        rows.push((0..sizes.len()).collect());
    } else {
        let mut row = Vec::new();
        let mut width = 0.0f32;
        for (index, (item_width, _)) in sizes.iter().copied().enumerate() {
            let next = if row.is_empty() {
                item_width
            } else {
                width + horizontal_spacing + item_width
            };
            if !row.is_empty() && next > inner_width {
                rows.push(std::mem::take(&mut row));
                width = item_width;
            } else {
                width = next;
            }
            row.push(index);
        }
        if !row.is_empty() {
            rows.push(row);
        }
    }

    let row_heights: Vec<f32> = rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|&index| sizes[index].1)
                .fold(0.0f32, f32::max)
        })
        .collect();
    let total_height =
        row_heights.iter().sum::<f32>() + vertical_spacing * rows.len().saturating_sub(1) as f32;
    let mut y = match vert {
        1 => top,
        3 => bottom - total_height,
        _ => (top + bottom - total_height) * 0.5,
    };
    let mut result = vec![(0.0f32, 0.0f32); sizes.len()];
    for (row_index, row) in rows.iter().enumerate() {
        let row_width = row.iter().map(|&index| sizes[index].0).sum::<f32>()
            + horizontal_spacing * row.len().saturating_sub(1) as f32;
        let mut x = match horiz {
            1 => left,
            3 => right - row_width,
            _ => (left + right - row_width) * 0.5,
        };
        for &index in row {
            let (width, height) = sizes[index];
            result[index] = (
                x + width * 0.5,
                y + (row_heights[row_index] - height) * 0.5 + height * 0.5,
            );
            x += width + horizontal_spacing;
        }
        y += row_heights[row_index] + vertical_spacing;
    }
    result
}

/// What a cell shows: each content's value, field or formula result.
#[cfg(any(test, feature = "test-hooks"))]
pub fn shown_cell_text(
    document: &document::Document,
    table: &Table,
    row: usize,
    column: usize,
) -> String {
    table.cell(row, column).map_or_else(String::new, |cell| {
        cell.contents
            .iter()
            .map(|content| content_display_value(document, table, content))
            .collect::<Vec<_>>()
            .join("|")
    })
}

pub fn content_display_value(
    document: &document::Document,
    table: &Table,
    content: &document::entities::table::CellContent,
) -> String {
    if let Some(handle) = content.field_handle {
        // A formula that read a deleted cell shows the error a spreadsheet
        // shows, not "####".
        let broken = document.fields.values().any(|field| {
            (field.handle == handle || field.owner == handle)
                && field.evaluator == "AcExpr"
                && field.code.contains("#REF!")
        });
        if broken {
            return "#REF!".to_string();
        }
        if let Some(value) =
            crate::entities::field::cell_text(document, handle, table.common.handle)
        {
            return value;
        }
        if let Some(value) = formula_over_formula_cells(document, table, handle) {
            return value;
        }
        if let Some(document::objects::ObjectType::Field(field)) = document.objects.get(&handle) {
            if !field.value_string.is_empty() {
                return field.value_string.clone();
            }
            let value = format_cell_value(&field.value);
            if !value.is_empty() {
                return value;
            }
        }
    }
    let value = format_cell_value(&content.value);
    evaluate_table_formula(table, &value).unwrap_or(value)
}

/// A formula cell the field evaluator cannot resolve (`=Sum(B4:H4)` over
/// cells that are themselves formulas holding a nested field such as
/// `CustomDP.Name`: the evaluator reads those cells without a field
/// context, so the nested field stays unresolved and the whole formula
/// shows nothing). Here each nested field is replaced by the number it
/// shows and each field cell by what it shows, then the plain formula
/// evaluator runs; a blank cell is skipped by the aggregate functions.
fn formula_over_formula_cells(
    document: &document::Document,
    table: &Table,
    field: document::Handle,
) -> Option<String> {
    thread_local! {
        static DEPTH: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    }
    // ponytail: every level re-evaluates all field cells of the table, so the
    // cost is (field cells)^depth; two levels cover a Sum over formula cells.
    // Cache per-cell values if deeper chains are needed.
    let depth = DEPTH.with(|d| d.get());
    if depth >= 2 {
        return None;
    }
    let mut def = document.fields.get(&field)?;
    if def.evaluator == "_text" {
        def = document
            .fields
            .values()
            .find(|f| f.owner == def.handle && f.evaluator == "AcExpr")?;
    }
    if def.evaluator != "AcExpr" {
        return None;
    }
    let mut kids: Vec<_> = document
        .fields
        .values()
        .filter(|f| f.owner == def.handle)
        .collect();
    kids.sort_by_key(|f| u64::from(f.handle));
    let body = def.code.trim().strip_prefix(r"\AcExpr")?;
    // Replace each `%<…>%` marker by the text its field shows.
    let mut expression = String::new();
    let mut rest = body;
    while let Some(start) = rest.find("%<") {
        expression.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after.find(">%")?;
        let inner = after[..end].trim();
        let shown = if let Some(index) = inner.strip_prefix(r"\_FldIdx ") {
            let kid = kids.get(index.trim().parse::<usize>().ok()?)?;
            crate::entities::field::evaluate(document, &kid.code, &[], Some(table.common.handle))?
        } else {
            crate::entities::field::evaluate(document, inner, &[], Some(table.common.handle))?
        };
        expression.push_str(shown.trim());
        rest = &after[end + 2..];
    }
    expression.push_str(rest);
    let (expression, number_format) = match expression.split_once(r"\f ") {
        Some((body, format)) => (body.trim().to_string(), Some(format.trim().to_string())),
        None => (expression.trim().to_string(), None),
    };
    // Field cells show what they show; the plain evaluator reads that.
    DEPTH.with(|d| d.set(depth + 1));
    let mut shown_table = table.clone();
    for (row, cells) in table.rows.iter().enumerate() {
        for (column, cell) in cells.cells.iter().enumerate() {
            if cell.contents.first().is_some_and(|c| c.field_handle.is_some()) {
                let text = shown_cell_text_of(document, table, cell);
                if let Some(target) = shown_table.cell_mut(row, column) {
                    target.set_text(&text);
                }
            }
        }
    }
    DEPTH.with(|d| d.set(depth));
    let value = evaluate_table_formula(&shown_table, &format!("={expression}"))?;
    // The number format kept after the formula (`\f "%lu2%pr1"`) applies to
    // the total as it does to any other formula cell.
    Some(match number_format.filter(|format| !format.is_empty()) {
        Some(format) => crate::entities::field::evaluate(
            document,
            &format!(r"\AcExpr ({value}) \f {format}"),
            &[],
            Some(table.common.handle),
        )
        .unwrap_or(value),
        None => value,
    })
}

fn shown_cell_text_of(
    document: &document::Document,
    table: &Table,
    cell: &document::entities::table::TableCell,
) -> String {
    cell.contents
        .iter()
        .map(|content| content_display_value(document, table, content))
        .collect::<Vec<_>>()
        .join("|")
}

/// A formula typed into a cell ("=A1+C1") is plain text, which other
/// programs keep showing as typed. Turns the cell into a formula field
/// (`\AcExpr (A1+C1)`), the form a formula cell is stored in, holding the
/// value the screen shows. A formula that does not evaluate stays as text.
/// Returns whether the cell changed.
pub fn typed_formula_to_field(
    document: &mut document::Document,
    table: document::Handle,
    row: usize,
    column: usize,
) -> bool {
    typed_formula_to_field_with_format(document, table, row, column, None)
}

/// `typed_formula_to_field` with a number format kept after the formula
/// (`\f "%lu2%pr3"`, from `cell_formula_format`): the field shows its
/// value in that format, as the formula it replaces did.
pub fn typed_formula_to_field_with_format(
    document: &mut document::Document,
    table: document::Handle,
    row: usize,
    column: usize,
    format: Option<&str>,
) -> bool {
    let Some(document::EntityType::Table(source)) = document.get_entity(table) else {
        return false;
    };
    let Some([content]) = source
        .cell(row, column)
        .map(|cell| cell.contents.as_slice())
    else {
        return false;
    };
    if content.field_handle.is_some() {
        return false;
    }
    let typed = content.clone();
    let raw = format_cell_value(&content.value);
    let Some(body) = raw.trim().strip_prefix('=').map(str::trim) else {
        return false;
    };
    if body.is_empty() {
        return false;
    }
    let Some(shown) = evaluate_table_formula(source, &raw) else {
        return false;
    };
    let (code, shown) = match format.map(str::trim).filter(|f| !f.is_empty()) {
        Some(format) => {
            let code = format!("\\AcExpr ({body}) {format}");
            let formatted = crate::entities::field::evaluate(document, &code, &[], Some(table));
            (code, formatted.unwrap_or(shown))
        }
        None => (format!("\\AcExpr ({body})"), shown),
    };
    if document
        .set_table_cell_field(
            table,
            row,
            column,
            "%<\\_FldIdx 0>%",
            vec![document::fields::NewField::new(code, shown)],
        )
        .is_none()
    {
        return false;
    }
    // The field is a new content; it keeps the format the typed one had.
    if let Some(document::EntityType::Table(target)) = document.get_entity_mut(table) {
        if let Some(field) = target
            .cell_mut(row, column)
            .and_then(|cell| cell.contents.first_mut())
        {
            keep_content_format(&typed, field);
        }
    }
    true
}

/// A content that takes another's place (text typed over a field, a typed
/// formula turned into its field) keeps the format the old one had: text
/// height and style, colour, rotation, alignment, data type and picture,
/// with the flags that say which of them the content sets.
pub fn keep_content_format(
    from: &document::entities::table::CellContent,
    to: &mut document::entities::table::CellContent,
) {
    to.text_height = from.text_height;
    to.text_style_handle = from.text_style_handle;
    to.text_style_name = from.text_style_name.clone();
    to.color = from.color;
    to.rotation = from.rotation;
    to.alignment = from.alignment;
    to.format_override_flags = from.format_override_flags;
    to.format_property_flags = from.format_property_flags;
    to.format_value_data_type = from.format_value_data_type;
    to.format_value_unit_type = from.format_value_unit_type;
    to.value_format = from.value_format.clone();
}

/// A formula cell's formula ("=A1+C1") and the text after it (its number
/// format, or empty).
fn cell_formula_parts(
    document: &document::Document,
    table: &Table,
    row: usize,
    column: usize,
) -> Option<(String, String)> {
    cell_formula_parts_with(document, table, row, column, false)
        .map(|(formula, tail, _)| (formula, tail))
}

/// A formula cell's formula as the editor shows it, a field inside the
/// formula (the 455 of `=(B7*455)/1000`, as a saved drawing stores one) written as
/// its value. `None` for a cell that is not a formula field. Editing such a
/// text and saving it stores the values, not the fields.
pub fn cell_formula_shown(
    document: &document::Document,
    table: &Table,
    row: usize,
    column: usize,
) -> Option<String> {
    cell_formula_parts_with(document, table, row, column, true).map(|(formula, ..)| formula)
}

/// A field inside a shown formula: where its value sits in the formula text
/// (byte range, the leading `=` counted) and the field's code, with the
/// objects its object ids refer to.
#[derive(Clone, Debug, PartialEq)]
pub struct FormulaOperand {
    pub range: std::ops::Range<usize>,
    pub code: String,
    pub objects: Vec<document::Handle>,
}

/// The fields inside the formula `cell_formula_shown` returns, in order.
pub fn cell_formula_operands(
    document: &document::Document,
    table: &Table,
    row: usize,
    column: usize,
) -> Vec<FormulaOperand> {
    cell_formula_parts_with(document, table, row, column, true)
        .map(|(.., operands)| operands)
        .unwrap_or_default()
}

/// The number format after a formula cell's formula, for a formula holding
/// fields too (see `cell_formula_shown`).
pub fn cell_formula_shown_format(
    document: &document::Document,
    table: &Table,
    row: usize,
    column: usize,
) -> Option<String> {
    cell_formula_parts_with(document, table, row, column, true)
        .map(|(_, format, _)| format)
        .filter(|format| !format.is_empty())
}

/// `code` with each `%<field>%` operand replaced by the field's value.
fn expand_operands(
    document: &document::Document,
    table: &Table,
    code: &str,
    objects: &[document::Handle],
    operands: &mut Vec<FormulaOperand>,
) -> Option<String> {
    let mut out = String::new();
    let mut rest = code;
    while let Some(start) = rest.find("%<") {
        out.push_str(&rest[..start]);
        let inner = &rest[start + 2..];
        // An operand may hold operands of its own.
        let (mut depth, mut end, mut at) = (1usize, None, 0usize);
        while at < inner.len() {
            if inner[at..].starts_with("%<") {
                depth += 1;
                at += 2;
            } else if inner[at..].starts_with(">%") {
                depth -= 1;
                if depth == 0 {
                    end = Some(at);
                    break;
                }
                at += 2;
            } else {
                at += inner[at..].chars().next().map_or(1, char::len_utf8);
            }
        }
        let end = end?;
        let host = Some(table.common.handle);
        let value = crate::entities::field::evaluate(document, &inner[..end], objects, host)?;
        // The `=` the formula text starts with is one byte.
        let from = out.len() + 1;
        out.push_str(&value);
        operands.push(FormulaOperand {
            range: from..out.len() + 1,
            code: inner[..end].to_string(),
            objects: objects.to_vec(),
        });
        rest = &inner[end + 2..];
    }
    out.push_str(rest);
    Some(out)
}

fn cell_formula_parts_with(
    document: &document::Document,
    table: &Table,
    row: usize,
    column: usize,
    expand: bool,
) -> Option<(String, String, Vec<FormulaOperand>)> {
    let [content] = table.cell(row, column)?.contents.as_slice() else {
        return None;
    };
    let field = |h| match document.objects.get(&h) {
        Some(document::objects::ObjectType::Field(f)) => Some(&**f),
        _ => None,
    };
    let mut current = field(content.field_handle?)?;
    // The container carries the template; the formula sits in its child.
    if current.evaluator_id == "_text" {
        if current.code.trim() != "%<\\_FldIdx 0>%" {
            return None;
        }
        let [child] = current.child_fields.as_slice() else {
            return None;
        };
        current = field(*child)?;
    }
    let inlined = if expand && !current.child_fields.is_empty() {
        document::fields::inline_code(document, current.handle)
    } else {
        None
    };
    if let Some((code, objects)) = inlined {
        let (body, tail) = split_expression_code(&code)?;
        let mut operands = Vec::new();
        let body = expand_operands(document, table, body, &objects, &mut operands)?;
        if body.is_empty() || !(tail.is_empty() || tail.starts_with("\\f")) {
            return None;
        }
        return Some((format!("={body}"), tail.to_string(), operands));
    }
    let (body, tail) = split_expression_code(&current.code)?;
    // After the formula only a number format may follow (`\f "%lu2%pr3"`,
    // as the reference and the Field dialog write it).
    if body.is_empty()
        || body.contains("%<")
        || !current.child_fields.is_empty()
        || !(tail.is_empty() || tail.starts_with("\\f"))
    {
        return None;
    }
    Some((format!("={body}"), tail.to_string(), Vec::new()))
}

/// The formula a formula-field cell holds, as typed ("=A1+C1"): the cell's
/// only content is a field whose one child is `\AcExpr (body)`, a number
/// format after it allowed. `None` for any other cell, a nested or mixed
/// field included.
pub fn cell_formula_text(
    document: &document::Document,
    table: &Table,
    row: usize,
    column: usize,
) -> Option<String> {
    cell_formula_parts(document, table, row, column).map(|(formula, _)| formula)
}

/// The number format after a formula cell's formula (`\f "%lu2%pr3"`), so
/// an edit of the formula keeps it. `None` when the cell has none.
pub fn cell_formula_format(
    document: &document::Document,
    table: &Table,
    row: usize,
    column: usize,
) -> Option<String> {
    cell_formula_parts(document, table, row, column)
        .map(|(_, format)| format)
        .filter(|format| !format.is_empty())
}

/// `\AcExpr (body) tail` split into the body, which may hold parentheses
/// of its own (`Sum(B4:G4)`), and what follows its closing parenthesis.
fn split_expression_code(code: &str) -> Option<(&str, &str)> {
    let rest = code.trim().strip_prefix("\\AcExpr")?.trim_start();
    if !rest.starts_with('(') {
        return None;
    }
    let mut depth = 0usize;
    for (offset, ch) in rest.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some((rest[1..offset].trim(), rest[offset + 1..].trim()));
                }
            }
            _ => {}
        }
    }
    None
}

/// Rewrite a formula cell's picture text to its computed value: the picture
/// block is what a file stores and other programs draw, and it must show the
/// same result the screen shows, not the raw "=A1+C1". Returns the picture
/// MTEXT handles whose text changed.
pub fn refresh_picture_formulas(
    document: &mut document::Document,
    table: document::Handle,
) -> Vec<document::Handle> {
    let Some(document::EntityType::Table(source)) = document.get_entity(table) else {
        return Vec::new();
    };
    let mut source = (**source).clone();
    // An edited table lets go of its picture handle but keeps the name; the
    // block is still there, and the picture lookup resolves through it.
    if source.block_record_handle.is_none() {
        if let Some(record) = document.block_records.get(&source.block_name) {
            source.block_record_handle = Some(record.handle);
        }
    }
    let mut updates: Vec<(document::Handle, String)> = Vec::new();
    let mut cells: Vec<(usize, usize, String)> = Vec::new();
    for row in 0..source.rows.len() {
        for column in 0..source.columns.len() {
            let Some(cell) = source.cell(row, column) else {
                continue;
            };
            let Some(content) = cell.contents.first() else {
                continue;
            };
            let raw = format_cell_value(&content.value);
            // A formula field keeps the value it had when last evaluated;
            // the cell and its picture follow the cells it reads.
            let formula_field = content
                .field_handle
                .is_some_and(|handle| is_formula_field(document, handle));
            if !formula_field && !raw.trim_start().starts_with('=') {
                continue;
            }
            let shown = content_display_value(document, &source, content);
            if shown == raw {
                continue;
            }
            if formula_field {
                cells.push((row, column, shown.clone()));
            }
            if let Some(picture) = cell_picture(document, &source, row, column) {
                for &member in &picture.members {
                    updates.push((member, shown.clone()));
                }
            }
        }
    }
    if let Some(document::EntityType::Table(target)) = document.get_entity_mut(table) {
        for (row, column, shown) in cells {
            if let Some(content) = target
                .cell_mut(row, column)
                .and_then(|cell| cell.contents.first_mut())
            {
                content.value.text = shown.clone();
                content.value.formatted_value = shown;
            }
        }
    }
    let mut changed = Vec::new();
    for (handle, text) in updates {
        if let Some(document::EntityType::MText(entity)) = document.get_entity_mut(handle) {
            if entity.value != text {
                entity.value = text;
                changed.push(handle);
            }
        }
    }
    changed
}

/// Whether a cell's field is one formula: a `_text` container whose only
/// child is an `AcExpr` field.
pub fn is_formula_field(document: &document::Document, container: document::Handle) -> bool {
    use document::objects::ObjectType;
    let Some(ObjectType::Field(container)) = document.objects.get(&container) else {
        return false;
    };
    let [child] = container.child_fields.as_slice() else {
        return false;
    };
    matches!(
        document.objects.get(child),
        Some(ObjectType::Field(child)) if child.evaluator_id == "AcExpr"
    )
}

pub fn resolved_content_geometry(
    document: &document::Document,
    table: &Table,
    row: usize,
    column: usize,
    cell: &document::entities::table::TableCell,
    content_index: usize,
) -> Option<document::entities::table::CellContentGeometry> {
    // The stored placement is the file's layout of the table as saved; an
    // edit drops the table's picture block, and from then on alignment,
    // margins and text place the content (as for a table drawn here).
    table.block_record_handle?;
    if let Some(geometry) = cell
        .contents
        .get(content_index)
        .and_then(|content| content.geometry.clone())
        .or_else(|| cell.geometries.get(content_index).cloned())
        .or_else(|| {
            (content_index == 0)
                .then(|| cell.geometry.clone())
                .flatten()
        })
    {
        return Some(geometry);
    }

    let handle = cell.geometry_handle?;
    let flat_index = row
        .saturating_mul(table.columns.len())
        .saturating_add(column);
    if let Some(document::objects::ObjectType::DataObject(object)) = document.objects.get(&handle) {
        if let document::objects::DataObjectData::TableGeometry(geometry) = &object.data {
            return geometry
                .cells
                .get(flat_index)
                .and_then(|cell| cell.geometry.get(content_index))
                .cloned();
        }
    }
    document.objects.values().find_map(|object| {
        let document::objects::ObjectType::DataObject(object) = object else {
            return None;
        };
        let document::objects::DataObjectData::TableGeometry(geometry) = &object.data else {
            return None;
        };
        geometry
            .cells
            .iter()
            .find(|geometry_cell| geometry_cell.table_geometry == handle)
            .and_then(|geometry_cell| geometry_cell.geometry.get(content_index))
            .cloned()
    })
}

pub fn block_cell_inserts(
    table: &Table,
    document: &document::Document,
    anno_scale: f32,
) -> Vec<document::entities::Insert> {
    use document::entities::table::ContentLayoutFlags;
    use document::entities::{AttributeEntity, EntityType, Insert};
    use document::types::Vector3;

    if table.rows.is_empty() || table.columns.is_empty() {
        return Vec::new();
    }
    let (h, down) = table_axes(table);
    let table_style = table.table_style_handle.and_then(|handle| {
        document
            .objects
            .get(&handle)
            .and_then(|object| match object {
                document::objects::ObjectType::TableStyle(style) => Some(&**style),
                _ => None,
            })
    });
    let flow = if resolved_flow_up(table, table_style) {
        -down
    } else {
        down
    };
    let (column_offsets, row_offsets) = table_offsets(table, anno_scale);
    let table_rotation = table
        .horizontal_direction
        .y
        .atan2(table.horizontal_direction.x);
    let mut inserts = Vec::new();

    for (row_index, row) in table.rows.iter().enumerate() {
        for (column_index, cell) in row.cells.iter().enumerate() {
            let Some((_, _, row_end, column_end)) =
                merged_owner_and_span(table, row_index, column_index)
            else {
                continue;
            };
            let block_contents: Vec<_> = cell
                .contents
                .iter()
                .enumerate()
                .filter(|(_, content)| content.block_handle.is_some())
                .collect();
            if block_contents.is_empty() {
                continue;
            }
            let (origin, row_top) = break_frame_for_row(
                table,
                document,
                row_index,
                h,
                flow,
                &row_offsets,
                anno_scale,
            );
            let row_bottom = row_top
                + row_offsets
                    .get(row_end + 1)
                    .copied()
                    .unwrap_or(row_offsets[row_index])
                - row_offsets[row_index];
            let column_left = column_offsets[column_index];
            let column_right = column_offsets
                .get(column_end + 1)
                .copied()
                .unwrap_or(column_left);
            let layout_style = style_for_property(
                table,
                row,
                column_index,
                cell,
                document::entities::table::CellStylePropertyFlags::CONTENT_LAYOUT,
            );
            let layout = layout_style
                .map(|style| style.layout_flags)
                .unwrap_or(ContentLayoutFlags::FLOW);
            let count = block_contents.len() as f32;

            for (slot_index, (content_index, content)) in block_contents.into_iter().enumerate() {
                let Some(block_handle) = content.block_handle else {
                    continue;
                };
                let Some(record) = document
                    .block_records
                    .iter()
                    .find(|record| record.handle == block_handle)
                else {
                    continue;
                };
                let mut x = (column_left + column_right) * 0.5;
                let mut y = (row_top + row_bottom) * 0.5;
                let mut z = 0.0f32;
                if let Some(geometry) = resolved_content_geometry(
                    document,
                    table,
                    row_index,
                    column_index,
                    cell,
                    content_index,
                ) {
                    x = column_left + geometry.distance_to_center.x as f32 * anno_scale;
                    y = row_top - geometry.distance_to_center.y as f32 * anno_scale;
                    z = geometry.distance_to_center.z as f32 * anno_scale;
                } else if count > 1.0 {
                    let index = slot_index as f32;
                    if layout.contains(ContentLayoutFlags::STACKED_VERTICAL) {
                        y = row_top + (index + 0.5) * (row_bottom - row_top) / count;
                    } else {
                        x = column_left + (index + 0.5) * (column_right - column_left) / count;
                    }
                }
                let mut position =
                    origin + h * x + flow * y + v3(&table.normal).normalize_or(Vec3::Z) * z;
                let scale_style = style_for_property(
                    table,
                    row,
                    column_index,
                    cell,
                    document::entities::table::CellStylePropertyFlags::BLOCK_SCALE,
                );
                let style_scale = scale_style
                    .map(|style| style.scale)
                    .filter(|scale| scale.abs() > 1e-9)
                    .unwrap_or(1.0);
                let content_scale = if content.format_property_flags
                    & document::entities::table::CellStylePropertyFlags::BLOCK_SCALE.bits() as i32
                    != 0
                    && content.scale.abs() > 1e-9
                {
                    content.scale
                } else if cell.block_scale.abs() > 1e-9 {
                    cell.block_scale
                } else {
                    1.0
                };
                let mut scale = if content.format_property_flags
                    & document::entities::table::CellStylePropertyFlags::BLOCK_SCALE.bits() as i32
                    != 0
                {
                    content_scale
                } else {
                    style_scale.max(content_scale)
                } * anno_scale as f64;
                let auto_scale = cell.auto_fit
                    || style_for_property(
                        table,
                        row,
                        column_index,
                        cell,
                        document::entities::table::CellStylePropertyFlags::AUTO_SCALE,
                    )
                    .is_some_and(|style| {
                        style
                            .property_flags
                            .contains(document::entities::table::CellStylePropertyFlags::AUTO_SCALE)
                    });
                let block_bounds = crate::entities::bounds::cell_block_bounds(document, &record.name);
                // A cell's margin: its style override, else the table's.
                let (table_h_margin, table_v_margin) = resolved_table_margins(
                    table,
                    table.table_style_handle.and_then(|handle| {
                        match document.objects.get(&handle) {
                            Some(document::objects::ObjectType::TableStyle(style)) => Some(&**style),
                            _ => None,
                        }
                    }),
                );
                let margin = |property| {
                    use document::entities::table::CellStylePropertyFlags as P;
                    let horizontal = matches!(property, P::MARGIN_LEFT | P::MARGIN_RIGHT);
                    style_for_property(table, row, column_index, cell, property)
                        .map(|style| match property {
                            P::MARGIN_LEFT => style.margin_left,
                            P::MARGIN_RIGHT => style.margin_right,
                            P::MARGIN_TOP => style.margin_top,
                            _ => style.margin_bottom,
                        })
                        .unwrap_or(if horizontal {
                            table_h_margin
                        } else {
                            table_v_margin
                        })
                        * anno_scale as f64
                };
                let margin_left =
                    margin(document::entities::table::CellStylePropertyFlags::MARGIN_LEFT);
                let margin_right =
                    margin(document::entities::table::CellStylePropertyFlags::MARGIN_RIGHT);
                let margin_top =
                    margin(document::entities::table::CellStylePropertyFlags::MARGIN_TOP);
                let margin_bottom =
                    margin(document::entities::table::CellStylePropertyFlags::MARGIN_BOTTOM);
                if let Some(bounds) = block_bounds.filter(|_| auto_scale) {
                    let width = bounds.max.x - bounds.min.x;
                    let height = bounds.max.y - bounds.min.y;
                    let fit_x = ((column_right - column_left) as f64 - margin_left - margin_right)
                        .max(0.0)
                        / width.max(1e-9);
                    let fit_y = ((row_bottom - row_top) as f64 - margin_top - margin_bottom)
                        .max(0.0)
                        / height.max(1e-9);
                    scale *= fit_x.min(fit_y);
                }
                let rotation_style = style_for_property(
                    table,
                    row,
                    column_index,
                    cell,
                    document::entities::table::CellStylePropertyFlags::ROTATION,
                );
                let content_rotation_explicit = content.format_property_flags
                    & document::entities::table::CellStylePropertyFlags::ROTATION.bits() as i32
                    != 0;
                let content_rotation = if content_rotation_explicit {
                    content.rotation
                } else {
                    rotation_style
                        .map(|style| style.rotation)
                        .unwrap_or(cell.rotation)
                };
                let rotation = table_rotation + content_rotation;
                // A lone block sits where the cell's alignment puts it: its
                // rotated, scaled extents against the cell's margins.
                let placed_here = count <= 1.0
                    && resolved_content_geometry(
                        document,
                        table,
                        row_index,
                        column_index,
                        cell,
                        content_index,
                    )
                    .is_none();
                if let Some(bounds) = block_bounds.filter(|_| placed_here) {
                    let alignment = style_for_property(
                        table,
                        row,
                        column_index,
                        cell,
                        document::entities::table::CellStylePropertyFlags::ALIGNMENT,
                    )
                    .map(|style| style.alignment)
                    .unwrap_or(5);
                    let (sin, cos) = content_rotation.sin_cos();
                    let width = (bounds.max.x - bounds.min.x) * scale.abs();
                    let height = (bounds.max.y - bounds.min.y) * scale.abs();
                    let half_x = ((width * cos).abs() + (height * sin).abs()) * 0.5;
                    let half_y = ((width * sin).abs() + (height * cos).abs()) * 0.5;
                    let cell_x = match (alignment - 1).rem_euclid(3) {
                        0 => column_left as f64 + margin_left + half_x,
                        2 => column_right as f64 - margin_right - half_x,
                        _ => (column_left + column_right) as f64 * 0.5,
                    };
                    let cell_y = match (alignment - 1).div_euclid(3) {
                        0 => row_top as f64 + margin_top + half_y,
                        2 => row_bottom as f64 - margin_bottom - half_y,
                        _ => (row_top + row_bottom) as f64 * 0.5,
                    };
                    let shift = h * (cell_x as f32 - x) + flow * (cell_y as f32 - y);
                    position += shift;
                }
                let mut insert = Insert::new(
                    record.name.clone(),
                    Vector3::new(position.x as f64, position.y as f64, position.z as f64),
                );
                insert.common = table.common.clone();
                insert.normal = table.normal;
                insert.rotation = rotation;
                insert.set_x_scale(scale);
                insert.set_y_scale(scale);
                insert.set_z_scale(scale);
                let local_anchor = if let Some(bounds) = block_bounds {
                    (bounds.min + bounds.max) * 0.5
                } else {
                    crate::entities::block_ref::block_base_point(document, &record.name)
                };
                let transformed_anchor =
                    crate::entities::block_ref::insert_transform(document, &insert)
                        .apply(local_anchor);
                insert.insert_point = insert.insert_point
                    + Vector3::new(
                        position.x as f64 - transformed_anchor.x,
                        position.y as f64 - transformed_anchor.y,
                        position.z as f64 - transformed_anchor.z,
                    );
                let attribute_definitions: Vec<_> = record
                    .entity_handles
                    .iter()
                    .filter_map(|handle| match document.get_entity(*handle) {
                        Some(EntityType::AttributeDefinition(definition)) => Some(definition),
                        _ => None,
                    })
                    .collect();
                for attribute in &content.attributes {
                    let definition = match document.get_entity(attribute.definition_handle) {
                        Some(EntityType::AttributeDefinition(definition)) => Some(definition),
                        _ => attribute_definitions
                            .get(attribute.index.max(0) as usize)
                            .copied(),
                    };
                    let Some(definition) = definition else {
                        continue;
                    };
                    let mut entity =
                        AttributeEntity::from_definition(definition, Some(attribute.value.clone()));
                    document::Entity::apply_transform(
                        &mut entity,
                        &crate::entities::block_ref::insert_transform(document, &insert),
                    );
                    entity.common.handle = table.common.handle;
                    insert.attributes.push(entity);
                }
                inserts.push(insert);
            }
        }
    }
    inserts
}

impl RenderConvertible for Table {
    fn to_render(&self, document: &document::Document) -> Option<RenderEntity> {
        if self.rows.is_empty() || self.columns.is_empty() {
            return None;
        }

        // Lay the table out in a local frame with the origin at zero. The world
        // insertion point is added back as f64 at the widening step below, so
        // large coordinates (UTM etc.) keep full precision instead of snapping
        // onto the coarse f32 grid — which would collide cell-text baselines and
        // overflow the integer border-dedup keys.
        let base = [
            self.insertion_point.x,
            self.insertion_point.y,
            self.insertion_point.z,
        ];
        let origin = Vec3::ZERO;
        let (h, v_down) = table_axes(self);

        let col_offsets: Vec<f32> = {
            let mut off = 0.0f32;
            let mut v = vec![0.0f32];
            for col in &self.columns {
                off += col.width as f32;
                v.push(off);
            }
            v
        };
        let total_w = *col_offsets.last().unwrap_or(&0.0);

        let row_offsets: Vec<f32> = {
            let mut off = 0.0f32;
            let mut v = vec![0.0f32];
            for row in &self.rows {
                off += row.height as f32;
                v.push(off);
            }
            v
        };
        let total_h = *row_offsets.last().unwrap_or(&0.0);

        let mut pts: Vec<[f32; 3]> = Vec::new();
        let mut tris_pts: Vec<[f32; 3]> = Vec::new();

        // Per-cell borders. When a cell carries a CellStyle, honour the
        // visibility / `invisible` flag of each of its four borders so
        // hidden borders disappear from the grid. Cells with no style still
        // emit the standard four borders. To avoid drawing each shared edge
        // twice we coalesce the segments by their (start, end) coordinates.
        use rustc_hash::FxHashSet as HashSet;
        let mut emitted: HashSet<(i32, i32, i32, i32)> = HashSet::default();
        let try_add = |a: Vec3,
                       b: Vec3,
                       vis: bool,
                       emitted: &mut HashSet<(i32, i32, i32, i32)>,
                       pts: &mut Vec<[f32; 3]>| {
            if !vis {
                return;
            }
            let key = (
                (a.x * 1_000.0) as i32,
                (a.y * 1_000.0) as i32,
                (b.x * 1_000.0) as i32,
                (b.y * 1_000.0) as i32,
            );
            let key_rev = (key.2, key.3, key.0, key.1);
            if emitted.contains(&key) || emitted.contains(&key_rev) {
                return;
            }
            emitted.insert(key);
            if !pts.is_empty() {
                pts.push([f32::NAN; 3]);
            }
            pts.push([a.x, a.y, a.z]);
            pts.push([b.x, b.y, b.z]);
        };
        for (ri, row) in self.rows.iter().enumerate() {
            let row_top = row_offsets[ri];
            let row_bot = row_offsets
                .get(ri + 1)
                .copied()
                .unwrap_or(row_top + row.height as f32);
            for (ci, cell) in row.cells.iter().enumerate() {
                let col_left = col_offsets[ci];
                let col_right = col_offsets.get(ci + 1).copied().unwrap_or(
                    col_left + self.columns.get(ci).map(|c| c.width as f32).unwrap_or(1.0),
                );
                // Default to visible when no style override is present.
                let (top_vis, right_vis, bottom_vis, left_vis) = cell
                    .style
                    .as_ref()
                    .map(|s| {
                        (
                            !s.top_border.invisible,
                            !s.right_border.invisible,
                            !s.bottom_border.invisible,
                            !s.left_border.invisible,
                        )
                    })
                    .unwrap_or((true, true, true, true));
                let tl = origin + h * col_left + v_down * row_top;
                let tr = origin + h * col_right + v_down * row_top;
                let br_ = origin + h * col_right + v_down * row_bot;
                let bl = origin + h * col_left + v_down * row_bot;
                try_add(tl, tr, top_vis, &mut emitted, &mut pts);
                try_add(tr, br_, right_vis, &mut emitted, &mut pts);
                try_add(bl, br_, bottom_vis, &mut emitted, &mut pts);
                try_add(tl, bl, left_vis, &mut emitted, &mut pts);
            }
        }
        // Suppress unused-variable warnings now that the simple grid-pass
        // is gone — col/row offsets still feed cell drawing below.
        let _ = (total_w, total_h);

        // Cell text — resolve defaults via TableStyle, then layer per-cell
        // overrides on top. Resolution order (text height, text style, alignment):
        //   1. CellContent.* (per-content explicit override)
        //   2. CellStyle.*   (per-cell explicit override)
        //   3. TableStyle.<row_kind>_row_style.* (table-wide default for this row class)
        //   4. compiled-in fallback (0.18 / "txt" / MiddleCenter)
        //
        // Row classification: row 0 is Title (when not suppressed), row 1 is
        // Header (when not suppressed), everything else is Data. The two
        // suppressed flags shift the leading rows down to Data.
        let lookup_style = |h: document::Handle| -> Option<&document::tables::TextStyle> {
            document.text_styles.iter().find(|s| s.handle == h)
        };
        let table_style: Option<&document::objects::TableStyle> =
            self.table_style_handle.and_then(|h| {
                document.objects.get(&h).and_then(|obj| match obj {
                    document::objects::ObjectType::TableStyle(ts) => Some(&**ts),
                    _ => None,
                })
            });
        let title_suppressed = resolved_title_suppressed(self, table_style);
        let header_suppressed = resolved_header_suppressed(self, table_style);

        let style_fonts = table_style_fonts(document);
        let files = FontFiles::of(document);
        let font_for_handle = |handle: Option<document::Handle>| -> Option<String> {
            handle.and_then(|h| style_fonts.get(&h).cloned())
        };
        // Build a ResolvedTextStyle for the cell — needed by the shared MText
        // pipeline so inline `\W`, `\Q`, etc. compose with the style baseline.
        let resolved_style_for_handle =
            |handle: Option<document::Handle>, font_name: String| -> ResolvedTextStyle {
                let style = handle.and_then(&lookup_style);
                ResolvedTextStyle {
                    font_name,
                    width_factor: style.map(|s| s.width_factor as f32).unwrap_or(1.0),
                    oblique_angle: style.map(|s| s.oblique_angle as f32).unwrap_or(0.0),
                    is_backward: style.map(|s| s.is_backward()).unwrap_or(false),
                    is_upside_down: style.map(|s| s.is_upside_down()).unwrap_or(false),
                    is_vertical: style.map(|s| s.is_vertical).unwrap_or(false),
                    files: files.clone(),
                }
            };

        for (ri, row) in self.rows.iter().enumerate() {
            let row_top = row_offsets[ri];
            let row_bot = row_offsets
                .get(ri + 1)
                .copied()
                .unwrap_or(row_top + row.height as f32);
            let row_mid = (row_top + row_bot) * 0.5;

            // Pick the appropriate row_style from TableStyle for this row's role.
            let legacy_row_style: Option<&document::objects::RowCellStyle> =
                table_style.map(|ts| {
                    let kind = match (title_suppressed, header_suppressed, ri) {
                        (false, _, 0) => 0,     // title
                        (false, false, 1) => 1, // header
                        (true, false, 0) => 1,  // header pulled up
                        _ => 2,                 // data
                    };
                    match kind {
                        0 => &ts.title_row_style,
                        1 => &ts.header_row_style,
                        _ => &ts.data_row_style,
                    }
                });
            // A row naming a cell style of the table style draws with it.
            let named_row_style = table_style
                .filter(|_| row.style_id != 0)
                .and_then(|ts| ts.cell_style_by_id(row.style_id))
                .map(|cell| cell.cell_style.to_row_style());
            let row_style = named_row_style.as_ref().or(legacy_row_style);

            for (ci, cell) in row.cells.iter().enumerate() {
                // What the cell shows (a field's value, a formula's result),
                // as for a table drawn from its cells outside a block.
                let shown = cell
                    .contents
                    .first()
                    .map(|content| content_display_value(document, self, content))
                    .unwrap_or_default();
                let text = shown.as_str();
                if text.is_empty() {
                    continue;
                }
                // The cell style the cell draws with: its own id, else its
                // column's, else its row's; a named (non-role) style by id.
                let first_id = [
                    cell.style_id,
                    self.columns.get(ci).map_or(0, |column| column.style_id),
                    row.style_id,
                ]
                .into_iter()
                .find(|id| *id != 0);
                let named_cell = table_style
                    .zip(first_id.filter(|id| *id > 3))
                    .and_then(|(ts, id)| ts.cell_style_by_id(id))
                    .map(|named| named.cell_style.to_row_style());
                let row_style = named_cell
                    .as_ref()
                    .or_else(|| {
                        table_style.map(|ts| {
                            match cell_role_kind(self, title_suppressed, header_suppressed, ri, ci)
                            {
                                0 => &ts.title_row_style,
                                1 => &ts.header_row_style,
                                _ => &ts.data_row_style,
                            }
                        })
                    })
                    .or(row_style);

                let col_left = col_offsets[ci];
                let col_width = self.columns.get(ci).map(|c| c.width as f32).unwrap_or(1.0);
                let col_right = col_left + col_width;

                // Resolve text height: content → cell-style → row-style → 0.18.
                let content = cell.contents.first();
                let cell_h = content
                    .and_then(|c| {
                        cell_text_height(self, row, ci, cell, c, row_style.map(|s| s.text_height))
                    })
                    .or_else(|| {
                        cell.style
                            .as_ref()
                            .map(|s| s.text_height)
                            .filter(|h| *h > 1e-6)
                    })
                    .or_else(|| row_style.map(|s| s.text_height).filter(|h| *h > 1e-6))
                    .map(|h| h as f32)
                    .unwrap_or(0.18);
                let margin = cell_h * 0.5_f32;

                // Resolve text-style handle: content → cell-style → row-style.
                let style_handle = cell_text_style_or_standard(
                    document, self, row, ci, cell, content, row_style, true,
                );
                let font_owned = font_for_handle(style_handle).unwrap_or_else(|| "txt".to_string());
                let resolved = resolved_style_for_handle(style_handle, font_owned);

                // Alignment resolution: cell.style.alignment (1-9) overrides;
                // otherwise fall back to row_style.alignment, then MiddleCenter.
                let align = cell
                    .style
                    .as_ref()
                    .map(|s| s.alignment)
                    .filter(|a| *a != 0)
                    .or_else(|| row_style.map(|s| s.alignment as i32))
                    .unwrap_or(5);
                let horiz = ((align - 1).rem_euclid(3)) + 1; // 1=left, 2=center, 3=right
                let vert = ((align - 1) / 3) + 1; // 1=top, 2=middle, 3=bottom

                // Position the cell's MText block anchor at the requested
                // alignment corner / midpoint of the cell's content area.
                let (x_offset, attach_h_anchor) = match horiz {
                    1 => (col_left + margin, 0.0_f32),
                    3 => (col_right - margin, 1.0_f32),
                    _ => (col_left + col_width * 0.5, 0.5_f32),
                };
                let (y_offset, v_anchor) = match vert {
                    1 => (row_top + margin, MTextVAnchor::Top),
                    3 => (row_bot - margin, MTextVAnchor::Bottom),
                    _ => (row_mid, MTextVAnchor::Middle),
                };
                let text_origin = origin + h * x_offset + v_down * y_offset;

                // Content rotation (radians) on top of table cell rotation.
                let rot = content.map(|c| c.rotation as f32).unwrap_or(0.0) + cell.rotation as f32;
                let layout = layout_mtext(&MTextRenderOpts {
                    layer_color: None,
                    // Not an MTEXT: text in a fixed box, never columnar.
                    columns: Default::default(),
                    value: text,
                    insertion: [text_origin.x as f64, text_origin.y as f64, origin.z as f64],
                    height: cell_h,
                    // Wraps within the cell like the drawn table does.
                    rect_w: (col_width - 2.0 * margin).max(0.0),
                    rotation: rot,
                    style: &resolved,
                    attach_h_anchor,
                    v_anchor,
                    line_spacing_factor: 1.0,
                    exact_line_spacing: false,
                    rectangle_height: 0.0,
                    vertical_text: false,
                    want_glyph_boxes: false,
                    break_long_words: true,
                });
                // Flatten TextStroke groups into the table's Lines buffer.
                // Per-run inline `\C` / `\c` colour is dropped here because the
                // table emits a single RenderObject::Lines for borders + text;
                // tracking it would require splitting the table into multiple
                // WireModels per cell colour. Borders + uniform-coloured runs
                // honour the entity's outer colour.
                for ts in &layout.strokes {
                    let ox = ts.origin[0] as f32;
                    let oy = ts.origin[1] as f32;
                    for stroke in &ts.strokes {
                        if stroke.len() < 2 {
                            continue;
                        }
                        if !pts.is_empty() {
                            pts.push([f32::NAN; 3]);
                        }
                        for &[x, y] in stroke {
                            pts.push([x + ox, y + oy, origin.z]);
                        }
                    }
                    for &[x, y] in &ts.fill_tris {
                        tris_pts.push([x + ox, y + oy, origin.z]);
                    }
                }
            }
        }

        // The layout above is in a local f32 frame (small magnitudes). Widen to
        // f64 and add the world insertion so the absolute position carries full
        // precision; tessellate.rs then applies world_offset.
        let pts_f64: Vec<[f64; 3]> = pts
            .into_iter()
            .map(|[x, y, z]| {
                if x.is_nan() {
                    [f64::NAN, f64::NAN, f64::NAN]
                } else {
                    [x as f64 + base[0], y as f64 + base[1], z as f64 + base[2]]
                }
            })
            .collect();
        let fill_tris_f64: Vec<[f64; 3]> = tris_pts
            .into_iter()
            .map(|[x, y, z]| [x as f64 + base[0], y as f64 + base[1], z as f64 + base[2]])
            .collect();
        Some(RenderEntity {
            pick_tris: Vec::new(),
            object: RenderObject::Lines(pts_f64),
            snap_pts: vec![(
                glam::DVec3::new(
                    self.insertion_point.x,
                    self.insertion_point.y,
                    self.insertion_point.z,
                ),
                SnapHint::Insertion,
            )],
            tangent_geoms: vec![],
            key_vertices: vec![],
            fill_tris: fill_tris_f64,
        })
    }
}

/// Builds colored geometry for tables without a stored display block.
pub fn tessellate_table(
    tab: &Table,
    document: &document::Document,
    selected: bool,
    entity_color: [f32; 4],
    line_weight_px: f32,
    // Annotation scale: multiplies the table's paper-size geometry so an
    // annotative table renders at the current annotation scale. 1.0 for a
    // non-annotative table (its geometry is already at model size).
    anno_scale: f32,
    // FIELDDISPLAY: fields show on a gray box.
    field_display: bool,
) -> Vec<crate::display::wire_model::WireModel> {
    use crate::display::tess_util::aci_to_rgba;
    use crate::display::wire_model::WireModel;
    use document::types::Color;
    use rustc_hash::FxHashMap as HashMap;

    if tab.rows.is_empty() || tab.columns.is_empty() {
        return Vec::new();
    }

    let rel = |p: Vec3| -> [f32; 3] {
        [
            (p.x as f64) as f32,
            (p.y as f64) as f32,
            (p.z as f64) as f32,
        ]
    };
    let resolve_col = |c: &Color, fallback: [f32; 4]| -> [f32; 4] {
        match c {
            Color::ByLayer | Color::ByBlock => fallback,
            _ => aci_to_rgba(c),
        }
    };
    let key4 = |c: [f32; 4]| -> [u8; 4] {
        [
            (c[0] * 255.0) as u8,
            (c[1] * 255.0) as u8,
            (c[2] * 255.0) as u8,
            (c[3] * 255.0) as u8,
        ]
    };
    let lw_px = |w: &document::types::LineWeight| -> f32 {
        match w {
            document::types::LineWeight::Value(v) if *v >= 0 => (*v as f32 / 100.0) * (96.0 / 25.4),
            _ => line_weight_px,
        }
    };

    let (h, v_down) = table_axes(tab);
    // Flow direction: `Up` stacks rows upward instead of downward.
    let table_style: Option<&document::objects::TableStyle> =
        tab.table_style_handle.and_then(|h| {
            document.objects.get(&h).and_then(|obj| match obj {
                document::objects::ObjectType::TableStyle(ts) => Some(&**ts),
                _ => None,
            })
        });
    let flow_up = resolved_flow_up(tab, table_style);
    let v_flow = if flow_up { -v_down } else { v_down };

    let (col_offsets, row_offsets) = table_offsets(tab, anno_scale);

    let title_suppressed = resolved_title_suppressed(tab, table_style);
    let header_suppressed = resolved_header_suppressed(tab, table_style);
    let top_label_rows =
        (usize::from(!title_suppressed) + usize::from(!header_suppressed)).min(tab.rows.len());
    let bottom_label_rows = usize::from(!tab.rows.is_empty());
    let (horizontal_margin, vertical_margin) = resolved_table_margins(tab, table_style);
    let h_margin = horizontal_margin as f32 * anno_scale;
    let v_margin = vertical_margin as f32 * anno_scale;

    let lookup_style = |hh: document::Handle| -> Option<&document::tables::TextStyle> {
        document.text_styles.iter().find(|s| s.handle == hh)
    };
    let style_fonts = table_style_fonts(document);
    let files = FontFiles::of(document);
    let font_for_handle = |handle: Option<document::Handle>| -> Option<String> {
        handle.and_then(|h| style_fonts.get(&h).cloned())
    };
    let resolved_style_for_handle =
        |handle: Option<document::Handle>, font_name: String| -> ResolvedTextStyle {
            let style = handle.and_then(lookup_style);
            ResolvedTextStyle {
                font_name,
                width_factor: style.map(|s| s.width_factor as f32).unwrap_or(1.0),
                oblique_angle: style.map(|s| s.oblique_angle as f32).unwrap_or(0.0),
                is_backward: style.map(|s| s.is_backward()).unwrap_or(false),
                is_upside_down: style.map(|s| s.is_upside_down()).unwrap_or(false),
                is_vertical: style.map(|s| s.is_vertical).unwrap_or(false),
                files: files.clone(),
            }
        };

    // Accumulators keyed by quantised colour (+ weight for borders).
    let mut fills: HashMap<[u8; 4], ([f32; 4], Vec<[f32; 3]>)> = HashMap::default();
    let mut field_fills: Vec<[f32; 3]> = Vec::new();
    // SDF cell text: glyph quads (per-vertex coloured) collected across all
    // cells; emitted as one text-carrying wire at the end.
    let mut text_verts: Vec<crate::display::text_vertex::TextVertex> = Vec::new();
    let mut text_by_layer: Vec<std::ops::Range<usize>> = Vec::new();
    let mut searchable: Vec<crate::display::wire_model::SearchableTextRun> = Vec::new();
    #[allow(clippy::type_complexity)]
    let mut borders: HashMap<([u8; 4], u32, u64), ([f32; 4], f32, Vec<[f64; 3]>)> =
        HashMap::default();
    let mut emitted: rustc_hash::FxHashSet<(i64, i64, i64, i64, i64, i64)> =
        rustc_hash::FxHashSet::default();
    let sel_col = WireModel::SELECTED;
    // Object snaps of the visible cell borders: where they meet, each point
    // once though up to four cells share it. The middle of one cell's border
    // is no point of the drawn line, which runs on through its neighbours.
    let mut border_snaps: Vec<(glam::DVec3, crate::display::wire_model::SnapHint)> = Vec::new();
    let mut snapped: rustc_hash::FxHashSet<[i64; 3]> = rustc_hash::FxHashSet::default();
    // The borders are laid out in f64 from the insertion point, so they and
    // their snaps stay exact far from the origin.
    let (insertion, across, down) = grip_frame(tab);
    let flow = if flow_up { -down } else { down };
    let running = |sizes: &mut dyn Iterator<Item = f64>| -> Vec<f64> {
        let mut total = 0.0;
        std::iter::once(0.0)
            .chain(sizes.map(|size| {
                total += size * f64::from(anno_scale);
                total
            }))
            .collect()
    };
    let column_lines = running(&mut tab.columns.iter().map(|column| column.width));
    let row_lines = running(&mut tab.rows.iter().map(|row| row.height));

    #[allow(clippy::type_complexity)]
    let mut add_edge =
        |a: glam::DVec3,
         b: glam::DVec3,
         col: [f32; 4],
         lw: f32,
         linetype: u64,
         borders: &mut HashMap<([u8; 4], u32, u64), ([f32; 4], f32, Vec<[f64; 3]>)>| {
            let k = (
                (a.x * 1000.0) as i64,
                (a.y * 1000.0) as i64,
                (a.z * 1000.0) as i64,
                (b.x * 1000.0) as i64,
                (b.y * 1000.0) as i64,
                (b.z * 1000.0) as i64,
            );
            let kr = (k.3, k.4, k.5, k.0, k.1, k.2);
            if emitted.contains(&k) || emitted.contains(&kr) {
                return;
            }
            emitted.insert(k);
            let entry = borders
                .entry((key4(col), (lw * 100.0) as u32, linetype))
                .or_insert_with(|| (col, lw, Vec::new()));
            if !entry.2.is_empty() {
                entry.2.push([f64::NAN; 3]);
            }
            entry.2.push(a.to_array());
            entry.2.push(b.to_array());
        };

    let normal = v3(&tab.normal).normalize_or(Vec3::Z);
    // Each row's named cell style: the one its id names, else the title,
    // header or data style of its role — the one its id names (1 to 3),
    // else the one its place gives it.
    let row_cells: Vec<Option<&document::objects::NamedTableCellStyle>> = tab
        .rows
        .iter()
        .enumerate()
        .map(|(ri, row)| {
            let ts = table_style?;
            let kind = match row_role_kind(tab, title_suppressed, header_suppressed, ri) {
                0 => document::objects::TITLE_CELL_STYLE,
                1 => document::objects::HEADER_CELL_STYLE,
                _ => document::objects::DATA_CELL_STYLE,
            };
            (row.style_id != 0)
                .then(|| ts.cell_style_by_id(row.style_id))
                .flatten()
                .or_else(|| ts.cell_style(kind))
        })
        .collect();
    let row_projections: Vec<Option<document::objects::RowCellStyle>> = row_cells
        .iter()
        .map(|cell| cell.map(|cell| cell.cell_style.to_row_style()))
        .collect();
    let column_count = tab.columns.len();
    let line_types = &document.line_types;
    for (ri, row) in tab.rows.iter().enumerate() {
        // A table style with its three row styles only has no cell style
        // for a row's id to name: the row's role still picks among them.
        let legacy_row_style: Option<&document::objects::RowCellStyle> = table_style.map(|ts| {
            match row_role_kind(tab, title_suppressed, header_suppressed, ri) {
                0 => &ts.title_row_style,
                1 => &ts.header_row_style,
                _ => &ts.data_row_style,
            }
        });
        let row_cell = row_cells[ri];
        let row_style: Option<&document::objects::RowCellStyle> =
            row_projections[ri].as_ref().or(legacy_row_style);
        // The cell style's margins, where it has its own.
        let cell_margins = row_cell.and_then(|cell| cell.cell_style.margins());
        let h_margin = cell_margins.map_or(h_margin, |(h, _)| h as f32 * anno_scale);
        let v_margin = cell_margins.map_or(v_margin, |(_, v)| v as f32 * anno_scale);

        for (ci, cell) in row.cells.iter().enumerate() {
            let Some((_, _, row_end, column_end)) = merged_owner_and_span(tab, ri, ci) else {
                continue;
            };
            // A cell's own cell style id, else its column's (a column's
            // wins over its row's), names the cell style it draws with.
            let cell_projection = table_style.and_then(|ts| {
                let id = if cell.style_id != 0 {
                    cell.style_id
                } else {
                    tab.columns.get(ci).map_or(0, |column| column.style_id)
                };
                (id != 0)
                    .then(|| ts.cell_style_by_id(id))
                    .flatten()
                    .map(|named| named.cell_style.to_row_style())
            });
            let row_style = cell_projection.as_ref().or(row_style);
            let frames = break_frames_for_row(
                tab,
                document,
                ri,
                h,
                v_flow,
                &row_offsets,
                anno_scale,
                top_label_rows,
                bottom_label_rows,
            );
            for (origin, row_top) in frames {
                let merged_height = row_offsets
                    .get(row_end + 1)
                    .copied()
                    .unwrap_or(row_offsets[ri])
                    - row_offsets[ri];
                let row_bot = row_top + merged_height;
                let row_mid = (row_top + row_bot) * 0.5;
                let col_left = col_offsets[ci];
                let col_right = col_offsets.get(column_end + 1).copied().unwrap_or(col_left);
                let col_width = col_right - col_left;
                let tl = origin + h * col_left + v_flow * row_top;
                let tr = origin + h * col_right + v_flow * row_top;
                let br_ = origin + h * col_right + v_flow * row_bot;
                let bl = origin + h * col_left + v_flow * row_bot;
                // ── Fill ──────────────────────────────────────────────────────
                let fill_style = style_for_property(
                    tab,
                    row,
                    ci,
                    cell,
                    document::entities::table::CellStylePropertyFlags::BACKGROUND_COLOR,
                );
                let (fill_on, fill_color) = if let Some(cs) = fill_style {
                    (cs.fill_enabled, cs.background_color)
                } else if let Some(rs) = row_style {
                    (rs.fill_enabled, rs.fill_color)
                } else {
                    (false, Color::ByLayer)
                };
                if fill_on {
                    let col = resolve_col(&fill_color, entity_color);
                    let buf = &mut fills
                        .entry(key4(col))
                        .or_insert_with(|| (col, Vec::new()))
                        .1;
                    for v in [bl, br_, tr, bl, tr, tl] {
                        buf.push(rel(v));
                    }
                }

                // ── Borders (per edge: cell override → row style → default) ───
                // (top, right, bottom, left)
                // A row edge shared with a row of the same cell style is
                // its inside line; a column edge inside the table likewise.
                let same_above =
                    ri > 0 && row_cells[ri - 1].map(|c| c.id) == row_cell.map(|c| c.id);
                let same_below = row_end + 1 < tab.rows.len()
                    && row_cells[row_end + 1].map(|c| c.id) == row_cell.map(|c| c.id);
                let grid_edge = |which: u8| -> i32 {
                    match which {
                        0 if same_above => 2,
                        0 => 1,
                        2 if same_below => 2,
                        2 => 4,
                        1 if column_end + 1 < column_count => 16,
                        1 => 32,
                        _ if ci > 0 => 16,
                        _ => 8,
                    }
                };
                // (visible, colour, weight, double spacing, linetype).
                let edge = |which: u8| -> (bool, [f32; 4], f32, f32, u64) {
                    let edge_flag = match which {
                        0 => document::entities::table::CellEdgeFlags::TOP,
                        1 => document::entities::table::CellEdgeFlags::RIGHT,
                        2 => document::entities::table::CellEdgeFlags::BOTTOM,
                        _ => document::entities::table::CellEdgeFlags::LEFT,
                    };
                    if let Some(cs) = style_for_border(tab, row, ci, cell, edge_flag) {
                        let b = match which {
                            0 => &cs.top_border,
                            1 => &cs.right_border,
                            2 => &cs.bottom_border,
                            _ => &cs.left_border,
                        };
                        (
                            !b.invisible,
                            if selected {
                                sel_col
                            } else {
                                resolve_col(&b.color, entity_color)
                            },
                            lw_px(&b.line_weight),
                            if b.border_type == document::entities::table::BorderType::Double {
                                b.double_spacing as f32 * anno_scale
                            } else {
                                0.0
                            },
                            b.line_type_handle.map_or(0, |handle| handle.value()),
                        )
                    } else if let Some(cs) = row_cell {
                        let mask = grid_edge(which);
                        let data = &cs.cell_style;
                        let grid = data.grid(mask);
                        let double = grid.is_some_and(|g| {
                            g.border.border_type == document::objects::TableBorderType::Double
                        });
                        (
                            !data.edge_hidden(mask),
                            if selected {
                                sel_col
                            } else {
                                grid.map_or(entity_color, |g| {
                                    resolve_col(&g.border.color, entity_color)
                                })
                            },
                            grid.map_or(line_weight_px, |g| lw_px(&g.border.line_weight)),
                            if double {
                                grid.map_or(0.0, |g| g.border.double_line_spacing as f32)
                                    * anno_scale
                            } else {
                                0.0
                            },
                            grid.map_or(0, |g| g.line_type.value()),
                        )
                    } else if let Some(rs) = row_style {
                        let b = match which {
                            0 => &rs.top_border,
                            1 => &rs.right_border,
                            2 => &rs.bottom_border,
                            _ => &rs.left_border,
                        };
                        (
                            !b.is_invisible,
                            if selected {
                                sel_col
                            } else {
                                resolve_col(&b.color, entity_color)
                            },
                            lw_px(&b.line_weight),
                            0.0,
                            0,
                        )
                    } else {
                        (
                            true,
                            if selected { sel_col } else { entity_color },
                            line_weight_px,
                            0.0,
                            0,
                        )
                    }
                };
                // A double edge is two lines its spacing apart, about the
                // edge line.
                let mut draw_edge = |a: glam::DVec3, b: glam::DVec3, which: u8| {
                    let (visible, color, weight, spacing, linetype) = edge(which);
                    if !visible {
                        return;
                    }
                    for point in [a, b] {
                        let key = (point * 1.0e4).round().to_array().map(|v| v as i64);
                        if snapped.insert(key) {
                            border_snaps
                                .push((point, crate::display::wire_model::SnapHint::Endpoint));
                        }
                    }
                    if spacing > 0.0 {
                        let along = (b - a).normalize_or(across);
                        let offset = normal.as_dvec3().cross(along) * f64::from(spacing * 0.5);
                        add_edge(
                            a + offset,
                            b + offset,
                            color,
                            weight,
                            linetype,
                            &mut borders,
                        );
                        add_edge(
                            a - offset,
                            b - offset,
                            color,
                            weight,
                            linetype,
                            &mut borders,
                        );
                    } else {
                        add_edge(a, b, color, weight, linetype, &mut borders);
                    }
                };
                // The piece of a broken table the row is drawn in starts off
                // the insertion point, and its rows off their own lines.
                let piece = insertion + (origin - v3(&tab.insertion_point)).as_dvec3();
                let shift = f64::from(row_top - row_offsets[ri]);
                let corner = |column: usize, row: usize| {
                    piece
                        + across * column_lines[column.min(column_lines.len() - 1)]
                        + flow * (row_lines[row.min(row_lines.len() - 1)] + shift)
                };
                let (left, right) = (ci, column_end + 1);
                let (top, bottom) = (ri, row_end + 1);
                draw_edge(corner(left, top), corner(right, top), 0);
                draw_edge(corner(right, top), corner(right, bottom), 1);
                draw_edge(corner(left, bottom), corner(right, bottom), 2);
                draw_edge(corner(left, top), corner(left, bottom), 3);

                let value_contents: Vec<_> = cell
                    .contents
                    .iter()
                    .enumerate()
                    .filter_map(|(index, content)| {
                        let text = content_display_value(document, tab, content);
                        (!text.is_empty()).then_some((index, content, text))
                    })
                    .collect();
                let fallback_text_height = style_for_property(
                    tab,
                    row,
                    ci,
                    cell,
                    document::entities::table::CellStylePropertyFlags::TEXT_HEIGHT,
                )
                .map(|style| style.text_height as f32)
                .or_else(|| row_style.map(|style| style.text_height as f32))
                .filter(|height| *height > 1e-6)
                .unwrap_or(0.18)
                    * anno_scale;
                let fallback_margin_left = style_for_property(
                    tab,
                    row,
                    ci,
                    cell,
                    document::entities::table::CellStylePropertyFlags::MARGIN_LEFT,
                )
                .map(|style| style.margin_left as f32 * anno_scale)
                .filter(|margin| margin_in_scale(*margin, fallback_text_height))
                .unwrap_or(side_margin(h_margin, fallback_text_height));
                let fallback_margin_right = style_for_property(
                    tab,
                    row,
                    ci,
                    cell,
                    document::entities::table::CellStylePropertyFlags::MARGIN_RIGHT,
                )
                .map(|style| style.margin_right as f32 * anno_scale)
                .filter(|margin| margin_in_scale(*margin, fallback_text_height))
                .unwrap_or(side_margin(h_margin, fallback_text_height));
                let fallback_margin_top = style_for_property(
                    tab,
                    row,
                    ci,
                    cell,
                    document::entities::table::CellStylePropertyFlags::MARGIN_TOP,
                )
                .map(|style| style.margin_top as f32 * anno_scale)
                .filter(|margin| margin_in_scale(*margin, fallback_text_height))
                .unwrap_or(side_margin(v_margin, fallback_text_height));
                let fallback_margin_bottom = style_for_property(
                    tab,
                    row,
                    ci,
                    cell,
                    document::entities::table::CellStylePropertyFlags::MARGIN_BOTTOM,
                )
                .map(|style| style.margin_bottom as f32 * anno_scale)
                .filter(|margin| margin_in_scale(*margin, fallback_text_height))
                .unwrap_or(side_margin(v_margin, fallback_text_height));
                let fallback_layout = style_for_property(
                    tab,
                    row,
                    ci,
                    cell,
                    document::entities::table::CellStylePropertyFlags::CONTENT_LAYOUT,
                )
                .map(|style| style.layout_flags)
                .unwrap_or(document::entities::table::ContentLayoutFlags::FLOW);
                let fallback_alignment = style_for_property(
                    tab,
                    row,
                    ci,
                    cell,
                    document::entities::table::CellStylePropertyFlags::ALIGNMENT,
                )
                .map(|style| style.alignment)
                .or_else(|| row_style.map(|style| style.alignment as i32))
                .unwrap_or(5);
                let fallback_h_spacing = style_for_property(
                    tab,
                    row,
                    ci,
                    cell,
                    document::entities::table::CellStylePropertyFlags::MARGIN_HORIZONTAL_SPACING,
                )
                .map(|style| style.horizontal_spacing as f32 * anno_scale)
                .unwrap_or(0.0);
                let fallback_v_spacing = style_for_property(
                    tab,
                    row,
                    ci,
                    cell,
                    document::entities::table::CellStylePropertyFlags::MARGIN_VERTICAL_SPACING,
                )
                .map(|style| style.vertical_spacing as f32 * anno_scale)
                .unwrap_or(0.0);
                let fallback_sizes: Vec<_> = value_contents
                    .iter()
                    .map(|(_, content, text)| {
                        let height = cell_text_height(
                            tab,
                            row,
                            ci,
                            cell,
                            content,
                            row_style.map(|s| s.text_height),
                        )
                        .map_or(fallback_text_height, |h| h as f32 * anno_scale);
                        let mut max_chars = 0usize;
                        let mut line_count = 0usize;
                        for line in text.split("\\P") {
                            max_chars = max_chars.max(line.chars().count());
                            line_count += 1;
                        }
                        (
                            (max_chars as f32 * height * 0.6).max(height * 0.5),
                            line_count.max(1) as f32 * height * 1.2,
                        )
                    })
                    .collect();
                let fallback_centers = fallback_content_centers(
                    [
                        col_left + fallback_margin_left,
                        row_top + fallback_margin_top,
                        col_right - fallback_margin_right,
                        row_bot - fallback_margin_bottom,
                    ],
                    &fallback_sizes,
                    fallback_layout,
                    fallback_alignment,
                    fallback_h_spacing,
                    fallback_v_spacing,
                );
                for (slot_index, (content_index, content, text)) in
                    value_contents.iter().enumerate()
                {
                    let cell_h = cell_text_height(
                        tab,
                        row,
                        ci,
                        cell,
                        content,
                        row_style.map(|s| s.text_height),
                    )
                    .or_else(|| {
                        row_style
                            .map(|style| style.text_height)
                            .filter(|height| *height > 1e-6)
                    })
                    .map(|height| height as f32)
                    .unwrap_or(0.18)
                        * anno_scale;
                    let margin_left = style_for_property(
                        tab,
                        row,
                        ci,
                        cell,
                        document::entities::table::CellStylePropertyFlags::MARGIN_LEFT,
                    )
                    .map(|style| style.margin_left as f32 * anno_scale)
                    .filter(|margin| *margin > 1e-6 && margin_in_scale(*margin, cell_h))
                    .unwrap_or_else(|| side_margin(h_margin, cell_h));
                    let margin_right = style_for_property(
                        tab,
                        row,
                        ci,
                        cell,
                        document::entities::table::CellStylePropertyFlags::MARGIN_RIGHT,
                    )
                    .map(|style| style.margin_right as f32 * anno_scale)
                    .filter(|margin| *margin > 1e-6 && margin_in_scale(*margin, cell_h))
                    .unwrap_or_else(|| side_margin(h_margin, cell_h));
                    let margin_top = style_for_property(
                        tab,
                        row,
                        ci,
                        cell,
                        document::entities::table::CellStylePropertyFlags::MARGIN_TOP,
                    )
                    .map(|style| style.margin_top as f32 * anno_scale)
                    .filter(|margin| *margin > 1e-6 && margin_in_scale(*margin, cell_h))
                    .unwrap_or_else(|| side_margin(v_margin, cell_h));
                    let margin_bottom = style_for_property(
                        tab,
                        row,
                        ci,
                        cell,
                        document::entities::table::CellStylePropertyFlags::MARGIN_BOTTOM,
                    )
                    .map(|style| style.margin_bottom as f32 * anno_scale)
                    .filter(|margin| *margin > 1e-6 && margin_in_scale(*margin, cell_h))
                    .unwrap_or_else(|| side_margin(v_margin, cell_h));
                    let style_handle = cell_text_style_or_standard(
                        document,
                        tab,
                        row,
                        ci,
                        cell,
                        Some(content),
                        row_style,
                        false,
                    );
                    let font_owned =
                        font_for_handle(style_handle).unwrap_or_else(|| "txt".to_string());
                    let resolved = resolved_style_for_handle(style_handle, font_owned);
                    let align = cell_content_alignment(
                        tab,
                        row,
                        ci,
                        cell,
                        Some(content),
                        row_style.map(|style| style.alignment as i32),
                    );
                    let horiz = ((align - 1).rem_euclid(3)) + 1;
                    let vert = ((align - 1) / 3) + 1;
                    let (mut x_offset, mut attach_h_anchor) = match horiz {
                        1 => (col_left + margin_left, 0.0_f32),
                        3 => (col_right - margin_right, 1.0_f32),
                        _ => (col_left + col_width * 0.5, 0.5_f32),
                    };
                    let (mut y_offset, mut v_anchor) = match vert {
                        1 => (row_top + margin_top, MTextVAnchor::Top),
                        3 => (row_bot - margin_bottom, MTextVAnchor::Bottom),
                        _ => (row_mid, MTextVAnchor::Middle),
                    };
                    let mut z_offset = 0.0;
                    if let Some(geometry) =
                        resolved_content_geometry(document, tab, ri, ci, cell, *content_index)
                    {
                        x_offset = col_left + geometry.distance_to_center.x as f32 * anno_scale;
                        y_offset = row_top - geometry.distance_to_center.y as f32 * anno_scale;
                        z_offset = geometry.distance_to_center.z as f32 * anno_scale;
                        attach_h_anchor = 0.5;
                        v_anchor = MTextVAnchor::Middle;
                    } else if value_contents.len() > 1 {
                        if let Some((x, y)) = fallback_centers.get(slot_index) {
                            x_offset = *x;
                            y_offset = *y;
                            attach_h_anchor = 0.5;
                            v_anchor = MTextVAnchor::Middle;
                        }
                    }
                    let to = origin + h * x_offset + v_flow * y_offset + normal * z_offset;
                    let content_rotation_explicit = content.format_property_flags
                        & document::entities::table::CellStylePropertyFlags::ROTATION.bits() as i32
                        != 0;
                    let rot = if content_rotation_explicit {
                        content.rotation as f32
                    } else {
                        style_for_property(
                            tab,
                            row,
                            ci,
                            cell,
                            document::entities::table::CellStylePropertyFlags::ROTATION,
                        )
                        .map(|style| style.rotation as f32)
                        .unwrap_or(cell.rotation as f32)
                    };
                    // FIELDDISPLAY boxes come from this same layout's cells.
                    let field_boxes =
                        content.field_handle.is_some() && field_display;
                    let layout = layout_mtext(&MTextRenderOpts {
                        layer_color: crate::entities::text_support::layer_inline_color(
                            &tab.common.layer,
                            document,
                        ),
                        columns: Default::default(),
                        value: text,
                        insertion: [to.x as f64, to.y as f64, to.z as f64],
                        height: cell_h,
                        // Wraps between the same margins the text is placed
                        // against, as its row height is fitted, so a line
                        // never runs past the cell's edge.
                        rect_w: (col_width - margin_left - margin_right).max(0.0),
                        rotation: rot,
                        style: &resolved,
                        attach_h_anchor,
                        v_anchor,
                        line_spacing_factor: 1.0,
                        exact_line_spacing: false,
                        rectangle_height: 0.0,
                        vertical_text: false,
                        want_glyph_boxes: field_boxes,
                        break_long_words: true,
                    });
                    // FIELDDISPLAY: a field cell's text on a gray box, one per line,
                    // from the same layout's character cells (screen only).
                    if field_boxes {
                        let cells = &layout.glyph_boxes;
                        let (sin_r, cos_r) = (rot as f64).sin_cos();
                        let mut lines: Vec<[f64; 4]> = Vec::new();
                        for b in cells {
                            let [l, base, r, top] = b.local.map(|v| v as f64);
                            match lines.last_mut() {
                                Some(c) if (c[1] - base).abs() <= 1e-3 * (top - base).max(c[3]) => {
                                    c[0] = c[0].min(l);
                                    c[2] = c[2].max(r);
                                    c[3] = c[3].max(top - base);
                                }
                                _ => lines.push([l, base, r, top - base]),
                            }
                        }
                        for [l, base, r, h] in lines.into_iter().filter(|[l, _, r, _]| r > l) {
                            let (b, t) = (
                                base - crate::entities::field::BOX_BELOW * h,
                                base + crate::entities::field::BOX_ABOVE * h,
                            );
                            let w = |x: f64, y: f64| {
                                [
                                    (to.x as f64 + x * cos_r - y * sin_r) as f32,
                                    (to.y as f64 + x * sin_r + y * cos_r) as f32,
                                    to.z as f32,
                                ]
                            };
                            let q = [w(l, b), w(r, b), w(r, t), w(l, t)];
                            field_fills.extend([q[0], q[1], q[2], q[0], q[2], q[3]]);
                        }
                    }
                    let tcol = if selected {
                        sel_col
                    } else if !matches!(content.color, Color::ByLayer | Color::ByBlock) {
                        resolve_col(&content.color, entity_color)
                    } else if let Some(style) = style_for_property(
                        tab,
                        row,
                        ci,
                        cell,
                        document::entities::table::CellStylePropertyFlags::CONTENT_COLOR,
                    ) {
                        resolve_col(&style.content_color, entity_color)
                    } else if let Some(style) = row_style {
                        resolve_col(&style.text_color, entity_color)
                    } else {
                        entity_color
                    };
                    {
                        for stroke in &layout.strokes {
                            // An inline `\C` / `\c` colour wins over the cell's.
                            let tcol = match stroke.color {
                                Some([r, g, b]) if !selected => [r, g, b, tcol[3]],
                                _ => tcol,
                            };
                            let letters = stroke.run.as_ref().filter(|run| {
                                !crate::text::web_font::requires_shaping(&run.text)
                            });
                            // The lines along a text and in its fractions have
                            // no letters.
                            let Some(run) = letters else {
                                if !stroke.fill_tris.is_empty() {
                                    let entry = fills
                                        .entry(key4(tcol))
                                        .or_insert_with(|| (tcol, Vec::new()));
                                    for &[x, y] in &stroke.fill_tris {
                                        entry.1.push([
                                            stroke.origin[0] as f32 + x,
                                            stroke.origin[1] as f32 + y,
                                            to.z as f32,
                                        ]);
                                    }
                                }
                                if !stroke.strokes.is_empty() {
                                    let entry = borders
                                        .entry((key4(tcol), (line_weight_px * 100.0) as u32, 0))
                                        .or_insert_with(|| (tcol, line_weight_px, Vec::new()));
                                    for s in &stroke.strokes {
                                        if s.len() < 2 {
                                            continue;
                                        }
                                        if !entry.2.is_empty() {
                                            entry.2.push([f64::NAN; 3]);
                                        }
                                        for &[x, y] in s {
                                            entry.2.push([
                                                stroke.origin[0] as f64 + x as f64,
                                                stroke.origin[1] as f64 + y as f64,
                                                to.z as f64,
                                            ]);
                                        }
                                    }
                                }
                                continue;
                            };
                            let (quads, pen_adv) =
                                crate::text::glyph_quads::layout_glyph_quads_shared(
                                    run.height,
                                    run.rotation,
                                    run.width_factor,
                                    run.oblique,
                                    run.tracking,
                                    &run.font,
                                    run.bold,
                                    &run.text,
                                );
                            let first_vertex = text_verts.len();
                            crate::display::text_vertex::push_glyph_vertices(
                                &mut text_verts,
                                &quads,
                                [stroke.origin[0], stroke.origin[1], to.z as f64],
                                1.0,
                                tcol,
                                0.0,
                            );
                            if stroke.by_layer && !selected && text_verts.len() > first_vertex {
                                text_by_layer.push(first_vertex..text_verts.len());
                            }
                            {
                                use crate::display::wire_model::{
                                    clean_searchable_text, SearchableTextRun,
                                };
                                let visible = clean_searchable_text(&run.text);
                                if !visible.is_empty() {
                                    searchable.push(SearchableTextRun {
                                        text: visible,
                                        origin: [stroke.origin[0], stroke.origin[1], to.z as f64],
                                        height: run.height,
                                        rotation: run.rotation,
                                        color: tcol,
                                        bold: run.bold,
                                        font: run.font.clone(),
                                        adv_width: pen_adv,
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let name = crate::display::wire_model::WireName::from_handle(tab.common.handle);
    let mk =
        |color: [f32; 4], points: Vec<[f32; 3]>, fill_tris: Vec<[f32; 3]>, lw: f32| -> WireModel {
            WireModel {
                name: name.clone(),
                color,
                selected,
                line_weight_px: lw,
                geom: std::sync::Arc::new(crate::display::wire_model::WireGeom {
                    points: points.into(),
                    // fill_tris_low intentionally empty: this fill renders on the
                    // top-level path, where consumers (face3d_gpu, xclip) treat a
                    // short low half as all-zero, so it draws at f32 precision
                    // (sub-metre error at UTM scale) — not a crash. Follow-up:
                    // double-single-split via points_to_ds to match emit_wire.
                    extras: crate::display::wire_model::WireExtras {
                        fill_tris,
                        ..Default::default()
                    }
                    .into_optional(),
                    ..Default::default()
                }),
                ..Default::default()
            }
        };

    let mut out: Vec<WireModel> = Vec::new();
    // Fills first (drawn under borders/text).
    for (_, (color, tris)) in fills {
        if !tris.is_empty() {
            out.push(mk(color, vec![], tris, 1.0));
        }
    }
    if !field_fills.is_empty() {
        let mut background = mk(crate::entities::field::BACKGROUND, vec![], field_fills, 1.0);
        background.plot_visible = false;
        out.push(background);
    }
    for ((_, _, linetype), (color, lw, pts)) in borders {
        if !pts.is_empty() {
            let mut high = Vec::with_capacity(pts.len());
            let mut low = Vec::with_capacity(pts.len());
            for point in pts {
                let split = point.map(WireModel::split_ds);
                high.push(split.map(|(high, _)| high));
                low.push(split.map(|(_, low)| if low.is_nan() { 0.0 } else { low }));
            }
            let mut wire = mk(color, high, vec![], lw);
            wire.geom_mut().points_low = low.into();
            if !border_snaps.is_empty() {
                wire.set_snap_pts(std::mem::take(&mut border_snaps));
            }
            if let Some(line_type) = line_types.iter().find(|lt| lt.handle.value() == linetype) {
                let (length, pattern) = crate::display::linetype_style::resolve_pattern(
                    line_types,
                    &line_type.name,
                    document.header.linetype_scale as f32,
                );
                wire.set_dash_pattern(length, pattern);
            }
            out.push(wire);
        }
    }
    // SDF cell text: one wire carrying the glyph quads (per-vertex coloured) +
    // a glyph-bounds AABB (f64 accumulate → f32) so the text draws + picks;
    // empty points so it adds no stroke geometry.
    if !text_verts.is_empty() {
        let (mut nx, mut ny, mut xx, mut xy) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for v in &text_verts {
            let x = v.pos[0] as f64 + v.pos_low[0] as f64;
            let y = v.pos[1] as f64 + v.pos_low[1] as f64;
            nx = nx.min(x);
            xx = xx.max(x);
            ny = ny.min(y);
            xy = xy.max(y);
        }
        let mut w = mk(entity_color, vec![], vec![], line_weight_px);
        w.aabb = [nx as f32, ny as f32, xx as f32, xy as f32];
        w.geom_mut().extras = crate::display::wire_model::WireExtras {
            text_verts,
            text_by_layer,
            searchable_text: searchable,
            ..Default::default()
        }
        .into_optional();
        out.push(w);
    }
    out
}

impl Grippable for Table {
    /// The reference's table grips: the insertion point; arrows that
    /// stretch the width (top right), the height (bottom left) or both
    /// (bottom right); a square on every column line; and the arrow at the
    /// bottom middle that breaks the table.
    fn grips(&self) -> Vec<GripDef> {
        use crate::entities::common::oriented_triangle_grip;
        let (origin, horizontal, down) = grip_frame(self);
        let width = self.total_width();
        // A broken table shows its grips on the first piece: the break
        // arrow sits at the break height.
        let height = first_piece_height(self).unwrap_or_else(|| self.total_height());
        let mut grips = vec![
            square_grip(0, origin),
            oriented_triangle_grip(1, origin + horizontal * width, horizontal),
            oriented_triangle_grip(2, origin + down * height, down),
            oriented_triangle_grip(
                3,
                origin + horizontal * width + down * height,
                (horizontal + down).normalize_or(down),
            ),
            oriented_triangle_grip(4, origin + horizontal * (width * 0.5) + down * height, down),
        ];
        let line_y = column_grip_offset(self);
        let mut offset = 0.0;
        for line in 0..=self.columns.len() {
            if line > 0 {
                offset += self.columns[line - 1].width;
            }
            grips.push(square_grip(
                100 + line,
                origin + horizontal * offset + down * line_y,
            ));
        }
        grips
    }

    /// The hover label says what the grip changes, in a few words.
    fn grip_menu(&self, grip_id: usize) -> Vec<crate::entities::object::GripMenuItem> {
        use crate::entities::object::{GripMenuAction, GripMenuItem};
        let label = match grip_id {
            0 => "Move table",
            1 => "Table width",
            2 => "Table height",
            3 => "Table width and height",
            4 => "Break table",
            CELL_GRIP_LEFT | CELL_GRIP_RIGHT => "Column width",
            CELL_GRIP_TOP | CELL_GRIP_BOTTOM => "Row height",
            CELL_GRIP_FILL => "Autofill cells",
            id if id >= 100 => "Column width",
            _ => "Stretch",
        };
        vec![GripMenuItem {
            label,
            action: GripMenuAction::Stretch,
        }]
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        if grip_id >= CELL_GRIP_LEFT {
            let Some(range) = prop_cell_range() else {
                return;
            };
            let Some(point) = cell_grip_point(self, range, grip_id, apply) else {
                return;
            };
            apply_cell_grip(self, range, grip_id, point);
            // The saved picture is drawn again from the cells.
            self.block_record_handle = None;
            return;
        }
        if let GripApply::Translate(delta) = apply {
            if let Some(grip) = self.grips().into_iter().find(|grip| grip.id == grip_id) {
                self.apply_grip(grip_id, GripApply::Absolute(grip.world + delta));
            }
            return;
        }
        let GripApply::Absolute(point) = apply else {
            return;
        };
        if grip_id == 0 {
            self.insertion_point.x = point.x;
            self.insertion_point.y = point.y;
            self.insertion_point.z = point.z;
            return;
        }
        let (origin, horizontal, down) = grip_frame(self);
        let along = (point - origin).dot(horizontal);
        let below = (point - origin).dot(down);
        let scale_columns = |table: &mut Self, width: f64| {
            let current = table.total_width();
            if current > 1.0e-12 {
                for column in &mut table.columns {
                    column.width *= width.max(1.0e-6) / current;
                }
            }
        };
        let scale_rows = |table: &mut Self, height: f64| {
            let current = first_piece_height(table).unwrap_or_else(|| table.total_height());
            if current > 1.0e-12 {
                for row in &mut table.rows {
                    row.height *= height.max(1.0e-6) / current;
                }
            }
        };
        match grip_id {
            1 => scale_columns(self, along),
            2 => scale_rows(self, below),
            3 => {
                scale_columns(self, along);
                scale_rows(self, below);
            }
            // Breaking: the table splits where the arrow is left.
            // Left at or below the table's bottom, the pieces join again.
            4 => {
                use document::entities::table::BreakOptionFlags;
                if below >= self.total_height() {
                    self.break_options.remove(BreakOptionFlags::ENABLE_BREAKS);
                    self.break_ranges.clear();
                } else if below > 1.0e-6 {
                    self.break_options.insert(BreakOptionFlags::ENABLE_BREAKS);
                    self.break_options
                        .remove(BreakOptionFlags::ALLOW_MANUAL_HEIGHTS);
                    self.apply_geom_prop("tbl_break_height", &below.to_string());
                }
            }
            // The left line moves the table's left edge, the others the
            // right edge of the column before them.
            100 => {
                if let Some(first) = self.columns.first_mut() {
                    let width = (first.width - along).max(1.0e-6);
                    let shift = horizontal * (first.width - width);
                    first.width = width;
                    self.insertion_point.x += shift.x;
                    self.insertion_point.y += shift.y;
                    self.insertion_point.z += shift.z;
                }
            }
            id if id > 100 => {
                let column = id - 101;
                let before: f64 = self.columns.iter().take(column).map(|c| c.width).sum();
                if let Some(definition) = self.columns.get_mut(column) {
                    definition.width = (along - before).max(1.0e-6);
                }
            }
            _ => {}
        }
        // Resize previews draw from the cells; commit refills the picture by
        // name, just as a cell edit does. A move keeps its authored picture.
        self.block_record_handle = None;
    }
}

/// The cells a picked range holds, each merged block once (by its top left
/// cell), as (row, column).
fn range_owner_cells(table: &Table, range: (usize, usize, usize, usize)) -> Vec<(usize, usize)> {
    if table.rows.is_empty() || table.columns.is_empty() {
        return Vec::new();
    }
    let (r0, c0, r1, c1) = widen_to_merged(table, range);
    let (r1, c1) = (
        r1.min(table.rows.len() - 1),
        c1.min(table.columns.len() - 1),
    );
    let mut owners = Vec::new();
    for row in r0..=r1 {
        for column in c0..=c1 {
            let (o0, oc, _, _) = widen_to_merged(table, (row, column, row, column));
            if (o0, oc) == (row, column) {
                owners.push((row, column));
            }
        }
    }
    owners
}

/// A row's value when the picked cells disagree on it.
fn varies_value(value: &PropValue) -> PropValue {
    const VARIES: &str = crate::entities::common::VARIES_LABEL;
    match value {
        PropValue::EditText(_) => PropValue::EditText(VARIES.into()),
        PropValue::EditNumber(_, kind) => PropValue::EditNumber(VARIES.into(), *kind),
        PropValue::PlainText(_) => PropValue::PlainText(VARIES.into()),
        PropValue::ReadOnly(_) => PropValue::ReadOnly(VARIES.into()),
        PropValue::Choice { options, .. } => PropValue::Choice {
            selected: VARIES.into(),
            options: options.clone(),
        },
        PropValue::ColorChoice(_) => PropValue::ColorVaries,
        PropValue::FieldLwChoice { field, .. } => PropValue::FieldLwVaries { field },
        PropValue::BoolToggle { .. } => PropValue::ReadOnly(VARIES.into()),
        other => other.clone(),
    }
}

/// The panel rows of a picked range of two or more cells: each cell's own
/// rows, a row kept as is where all agree, else *VARIES*. None for a single
/// cell (a merged block counts as one) or no range.
fn range_cell_properties(table: &Table, text_style_names: &[String]) -> Option<Vec<PropSection>> {
    let range = prop_cell_range()?;
    let owners = range_owner_cells(table, range);
    if owners.len() < 2 {
        return None;
    }
    let columns = table.columns.len();
    let saved_cell = prop_current_cell();
    let mut merged: Option<Vec<PropSection>> = None;
    for (row, column) in owners {
        set_prop_cell_range(Some((row, column, row, column)));
        set_prop_current_cell(row * columns + column);
        let sections = table.geometry_properties(text_style_names);
        match merged.as_mut() {
            None => merged = Some(sections),
            Some(acc) => {
                for section in acc.iter_mut() {
                    let Some(other) = sections.iter().find(|s| s.title == section.title) else {
                        continue;
                    };
                    for prop in section.props.iter_mut() {
                        let differs = other
                            .props
                            .iter()
                            .find(|o| o.field == prop.field)
                            .is_some_and(|o| o.value != prop.value);
                        if differs {
                            prop.value = varies_value(&prop.value);
                        }
                    }
                }
            }
        }
    }
    set_prop_cell_range(Some(range));
    set_prop_current_cell(saved_cell);
    merged
}

/// Height of the first piece of a broken table: the rows that fit in the
/// break height (at least one). None when the table is whole.
pub fn first_piece_height(table: &Table) -> Option<f64> {
    use document::entities::table::BreakOptionFlags;
    if !table
        .break_options
        .contains(BreakOptionFlags::ENABLE_BREAKS)
    {
        return None;
    }
    let limit = table.break_data.first().map(|data| data.height)?;
    if limit <= 1.0e-6 || limit >= table.total_height() {
        return None;
    }
    let mut height = 0.0;
    for (index, row) in table.rows.iter().enumerate() {
        if index > 0 && height + row.height > limit {
            break;
        }
        height += row.height;
    }
    Some(height)
}

/// Insertion point and the table's across and downward directions.
pub fn grip_frame(table: &Table) -> (glam::DVec3, glam::DVec3, glam::DVec3) {
    let origin = glam::DVec3::new(
        table.insertion_point.x,
        table.insertion_point.y,
        table.insertion_point.z,
    );
    let horizontal = glam::DVec3::new(
        table.horizontal_direction.x,
        table.horizontal_direction.y,
        table.horizontal_direction.z,
    )
    .normalize_or(glam::DVec3::X);
    let normal = glam::DVec3::new(table.normal.x, table.normal.y, table.normal.z)
        .normalize_or(glam::DVec3::Z);
    let down = horizontal.cross(normal).normalize_or(glam::DVec3::NEG_Y);
    (origin, horizontal, down)
}

/// The column grips sit on the top edge of the first row whose cells do
/// not span columns (below a merged title).
pub fn column_grip_offset(table: &Table) -> f64 {
    let mut offset = 0.0;
    for (index, row) in table.rows.iter().enumerate() {
        let spans = table.merged_ranges.iter().any(|range| {
            range.top_row <= index && index <= range.bottom_row && range.right_col > range.left_col
        });
        if !spans {
            return offset;
        }
        offset += row.height;
    }
    0.0
}

impl PropertyEditable for Table {
    fn geometry_properties(&self, text_style_names: &[String]) -> Vec<PropSection> {
        // Several picked cells: each row lists its value when every picked
        // cell has the same one, else *VARIES* (one cell's values used to
        // stand for all, and width/height showed the whole span).
        if let Some(merged) = range_cell_properties(self, text_style_names) {
            return merged;
        }
        use crate::entities::common::edit_prop as edit;
        use document::entities::table::{BreakOptionFlags, CellStateFlags, CellStylePropertyFlags};
        let bool_text = |value: bool| if value { t!("Yes") } else { t!("No") }.into_owned();
        let toggle = |label: &str, field: &'static str, value: bool, enabled: bool| -> Property {
            Property {
                label: label.into(),
                field,
                value: if enabled {
                    PropValue::BoolToggle { field, value }
                } else {
                    PropValue::ReadOnly(bool_text(value))
                },
            }
        };
        let choice = |label: &str,
                      field: &'static str,
                      selected: String,
                      options: Vec<String>,
                      enabled: bool|
         -> Property {
            Property {
                label: label.into(),
                field,
                value: if enabled {
                    PropValue::Choice { selected, options }
                } else {
                    PropValue::ReadOnly(selected)
                },
            }
        };
        let number = |label: &str, field: &'static str, value: f64, enabled: bool| -> Property {
            if enabled {
                edit(label, field, value)
            } else {
                ro(label, field, crate::entities::common::format_length(value))
            }
        };
        let text = |label: &str, field: &'static str, value: String, enabled: bool| -> Property {
            Property {
                label: label.into(),
                field,
                value: if enabled {
                    PropValue::PlainText(value)
                } else {
                    PropValue::ReadOnly(value)
                },
            }
        };
        let color_text = |color: document::types::Color| match color {
            document::types::Color::None => "None".to_string(),
            document::types::Color::ByLayer => "ByLayer".to_string(),
            document::types::Color::ByBlock => "ByBlock".to_string(),
            document::types::Color::Index(index) => index.to_string(),
            document::types::Color::Rgb { r, g, b } => format!("{r},{g},{b}"),
        };
        let color = |label: &str,
                     field: &'static str,
                     value: document::types::Color,
                     enabled: bool|
         -> Property {
            Property {
                label: label.into(),
                field,
                value: if enabled {
                    PropValue::ColorChoice(value)
                } else {
                    PropValue::ReadOnly(color_text(value))
                },
            }
        };
        let break_height = self
            .break_data
            .first()
            .map(|data| data.height)
            .unwrap_or(0.0);
        let breaks_enabled = self.break_options.contains(BreakOptionFlags::ENABLE_BREAKS);
        let manual_positions = self
            .break_options
            .contains(BreakOptionFlags::ALLOW_MANUAL_POSITIONS);
        let manual_heights = self
            .break_options
            .contains(BreakOptionFlags::ALLOW_MANUAL_HEIGHTS);
        let cell_count = self.rows.len().saturating_mul(self.columns.len());
        let cell_index = prop_current_cell().min(cell_count.saturating_sub(1));
        let cell_row = if self.columns.is_empty() {
            0
        } else {
            cell_index / self.columns.len()
        };
        let cell_column = if self.columns.is_empty() {
            0
        } else {
            cell_index % self.columns.len()
        };
        let table_row = self.rows.get(cell_row);
        let cell = self.cell(cell_row, cell_column);
        let row_style = table_row.and_then(|row| row.style.as_ref());
        let column_style = self
            .columns
            .get(cell_column)
            .and_then(|column| column.style.as_ref());
        let style_for = |property| {
            table_row.and_then(|row| {
                cell.and_then(|cell| style_for_property(self, row, cell_column, cell, property))
            })
        };
        // The height the cell's text is drawn at (content format, inline
        // whole-text height, then the style chain), not just the style's.
        let shown_text_height = table_row
            .zip(cell)
            .and_then(|(row, cell)| shown_cell_text_height(self, row, cell_column, cell, None))
            .unwrap_or(0.18);
        let alignment_style = style_for(CellStylePropertyFlags::ALIGNMENT);
        let alignment = match alignment_style.map(|style| style.alignment).unwrap_or(5) {
            1 => "Top Left",
            2 => "Top Center",
            3 => "Top Right",
            4 => "Middle Left",
            6 => "Middle Right",
            7 => "Bottom Left",
            8 => "Bottom Center",
            9 => "Bottom Right",
            _ => "Middle Center",
        };
        let state = cell.map(|cell| cell.state).unwrap_or_default();
        let content_editable =
            !state.intersects(CellStateFlags::CONTENT_LOCKED | CellStateFlags::CONTENT_READ_ONLY);
        let format_editable =
            !state.intersects(CellStateFlags::FORMAT_LOCKED | CellStateFlags::FORMAT_READ_ONLY);
        let immutable_lock =
            state.intersects(CellStateFlags::CONTENT_READ_ONLY | CellStateFlags::FORMAT_READ_ONLY);
        let cell_locked = state.intersects(
            CellStateFlags::CONTENT_LOCKED
                | CellStateFlags::CONTENT_READ_ONLY
                | CellStateFlags::FORMAT_LOCKED
                | CellStateFlags::FORMAT_READ_ONLY,
        );
        let table_flow_up = self
            .legacy_style_override
            .as_ref()
            .and_then(|style| style.flow_direction)
            .map(|flow| flow != 0)
            .unwrap_or_else(|| {
                self.base_style.as_ref().is_some_and(|style| {
                    style
                        .property_flags
                        .contains(CellStylePropertyFlags::FLOW_DIRECTION_BOTTOM_TO_TOP)
                })
            });
        let legacy = self.legacy_style_override.as_ref();
        let horizontal_margin = legacy
            .and_then(|style| style.horizontal_cell_margin)
            .or_else(|| self.base_style.as_ref().map(|style| style.margin_left))
            .unwrap_or(0.06);
        let vertical_margin = legacy
            .and_then(|style| style.vertical_cell_margin)
            .or_else(|| self.base_style.as_ref().map(|style| style.margin_top))
            .unwrap_or(0.06);
        // Picked cells: the panel lists only the cells (as the reference
        // palette does), the first picked cell's values standing for all.
        if let Some(range) = prop_cell_range() {
            let (r0, c0, r1, c1) = widen_to_merged(self, range);
            let span_width: f64 = self.columns[c0..=c1.min(self.columns.len() - 1)]
                .iter()
                .map(|column| column.width)
                .sum();
            let span_height: f64 = self.rows[r0..=r1.min(self.rows.len() - 1)]
                .iter()
                .map(|row| row.height)
                .sum();
            let kind_name =
                |kind: u8| ["Title", "Header", "Data"][kind.min(2) as usize].to_string();
            let explicit = |id: i32| (1..=3).contains(&id).then(|| kind_name((id - 1) as u8));
            let roles = || vec!["Title".to_string(), "Header".into(), "Data".into()];
            let mut cell_styles = vec!["By Row/Column".to_string()];
            cell_styles.extend(roles());
            let mut column_styles = vec!["(none)".to_string()];
            column_styles.extend(roles());
            let fill = style_for(CellStylePropertyFlags::BACKGROUND_COLOR);
            let fill_name = match fill {
                Some(style) if style.fill_enabled => cell_color_name(style.background_color),
                _ => "None".to_string(),
            };
            let border = table_row.and_then(|row| {
                cell.and_then(|cell| {
                    style_for_border(
                        self,
                        row,
                        cell_column,
                        cell,
                        document::entities::table::CellEdgeFlags::TOP,
                    )
                })
            });
            let border_color =
                border.map_or(document::types::Color::ByBlock, |s| s.top_border.color);
            let border_lw = border.map_or(document::types::LineWeight::ByBlock, |s| {
                s.top_border.line_weight
            });
            let named_colors = |current: String| {
                let mut options: Vec<String> = CELL_COLOR_NAMES
                    .iter()
                    .map(|name| name.to_string())
                    .collect();
                if !options.contains(&current) {
                    options.push(current);
                }
                options
            };
            let mut fill_options = vec!["None".to_string()];
            fill_options.extend(
                named_colors(fill_name.clone())
                    .into_iter()
                    .filter(|o| o != "None"),
            );
            let locking = match (
                state
                    .intersects(CellStateFlags::CONTENT_LOCKED | CellStateFlags::CONTENT_READ_ONLY),
                state.intersects(CellStateFlags::FORMAT_LOCKED | CellStateFlags::FORMAT_READ_ONLY),
            ) {
                (false, false) => "Unlocked",
                (true, false) => "Content locked",
                (false, true) => "Format locked",
                (true, true) => "Content and format locked",
            };
            let category = table_row
                .zip(cell)
                .and_then(|(row, cell)| cell_value_type(row, cell_column, self, cell))
                .map(|(data_type, unit_type)| cell_data_category(data_type, unit_type))
                .unwrap_or("General");
            let text_style = style_for(CellStylePropertyFlags::TEXT_STYLE)
                .map(|style| style.text_style_name.clone())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "Standard".to_string());
            let mut available_text_styles = text_style_names.to_vec();
            if !available_text_styles
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&text_style))
            {
                available_text_styles.insert(0, text_style.clone());
            }
            let rotation = style_for(CellStylePropertyFlags::ROTATION)
                .map(|style| style.rotation)
                .or_else(|| cell.map(|cell| cell.rotation))
                .unwrap_or(0.0)
                .to_degrees();
            let linked =
                cell.is_some_and(|cell| cell.has_linked_data || cell.data_link_handle.is_some());
            let alignments: Vec<String> = [
                "Top Left",
                "Top Center",
                "Top Right",
                "Middle Left",
                "Middle Center",
                "Middle Right",
                "Bottom Left",
                "Bottom Center",
                "Bottom Right",
            ]
            .iter()
            .map(|a| a.to_string())
            .collect();
            return vec![
                PropSection {
                    title: t!("Cell").into_owned(),
                    props: vec![
                        choice(
                            t!("Cell style").as_ref(),
                            "tbl_cell_style_name",
                            cell.and_then(|cell| explicit(cell.style_id))
                                .unwrap_or_else(|| "By Row/Column".to_string()),
                            cell_styles,
                            format_editable,
                        ),
                        choice(
                            t!("Row style").as_ref(),
                            "tbl_cell_row_style",
                            kind_name(row_role_kind(self, false, false, r0)),
                            roles(),
                            true,
                        ),
                        choice(
                            t!("Column style").as_ref(),
                            "tbl_cell_column_style",
                            self.columns
                                .get(c0)
                                .and_then(|column| explicit(column.style_id))
                                .unwrap_or_else(|| "(none)".to_string()),
                            column_styles,
                            true,
                        ),
                        number(
                            t!("Cell width").as_ref(),
                            "tbl_cell_width",
                            span_width,
                            true,
                        ),
                        number(
                            t!("Cell height").as_ref(),
                            "tbl_cell_height",
                            span_height,
                            true,
                        ),
                        choice(
                            t!("Alignment").as_ref(),
                            "tbl_cell_alignment",
                            alignment.to_string(),
                            alignments,
                            format_editable,
                        ),
                        choice(
                            t!("Background fill").as_ref(),
                            "tbl_cell_bg",
                            fill_name,
                            fill_options,
                            format_editable,
                        ),
                        choice(
                            t!("Border color").as_ref(),
                            "tbl_cell_border_color",
                            cell_color_name(border_color),
                            named_colors(cell_color_name(border_color)),
                            format_editable,
                        ),
                        Property {
                            label: t!("Border lineweight").into_owned(),
                            field: "tbl_cell_border_lw",
                            value: if format_editable {
                                PropValue::FieldLwChoice {
                                    field: "tbl_cell_border_lw",
                                    value: border_lw,
                                }
                            } else {
                                PropValue::ReadOnly(format!("{border_lw:?}"))
                            },
                        },
                        choice(
                            t!("Border linetype").as_ref(),
                            "tbl_cell_border_lt",
                            "ByBlock".to_string(),
                            vec!["ByBlock".into(), "ByLayer".into(), "Continuous".into()],
                            format_editable,
                        ),
                        number(
                            t!("Horizontal cell margin").as_ref(),
                            "tbl_cell_hmargin",
                            style_for(CellStylePropertyFlags::MARGIN_LEFT)
                                .map(|style| style.margin_left)
                                .unwrap_or(horizontal_margin),
                            format_editable,
                        ),
                        number(
                            t!("Vertical cell margin").as_ref(),
                            "tbl_cell_vmargin",
                            style_for(CellStylePropertyFlags::MARGIN_TOP)
                                .map(|style| style.margin_top)
                                .unwrap_or(vertical_margin),
                            format_editable,
                        ),
                        choice(
                            t!("Cell locking").as_ref(),
                            "tbl_cell_lock",
                            locking.to_string(),
                            vec![
                                "Unlocked".into(),
                                "Content locked".into(),
                                "Format locked".into(),
                                "Content and format locked".into(),
                            ],
                            !immutable_lock,
                        ),
                        ro(
                            t!("Cell data link").as_ref(),
                            "tbl_cell_link",
                            if linked { "Linked" } else { "Not linked" },
                        ),
                    ],
                },
                PropSection {
                    title: t!("Content").into_owned(),
                    props: vec![
                        ro(
                            t!("Cell type").as_ref(),
                            "tbl_cell_type",
                            match cell.map(|cell| cell.cell_type) {
                                Some(document::entities::table::CellType::Block) => "Block",
                                _ => "Text",
                            },
                        ),
                        text(
                            t!("Contents").as_ref(),
                            "tbl_cell_text",
                            cell.map(|cell| cell.text_value().to_string())
                                .unwrap_or_default(),
                            content_editable,
                        ),
                        choice(
                            t!("Text style").as_ref(),
                            "tbl_cell_text_style",
                            text_style,
                            available_text_styles,
                            format_editable,
                        ),
                        number(
                            t!("Text height").as_ref(),
                            "tbl_cell_text_height",
                            shown_text_height,
                            format_editable,
                        ),
                        choice(
                            t!("Text rotation").as_ref(),
                            "tbl_cell_rotation",
                            format!("{rotation:.0}"),
                            vec!["0".into(), "90".into(), "180".into(), "270".into()],
                            format_editable,
                        ),
                        color(
                            t!("Text color").as_ref(),
                            "tbl_cell_content_color",
                            style_for(CellStylePropertyFlags::CONTENT_COLOR)
                                .map(|style| style.content_color)
                                .unwrap_or(document::types::Color::ByBlock),
                            format_editable,
                        ),
                        choice(
                            t!("Data type").as_ref(),
                            "tbl_cell_data_category",
                            category.to_string(),
                            CELL_DATA_CATEGORIES
                                .iter()
                                .map(|(name, _, _)| name.to_string())
                                .collect(),
                            format_editable,
                        ),
                        text(
                            t!("Additional format").as_ref(),
                            "tbl_cell_format",
                            table_row
                                .zip(cell)
                                .map(|(row, cell)| cell_value_picture(row, cell_column, self, cell))
                                .unwrap_or_default(),
                            format_editable,
                        ),
                    ],
                },
            ];
        }
        // The table and its place, as the reference palette lists them: the
        // row and column counts are read-only, the size and flow editable.
        let mut sections = vec![
            PropSection {
                title: t!("Table").into_owned(),
                props: vec![
                    ro(t!("Table style").as_ref(), "tbl_style_handle", "Standard"),
                    ro(t!("Rows").as_ref(), "tbl_rows", self.rows.len().to_string()),
                    ro(
                        t!("Columns").as_ref(),
                        "tbl_cols",
                        self.columns.len().to_string(),
                    ),
                    choice(
                        t!("Direction").as_ref(),
                        "tbl_flow_direction",
                        if table_flow_up { "Up" } else { "Down" }.to_string(),
                        vec!["Down".into(), "Up".into()],
                        true,
                    ),
                    edit(t!("Table width").as_ref(), "tbl_width", self.total_width()),
                    edit(
                        t!("Table height").as_ref(),
                        "tbl_height",
                        self.total_height(),
                    ),
                ],
            },
            PropSection {
                title: t!("Geometry").into_owned(),
                props: vec![
                    edit(
                        t!("Position X").as_ref(),
                        "tbl_insert_x",
                        self.insertion_point.x,
                    ),
                    edit(
                        t!("Position Y").as_ref(),
                        "tbl_insert_y",
                        self.insertion_point.y,
                    ),
                    edit(
                        t!("Position Z").as_ref(),
                        "tbl_insert_z",
                        self.insertion_point.z,
                    ),
                ],
            },
        ];

        if prop_current_cell_active() {
            let cell_type = match cell.map(|cell| cell.cell_type) {
                Some(document::entities::table::CellType::Block) => "Block",
                _ => "Text",
            };
            let data_type = cell
                .and_then(|cell| cell.contents.first())
                .map(|content| match content.value.value_type {
                    document::entities::table::CellValueType::Long => "Integer",
                    document::entities::table::CellValueType::Double => "Decimal",
                    document::entities::table::CellValueType::Date => "Date",
                    document::entities::table::CellValueType::Point2D => "Point 2D",
                    document::entities::table::CellValueType::Point3D => "Point 3D",
                    document::entities::table::CellValueType::Handle => "Handle",
                    _ => "Text",
                })
                .unwrap_or("Text");
            let style_source = if cell.and_then(|cell| cell.style.as_ref()).is_some() {
                "Cell override"
            } else if row_style.is_some() {
                "Row override"
            } else if column_style.is_some() {
                "Column override"
            } else {
                "Table style"
            };
            let text_style = style_for(CellStylePropertyFlags::TEXT_STYLE)
                .map(|style| style.text_style_name.clone())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "Standard".to_string());
            let mut available_text_styles = text_style_names.to_vec();
            if !available_text_styles
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&text_style))
            {
                available_text_styles.insert(0, text_style.clone());
            }
            let rotation = style_for(CellStylePropertyFlags::ROTATION)
                .map(|style| style.rotation)
                .or_else(|| cell.map(|cell| cell.rotation))
                .unwrap_or(0.0)
                .to_degrees();
            sections.push(PropSection {
                title: t!("Cell").into_owned(),
                props: vec![
                    Property {
                        label: t!("Current cell").into_owned(),
                        field: "tbl_current_cell",
                        value: PropValue::Stepper {
                            field: "tbl_current_cell",
                            display: format!(
                                "{},{}  ({} / {})",
                                cell_row,
                                cell_column,
                                cell_index.saturating_add(1),
                                cell_count
                            ),
                        },
                    },
                    ro(t!("Row").as_ref(), "tbl_cell_row", cell_row.to_string()),
                    ro(
                        t!("Column").as_ref(),
                        "tbl_cell_column",
                        cell_column.to_string(),
                    ),
                    ro(t!("Cell style").as_ref(), "tbl_cell_style", style_source),
                    choice(
                        t!("Cell type").as_ref(),
                        "tbl_cell_type",
                        cell_type.to_string(),
                        vec!["Text".into(), "Block".into()],
                        content_editable,
                    ),
                    text(
                        t!("Contents").as_ref(),
                        "tbl_cell_text",
                        cell.map(|cell| cell.text_value().to_string())
                            .unwrap_or_default(),
                        content_editable,
                    ),
                    choice(
                        t!("Alignment").as_ref(),
                        "tbl_cell_alignment",
                        alignment.to_string(),
                        vec![
                            "Top Left".into(),
                            "Top Center".into(),
                            "Top Right".into(),
                            "Middle Left".into(),
                            "Middle Center".into(),
                            "Middle Right".into(),
                            "Bottom Left".into(),
                            "Bottom Center".into(),
                            "Bottom Right".into(),
                        ],
                        format_editable,
                    ),
                    choice(
                        t!("Text style").as_ref(),
                        "tbl_cell_text_style",
                        text_style,
                        available_text_styles,
                        format_editable,
                    ),
                    choice(
                        t!("Text rotation").as_ref(),
                        "tbl_cell_rotation",
                        format!("{rotation:.0}"),
                        vec!["0".into(), "90".into(), "180".into(), "270".into()],
                        format_editable,
                    ),
                    number(
                        t!("Text height").as_ref(),
                        "tbl_cell_text_height",
                        shown_text_height,
                        format_editable,
                    ),
                    color(
                        t!("Content color").as_ref(),
                        "tbl_cell_content_color",
                        style_for(CellStylePropertyFlags::CONTENT_COLOR)
                            .map(|style| style.content_color)
                            .unwrap_or(document::types::Color::ByBlock),
                        format_editable,
                    ),
                    color(
                        t!("Background color").as_ref(),
                        "tbl_cell_background_color",
                        style_for(CellStylePropertyFlags::BACKGROUND_COLOR)
                            .map(|style| style.background_color)
                            .unwrap_or(document::types::Color::ByBlock),
                        format_editable,
                    ),
                    choice(
                        t!("Data type").as_ref(),
                        "tbl_cell_data_type",
                        data_type.to_string(),
                        vec![
                            "Text".into(),
                            "Integer".into(),
                            "Decimal".into(),
                            "Date".into(),
                            "Point 2D".into(),
                            "Point 3D".into(),
                            "Handle".into(),
                        ],
                        format_editable,
                    ),
                    text(
                        t!("Data format").as_ref(),
                        "tbl_cell_format",
                        style_for(CellStylePropertyFlags::DATA_FORMAT)
                            .map(|style| style.value_format.clone())
                            .unwrap_or_default(),
                        format_editable,
                    ),
                    toggle(
                        t!("Background fill").as_ref(),
                        "tbl_cell_fill",
                        style_for(CellStylePropertyFlags::BACKGROUND_COLOR)
                            .is_some_and(|style| style.fill_enabled),
                        format_editable,
                    ),
                    number(
                        t!("Left margin").as_ref(),
                        "tbl_cell_margin_left",
                        style_for(CellStylePropertyFlags::MARGIN_LEFT)
                            .map(|style| style.margin_left)
                            .unwrap_or(horizontal_margin),
                        format_editable,
                    ),
                    number(
                        t!("Top margin").as_ref(),
                        "tbl_cell_margin_top",
                        style_for(CellStylePropertyFlags::MARGIN_TOP)
                            .map(|style| style.margin_top)
                            .unwrap_or(vertical_margin),
                        format_editable,
                    ),
                    number(
                        t!("Right margin").as_ref(),
                        "tbl_cell_margin_right",
                        style_for(CellStylePropertyFlags::MARGIN_RIGHT)
                            .map(|style| style.margin_right)
                            .unwrap_or(horizontal_margin),
                        format_editable,
                    ),
                    number(
                        t!("Bottom margin").as_ref(),
                        "tbl_cell_margin_bottom",
                        style_for(CellStylePropertyFlags::MARGIN_BOTTOM)
                            .map(|style| style.margin_bottom)
                            .unwrap_or(vertical_margin),
                        format_editable,
                    ),
                    toggle(
                        t!("Top border").as_ref(),
                        "tbl_cell_border_top",
                        table_row
                            .and_then(|row| {
                                cell.and_then(|cell| {
                                    style_for_border(
                                        self,
                                        row,
                                        cell_column,
                                        cell,
                                        document::entities::table::CellEdgeFlags::TOP,
                                    )
                                })
                            })
                            .is_none_or(|style| !style.top_border.invisible),
                        format_editable,
                    ),
                    toggle(
                        t!("Right border").as_ref(),
                        "tbl_cell_border_right",
                        table_row
                            .and_then(|row| {
                                cell.and_then(|cell| {
                                    style_for_border(
                                        self,
                                        row,
                                        cell_column,
                                        cell,
                                        document::entities::table::CellEdgeFlags::RIGHT,
                                    )
                                })
                            })
                            .is_none_or(|style| !style.right_border.invisible),
                        format_editable,
                    ),
                    toggle(
                        t!("Bottom border").as_ref(),
                        "tbl_cell_border_bottom",
                        table_row
                            .and_then(|row| {
                                cell.and_then(|cell| {
                                    style_for_border(
                                        self,
                                        row,
                                        cell_column,
                                        cell,
                                        document::entities::table::CellEdgeFlags::BOTTOM,
                                    )
                                })
                            })
                            .is_none_or(|style| !style.bottom_border.invisible),
                        format_editable,
                    ),
                    toggle(
                        t!("Left border").as_ref(),
                        "tbl_cell_border_left",
                        table_row
                            .and_then(|row| {
                                cell.and_then(|cell| {
                                    style_for_border(
                                        self,
                                        row,
                                        cell_column,
                                        cell,
                                        document::entities::table::CellEdgeFlags::LEFT,
                                    )
                                })
                            })
                            .is_none_or(|style| !style.left_border.invisible),
                        format_editable,
                    ),
                    toggle(
                        t!("Locked").as_ref(),
                        "tbl_cell_locked",
                        cell_locked,
                        !immutable_lock,
                    ),
                ],
            });
        }

        sections.push(PropSection {
            title: t!("Table Breaks").into_owned(),
            props: vec![
                toggle(
                    t!("Enabled").as_ref(),
                    "tbl_break_enabled",
                    breaks_enabled,
                    true,
                ),
                choice(
                    t!("Direction").as_ref(),
                    "tbl_break_direction",
                    match self.break_flow_direction {
                        document::entities::table::BreakFlowDirection::Right => "Right",
                        document::entities::table::BreakFlowDirection::Left => "Left",
                        document::entities::table::BreakFlowDirection::Vertical => "Down",
                    }
                    .to_string(),
                    vec!["Right".into(), "Left".into(), "Down".into()],
                    breaks_enabled && !manual_positions,
                ),
                toggle(
                    t!("Repeat top labels").as_ref(),
                    "tbl_break_repeat_top",
                    self.break_options
                        .contains(BreakOptionFlags::REPEAT_TOP_LABELS),
                    breaks_enabled,
                ),
                toggle(
                    t!("Repeat bottom labels").as_ref(),
                    "tbl_break_repeat_bottom",
                    self.break_options
                        .contains(BreakOptionFlags::REPEAT_BOTTOM_LABELS),
                    breaks_enabled,
                ),
                toggle(
                    t!("Manual positions").as_ref(),
                    "tbl_break_manual_positions",
                    manual_positions,
                    breaks_enabled,
                ),
                toggle(
                    t!("Manual heights").as_ref(),
                    "tbl_break_manual_heights",
                    manual_heights,
                    breaks_enabled,
                ),
                number(
                    t!("Break height").as_ref(),
                    "tbl_break_height",
                    break_height,
                    breaks_enabled && !manual_heights,
                ),
                number(
                    t!("Spacing").as_ref(),
                    "tbl_break_spacing",
                    self.break_spacing,
                    breaks_enabled && !manual_positions,
                ),
            ],
        });

        sections
    }

    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        use crate::entities::common::{parse_prop, PropKind};
        use document::entities::table::{
            BreakOptionFlags, CellStateFlags, CellStyle, CellStylePropertyFlags,
        };
        // A picked range shows its whole width and height: a new value
        // scales the range's columns (rows) together to reach it.
        if matches!(field, "tbl_cell_width" | "tbl_cell_height")
            && !self.rows.is_empty()
            && !self.columns.is_empty()
        {
            if let (Some(range), Some(number)) = (
                prop_cell_range(),
                parse_prop(value, PropKind::Length).filter(|n| *n > 0.0),
            ) {
                let (r0, c0, r1, c1) = widen_to_merged(self, range);
                let several = range_owner_cells(self, range).len() >= 2;
                let sizes: Vec<&mut f64> = if field == "tbl_cell_width" {
                    self.columns[c0..=c1]
                        .iter_mut()
                        .map(|c| &mut c.width)
                        .collect()
                } else {
                    self.rows[r0..=r1]
                        .iter_mut()
                        .map(|r| &mut r.height)
                        .collect()
                };
                // Two or more picked cells: each column (row) takes the value,
                // as the reference does; scaling the span to it squeezed the
                // rows of a picked block to a fraction of what was typed.
                if several {
                    for size in sizes {
                        *size = number;
                    }
                    return;
                }
                let span: f64 = sizes.iter().map(|size| **size).sum();
                if span > 1e-12 {
                    for size in sizes {
                        *size *= number / span;
                    }
                }
                return;
            }
        }
        // A picked range: the value goes into every picked cell.
        if field.starts_with("tbl_cell_") && value != "toggle" {
            if let Some(range) = prop_cell_range() {
                let (r0, c0, r1, c1) = widen_to_merged(self, range);
                let columns = self.columns.len();
                if (r0, c0) != (r1, c1) && columns > 0 {
                    let saved = prop_current_cell();
                    set_prop_cell_range(None);
                    for row in r0..=r1 {
                        for column in c0..=c1 {
                            let (o0, oc, _, _) = widen_to_merged(self, (row, column, row, column));
                            if (o0, oc) != (row, column) {
                                continue;
                            }
                            set_prop_current_cell(row * columns + column);
                            self.apply_geom_prop(field, value);
                        }
                    }
                    set_prop_current_cell(saved);
                    set_prop_cell_range(Some(range));
                    return;
                }
            }
        }
        let flag = match field {
            "tbl_break_enabled" => Some(BreakOptionFlags::ENABLE_BREAKS),
            "tbl_break_repeat_top" => Some(BreakOptionFlags::REPEAT_TOP_LABELS),
            "tbl_break_repeat_bottom" => Some(BreakOptionFlags::REPEAT_BOTTOM_LABELS),
            "tbl_break_manual_positions" => Some(BreakOptionFlags::ALLOW_MANUAL_POSITIONS),
            "tbl_break_manual_heights" => Some(BreakOptionFlags::ALLOW_MANUAL_HEIGHTS),
            _ => None,
        };
        if let Some(flag) = flag {
            if flag != BreakOptionFlags::ENABLE_BREAKS
                && !self.break_options.contains(BreakOptionFlags::ENABLE_BREAKS)
            {
                return;
            }
            let on = if value == "toggle" {
                !self.break_options.contains(flag)
            } else {
                value == "true"
            };
            self.break_options.set(flag, on);
            self.break_ranges.clear();
            return;
        }
        match field {
            "tbl_title_suppressed" | "tbl_header_suppressed" => {
                let enabled = if value == "toggle" {
                    let current = if field == "tbl_title_suppressed" {
                        self.legacy_style_override
                            .as_ref()
                            .and_then(|style| style.title_suppressed)
                            .unwrap_or(false)
                    } else {
                        self.legacy_style_override
                            .as_ref()
                            .and_then(|style| style.header_suppressed)
                            .unwrap_or(false)
                    };
                    !current
                } else {
                    value == "true"
                };
                let style = self
                    .legacy_style_override
                    .get_or_insert_with(Default::default);
                if field == "tbl_title_suppressed" {
                    style.flags |= 0x0001;
                    style.title_suppressed = Some(enabled);
                } else {
                    style.flags |= 0x0002;
                    style.header_suppressed = Some(enabled);
                }
                self.override_flag = true;
                return;
            }
            "tbl_flow_direction" => {
                let up = value.trim().eq_ignore_ascii_case("up");
                let style = self.base_style.get_or_insert_with(Default::default);
                style
                    .property_flags
                    .set(CellStylePropertyFlags::FLOW_DIRECTION_BOTTOM_TO_TOP, up);
                let legacy = self
                    .legacy_style_override
                    .get_or_insert_with(Default::default);
                legacy.flags |= 0x0004;
                legacy.flow_direction = Some(if up { 1 } else { 0 });
                self.override_flag = true;
                return;
            }
            _ => {}
        }
        let cell_index = prop_current_cell();
        let columns = self.columns.len();
        let cell_position = (columns > 0).then_some((cell_index / columns, cell_index % columns));
        if let Some((row, column)) = cell_position {
            let state = self
                .cell(row, column)
                .map(|cell| cell.state)
                .unwrap_or_default();
            let content_editable = !state
                .intersects(CellStateFlags::CONTENT_LOCKED | CellStateFlags::CONTENT_READ_ONLY);
            let format_editable =
                !state.intersects(CellStateFlags::FORMAT_LOCKED | CellStateFlags::FORMAT_READ_ONLY);
            match field {
                "tbl_cell_text" => {
                    if !content_editable {
                        return;
                    }
                    if let Some(cell) = self.cell_mut(row, column) {
                        cell.set_text(value);
                    }
                    return;
                }
                "tbl_cell_type" => {
                    if !content_editable {
                        return;
                    }
                    if let Some(cell) = self.cell_mut(row, column) {
                        cell.cell_type = if value.trim().eq_ignore_ascii_case("block") {
                            document::entities::table::CellType::Block
                        } else {
                            document::entities::table::CellType::Text
                        };
                    }
                    return;
                }
                "tbl_cell_alignment" => {
                    if !format_editable {
                        return;
                    }
                    let alignment = match value.trim().to_ascii_uppercase().as_str() {
                        "TOP LEFT" => 1,
                        "TOP CENTER" => 2,
                        "TOP RIGHT" => 3,
                        "MIDDLE LEFT" => 4,
                        "MIDDLE RIGHT" => 6,
                        "BOTTOM LEFT" => 7,
                        "BOTTOM CENTER" => 8,
                        "BOTTOM RIGHT" => 9,
                        _ => 5,
                    };
                    if let Some(cell) = self.cell_mut(row, column) {
                        let style = cell.style.get_or_insert_with(CellStyle::new);
                        style.alignment = alignment;
                        style
                            .property_flags
                            .insert(document::entities::table::CellStylePropertyFlags::ALIGNMENT);
                    }
                    return;
                }
                "tbl_cell_text_style" => {
                    if !format_editable {
                        return;
                    }
                    if let Some(cell) = self.cell_mut(row, column) {
                        let style = cell.style.get_or_insert_with(CellStyle::new);
                        style.text_style_name = value.trim().to_string();
                        style
                            .property_flags
                            .insert(CellStylePropertyFlags::TEXT_STYLE);
                    }
                    return;
                }
                "tbl_cell_rotation" => {
                    if !format_editable {
                        return;
                    }
                    if let Some(rotation) = parse_prop(value, PropKind::Angle) {
                        if let Some(cell) = self.cell_mut(row, column) {
                            let style = cell.style.get_or_insert_with(CellStyle::new);
                            style.rotation = rotation.to_radians();
                            style
                                .property_flags
                                .insert(CellStylePropertyFlags::ROTATION);
                        }
                    }
                    return;
                }
                "tbl_cell_data_type" => {
                    if !format_editable {
                        return;
                    }
                    if let Some(cell) = self.cell_mut(row, column) {
                        if cell.contents.is_empty() {
                            cell.set_text("");
                        }
                        if let Some(content) = cell.contents.first_mut() {
                            content.value.value_type =
                                match value.trim().to_ascii_uppercase().as_str() {
                                    "INTEGER" => document::entities::table::CellValueType::Long,
                                    "DECIMAL" => document::entities::table::CellValueType::Double,
                                    "DATE" => document::entities::table::CellValueType::Date,
                                    "POINT 2D" => document::entities::table::CellValueType::Point2D,
                                    "POINT 3D" => document::entities::table::CellValueType::Point3D,
                                    "HANDLE" => document::entities::table::CellValueType::Handle,
                                    _ => document::entities::table::CellValueType::String,
                                };
                            content.value.raw_type_code = content.value.value_type as i32;
                        }
                        let style = cell.style.get_or_insert_with(CellStyle::new);
                        style
                            .property_flags
                            .insert(CellStylePropertyFlags::DATA_TYPE);
                    }
                    return;
                }
                "tbl_cell_format" => {
                    if !format_editable {
                        return;
                    }
                    if let Some(cell) = self.cell_mut(row, column) {
                        release_content_format(cell, CellStylePropertyFlags::DATA_FORMAT);
                        let style = cell.style.get_or_insert_with(CellStyle::new);
                        style.value_format = value.to_string();
                        style
                            .property_flags
                            .insert(document::entities::table::CellStylePropertyFlags::DATA_FORMAT);
                    }
                    return;
                }
                "tbl_cell_fill" => {
                    if !format_editable {
                        return;
                    }
                    if let Some(cell) = self.cell_mut(row, column) {
                        let style = cell.style.get_or_insert_with(CellStyle::new);
                        style.fill_enabled = if value == "toggle" {
                            !style.fill_enabled
                        } else {
                            value == "true"
                        };
                        style.property_flags.insert(
                            document::entities::table::CellStylePropertyFlags::BACKGROUND_COLOR,
                        );
                    }
                    return;
                }
                "tbl_cell_border_top"
                | "tbl_cell_border_right"
                | "tbl_cell_border_bottom"
                | "tbl_cell_border_left" => {
                    if !format_editable {
                        return;
                    }
                    if let Some(cell) = self.cell_mut(row, column) {
                        use document::entities::table::{BorderPropertyFlags, CellEdgeFlags};
                        let style = cell.style.get_or_insert_with(CellStyle::new);
                        let (border, edge) = match field {
                            "tbl_cell_border_top" => (&mut style.top_border, CellEdgeFlags::TOP),
                            "tbl_cell_border_right" => {
                                (&mut style.right_border, CellEdgeFlags::RIGHT)
                            }
                            "tbl_cell_border_bottom" => {
                                (&mut style.bottom_border, CellEdgeFlags::BOTTOM)
                            }
                            _ => (&mut style.left_border, CellEdgeFlags::LEFT),
                        };
                        let visible = if value == "toggle" {
                            border.invisible
                        } else {
                            value == "true"
                        };
                        border.invisible = !visible;
                        border
                            .override_flags
                            .insert(BorderPropertyFlags::INVISIBILITY);
                        style.applied_border_edges.insert(edge);
                    }
                    return;
                }
                "tbl_cell_style_name" | "tbl_cell_row_style" | "tbl_cell_column_style" => {
                    let id = match value.trim().to_ascii_lowercase().as_str() {
                        "title" => 1,
                        "header" => 2,
                        "data" => 3,
                        _ => 0,
                    };
                    match field {
                        "tbl_cell_style_name" if format_editable => {
                            if let Some(cell) = self.cell_mut(row, column) {
                                cell.style_id = id;
                            }
                        }
                        "tbl_cell_row_style" if id > 0 => {
                            if let Some(target) = self.rows.get_mut(row) {
                                target.style_id = id;
                            }
                        }
                        "tbl_cell_column_style" => {
                            if let Some(target) = self.columns.get_mut(column) {
                                target.style_id = id;
                            }
                        }
                        _ => {}
                    }
                    return;
                }
                "tbl_cell_bg" => {
                    if !format_editable {
                        return;
                    }
                    let color = parse_cell_color(value);
                    if color.is_none() && !value.trim().eq_ignore_ascii_case("none") {
                        return;
                    }
                    if let Some(cell) = self.cell_mut(row, column) {
                        let style = cell.style.get_or_insert_with(CellStyle::new);
                        style.fill_enabled = color.is_some();
                        if let Some(color) = color {
                            style.background_color = color;
                        }
                        style
                            .property_flags
                            .insert(CellStylePropertyFlags::BACKGROUND_COLOR);
                    }
                    return;
                }
                "tbl_cell_border_color" => {
                    if !format_editable {
                        return;
                    }
                    if let Some(color) = parse_cell_color(value) {
                        self.edit_cell_borders(row, column, |border| {
                            border.color = color;
                            document::entities::table::BorderPropertyFlags::COLOR
                        });
                    }
                    return;
                }
                "tbl_cell_lock" => {
                    if state.intersects(
                        CellStateFlags::CONTENT_READ_ONLY | CellStateFlags::FORMAT_READ_ONLY,
                    ) {
                        return;
                    }
                    let text = value.trim().to_ascii_lowercase();
                    let both = text.starts_with("content and");
                    let content = both || text.starts_with("content");
                    let format = both || text.starts_with("format");
                    if let Some(cell) = self.cell_mut(row, column) {
                        cell.state.set(CellStateFlags::CONTENT_LOCKED, content);
                        cell.state.set(CellStateFlags::FORMAT_LOCKED, format);
                    }
                    return;
                }
                "tbl_cell_data_category" => {
                    if !format_editable {
                        return;
                    }
                    let Some((_, data_type, unit_type)) = CELL_DATA_CATEGORIES
                        .iter()
                        .find(|(name, _, _)| name.eq_ignore_ascii_case(value.trim()))
                    else {
                        return;
                    };
                    if let Some(cell) = self.cell_mut(row, column) {
                        release_content_format(cell, CellStylePropertyFlags::DATA_TYPE);
                        let style = cell.style.get_or_insert_with(CellStyle::new);
                        style.value_data_type = *data_type;
                        style.value_unit_type = *unit_type;
                        style
                            .property_flags
                            .insert(CellStylePropertyFlags::DATA_TYPE);
                    }
                    return;
                }
                "tbl_cell_locked" => {
                    if state.intersects(
                        CellStateFlags::CONTENT_READ_ONLY | CellStateFlags::FORMAT_READ_ONLY,
                    ) {
                        return;
                    }
                    if let Some(cell) = self.cell_mut(row, column) {
                        let locked = if value == "toggle" {
                            !cell.state.intersects(
                                CellStateFlags::CONTENT_LOCKED | CellStateFlags::FORMAT_LOCKED,
                            )
                        } else {
                            value == "true"
                        };
                        cell.state.set(CellStateFlags::CONTENT_LOCKED, locked);
                        cell.state.set(CellStateFlags::FORMAT_LOCKED, locked);
                    }
                    return;
                }
                _ => {}
            }
        }
        let kind = match field {
            "tbl_direction" => PropKind::Angle,
            "tbl_rows" | "tbl_cols" => PropKind::Factor,
            _ => PropKind::Length,
        };
        let Some(number) = parse_prop(value, kind) else {
            if field == "tbl_break_direction" {
                if !self.break_options.contains(BreakOptionFlags::ENABLE_BREAKS)
                    || self
                        .break_options
                        .contains(BreakOptionFlags::ALLOW_MANUAL_POSITIONS)
                {
                    return;
                }
                self.break_flow_direction = match value.trim().to_ascii_uppercase().as_str() {
                    "LEFT" => document::entities::table::BreakFlowDirection::Left,
                    "DOWN" | "VERTICAL" => document::entities::table::BreakFlowDirection::Vertical,
                    _ => document::entities::table::BreakFlowDirection::Right,
                };
                self.break_ranges.clear();
            }
            return;
        };
        match field {
            "tbl_insert_x" => self.insertion_point.x = number,
            "tbl_insert_y" => self.insertion_point.y = number,
            "tbl_insert_z" => self.insertion_point.z = number,
            "tbl_direction" => {
                let radians = number.to_radians();
                self.horizontal_direction.x = radians.cos();
                self.horizontal_direction.y = radians.sin();
                self.horizontal_direction.z = 0.0;
                // The picture block holds the table turned to its direction.
                self.block_record_handle = None;
            }
            "tbl_rows" => {
                let requested = number.round().max(1.0) as usize;
                // Grow only up to the cell budget (`requested` may be
                // 1e15): the grow loop is an iteration count, not
                // geometry, and used to push rows until the allocator
                // failed. Shrinking to a smaller requested count stays
                // exact — `grow_to` is never above `requested`, so the
                // two loops cannot fight.
                let grow_to = requested.min(MAX_TABLE_CELLS / self.columns.len().max(1));
                let rows = self.rows.len();
                if rows == 0 {
                    while self.rows.len() < grow_to {
                        self.add_row();
                    }
                } else if grow_to > rows {
                    insert_rows_like(self, rows - 1, rows, grow_to - rows);
                }
                while self.rows.len() > requested {
                    self.remove_row(self.rows.len() - 1);
                }
                self.break_ranges.clear();
            }
            "tbl_cols" => {
                let requested = number.round().max(1.0) as usize;
                let grow_to = requested.min(MAX_TABLE_CELLS / self.rows.len().max(1));
                let columns = self.columns.len();
                if columns == 0 {
                    while self.columns.len() < grow_to {
                        self.add_column(2.0);
                    }
                } else if grow_to > columns {
                    insert_columns_like(self, columns - 1, columns, grow_to - columns);
                }
                while self.columns.len() > requested {
                    self.remove_column(self.columns.len() - 1);
                }
                self.break_ranges.clear();
            }
            "tbl_column_width" if number > 0.0 => {
                for column in &mut self.columns {
                    column.width = number;
                }
                self.break_ranges.clear();
            }
            "tbl_row_height" if number > 0.0 => {
                for row in &mut self.rows {
                    row.height = number;
                }
                self.break_ranges.clear();
            }
            "tbl_width" if number > 0.0 => {
                let current = self.total_width();
                if current > 1.0e-12 {
                    for column in &mut self.columns {
                        column.width *= number / current;
                    }
                }
                self.break_ranges.clear();
            }
            "tbl_height" if number > 0.0 => {
                let current = self.total_height();
                if current > 1.0e-12 {
                    for row in &mut self.rows {
                        row.height *= number / current;
                    }
                }
                self.break_ranges.clear();
            }
            "tbl_horizontal_margin" if number >= 0.0 => {
                let style = self.base_style.get_or_insert_with(Default::default);
                style.margin_left = number;
                style.margin_right = number;
                style.property_flags.insert(
                    CellStylePropertyFlags::MARGIN_LEFT | CellStylePropertyFlags::MARGIN_RIGHT,
                );
                let legacy = self
                    .legacy_style_override
                    .get_or_insert_with(Default::default);
                legacy.flags |= 0x0008;
                legacy.horizontal_cell_margin = Some(number);
                self.override_flag = true;
            }
            "tbl_vertical_margin" if number >= 0.0 => {
                let style = self.base_style.get_or_insert_with(Default::default);
                style.margin_top = number;
                style.margin_bottom = number;
                style.property_flags.insert(
                    CellStylePropertyFlags::MARGIN_TOP | CellStylePropertyFlags::MARGIN_BOTTOM,
                );
                let legacy = self
                    .legacy_style_override
                    .get_or_insert_with(Default::default);
                legacy.flags |= 0x0010;
                legacy.vertical_cell_margin = Some(number);
                self.override_flag = true;
            }
            "tbl_cell_width" | "tbl_cell_height" if number > 0.0 => {
                if let Some((row, column)) = cell_position {
                    let (r0, c0, r1, c1) = widen_to_merged(self, (row, column, row, column));
                    if field == "tbl_cell_width" {
                        let others: f64 =
                            self.columns[c0..c1].iter().map(|column| column.width).sum();
                        if let Some(last) = self.columns.get_mut(c1) {
                            last.width = (number - others).max(1e-6);
                        }
                    } else {
                        let others: f64 = self.rows[r0..r1].iter().map(|row| row.height).sum();
                        if let Some(last) = self.rows.get_mut(r1) {
                            last.height = (number - others).max(1e-6);
                        }
                    }
                }
            }
            "tbl_cell_hmargin" | "tbl_cell_vmargin" if number >= 0.0 => {
                if let Some((row, column)) = cell_position {
                    let state = self
                        .cell(row, column)
                        .map(|cell| cell.state)
                        .unwrap_or_default();
                    if state.intersects(
                        CellStateFlags::FORMAT_LOCKED | CellStateFlags::FORMAT_READ_ONLY,
                    ) {
                        return;
                    }
                    if let Some(cell) = self.cell_mut(row, column) {
                        let style = cell.style.get_or_insert_with(CellStyle::new);
                        if field == "tbl_cell_hmargin" {
                            style.margin_left = number;
                            style.margin_right = number;
                            style.property_flags.insert(
                                CellStylePropertyFlags::MARGIN_LEFT
                                    | CellStylePropertyFlags::MARGIN_RIGHT,
                            );
                        } else {
                            style.margin_top = number;
                            style.margin_bottom = number;
                            style.property_flags.insert(
                                CellStylePropertyFlags::MARGIN_TOP
                                    | CellStylePropertyFlags::MARGIN_BOTTOM,
                            );
                        }
                    }
                }
            }
            "tbl_cell_text_height" if number > 0.0 => {
                if let Some((row, column)) = cell_position {
                    let state = self
                        .cell(row, column)
                        .map(|cell| cell.state)
                        .unwrap_or_default();
                    if state.intersects(
                        CellStateFlags::FORMAT_LOCKED | CellStateFlags::FORMAT_READ_ONLY,
                    ) {
                        return;
                    }
                    if let Some(cell) = self.cell_mut(row, column) {
                        let style = cell.style.get_or_insert_with(CellStyle::new);
                        style.text_height = number;
                        style
                            .property_flags
                            .insert(document::entities::table::CellStylePropertyFlags::TEXT_HEIGHT);
                        // The content's own height and a whole-text inline
                        // height outrank the cell style: the typed height
                        // used to be stored but never drawn.
                        for content in cell.contents.iter_mut() {
                            if content.sets(
                                document::entities::table::CellStylePropertyFlags::TEXT_HEIGHT,
                            ) {
                                content.text_height = number;
                            }
                        }
                        let plain = cell
                            .contents
                            .first()
                            .is_some_and(|c| c.field_handle.is_none());
                        if plain {
                            if let Some(stripped) =
                                strip_whole_text_inline_height(cell.text_value())
                            {
                                cell.set_text(&stripped);
                            }
                        }
                    }
                }
            }
            "tbl_cell_margin_left"
            | "tbl_cell_margin_top"
            | "tbl_cell_margin_right"
            | "tbl_cell_margin_bottom"
                if number >= 0.0 =>
            {
                if let Some((row, column)) = cell_position {
                    let state = self
                        .cell(row, column)
                        .map(|cell| cell.state)
                        .unwrap_or_default();
                    if state.intersects(
                        CellStateFlags::FORMAT_LOCKED | CellStateFlags::FORMAT_READ_ONLY,
                    ) {
                        return;
                    }
                    if let Some(cell) = self.cell_mut(row, column) {
                        let style = cell.style.get_or_insert_with(CellStyle::new);
                        let flag = match field {
                            "tbl_cell_margin_left" => {
                                style.margin_left = number;
                                CellStylePropertyFlags::MARGIN_LEFT
                            }
                            "tbl_cell_margin_top" => {
                                style.margin_top = number;
                                CellStylePropertyFlags::MARGIN_TOP
                            }
                            "tbl_cell_margin_right" => {
                                style.margin_right = number;
                                CellStylePropertyFlags::MARGIN_RIGHT
                            }
                            _ => {
                                style.margin_bottom = number;
                                CellStylePropertyFlags::MARGIN_BOTTOM
                            }
                        };
                        style.property_flags.insert(flag);
                    }
                }
            }
            "tbl_break_height"
                if number >= 0.0
                    && self.break_options.contains(BreakOptionFlags::ENABLE_BREAKS)
                    && !self
                        .break_options
                        .contains(BreakOptionFlags::ALLOW_MANUAL_HEIGHTS) =>
            {
                if self.break_data.is_empty() {
                    self.break_data
                        .push(document::entities::table::TableBreakData {
                            position: document::types::Vector3::ZERO,
                            height: number,
                            flags: 0,
                        });
                } else {
                    for data in &mut self.break_data {
                        data.height = number;
                    }
                }
                self.break_ranges.clear();
            }
            "tbl_break_spacing"
                if number >= 0.0
                    && self.break_options.contains(BreakOptionFlags::ENABLE_BREAKS)
                    && !self
                        .break_options
                        .contains(BreakOptionFlags::ALLOW_MANUAL_POSITIONS) =>
            {
                self.break_spacing = number;
                self.break_ranges.clear();
            }
            _ => {}
        }
    }
}

pub mod scaling;

impl Transformable for Table {
    fn apply_transform(&mut self, t: &EntityTransform) {
        let direction = self.horizontal_direction;
        scaling::prepare_unstyled(self, t);
        transform::apply_standard_entity_transform(self, t, |entity, p1, p2| {
            transform::reflect_xy_point(
                &mut entity.insertion_point.x,
                &mut entity.insertion_point.y,
                p1,
                p2,
            );
            // Reflect the horizontal direction by reflecting a tip point
            let mut tip_x = entity.insertion_point.x + entity.horizontal_direction.x;
            let mut tip_y = entity.insertion_point.y + entity.horizontal_direction.y;
            transform::reflect_xy_point(&mut tip_x, &mut tip_y, p1, p2);
            entity.horizontal_direction.x = tip_x - entity.insertion_point.x;
            entity.horizontal_direction.y = tip_y - entity.insertion_point.y;
        });
        scaling::finish(self, t);
        // The picture block holds the table turned to its direction, so a
        // turned table lets go of it and is drawn again from its cells; the
        // picture is written anew along the new direction.
        let turned = |a: &document::types::Vector3| a.y.atan2(a.x);
        let tau = std::f64::consts::TAU;
        let delta = (turned(&self.horizontal_direction) - turned(&direction)).rem_euclid(tau);
        if delta.min(tau - delta) > 1e-9 {
            self.block_record_handle = None;
        }
    }
}

/// Keep the per-cell merge dimensions (what DXF stores) in step with
/// `merged_ranges` (what DWG stores) after a scripted create or edit. Cells a
/// script did not touch keep their merge state when the ranges are unchanged.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub fn normalize_scripted_table(old: Option<&Table>, new: &mut Table) {
    if old.is_some_and(|old| old.merged_ranges == new.merged_ranges) {
        return;
    }
    for row in &mut new.rows {
        for cell in &mut row.cells {
            cell.merge_width = 1;
            cell.merge_height = 1;
        }
    }
    let ranges = new.merged_ranges.clone();
    for range in &ranges {
        if let Some(cell) = new
            .rows
            .get_mut(range.top_row)
            .and_then(|row| row.cells.get_mut(range.left_col))
        {
            cell.merge_width = range.col_count() as i32;
            cell.merge_height = range.row_count() as i32;
        }
    }
}

/// The column label of a 0-based column: A … Z, AA, AB …
pub fn column_label(mut column: usize) -> String {
    let mut label = Vec::new();
    loop {
        label.push(b'A' + (column % 26) as u8);
        if column < 26 {
            break;
        }
        column = column / 26 - 1;
    }
    label.reverse();
    String::from_utf8(label).unwrap_or_default()
}

/// A copy of a table keeps the text its fields show as plain values: the
/// FIELD objects belong to the table it was copied from.
pub fn detach_fields(table: &mut Table) {
    use document::entities::table::TableCellContentType;
    let contents = table
        .rows
        .iter_mut()
        .flat_map(|row| row.cells.iter_mut())
        .flat_map(|cell| cell.contents.iter_mut());
    for content in contents {
        if content.field_handle.take().is_some()
            && content.content_type == TableCellContentType::Field
        {
            content.content_type = TableCellContentType::Value;
        }
    }
    table.field_handles.clear();
}

/// A rectangular cell range, inclusive, widened to whole merged cells.
pub fn widen_to_merged(
    table: &Table,
    (mut r0, mut c0, mut r1, mut c1): (usize, usize, usize, usize),
) -> (usize, usize, usize, usize) {
    let last_row = table.rows.len().saturating_sub(1);
    let last_column = table.columns.len().saturating_sub(1);
    (r0, r1) = (r0.min(last_row), r1.min(last_row));
    (c0, c1) = (c0.min(last_column), c1.min(last_column));
    loop {
        let before = (r0, c0, r1, c1);
        for row in r0..=r1.min(last_row) {
            for column in c0..=c1.min(last_column) {
                let Some(owner) = (0..=row)
                    .rev()
                    .flat_map(|r| (0..=column).rev().map(move |c| (r, c)))
                    .find_map(|(r, c)| {
                        merged_owner_and_span(table, r, c)
                            .filter(|&(_, _, re, ce)| row <= re && column <= ce)
                    })
                else {
                    continue;
                };
                r0 = r0.min(owner.0);
                c0 = c0.min(owner.1);
                r1 = r1.max(owner.2);
                c1 = c1.max(owner.3);
            }
        }
        if before == (r0, c0, r1, c1) {
            return (r0, c0, r1.min(last_row), c1.min(last_column));
        }
    }
}

/// The row and column labels a selected table shows round its grid: a band
/// of column letters before the first row and a band of row numbers left of
/// the first column, sized from the smallest row text height and the table
/// margins (band height: text height plus both vertical margins; band width:
/// three digits plus both horizontal margins).
pub struct TableIndicator {
    /// Each label cell: corners and whether it is in the selected range.
    pub boxes: Vec<([Vec3; 4], bool)>,
    /// The label cells' edges.
    pub lines: Vec<[Vec3; 2]>,
    /// Label text and its centre.
    pub labels: Vec<(String, Vec3)>,
    pub text_height: f32,
    pub style: ResolvedTextStyle,
    /// Text rotation (the table's horizontal direction).
    pub rotation: f32,
    /// The selected range's outline (corners in order).
    pub outline: Option<[Vec3; 4]>,
    /// The selected range's outline in every fragment it shows in.
    pub outlines: Vec<[Vec3; 4]>,
}

pub fn table_indicator(
    tab: &Table,
    document: &document::Document,
    range: Option<(usize, usize, usize, usize)>,
) -> Option<TableIndicator> {
    if tab.rows.is_empty() || tab.columns.is_empty() {
        return None;
    }
    let table_style: Option<&document::objects::TableStyle> =
        tab.table_style_handle
            .and_then(|h| match document.objects.get(&h)? {
                document::objects::ObjectType::TableStyle(ts) => Some(&**ts),
                _ => None,
            });
    let (h, down) = table_axes(tab);
    let flow = if resolved_flow_up(tab, table_style) {
        -down
    } else {
        down
    };
    let (col_offsets, row_offsets) = table_offsets(tab, 1.0);
    let (hm, vm) = resolved_table_margins(tab, table_style);
    let title_suppressed = resolved_title_suppressed(tab, table_style);
    let header_suppressed = resolved_header_suppressed(tab, table_style);
    use document::entities::table::CellStylePropertyFlags as P;
    let mut text_height = f64::MAX;
    let mut style_handle = None;
    for (ri, row) in tab.rows.iter().enumerate() {
        // The style the row's first cell draws with: the role its ids
        // name, else the one the row's place gives it.
        let legacy = table_style.map(|ts| {
            match cell_role_kind(tab, title_suppressed, header_suppressed, ri, 0) {
                0 => &ts.title_row_style,
                1 => &ts.header_row_style,
                _ => &ts.data_row_style,
            }
        });
        let height = row
            .cells
            .first()
            .and_then(|cell| style_for_property(tab, row, 0, cell, P::TEXT_HEIGHT))
            .map(|style| style.text_height)
            .filter(|h| *h > 1e-9)
            .or_else(|| legacy.map(|style| style.text_height));
        if let Some(height) = height.filter(|h| *h > 1e-9) {
            text_height = text_height.min(height);
        }
        style_handle = row
            .cells
            .first()
            .and_then(|cell| cell_text_style(document, tab, row, 0, cell, None))
            .or_else(|| legacy.and_then(|style| style.text_style_handle))
            .or(style_handle);
    }
    if !text_height.is_finite() || text_height == f64::MAX {
        text_height = 0.18;
    }
    let style_name = style_handle
        .and_then(|handle| document.text_styles.iter().find(|s| s.handle == handle))
        .map_or_else(|| "Standard".to_string(), |s| s.name.clone());
    let style = crate::entities::text_support::resolve_text_style(&style_name, document);
    // The grid's typical row / column (the median), not its smallest: one
    // row or column dragged down to almost nothing must not shrink every
    // band and label with it.
    let typical = |sizes: &mut dyn Iterator<Item = f32>| {
        let mut sizes: Vec<f32> = sizes.filter(|size| *size > 0.0).collect();
        if sizes.is_empty() {
            return f32::INFINITY;
        }
        sizes.sort_by(f32::total_cmp);
        sizes[sizes.len() / 2]
    };
    let min_row = typical(&mut tab.rows.iter().map(|row| row.height as f32));
    let min_column = typical(&mut tab.columns.iter().map(|column| column.width as f32));
    let label_chars = column_label(tab.columns.len() - 1).len().max(3) as f32;
    // Labels and padding must fit the current grid, including multi-letter
    // columns and tables whose inherited text style is much larger than a cell.
    let text_h = (text_height as f32)
        .min(min_row * 0.3)
        .min(min_column / (label_chars * 2.0));
    let hm = (hm as f32).min(min_column * 0.1);
    let vm = (vm as f32).min(min_row * 0.1);
    // The row numbers' column: the ink width of three of the font's widest
    // digits, plus the cell margins (measured at height 4.5: txt 12, romans
    // 11.57, Arial 9.95 — twice that at height 9).
    let ink = crate::entities::text_support::text_local_bounds(
        &style.font_name,
        "888",
        text_h,
        style.width_factor,
        0.0,
    )
    .map(|bounds| bounds.ink_max[0] - bounds.ink_min[0])
    .filter(|width| *width > 0.0);
    let digits = ink.unwrap_or_else(|| {
        layout_mtext(&MTextRenderOpts {
            layer_color: None,
            columns: Default::default(),
            value: "000",
            insertion: [0.0; 3],
            height: text_h,
            rect_w: 0.0,
            rotation: 0.0,
            style: &style,
            attach_h_anchor: 0.0,
            v_anchor: MTextVAnchor::Middle,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: false,
            want_glyph_boxes: false,
            break_long_words: true,
        })
        .line_widths
        .first()
        .copied()
        .unwrap_or(text_h * 3.0)
    });
    let band_h = (text_h + 2.0 * vm).min(min_row);
    let band_w = (digits + 2.0 * hm).min(min_column);
    let range = range.map(|r| widen_to_merged(tab, r));
    let in_range = |index: usize, row: bool| {
        range.is_some_and(|(r0, c0, r1, c1)| {
            if row {
                (r0..=r1).contains(&index)
            } else {
                (c0..=c1).contains(&index)
            }
        })
    };
    let width = *col_offsets.last()?;
    let mut indicator = TableIndicator {
        boxes: Vec::new(),
        lines: Vec::new(),
        labels: Vec::new(),
        text_height: text_h,
        style,
        rotation: h.y.atan2(h.x),
        outline: None,
        outlines: Vec::new(),
    };
    // Each fragment of a broken table carries its own strips: its rows
    // (repeated label rows included) and the column letters above it.
    let top_label_rows =
        (usize::from(!title_suppressed) + usize::from(!header_suppressed)).min(tab.rows.len());
    let bottom_label_rows = usize::from(!tab.rows.is_empty());
    let mut fragments: Vec<(Vec3, Vec<(usize, f32)>)> = Vec::new();
    for ri in 0..tab.rows.len() {
        for (origin, top) in break_frames_for_row(
            tab,
            document,
            ri,
            h,
            flow,
            &row_offsets,
            1.0,
            top_label_rows,
            bottom_label_rows,
        ) {
            match fragments
                .iter_mut()
                .find(|(o, _)| (*o - origin).length_squared() < 1e-8)
            {
                Some((_, rows)) => rows.push((ri, top)),
                None => fragments.push((origin, vec![(ri, top)])),
            }
        }
    }
    for (origin, rows) in &fragments {
        let at = |x: f32, y: f32| *origin + h * x + flow * y;
        let quad =
            |x0: f32, y0: f32, x1: f32, y1: f32| [at(x0, y0), at(x1, y0), at(x1, y1), at(x0, y1)];
        let bottom = rows
            .iter()
            .map(|&(ri, top)| top + (row_offsets[ri + 1] - row_offsets[ri]))
            .fold(0.0f32, f32::max);
        indicator
            .boxes
            .push((quad(-band_w, -band_h, 0.0, 0.0), false));
        for (ci, pair) in col_offsets.windows(2).enumerate() {
            indicator
                .boxes
                .push((quad(pair[0], -band_h, pair[1], 0.0), in_range(ci, false)));
            indicator.labels.push((
                column_label(ci),
                at((pair[0] + pair[1]) * 0.5, -band_h * 0.5),
            ));
        }
        for &(ri, top) in rows {
            let bottom = top + (row_offsets[ri + 1] - row_offsets[ri]);
            indicator
                .boxes
                .push((quad(-band_w, top, 0.0, bottom), in_range(ri, true)));
            indicator.labels.push((
                (ri + 1).to_string(),
                at(-band_w * 0.5, (top + bottom) * 0.5),
            ));
            indicator.lines.push([at(-band_w, bottom), at(0.0, bottom)]);
            indicator.lines.push([at(-band_w, top), at(0.0, top)]);
        }
        for x in std::iter::once(-band_w).chain(col_offsets.iter().copied()) {
            indicator.lines.push([at(x, -band_h), at(x, 0.0)]);
        }
        indicator
            .lines
            .push([at(-band_w, -band_h), at(0.0, -band_h)]);
        indicator
            .lines
            .push([at(-band_w, -band_h), at(width, -band_h)]);
        indicator
            .lines
            .push([at(-band_w, -band_h), at(-band_w, bottom)]);
        // The picked range's part in this fragment.
        if let Some((r0, c0, r1, c1)) = range {
            let picked: Vec<_> = rows
                .iter()
                .filter(|(ri, _)| (r0..=r1).contains(ri))
                .collect();
            if let (Some(first), Some(last)) = (
                picked.iter().map(|(_, top)| *top).reduce(f32::min),
                picked
                    .iter()
                    .map(|&&(ri, top)| top + (row_offsets[ri + 1] - row_offsets[ri]))
                    .reduce(f32::max),
            ) {
                let outline = quad(col_offsets[c0], first, col_offsets[c1 + 1], last);
                indicator.outline.get_or_insert(outline);
                indicator.outlines.push(outline);
            }
        }
    }
    Some(indicator)
}

/// The data types a cell can read as, in the window's order.
pub const FORMAT_KINDS: [&str; 9] = [
    "Angle",
    "Currency",
    "Date",
    "Decimal Number",
    "General",
    "Percentage",
    "Point",
    "Text",
    "Whole Number",
];

/// The cell (its merged owner) whose inside holds `point`, at least `margin`
/// away from the cell's edges: a pick near a grid line takes the table, one
/// inside a cell takes the cell.
pub fn table_cell_inside(
    table: &document::entities::Table,
    table_style: Option<&document::objects::TableStyle>,
    point: DVec3,
    margin: f64,
) -> Option<(usize, usize)> {
    let hit = table_cell_at(table, table_style, point)?;
    let (r0, c0, r1, c1) =
        widen_to_merged(table, (hit.row, hit.column, hit.row, hit.column));
    let horizontal = glam::DVec3::new(
        table.horizontal_direction.x,
        table.horizontal_direction.y,
        table.horizontal_direction.z,
    )
    .normalize_or(glam::DVec3::X);
    let normal = glam::DVec3::new(table.normal.x, table.normal.y, table.normal.z)
        .normalize_or(glam::DVec3::Z);
    let mut down = horizontal.cross(normal).normalize_or(glam::DVec3::NEG_Y);
    if resolved_flow_up(table, table_style) {
        down = -down;
    }
    let origin = glam::DVec3::new(
        table.insertion_point.x,
        table.insertion_point.y,
        table.insertion_point.z,
    );
    let x = (point - origin).dot(horizontal);
    let y = (point - origin).dot(down);
    let left: f64 = table.columns[..c0].iter().map(|c| c.width).sum();
    let right: f64 = left + table.columns[c0..=c1].iter().map(|c| c.width).sum::<f64>();
    let top: f64 = table.rows[..r0].iter().map(|r| r.height).sum();
    let bottom: f64 = top + table.rows[r0..=r1].iter().map(|r| r.height).sum::<f64>();
    (x > left + margin && x < right - margin && y > top + margin && y < bottom - margin)
        .then_some((r0, c0))
}

/// Resolve the table cell under `click_world`. Shared by the double-click
/// shortcut and the TABLEDIT command so both agree on grid coordinates,
/// flow direction and locked-cell detection. `table_style` is the style
/// object the table references, when the caller has the document at hand;
/// the table's embedded base style covers the common fallbacks.
pub fn table_cell_at(
    table: &document::entities::Table,
    table_style: Option<&document::objects::TableStyle>,
    click_world: DVec3,
) -> Option<TableCellHit> {
    let horizontal = glam::DVec3::new(
        table.horizontal_direction.x,
        table.horizontal_direction.y,
        table.horizontal_direction.z,
    )
    .normalize_or(glam::DVec3::X);
    let normal = glam::DVec3::new(table.normal.x, table.normal.y, table.normal.z)
        .normalize_or(glam::DVec3::Z);
    let mut down = horizontal.cross(normal).normalize_or(glam::DVec3::NEG_Y);
    if resolved_flow_up(table, table_style) {
        down = -down;
    }
    let origin = glam::DVec3::new(
        table.insertion_point.x,
        table.insertion_point.y,
        table.insertion_point.z,
    );
    let relative = click_world - origin;
    let x = relative.dot(horizontal);
    let y = relative.dot(down);
    if x < 0.0 || y < 0.0 {
        return None;
    }
    let column = table
        .columns
        .iter()
        .scan(0.0, |offset, column| {
            *offset += column.width;
            Some(*offset)
        })
        .position(|end| x <= end)?;
    let row = table
        .rows
        .iter()
        .scan(0.0, |offset, row| {
            *offset += row.height;
            Some(*offset)
        })
        .position(|end| y <= end)?;
    // A merged cell is one cell: a pick anywhere inside its span edits the
    // owner, never a hidden covered cell underneath it (the in-place editor
    // already widens, and a scripted TABLEDIT must reach the same cell).
    let (row, column, _, _) =
        widen_to_merged(table, (row, column, row, column));
    Some(TableCellHit {
        row,
        column,
        locked: cell_locked(table, row, column),
    })
}

/// A table cell resolved from a pick: grid coordinates plus whether its
/// content is locked against editing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableCellHit {
    pub row: usize,
    pub column: usize,
    pub locked: bool,
}

/// True when the cell's content may not be edited (locked or read-only).
pub fn cell_locked(table: &document::entities::Table, row: usize, column: usize) -> bool {
    use document::entities::table::CellStateFlags;
    table.cell(row, column).is_some_and(|cell| {
        cell.state
            .intersects(CellStateFlags::CONTENT_LOCKED | CellStateFlags::CONTENT_READ_ONLY)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines along the text of a cell and in its fractions have no letters
    /// of their own, and are drawn with the borders.
    #[test]
    fn the_lines_of_a_cell_text_are_drawn() {
        let document = document::Document::new();
        let points = |text: &str| -> usize {
            let mut table = Table::new(document::types::Vector3::ZERO, 1, 1);
            table.set_column_width(0, 40.0);
            table.rows[0].height = 10.0;
            assert!(table.set_cell_text(0, 0, text));
            let wires = tessellate_table(&table, &document, false, [1.0; 4], 1.0, 1.0, true);
            let points = wires.iter().flat_map(|wire| wire.points.iter());
            points.filter(|point| point[0].is_finite()).count()
        };
        let plain = points("AB");
        for (text, lines) in [("\\LAB", 1), ("\\O\\KAB", 2), ("\\S1/2;", 1), ("\\S1^2;", 0)] {
            assert_eq!(points(text), plain + 2 * lines, "{text}");
        }
    }

    /// The fill diamond also runs up and left, a number series backwards.
    #[test]
    fn fill_grip_fills_up_and_left_too() {
        let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 6, 6);
        for (row, column, text) in [(3, 3, "5"), (4, 3, "6")] {
            table.set_cell_text(row, column, text);
            let cell = table.cell_mut(row, column).unwrap();
            cell.contents[0].value.value_type = document::entities::table::CellValueType::Long;
        }
        let (origin, horizontal, down) = grip_frame(&table);
        let centre = |t: &Table, row: usize, column: usize| {
            let x: f64 = t.columns.iter().take(column).map(|c| c.width).sum::<f64>()
                + t.columns[column].width / 2.0;
            let y: f64 =
                t.rows.iter().take(row).map(|r| r.height).sum::<f64>() + t.rows[row].height / 2.0;
            origin + horizontal * x + down * y
        };
        let mut up = table.clone();
        apply_cell_grip(&mut up, (3, 3, 4, 3), CELL_GRIP_FILL, centre(&table, 1, 3));
        let text = |t: &Table, r: usize, c: usize| t.cell(r, c).unwrap().text_value().to_string();
        assert_eq!((text(&up, 2, 3), text(&up, 1, 3)), ("4".into(), "3".into()));
        assert_eq!(text(&up, 0, 3), "", "only up to the cursor's row");

        let mut left = table.clone();
        left.set_cell_text(3, 3, "A");
        apply_cell_grip(
            &mut left,
            (3, 3, 3, 3),
            CELL_GRIP_FILL,
            centre(&table, 3, 1),
        );
        assert_eq!(
            (text(&left, 3, 2), text(&left, 3, 1), text(&left, 3, 0)),
            ("A".into(), "A".into(), String::new())
        );
    }

    /// Two numbered texts dragged on count on, each way and across columns;
    /// equal texts repeat, whatever numbers they hold.
    #[test]
    fn fill_grip_continues_numbered_texts() {
        let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 2, 6);
        for (row, column, text) in [
            (0, 2, "Pump 3"),
            (0, 3, "Pump 4"),
            (1, 2, "X200-M2"),
            (1, 3, "X200-M2"),
        ] {
            table.set_cell_text(row, column, text);
        }
        let (origin, horizontal, down) = grip_frame(&table);
        let centre = |column: usize| {
            let x: f64 = table.columns.iter().take(column).map(|c| c.width).sum::<f64>()
                + table.columns[column].width / 2.0;
            origin + horizontal * x + down * (table.rows[0].height / 2.0)
        };
        let row = |t: &Table, r: usize| -> Vec<String> {
            (0..6).map(|c| t.cell(r, c).unwrap().text_value().to_string()).collect()
        };
        let mut right = table.clone();
        apply_cell_grip(&mut right, (0, 2, 1, 3), CELL_GRIP_FILL, centre(5));
        assert_eq!(row(&right, 0)[2..], ["Pump 3", "Pump 4", "Pump 5", "Pump 6"]);
        assert_eq!(row(&right, 1)[2..], ["X200-M2"; 4]);
        let mut left = table.clone();
        apply_cell_grip(&mut left, (0, 2, 1, 3), CELL_GRIP_FILL, centre(0));
        assert_eq!(row(&left, 0)[..4], ["Pump 1", "Pump 2", "Pump 3", "Pump 4"]);
    }

    /// A row that names the data cell style is a data row wherever it is.
    /// Drawn from its cells, the first and second rows of a table of data
    /// rows take the data text height, as the rows below them do — also
    /// when the table style has its three row styles and no cell styles to
    /// look the name up in.
    #[test]
    fn rows_that_name_the_data_style_are_drawn_as_data_rows_wherever_they_are() {
        use document::types::Vector3;
        let mut document = document::Document::new();
        let mut style = document::objects::TableStyle::standard();
        style.title_row_style.text_height = 6.0;
        style.header_row_style.text_height = 4.5;
        style.data_row_style.text_height = 2.0;
        assert!(
            style.modern_overrides.is_empty(),
            "the style has its three row styles only"
        );
        let handle = document.allocate_handle();
        document
            .objects
            .insert(handle, document::objects::ObjectType::TableStyle(Box::new(style)));
        let mut table = Table::new(Vector3::ZERO, 3, 1);
        table.table_style_handle = Some(handle);
        table.columns[0].width = 60.0;
        for row in &mut table.rows {
            row.height = 12.0;
            // The data cell style, by its id.
            row.style_id = 3;
        }
        // How high the text of `row` is drawn, alone in the table.
        let drawn = |row: usize| {
            let mut table = table.clone();
            table.set_cell_text(row, 0, "H");
            let wires = tessellate_table(&table, &document, false, [1.0; 4], 1.0, 1.0, true);
            let text = wires
                .iter()
                .find(|wire| !wire.text_verts.is_empty())
                .expect("the cell's text is drawn");
            text.aabb[3] - text.aabb[1]
        };
        let (first, second, third) = (drawn(0), drawn(1), drawn(2));
        assert!(
            (first - third).abs() < 1e-3 && (second - third).abs() < 1e-3,
            "the first rows' text is {first} and {second} high, a data row's {third}"
        );
    }

    /// The band of row numbers and column letters around a table being
    /// edited is as high as the smallest text of its rows. A table of data
    /// rows measures it by the data style alone: not by the title or header
    /// style when it has one or two rows, nor by a smaller title text when
    /// it has more.
    #[test]
    fn the_indicator_of_a_table_of_data_rows_takes_the_data_text_height() {
        use document::types::Vector3;
        // The indicator's text height for `rows` data rows, in a table style
        // with these title, header and data text heights.
        let indicator = |heights: [f64; 3], rows: usize| {
            let mut document = document::Document::new();
            let mut style = document::objects::TableStyle::standard();
            style.title_row_style.text_height = heights[0];
            style.header_row_style.text_height = heights[1];
            style.data_row_style.text_height = heights[2];
            let handle = document.allocate_handle();
            document
                .objects
                .insert(handle, document::objects::ObjectType::TableStyle(Box::new(style)));
            let mut table = Table::new(Vector3::ZERO, rows, 1);
            table.table_style_handle = Some(handle);
            // Cells large enough for the text, so the band is not shrunk to fit them.
            table.columns[0].width = 100.0;
            for row in &mut table.rows {
                row.style_id = 3;
                row.height = 30.0;
            }
            table_indicator(&table, &document, None)
                .expect("the table has cells")
                .text_height
        };
        let small_data = [1, 2, 3].map(|rows| indicator([6.0, 4.5, 2.0], rows));
        let large_data = indicator([2.0, 2.0, 6.0], 3);
        assert!(
            small_data.iter().all(|height| (height - 2.0).abs() < 1e-6)
                && (large_data - 6.0).abs() < 1e-6,
            "data text 2 high: {small_data:?} for one, two and three rows; \
             data text 6 high under a title of 2: {large_data}"
        );
    }

    /// A cell taller text than its row, top-centred, with no margin of its
    /// own: the cell editor puts its text at the table's margin below the
    /// cell's top edge, as the table draws it, not half the text height down
    /// (which is near the middle of the row and runs the caret into the next).
    #[test]
    fn the_cell_editor_text_sits_at_the_table_margin_below_the_top_edge() {
        use document::entities::table::CellStylePropertyFlags as P;
        use document::types::Vector3;
        let mut document = document::Document::new();
        let style = document.allocate_handle();
        let standard = document::objects::TableStyle::standard();
        let margin = standard.vertical_margin;
        document
            .objects
            .insert(style, document::objects::ObjectType::TableStyle(Box::new(standard)));
        let mut table = Table::new(Vector3::ZERO, 1, 1);
        table.table_style_handle = Some(style);
        table.columns[0].width = 12.27;
        table.rows[0].height = 4.10;
        table.set_cell_text(0, 0, "Text");
        let cell = table.cell_mut(0, 0).unwrap();
        let own = cell.style.get_or_insert_with(Default::default);
        own.text_height = 4.572;
        own.alignment = 2;
        own.property_flags.insert(P::TEXT_HEIGHT | P::ALIGNMENT);
        table.block_record_handle = None;
        let picture = cell_picture(&document, &table, 0, 0).expect("the cell has a picture");
        assert!(
            margin > 1e-6 && margin < 4.572 * 0.5,
            "a small table margin"
        );
        assert!(
            (picture.text.insertion_point.y.abs() - margin).abs() < 1e-9,
            "the text starts {} below the top, not {margin}",
            picture.text.insertion_point.y.abs()
        );
    }

    /// A table turned a quarter (direction +Y) as files save it: its picture
    /// block already holds the table turned, relative to the insertion point
    /// (the top edge runs up from it, the cell text reads along +Y). The
    /// picture is drawn there unturned, not turned a second time, and the
    /// cell editor still finds the cell's drawn text in it. (#4453)
    #[test]
    fn a_turned_tables_picture_is_drawn_as_saved() {
        use document::types::Vector3;
        let mut document = document::Document::new();
        let mut text = document::MText::new();
        text.value = "A".into();
        text.height = 0.5;
        // Laid out along +X it would be at (3, -1); turned a quarter, (1, 3).
        text.insertion_point = Vector3::new(1.0, 3.0, 0.0);
        text.rotation = std::f64::consts::FRAC_PI_2;
        let top = document::entities::Line::from_points(Vector3::ZERO, Vector3::new(0.0, 6.0, 0.0));
        crate::entities::doc_edit::define_block_raw_doc(
            &mut document,
            "*T1",
            Vector3::ZERO,
            &[
                document::EntityType::MText(Box::new(text)),
                document::EntityType::Line(top),
            ],
        );
        let record = document.block_records.get("*T1").expect("the picture block");
        let (record_handle, text_handle) = (record.handle, record.entity_handles[0]);
        let mut table = Table::new(Vector3::new(40.0, 0.0, 0.0), 1, 1);
        table.horizontal_direction = Vector3::new(0.0, 1.0, 0.0);
        table.columns[0].width = 6.0;
        table.rows[0].height = 2.0;
        table.set_cell_text(0, 0, "A");
        table.block_name = "*T1".into();
        table.block_record_handle = Some(record_handle);

        let picture = crate::entities::block_ref::entity_render_block_uses(
            &document,
            &document::EntityType::Table(Box::new(table.clone())),
            1.0,
        )
        .into_iter()
        .find(|u| u.active && u.role == crate::entities::block_ref::BlockRole::TablePicture)
        .expect("the table draws its picture");
        let transform = crate::entities::block_ref::insert_transform(&document, &picture.insert);
        let end = transform.apply(Vector3::new(0.0, 6.0, 0.0));
        assert!(
            (end.x - 40.0).abs() < 1e-9 && (end.y - 6.0).abs() < 1e-9,
            "the top edge ends at (40, 6), up from the insertion point, not at ({}, {})",
            end.x,
            end.y
        );
        let cell = cell_picture(&document, &table, 0, 0).expect("the cell has a picture");
        assert_eq!(cell.members, [text_handle], "the cell's drawn text is found");
    }

    /// The picture holds the table turned to its direction: turning the table
    /// lets go of it (drawn again from the cells, and written anew along the
    /// new direction), moving it keeps the picture.
    #[test]
    fn turning_a_table_lets_go_of_its_picture_and_moving_keeps_it() {
        use document::types::Vector3;
        let turned_or_moved = |transform: &EntityTransform| {
            let mut table = Table::new(Vector3::ZERO, 1, 1);
            table.block_name = "*T1".into();
            table.block_record_handle = Some(document::Handle::new(0x40));
            table.apply_transform(transform);
            table.block_record_handle
        };
        assert!(
            turned_or_moved(&EntityTransform::Translate(DVec3::new(5.0, 2.0, 0.0))).is_some(),
            "a moved table keeps its picture"
        );
        assert!(
            turned_or_moved(&EntityTransform::Rotate {
                center: DVec3::ZERO,
                axis: DVec3::Z,
                angle_rad: std::f64::consts::FRAC_PI_2,
            })
            .is_none(),
            "a turned table lets go of its picture"
        );
        assert!(
            turned_or_moved(&EntityTransform::Rotate {
                center: DVec3::ZERO,
                axis: DVec3::Z,
                angle_rad: std::f64::consts::TAU,
            })
            .is_some(),
            "a full turn leaves it as it was"
        );
    }

    /// Text wraps between the margins it is placed against: a long
    /// left-aligned line ends inside the cell, not past the
    /// cell's edge (with no table margin the text sits half its height in).
    #[test]
    fn wrapped_cell_text_stays_inside_the_cell() {
        use document::entities::table::CellStylePropertyFlags as P;
        let document = document::Document::new();
        let mut table = Table::new(document::types::Vector3::ZERO, 1, 1);
        table.columns[0].width = 2.0;
        table.rows[0].height = 2.0;
        table.set_cell_text(0, 0, &"l".repeat(200));
        let style = table
            .cell_mut(0, 0)
            .unwrap()
            .style
            .get_or_insert_with(Default::default);
        style.alignment = 4;
        style.property_flags.insert(P::ALIGNMENT);
        let wires = tessellate_table(&table, &document, false, [1.0; 4], 1.0, 1.0, true);
        let text = wires
            .iter()
            .find(|wire| !wire.text_verts.is_empty())
            .expect("the cell's text is drawn");
        // The glyph quads' bounds (a little wider than the ink) stay
        // inside the cell's edges at 0 and 2.
        assert!(
            text.aabb[2] <= 2.0,
            "text ends at {} past the cell's edge",
            text.aabb[2]
        );
        assert!(text.aabb[0] >= 0.0, "text starts at {}", text.aabb[0]);
    }

    /// The borders a cell shows snap where they meet, never at the middle of a
    /// cell; the edges a merge or a hidden border leaves out do not snap. Far
    /// from the origin the points stay exact.
    #[test]
    fn visible_cell_borders_snap_at_their_corners_only() {
        use crate::display::wire_model::SnapHint;
        let document = document::Document::new();
        let at = document::types::Vector3::new(500_000.123, 300_000.456, 0.0);
        let mut table = Table::new(at, 2, 2);
        for column in &mut table.columns {
            column.width = 4.0;
        }
        for row in &mut table.rows {
            row.height = 1.0;
        }
        let snaps = |table: &Table| -> Vec<(glam::DVec3, bool)> {
            tessellate_table(table, &document, false, [1.0; 4], 1.0, 1.0, true)
                .iter()
                .flat_map(|wire| wire.iter_snap_points().collect::<Vec<_>>())
                .filter_map(|(point, hint)| match hint {
                    SnapHint::Endpoint => Some((point, false)),
                    SnapHint::Midpoint => Some((point, true)),
                    _ => None,
                })
                .collect()
        };
        let has = |found: &[(glam::DVec3, bool)], x: f64, y: f64, middle: bool| {
            let want = glam::DVec3::new(at.x + x, at.y - y, 0.0);
            found
                .iter()
                .any(|(point, m)| *m == middle && point.distance(want) < 1e-6)
        };
        let grid = snaps(&table);
        assert_eq!(grid.len(), 9, "nine corners and no middles: {grid:?}");
        assert!(has(&grid, 4.0, 1.0, false), "the inner corner");
        assert!(has(&grid, 8.0, 2.0, false), "the last corner");

        // The line between the top two cells hidden from both sides.
        use document::entities::table::CellEdgeFlags as E;
        let mut hidden = table.clone();
        for (column, edge) in [(0, E::RIGHT), (1, E::LEFT)] {
            let cell = hidden.cell_mut(0, column).unwrap();
            let style = cell.style.get_or_insert_with(Default::default);
            style.applied_border_edges.insert(edge);
            if edge == E::RIGHT {
                style.right_border.invisible = true;
            } else {
                style.left_border.invisible = true;
            }
        }
        let hidden = snaps(&hidden);
        assert!(has(&hidden, 4.0, 1.0, false), "the line below still ends here");

        // The top row merged: its inner line is gone, the edge is one line.
        table.merge_cells(document::entities::table::CellRange::new(0, 0, 0, 1));
        let merged = snaps(&table);
        assert!(!has(&merged, 4.0, 0.0, false), "no corner inside a merge");
        assert!(has(&merged, 4.0, 1.0, false), "the line below starts here");
    }

    /// An empty cell shows the height text typed into it will have: the
    /// table style's, not a fixed one.
    #[test]
    fn an_empty_cell_shows_the_text_height_of_its_style() {
        let table = Table::new(document::types::Vector3::ZERO, 3, 2);
        let cell = table.cell(2, 1).unwrap();
        assert!(cell.contents.is_empty(), "a new cell has no content");
        let shown = panel_cell_text_height(&table, &table.rows[2], 1, cell, Some(4.572));
        assert_eq!(shown, 4.572);
    }

    /// A row fitted to wrapped text holds every line: the last line ends
    /// above the cell's bottom edge, as the text is placed against the
    /// same margins it is fitted with.
    #[test]
    fn fitted_row_holds_all_wrapped_lines() {
        let document = document::Document::new();
        let mut table = Table::new(document::types::Vector3::ZERO, 1, 1);
        table.columns[0].width = 2.0;
        table.rows[0].height = 0.1;
        table.set_cell_text(0, 0, &"l ".repeat(40));
        assert!(settle_table(&mut table, &document));
        let wires = tessellate_table(&table, &document, false, [1.0; 4], 1.0, 1.0, true);
        let text = wires
            .iter()
            .find(|wire| !wire.text_verts.is_empty())
            .expect("the cell's text is drawn");
        let bottom = f64::from(text.aabb[1]);
        let height = table.rows[0].height;
        assert!(
            bottom >= -height,
            "text reaches {bottom}, below the cell's bottom edge at {}",
            -height
        );
    }

    /// An empty row keeps the height of one line of its text and its
    /// margins, like a row with text: a row grip dragged onto the row above
    /// must not squeeze it to nothing, or its grips sit on the neighbour's
    /// and it can no longer be dragged back.
    #[test]
    fn an_empty_row_squeezed_by_its_grip_keeps_one_line() {
        let document = document::Document::new();
        let mut table = Table::new(document::types::Vector3::ZERO, 2, 1);
        table.columns[0].width = 20.0;
        for row in &mut table.rows {
            row.height = 10.0;
        }
        table.set_cell_text(0, 0, "x");
        let (origin, _, down) = grip_frame(&table);
        apply_cell_grip(
            &mut table,
            (1, 0, 1, 0),
            CELL_GRIP_BOTTOM,
            origin + down * 10.0,
        );
        assert!(table.rows[1].height < 1e-3, "the drag squeezes the row");
        settle_table(&mut table, &document);
        let mut one_line = Table::new(document::types::Vector3::ZERO, 1, 1);
        one_line.columns[0].width = 20.0;
        one_line.rows[0].height = 1e-6;
        one_line.set_cell_text(0, 0, "x");
        settle_table(&mut one_line, &document);
        let need = one_line.rows[0].height;
        assert!(need > 0.1, "a line of text needs {need}");
        assert!(
            (table.rows[1].height - need).abs() < 1e-9,
            "the empty row is {} high, a line needs {need}",
            table.rows[1].height
        );
    }

    /// A file keeps where each cell's text sat when it was saved. That
    /// placement holds only while the table is as the file left it: once
    /// the table is edited (its picture block dropped), the cell's
    /// alignment places the content again.
    #[test]
    fn a_files_stored_cell_placement_is_dropped_once_the_table_is_edited() {
        use document::types::{Handle, Vector3};
        let document = document::Document::new();
        let mut table = Table::new(Vector3::ZERO, 2, 2);
        table.set_cell_text(1, 1, "x");
        let at = Vector3::new(1.0, -0.5, 0.0);
        table.cell_mut(1, 1).unwrap().contents[0].geometry =
            Some(document::entities::table::CellContentGeometry {
                distance_to_top_left: at,
                distance_to_center: at,
                width: 0.2,
                height: 0.2,
                outer_width: 0.2,
                outer_height: 0.2,
                flags: 0,
            });
        table.block_record_handle = Some(Handle::new(0x2A));
        let placed = |t: &Table| {
            let cell = t.cell(1, 1).unwrap();
            resolved_content_geometry(&document, t, 1, 1, cell, 0).is_some()
        };
        assert!(placed(&table), "as opened: the file's placement");
        let style = table
            .cell_mut(1, 1)
            .unwrap()
            .style
            .get_or_insert_with(Default::default);
        style.alignment = 1;
        style
            .property_flags
            .insert(document::entities::table::CellStylePropertyFlags::ALIGNMENT);
        table.block_record_handle = None;
        assert!(
            !placed(&table),
            "after an edit the cell's alignment places the text"
        );
    }

    #[test]
    fn table_grips_say_what_they_change() {
        let table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 3, 3);
        let label = |id: usize| table.grip_menu(id)[0].label;
        assert_eq!(label(0), "Move table");
        assert_eq!(label(4), "Break table");
        assert_eq!(label(101), "Column width");
        assert_eq!(label(CELL_GRIP_BOTTOM), "Row height");
        assert_eq!(label(CELL_GRIP_FILL), "Autofill cells");
        for id in table.grips().iter().map(|grip| grip.id) {
            assert_ne!(label(id), "Stretch", "grip {id}");
        }
    }

    fn grip_at(table: &Table, id: usize) -> glam::DVec3 {
        table
            .grips()
            .into_iter()
            .find(|grip| grip.id == id)
            .expect("grip")
            .world
    }

    /// The bottom-middle arrow breaks the table where it is left, then sits
    /// on the first piece's bottom; left below the table it joins it again.
    #[test]
    fn break_grip_sits_on_the_first_piece_and_joins_below_the_table() {
        use document::entities::table::BreakOptionFlags;
        let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 8, 2);
        let total = table.total_height();
        let (origin, _, down) = grip_frame(&table);
        let depth = |p: glam::DVec3| (p - origin).dot(down);
        assert!((depth(grip_at(&table, 4)) - total).abs() < 1e-9);

        let row = table.rows[0].height;
        table.apply_grip(4, GripApply::Absolute(origin + down * (row * 2.4)));
        assert!(table
            .break_options
            .contains(BreakOptionFlags::ENABLE_BREAKS));
        for id in [2, 3, 4] {
            assert!(
                (depth(grip_at(&table, id)) - row * 2.0).abs() < 1e-9,
                "grip {id}"
            );
        }
        // dragging it again moves the break instead of doing nothing
        table.apply_grip(4, GripApply::Translate(down * row));
        assert!((depth(grip_at(&table, 4)) - row * 3.0).abs() < 1e-9);

        table.apply_grip(4, GripApply::Absolute(origin + down * (total + 1.0)));
        assert!(!table
            .break_options
            .contains(BreakOptionFlags::ENABLE_BREAKS));
        assert!((depth(grip_at(&table, 4)) - total).abs() < 1e-9);
    }

    /// The top and left grips of a picked cell move the edge it shares with
    /// the row above / the column to its left: dragging the third row's top
    /// edge up shrinks the second row by what the third gains, and the
    /// table keeps its height (and width for the left edge).
    #[test]
    fn a_cells_top_and_left_grips_move_the_edge_shared_with_its_neighbour() {
        let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 4, 3);
        for row in &mut table.rows {
            row.height = 10.0;
        }
        for column in &mut table.columns {
            column.width = 20.0;
        }
        let (origin, horizontal, down) = grip_frame(&table);
        let at = |x: f64, y: f64| origin + horizontal * x + down * y;
        let heights = |table: &Table| table.rows.iter().map(|row| row.height).collect::<Vec<_>>();
        let widths = |table: &Table| {
            table
                .columns
                .iter()
                .map(|column| column.width)
                .collect::<Vec<_>>()
        };

        // Third row's top edge (y = 20) dragged up by 4.
        apply_cell_grip(&mut table, (2, 1, 2, 1), CELL_GRIP_TOP, at(30.0, 16.0));
        assert_eq!(heights(&table), vec![10.0, 6.0, 14.0, 10.0]);
        // Second column's left edge (x = 20) dragged left by 5.
        apply_cell_grip(&mut table, (2, 1, 2, 1), CELL_GRIP_LEFT, at(15.0, 23.0));
        assert_eq!(widths(&table), vec![15.0, 25.0, 20.0]);
        // Dragged down past the cell's own bottom: the edge stops just short
        // of it, and the total height still holds.
        apply_cell_grip(&mut table, (2, 1, 2, 1), CELL_GRIP_TOP, at(30.0, 60.0));
        let h = heights(&table);
        assert!(h[2] > 0.0 && h[2] < 1.0e-3, "{h:?}");
        assert!((h.iter().sum::<f64>() - 40.0).abs() < 1.0e-9, "{h:?}");
        // The first row has no neighbour above: its top edge still narrows it.
        apply_cell_grip(&mut table, (0, 0, 0, 0), CELL_GRIP_TOP, at(10.0, 3.0));
        assert_eq!(table.rows[0].height, 7.0);
    }

    fn sample_table() -> Table {
        let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 2, 2);
        table.set_cell_text(0, 0, "10");
        table.set_cell_text(0, 1, "20");
        table.set_cell_text(1, 0, "30");
        table.set_cell_text(1, 1, "40");
        table
    }

    /// One clicked cell, as the viewport sets it: a one-cell range.
    fn pick_cell(row: usize, column: usize) {
        set_prop_cell_range(Some((row, column, row, column)));
        set_prop_current_cell(row * 2 + column);
    }

    /// The panel row `field` as debug text (any value kind).
    fn panel_value(table: &Table, field: &str) -> String {
        table
            .geometry_properties(&[])
            .iter()
            .flat_map(|section| section.props.iter())
            .find(|prop| prop.field == field)
            .map(|prop| format!("{:?}", prop.value))
            .unwrap_or_else(|| panic!("no panel row {field}"))
    }

    /// Cell size and margins are typed into the same input rows as the text
    /// height, not shown as read-only text.
    #[test]
    fn cell_size_and_margin_rows_are_editable_inputs() {
        let table = sample_table();
        pick_cell(1, 1);
        for field in [
            "tbl_cell_width",
            "tbl_cell_height",
            "tbl_cell_hmargin",
            "tbl_cell_vmargin",
            "tbl_cell_text_height",
        ] {
            assert!(
                panel_value(&table, field).starts_with("EditNumber"),
                "{field}: {}",
                panel_value(&table, field)
            );
        }
        set_prop_cell_range(None);
    }

    /// Several picked cells: a row whose values differ shows *VARIES*, one
    /// whose values agree keeps it; the first cell no longer stands for all.
    #[test]
    fn picked_cells_show_varies_where_they_differ() {
        let table = sample_table();
        set_prop_cell_range(Some((0, 0, 1, 1)));
        set_prop_current_cell(0);
        let contents = panel_value(&table, "tbl_cell_text");
        let width = panel_value(&table, "tbl_cell_width");
        set_prop_cell_range(None);
        assert!(
            contents.contains(crate::entities::common::VARIES_LABEL),
            "{contents}"
        );
        assert!(
            !width.contains(crate::entities::common::VARIES_LABEL),
            "{width}"
        );
        // A single cell still shows its own value.
        pick_cell(1, 1);
        assert!(panel_value(&table, "tbl_cell_text").contains("40"));
        set_prop_cell_range(None);
    }

    /// A height typed for a picked column of cells goes to each row, as the
    /// reference does; it used to scale the span to the typed total.
    #[test]
    fn picked_cells_height_sets_each_row() {
        let mut table = sample_table();
        for row in table.rows.iter_mut() {
            row.height = 4.5;
        }
        set_prop_cell_range(Some((0, 0, 1, 0)));
        set_prop_current_cell(0);
        table.apply_geom_prop("tbl_cell_height", "0.8");
        set_prop_cell_range(None);
        let heights: Vec<f64> = table.rows.iter().map(|row| row.height).collect();
        assert_eq!(heights, vec![0.8, 0.8]);
    }

    /// The panel's text height is the drawn one: a whole-text inline height
    /// or the content's own format outrank the style chain. Typing a height
    /// replaces both, so the typed value is what gets drawn.
    #[test]
    fn panel_text_height_is_the_drawn_height() {
        use document::entities::table::CellStylePropertyFlags as P;
        let mut table = sample_table();
        table.set_cell_text(0, 0, "{\\H2.5;Invertor}");
        pick_cell(0, 0);
        assert!(panel_value(&table, "tbl_cell_text_height").contains("2.5"));
        table.apply_geom_prop("tbl_cell_text_height", "0.3");
        assert_eq!(table.cell(0, 0).unwrap().text_value(), "Invertor");
        assert!(panel_value(&table, "tbl_cell_text_height").contains("0.3"));

        let content = &mut table.cell_mut(0, 1).unwrap().contents[0];
        content.format_property_flags |= P::TEXT_HEIGHT.bits() as i32;
        content.text_height = 1.25;
        pick_cell(0, 1);
        assert!(panel_value(&table, "tbl_cell_text_height").contains("1.25"));
        table.apply_geom_prop("tbl_cell_text_height", "0.4");
        assert_eq!(table.cell(0, 1).unwrap().contents[0].text_height, 0.4);
        set_prop_cell_range(None);
        set_prop_current_cell(0);
    }

    /// A text height set on the cell content (what the reference stores when
    /// the cell's Text height is edited) is drawn, so the panel with a
    /// drawing's row style shows it, not the row style's height.
    #[test]
    fn the_panel_with_a_row_style_shows_the_content_text_height() {
        use document::entities::table::CellStylePropertyFlags as P;
        let mut table = sample_table();
        {
            let content = &mut table.cell_mut(0, 0).unwrap().contents[0];
            content.text_height = 0.3;
            content.format_override_flags = P::TEXT_HEIGHT.bits() as i32;
        }
        let shown = |table: &Table, row: usize, column: usize| {
            panel_cell_text_height(
                table,
                &table.rows[row],
                column,
                table.cell(row, column).unwrap(),
                Some(0.110186),
            )
        };
        assert_eq!(shown(&table, 0, 0), 0.3);
        // A cell without an override still shows the row style's height.
        assert_eq!(shown(&table, 0, 1), 0.110186);
        // An inline factor scales the height the style gives; an absolute
        // inline height is the height.
        table.set_cell_text(0, 1, "\\H0.5x;abc");
        assert!((shown(&table, 0, 1) - 0.055093).abs() < 1e-9);
        table.set_cell_text(1, 1, "{\\H0.25;abc}");
        assert_eq!(shown(&table, 1, 1), 0.25);
    }

    #[test]
    fn whole_text_inline_height_only_reads_absolute_whole_text() {
        assert_eq!(whole_text_inline_height("\\H2;abc"), Some(2.0));
        assert_eq!(whole_text_inline_height("{\\H0.25;abc}"), Some(0.25));
        assert_eq!(whole_text_inline_height("\\H2x;abc"), None);
        assert_eq!(whole_text_inline_height("\\H2;a\\H3;b"), None);
        assert_eq!(whole_text_inline_height("abc"), None);
        assert_eq!(
            strip_whole_text_inline_height("{\\H2;abc}").as_deref(),
            Some("abc")
        );
        assert_eq!(
            strip_whole_text_inline_height("\\H2;abc").as_deref(),
            Some("abc")
        );
    }

    /// A colour picked in a cell's editor wraps the value as `{\C1;2}`; the
    /// data type check reads the value `2`, not the formatting codes.
    #[test]
    fn the_data_type_check_ignores_formatting_codes() {
        use document::entities::table::{CellStyle, CellStylePropertyFlags as P};
        let document = document::Document::new();
        let mut table = sample_table();
        let mut style = CellStyle::default();
        style.property_flags.insert(P::DATA_TYPE);
        style.value_data_type = 2;
        table.cell_mut(0, 0).unwrap().style = Some(style);
        assert!(typed_text_fits(&document, &table, 0, 0, "2"));
        assert!(typed_text_fits(&document, &table, 0, 0, "{\\C1;2}"));
        assert!(typed_text_fits(&document, &table, 0, 0, "\\H0.3;\\C3;4.5"));
        assert!(!typed_text_fits(&document, &table, 0, 0, "{\\C1;word}"));
        assert_eq!(strip_inline_format_codes("{\\C1;2}"), "2");
        assert_eq!(strip_inline_format_codes("a\\\\b\\{c"), "a\\b{c");
        // The value typed into a General cell is typed by its plain text.
        assert_eq!(entered_value_type("{\\C1;2}"), entered_value_type("2"));
    }

    /// A formula fits a cell of any data type: it is stored as a formula
    /// field, and the type is for the value it shows. One colour over the
    /// whole formula is the cell's text colour; a code inside the formula,
    /// or text that is not a formula, has to read as the type.
    #[test]
    fn a_formula_fits_a_cell_of_any_data_type() {
        use document::entities::table::{CellStyle, CellStylePropertyFlags as P};
        let document = document::Document::new();
        let mut table = sample_table();
        let mut style = CellStyle::default();
        style.property_flags.insert(P::DATA_TYPE);
        style.value_data_type = 2;
        table.cell_mut(0, 0).unwrap().style = Some(style);
        assert!(typed_text_fits(&document, &table, 0, 0, "=B1*2"));
        assert!(typed_text_fits(&document, &table, 0, 0, "=B1"));
        assert!(typed_text_fits(&document, &table, 0, 0, "{\\C1;=B1*2}"));
        assert!(!typed_text_fits(&document, &table, 0, 0, "=B1{\\C1;*2}"));
        assert!(!typed_text_fits(&document, &table, 0, 0, "=B1*"));
    }

    /// Delimiters located independently (`find('(')` forward, `rfind(')')`
    /// backward) must not produce a reversed slice: `=)(` used to build
    /// `&body[2..0]` — `slice index starts at 2 but ends at 0` — killing the
    /// render pass from a single pasted cell value.
    #[test]
    fn malformed_formula_is_ignored_instead_of_panicking() {
        let table = sample_table();
        for expression in ["=)(", "=a)b(c", "=)"] {
            assert_eq!(
                evaluate_table_formula(&table, expression),
                None,
                "{expression} should not evaluate"
            );
        }
    }

    /// Well-formed formulas keep evaluating across the whole file — the
    /// guard must only reject malformed delimiters.
    #[test]
    fn well_formed_formulas_still_evaluate() {
        let table = sample_table();
        assert_eq!(
            evaluate_table_formula(&table, "=SUM(A1:B2)"),
            Some("100".to_string())
        );
        assert_eq!(
            evaluate_table_formula(&table, "=AVERAGE(A1:B2)"),
            Some("25".to_string())
        );
        assert_eq!(
            evaluate_table_formula(&table, "=A1"),
            Some("10".to_string())
        );
        assert_eq!(evaluate_table_formula(&table, "not a formula"), None);
    }

    /// M048: a table formula is an expression, not just a lone aggregate.
    /// The reference accepts cell references, numbers, parentheses and the
    /// `+ - * / ^` operators (with `SUM`/`AVERAGE`/… callable inside them);
    /// this build only understood a single `SUM(A1:B2)`-shaped call, so
    /// `=A1*B1` or `=SUM(A1:B2)*2` showed their literal text in the cell.
    #[test]
    fn formula_arithmetic_combines_cells_numbers_and_aggregates() {
        let table = sample_table();
        for (expression, expected) in [
            ("=A1+B1", "30"),
            ("=A1*B1-A2", "170"),
            ("=(A1+B1)/2", "15"),
            ("=SUM(A1:B2)*2", "200"),
            ("=-A1", "-10"),
            ("=2^3", "8"),
            ("=A1+B1*2", "50"),
            ("=A1 * (B1 - A2)", "-100"),
        ] {
            assert_eq!(
                evaluate_table_formula(&table, expression),
                Some(expected.to_string()),
                "{expression}"
            );
        }
    }

    /// A table inside a block is drawn by `to_render`: a formula cell shows
    /// its result there too, not the formula as typed.
    #[test]
    fn a_table_drawn_inside_a_block_shows_a_formula_result() {
        let document = document::Document::new();
        let drawn = |third: &str| -> Vec<[u64; 3]> {
            let mut table = Table::new(document::types::Vector3::ZERO, 2, 2);
            table.set_cell_text(0, 0, "2");
            table.set_cell_text(0, 1, "3");
            table.set_cell_text(1, 0, third);
            match table.to_render(&document).map(|entity| entity.object) {
                Some(RenderObject::Lines(points)) => points
                    .iter()
                    .map(|p| [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()])
                    .collect(),
                _ => panic!("a table draws as lines"),
            }
        };
        assert_ne!(
            drawn("6"),
            drawn("7"),
            "the cell text is part of the drawing"
        );
        assert_eq!(drawn("=A1*B1"), drawn("6"));
    }

    /// The same expression reaches the rendered cell text: `content_display_value`
    /// is what the tessellator draws for the cell.
    #[test]
    fn formula_arithmetic_is_what_the_cell_draws() {
        let document = document::Document::new();
        let mut table = Table::new(document::types::Vector3::ZERO, 2, 2);
        table.set_cell_text(0, 0, "2");
        table.set_cell_text(0, 1, "3");
        table.set_cell_text(1, 0, "=A1*B1");
        let cell = table.cell(1, 0).unwrap();
        assert_eq!(
            content_display_value(&document, &table, &cell.contents[0]),
            "6"
        );
    }

    /// A cell range can name any `usize` — `A1:A18446744073709551615`
    /// parses to row ≈ 1.8e19. `cell()` returns None for out-of-bounds
    /// indices, but the range loop still *walked* every index on the
    /// render path. Clamping the walk to the table's own rows/columns
    /// must collect exactly the same values (each skipped cell would
    /// have been None) and stay instant; the elapsed guard keeps a
    /// future un-clamped loop from creeping back in.
    #[test]
    fn a_filled_formula_moves_its_cell_references_with_the_cell() {
        assert_eq!(
            shift_formula_references("=SUM(A5:C5)", 1, 0).as_deref(),
            Some("=SUM(A6:C6)")
        );
        assert_eq!(
            shift_formula_references("=a1*Z2+3.5e2-AVERAGE(B1:B3)", 2, 1).as_deref(),
            Some("=B3*AA4+3.5e2-AVERAGE(C3:C5)")
        );
        assert_eq!(
            shift_formula_references("=SUM(B2:B4)", -1, -1).as_deref(),
            Some("=SUM(A1:A3)")
        );
        assert_eq!(shift_formula_references("=A1+1", -1, 0), None);
        assert_eq!(shift_formula_references("=B1+1", 0, -2), None);
        assert_eq!(column_letters(0), "A");
        assert_eq!(column_letters(25), "Z");
        assert_eq!(column_letters(26), "AA");
        assert_eq!(column_letters(701), "ZZ");
        assert_eq!(column_letters(702), "AAA");
    }

    /// A row or column inserted or deleted moves the references of the
    /// table's formulas as a spreadsheet does: a reference follows its cell,
    /// a range follows the rows inside it, a deleted cell becomes #REF!.
    #[test]
    fn a_formula_keeps_its_cells_across_an_inserted_or_deleted_row_or_column() {
        use TableLineEdit::*;
        let remap = remap_formula_references;
        // D5 is row 4, column 3.
        let above = InsertRows { at: 4, count: 1 };
        assert_eq!(remap("=(D5*515)/1000", above), "=(D6*515)/1000");
        assert_eq!(
            remap("=(D5*515)/1000", InsertRows { at: 5, count: 2 }),
            "=(D5*515)/1000"
        );
        assert_eq!(remap("=D5+D3", InsertRows { at: 3, count: 2 }), "=D7+D3");
        assert_eq!(remap("=D5*2", DeleteRows { first: 4, last: 4 }), "=#REF!*2");
        assert_eq!(remap("=D5*2", DeleteRows { first: 1, last: 2 }), "=D3*2");
        // A range grows with a row inserted inside it, moves with one above
        // it and shrinks to the cells that are left.
        assert_eq!(
            remap("=SUM(A2:A5)", InsertRows { at: 2, count: 1 }),
            "=SUM(A2:A6)"
        );
        assert_eq!(
            remap("=SUM(A2:A5)", InsertRows { at: 1, count: 1 }),
            "=SUM(A3:A6)"
        );
        assert_eq!(
            remap("=SUM(A2:A5)", DeleteRows { first: 1, last: 2 }),
            "=SUM(A2:A3)"
        );
        assert_eq!(
            remap("=SUM(A2:A5)", DeleteRows { first: 0, last: 1 }),
            "=SUM(A1:A3)"
        );
        assert_eq!(
            remap("=SUM(A2:A5)", DeleteRows { first: 3, last: 5 }),
            "=SUM(A2:A3)"
        );
        assert_eq!(
            remap("=SUM(A2:A3)+1", DeleteRows { first: 1, last: 2 }),
            "=SUM(#REF!)+1"
        );
        // Columns.
        assert_eq!(remap("=B1+C1", InsertColumns { at: 1, count: 1 }), "=C1+D1");
        assert_eq!(
            remap("=B1+C1", DeleteColumns { first: 2, last: 2 }),
            "=B1+#REF!"
        );
        assert_eq!(
            remap("=AVERAGE(A1:C1)", DeleteColumns { first: 0, last: 0 }),
            "=AVERAGE(A1:B1)"
        );
        // A row edit leaves the columns alone, and function names stay.
        assert_eq!(
            remap("=ATAN2(A1,B1)", InsertColumns { at: 0, count: 1 }),
            "=ATAN2(B1,C1)"
        );
        assert_eq!(
            remap("=SUM(B1:B2)", InsertRows { at: 5, count: 1 }),
            "=SUM(B1:B2)"
        );
        // A field's code: only the expression moves, not its format.
        assert_eq!(
            remap_expression_code(r#"\AcExpr (D5*515/1000) \f "%lu2%pr2""#, above).as_deref(),
            Some(r#"\AcExpr (D6*515/1000) \f "%lu2%pr2""#)
        );
        assert_eq!(remap_expression_code(r"\AcVar Date", above), None);
        // A field nested in the formula stays a field; only the cell moves.
        assert_eq!(
            remap_expression_code(
                r"\AcExpr ((B5*%<\_FldIdx 0>%)/1000)",
                InsertColumns { at: 1, count: 1 }
            )
            .as_deref(),
            Some(r"\AcExpr ((C5*%<\_FldIdx 0>%)/1000)")
        );
        assert_eq!(
            remap(
                r"=(B5*%<\AcVar CustomDP.P_W1>%)/1000",
                InsertColumns { at: 1, count: 1 }
            ),
            r"=(C5*%<\AcVar CustomDP.P_W1>%)/1000"
        );
    }

    #[test]
    fn formula_range_evaluation_is_bounded_by_the_table() {
        let table = sample_table();
        let start = std::time::Instant::now();
        assert_eq!(
            evaluate_table_formula(&table, "=SUM(A1:A18446744073709551615)"),
            Some("40".to_string()),
            "A1:A… is column A only: 10 + 30"
        );
        assert_eq!(
            evaluate_table_formula(&table, "=COUNT(A1:A1000000000)"),
            Some("2".to_string()),
            "column A holds two numeric cells"
        );
        assert_eq!(
            evaluate_table_formula(&table, "=SUM(A1:Z999999999)"),
            Some("100".to_string())
        );
        assert_eq!(
            evaluate_table_formula(&table, "=AVERAGE(A1:ZZ18446744073709551615)"),
            Some("25".to_string())
        );
        let elapsed = start.elapsed();
        assert!(
            elapsed < std::time::Duration::from_secs(5),
            "formula evaluation took {elapsed:?} — the range walk is unbounded again"
        );
    }

    /// A column count driven to `MAX_TYPED_MAGNITUDE` (1e15) grows one
    /// column per loop iteration until the allocator fails: the magnitude
    /// check bounds geometry, not iteration counts. Bound the cell grid
    /// instead — column growth is limited by the rows already present.
    #[test]
    fn tbl_column_count_stays_within_budget() {
        let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 1, 1);
        let cap = MAX_TABLE_CELLS / table.rows.len().max(1);
        table.apply_geom_prop("tbl_cols", &(cap + 10).to_string());
        assert!(
            table.columns.len() <= cap,
            "tbl_cols grew to {} columns (budget {} cells over {} rows)",
            table.columns.len(),
            MAX_TABLE_CELLS,
            table.rows.len()
        );
        table.apply_geom_prop("tbl_cols", "1000000000000000");
        assert!(
            table.columns.len() <= cap,
            "tbl_cols grew to {} columns from a hostile value",
            table.columns.len()
        );
    }

    /// Same budget applied to row growth: with 10 columns the table may
    /// hold `MAX_TABLE_CELLS / 10` rows, never the requested 1e15.
    #[test]
    fn tbl_row_count_stays_within_budget() {
        let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 1, 1);
        table.apply_geom_prop("tbl_cols", "10");
        let cap = MAX_TABLE_CELLS / table.columns.len().max(1);
        table.apply_geom_prop("tbl_rows", &(cap + 10).to_string());
        assert!(
            table.rows.len() <= cap,
            "tbl_rows grew to {} rows (budget {} cells over {} columns)",
            table.rows.len(),
            MAX_TABLE_CELLS,
            table.columns.len()
        );
        table.apply_geom_prop("tbl_rows", "1000000000000000");
        assert!(
            table.rows.len() <= cap,
            "tbl_rows grew to {} rows from a hostile value",
            table.rows.len()
        );
    }
}

/// Border edits on one cell: each of its four borders starts from the border
/// it draws with now (cell, row, column or table style), takes the change and
/// becomes the cell's own override for that edge.
pub trait TableCellBordersExt {
    fn edit_cell_borders(
        &mut self,
        row: usize,
        column: usize,
        edit: impl Fn(
            &mut document::entities::table::CellBorder,
        ) -> document::entities::table::BorderPropertyFlags,
    ) {
        use document::entities::table::CellEdgeFlags as E;
        self.edit_cell_borders_on(row, column, E::TOP | E::RIGHT | E::BOTTOM | E::LEFT, edit);
    }

    /// The same on the cell's `edges` only.
    fn edit_cell_borders_on(
        &mut self,
        row: usize,
        column: usize,
        edges: document::entities::table::CellEdgeFlags,
        edit: impl Fn(
            &mut document::entities::table::CellBorder,
        ) -> document::entities::table::BorderPropertyFlags,
    );
}

impl TableCellBordersExt for Table {
    fn edit_cell_borders_on(
        &mut self,
        row: usize,
        column: usize,
        wanted: document::entities::table::CellEdgeFlags,
        edit: impl Fn(
            &mut document::entities::table::CellBorder,
        ) -> document::entities::table::BorderPropertyFlags,
    ) {
        use document::entities::table::{CellBorder, CellEdgeFlags, CellStyle};
        let edges = [
            CellEdgeFlags::TOP,
            CellEdgeFlags::RIGHT,
            CellEdgeFlags::BOTTOM,
            CellEdgeFlags::LEFT,
        ];
        let pick = |style: &CellStyle, edge: CellEdgeFlags| -> CellBorder {
            if edge == CellEdgeFlags::TOP {
                style.top_border.clone()
            } else if edge == CellEdgeFlags::RIGHT {
                style.right_border.clone()
            } else if edge == CellEdgeFlags::BOTTOM {
                style.bottom_border.clone()
            } else {
                style.left_border.clone()
            }
        };
        let current: Vec<CellBorder> = {
            let (Some(table_row), Some(cell)) = (self.rows.get(row), self.cell(row, column)) else {
                return;
            };
            edges
                .iter()
                .map(|edge| {
                    style_for_border(self, table_row, column, cell, *edge)
                        .map(|style| pick(style, *edge))
                        .unwrap_or_default()
                })
                .collect()
        };
        let Some(cell) = self.cell_mut(row, column) else {
            return;
        };
        use document::entities::table::CellStateFlags;
        if cell
            .state
            .intersects(CellStateFlags::FORMAT_LOCKED | CellStateFlags::FORMAT_READ_ONLY)
        {
            return;
        }
        let style = cell.style.get_or_insert_with(CellStyle::new);
        for (edge, mut border) in edges.into_iter().zip(current) {
            if !wanted.contains(edge) {
                continue;
            }
            let flag = edit(&mut border);
            border.override_flags.insert(flag);
            if edge == CellEdgeFlags::TOP {
                style.top_border = border;
            } else if edge == CellEdgeFlags::RIGHT {
                style.right_border = border;
            } else if edge == CellEdgeFlags::BOTTOM {
                style.bottom_border = border;
            } else {
                style.left_border = border;
            }
            style.applied_border_edges.insert(edge);
        }
    }
}

/// Grip ids of a picked cell range: its left, right, top and bottom edge
/// midpoints (column width / row height) and the fill diamond at the
/// bottom-right corner. Far above the column grips (`101 + column`).
pub const CELL_GRIP_LEFT: usize = 0x7fff_ff00;
pub const CELL_GRIP_RIGHT: usize = CELL_GRIP_LEFT + 1;
pub const CELL_GRIP_TOP: usize = CELL_GRIP_LEFT + 2;
pub const CELL_GRIP_BOTTOM: usize = CELL_GRIP_LEFT + 3;
pub const CELL_GRIP_FILL: usize = CELL_GRIP_LEFT + 4;

/// The picked range's edges along and down the table: (x0, x1, y0, y1).
fn cell_range_edges(table: &Table, range: (usize, usize, usize, usize)) -> (f64, f64, f64, f64) {
    let (r0, c0, r1, c1) = range;
    let x0: f64 = table.columns.iter().take(c0).map(|c| c.width).sum();
    let x1 = x0
        + table
            .columns
            .iter()
            .skip(c0)
            .take(c1 + 1 - c0)
            .map(|c| c.width)
            .sum::<f64>();
    let y0: f64 = table.rows.iter().take(r0).map(|r| r.height).sum();
    let y1 = y0
        + table
            .rows
            .iter()
            .skip(r0)
            .take(r1 + 1 - r0)
            .map(|r| r.height)
            .sum::<f64>();
    (x0, x1, y0, y1)
}

/// The grips a picked cell range shows.
pub fn cell_range_grips(table: &Table, range: (usize, usize, usize, usize)) -> Vec<GripDef> {
    if table.rows.is_empty() || table.columns.is_empty() {
        return Vec::new();
    }
    let range = widen_to_merged(table, range);
    let (origin, horizontal, down) = grip_frame(table);
    let (x0, x1, y0, y1) = cell_range_edges(table, range);
    let at = |x: f64, y: f64| origin + horizontal * x + down * y;
    let (xm, ym) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
    let mut fill = square_grip(CELL_GRIP_FILL, at(x1, y1));
    fill.shape = crate::entities::object::GripShape::Diamond;
    vec![
        square_grip(CELL_GRIP_LEFT, at(x0, ym)),
        square_grip(CELL_GRIP_RIGHT, at(x1, ym)),
        square_grip(CELL_GRIP_TOP, at(xm, y0)),
        square_grip(CELL_GRIP_BOTTOM, at(xm, y1)),
        fill,
    ]
}

/// How far a shared edge may move: neither side goes under `min`. Two sides
/// already too thin for that (a file can store them) keep the edge put
/// rather than give `clamp` a range it panics on.
fn shared_edge_shift(moved: f64, before: f64, after: f64, min: f64) -> f64 {
    let (lo, hi) = (min - before, after - min);
    if lo <= hi {
        moved.clamp(lo, hi)
    } else {
        0.0
    }
}

/// A cell grip moved to `point`: the right and bottom edge grips size the
/// column / row on their side of the range by how far the edge moves. The
/// left and top edge grips move the edge the range shares with the column /
/// row before it: one narrows by what the other gains, so the edge follows
/// the cursor and the table keeps its size. The first column / row has no
/// neighbour there and narrows as its edge moves in. The diamond fills the
/// cells it is dragged over from the picked ones.
pub fn apply_cell_grip(
    table: &mut Table,
    range: (usize, usize, usize, usize),
    grip_id: usize,
    point: glam::DVec3,
) {
    apply_cell_grip_with(table, range, grip_id, point, &FillFormulas::new());
}

/// The point a cell-range grip is dragged to: an absolute point as given, a
/// move from where the grip sits.
fn cell_grip_point(
    table: &Table,
    range: (usize, usize, usize, usize),
    grip_id: usize,
    apply: GripApply,
) -> Option<glam::DVec3> {
    match apply {
        GripApply::Absolute(point) => Some(point),
        GripApply::Translate(delta) => cell_range_grips(table, range)
            .into_iter()
            .find(|grip| grip.id == grip_id)
            .map(|grip| grip.world + delta),
    }
}

/// The formulas of a table's formula-field cells ("=SUM(A5:C5)"), by cell,
/// as a fill reads them from the cells it copies.
pub type FillFormulas = std::collections::HashMap<(usize, usize), String>;

/// A cell a fill copied from a field cell: (source, target).
pub type FillPair = ((usize, usize), (usize, usize));

/// The fill diamond dragged on a table in a drawing. Unlike the table on
/// its own, the drawing knows which cells hold a formula: a formula is
/// filled with its references moved along with the cell. Returns the cells
/// filled from a field cell, for `commit_fill_fields`.
pub fn apply_fill_grip(
    document: &mut document::Document,
    handle: document::Handle,
    apply: GripApply,
) -> Option<Vec<FillPair>> {
    let range = prop_cell_range()?;
    let document::EntityType::Table(table) = document.get_entity(handle)? else {
        return None;
    };
    let (r0, c0, r1, c1) = widen_to_merged(table, range);
    let mut formulas = FillFormulas::new();
    for row in r0..=r1 {
        for column in c0..=c1 {
            if let Some(formula) = cell_formula_text(document, table, row, column) {
                formulas.insert((row, column), formula);
            }
        }
    }
    let document::EntityType::Table(table) = document.get_entity_mut(handle)? else {
        return None;
    };
    let point = cell_grip_point(table, range, CELL_GRIP_FILL, apply)?;
    let pairs = apply_cell_grip_with(table, range, CELL_GRIP_FILL, point, &formulas);
    // The saved picture is drawn again from the cells.
    table.block_record_handle = None;
    Some(pairs)
}

/// Gives a filled cell's content the format of the content it was filled
/// from: text height, text style, colour, alignment, data type and number
/// format, as Properties reads them.
fn copy_content_format(
    from: &document::entities::table::CellContent,
    to: &mut document::entities::table::CellContent,
) {
    to.text_height = from.text_height;
    to.text_style_handle = from.text_style_handle;
    to.text_style_name = from.text_style_name.clone();
    to.color = from.color;
    to.alignment = from.alignment;
    to.format_override_flags = from.format_override_flags;
    to.format_property_flags = from.format_property_flags;
    to.format_value_data_type = from.format_value_data_type;
    to.format_value_unit_type = from.format_value_unit_type;
    to.value_format = from.value_format.clone();
}

/// After a filled cell became a field again (which gives it a new content),
/// it takes back the source content's format and value type, unless its
/// format is locked.
fn restore_filled_format(
    document: &mut document::Document,
    handle: document::Handle,
    (source_row, source_column): (usize, usize),
    (row, column): (usize, usize),
) {
    use document::entities::table::CellStateFlags;
    let Some(document::EntityType::Table(table)) = document.get_entity_mut(handle) else {
        return;
    };
    let Some(from) = table
        .cell(source_row, source_column)
        .and_then(|cell| cell.contents.first())
        .cloned()
    else {
        return;
    };
    let Some(target) = table.cell_mut(row, column) else {
        return;
    };
    if target
        .state
        .intersects(CellStateFlags::FORMAT_LOCKED | CellStateFlags::FORMAT_READ_ONLY)
    {
        return;
    }
    let Some(to) = target.contents.first_mut() else {
        return;
    };
    copy_content_format(&from, to);
    to.value.value_type = from.value.value_type;
    to.value.raw_type_code = from.value.raw_type_code;
    to.value.unit_type = from.value.unit_type;
    to.value.raw_unit_type_code = from.value.raw_unit_type_code;
    to.value.format = from.value.format.clone();
}

/// Makes the cells a committed fill copied from field cells fields again:
/// a formula ("=SUM(A6:C6)", already moved) becomes a formula field, as a
/// typed one does; any other field is copied as it is. Returns whether a
/// cell changed.
pub fn commit_fill_fields(
    document: &mut document::Document,
    handle: document::Handle,
    pairs: &[FillPair],
) -> bool {
    use document::objects::ObjectType;
    let mut changed = false;
    for &((source_row, source_column), (row, column)) in pairs {
        let Some(document::EntityType::Table(table)) = document.get_entity(handle) else {
            return changed;
        };
        let typed_formula = table
            .cell(row, column)
            .is_some_and(|cell| cell.text_value().trim_start().starts_with('='));
        if typed_formula {
            // A filled formula keeps the number format of the cell it came from.
            let format = cell_formula_format(document, table, source_row, source_column);
            changed |= typed_formula_to_field_with_format(
                document,
                handle,
                row,
                column,
                format.as_deref(),
            );
            continue;
        }
        let Some(container) = table
            .cell(source_row, source_column)
            .and_then(|cell| cell.contents.first())
            .and_then(|content| content.field_handle)
        else {
            continue;
        };
        // A formula holding a field of its own (`(B7*%<\AcVar CustomDP.X>%)/1000`)
        // is copied with its cell references moved.
        if let Some(code) = moved_nested_formula_code(
            document,
            table,
            container,
            (row as isize - source_row as isize, column as isize - source_column as isize),
        ) {
            let shown = crate::entities::field::evaluate(document, &code, &[], Some(handle))
                .unwrap_or_default();
            changed |= document
                .set_table_cell_field(
                    handle,
                    row,
                    column,
                    "%<\\_FldIdx 0>%",
                    vec![document::fields::NewField::new(code, shown)],
                )
                .is_some();
            continue;
        }
        let field = |handle| match document.objects.get(&handle) {
            Some(ObjectType::Field(field)) => Some(&**field),
            _ => None,
        };
        let Some(container) = field(container) else {
            continue;
        };
        if container.evaluator_id != "_text" {
            continue;
        }
        // One level of fields below the container is what a cell field is
        // made of; a deeper tree stays the text it shows.
        let children: Option<Vec<document::fields::NewField>> = container
            .child_fields
            .iter()
            .map(|&child| {
                let child = field(child)?;
                child.child_fields.is_empty().then(|| {
                    let mut copy = document::fields::NewField::new(
                        child.code.clone(),
                        child.value_string.clone(),
                    );
                    copy.evaluator = child.evaluator_id.clone();
                    copy.objects = child.referenced_objects.clone();
                    copy.value = child.value.clone();
                    copy.evaluation_option = child.evaluation_option;
                    copy
                })
            })
            .collect();
        let Some(children) = children else {
            continue;
        };
        let template = container.code.clone();
        changed |= document
            .set_table_cell_field(handle, row, column, &template, children)
            .is_some();
    }
    if changed {
        for &(source, target) in pairs {
            restore_filled_format(document, handle, source, target);
        }
    }
    changed
}

/// The code of a formula cell whose expression holds fields of its own
/// (`\AcExpr ((B7*%<\AcVar CustomDP.Name>%)/1000)`, the fields stored as
/// operands of the expression), written with them inline and every cell
/// reference outside the fields moved by `(rows, columns)`. `None` for any
/// other field, or when a reference would leave the table's top left.
fn moved_nested_formula_code(
    document: &document::Document,
    table: &Table,
    container: document::Handle,
    (rows, columns): (isize, isize),
) -> Option<String> {
    use document::objects::ObjectType;
    let _ = table;
    let field = |h| match document.objects.get(&h) {
        Some(ObjectType::Field(f)) => Some(&**f),
        _ => None,
    };
    let container = field(container)?;
    if container.evaluator_id != "_text" || container.code.trim() != "%<\\_FldIdx 0>%" {
        return None;
    }
    let [child] = container.child_fields.as_slice() else {
        return None;
    };
    let expression = field(*child)?;
    if expression.child_fields.is_empty() {
        return None;
    }
    // The operands go back inline where the expression names them.
    let mut inline = String::new();
    let mut rest = expression.code.as_str();
    while let Some(start) = rest.find("%<") {
        inline.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after.find(">%")?;
        let inner = after[..end].trim();
        match inner.strip_prefix("\\_FldIdx ") {
            Some(index) => {
                let operand = field(*expression.child_fields.get(index.trim().parse::<usize>().ok()?)?)?;
                if !operand.child_fields.is_empty() {
                    return None;
                }
                inline.push_str(&format!("%<{}>%", operand.code.trim()));
            }
            None => inline.push_str(&rest[start..start + 2 + end + 2]),
        }
        rest = &after[end + 2..];
    }
    inline.push_str(rest);
    let (body, tail) = split_expression_code(&inline)?;
    if !(tail.is_empty() || tail.starts_with("\\f")) {
        return None;
    }
    // Move the references between the fields, leave the fields alone.
    let mut moved = String::new();
    let mut rest = body;
    while let Some(start) = rest.find("%<") {
        let after = &rest[start + 2..];
        let end = after.find(">%")?;
        moved.push_str(&shift_formula_references(&format!("={}", &rest[..start]), rows, columns)?[1..]);
        moved.push_str(&rest[start..start + 2 + end + 2]);
        rest = &after[end + 2..];
    }
    moved.push_str(&shift_formula_references(&format!("={rest}"), rows, columns)?[1..]);
    Some(if tail.is_empty() {
        format!("\\AcExpr ({moved})")
    } else {
        format!("\\AcExpr ({moved}) {tail}")
    })
}

/// A formula filled `rows` down and `columns` right: each cell reference
/// ("A5", not a function name such as "SUM") moves with the cell, as a
/// spreadsheet's fill does. `None` when a reference would move above the
/// first row or left of the first column.
pub fn shift_formula_references(
    formula: &str,
    rows: isize,
    columns: isize,
) -> Option<String> {
    let chars: Vec<char> = formula.chars().collect();
    let mut out = String::with_capacity(formula.len());
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        let word_start = index == 0 || {
            let before = chars[index - 1];
            !(before.is_ascii_alphanumeric() || before == '_' || before == '.')
        };
        if !(word_start && ch.is_ascii_alphabetic()) {
            out.push(ch);
            index += 1;
            continue;
        }
        let mut end = index;
        while end < chars.len() && chars[end].is_ascii_alphanumeric() {
            end += 1;
        }
        let word: String = chars[index..end].iter().collect();
        let letters = word.chars().take_while(char::is_ascii_alphabetic).count();
        let is_reference = letters <= 3
            && letters < word.len()
            && word[letters..].chars().all(|ch| ch.is_ascii_digit());
        match is_reference.then(|| table_cell_reference(&word)).flatten() {
            Some((row, column)) => {
                let row = row.checked_add_signed(rows)?;
                let column = column.checked_add_signed(columns)?;
                out.push_str(&column_letters(column));
                out.push_str(&(row + 1).to_string());
            }
            None => out.push_str(&word),
        }
        index = end;
    }
    Some(out)
}

/// A column's letters: 0 is "A", 25 "Z", 26 "AA".
fn column_letters(mut column: usize) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push((b'A' + (column % 26) as u8) as char);
        if column < 26 {
            break;
        }
        column = column / 26 - 1;
    }
    letters.iter().rev().collect()
}

/// A row or column insert or delete, as the references in a table's
/// formulas see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableLineEdit {
    InsertRows { at: usize, count: usize },
    DeleteRows { first: usize, last: usize },
    InsertColumns { at: usize, count: usize },
    DeleteColumns { first: usize, last: usize },
}

impl TableLineEdit {
    fn is_rows(self) -> bool {
        matches!(self, Self::InsertRows { .. } | Self::DeleteRows { .. })
    }

    /// Where row or column `index` (whichever the edit is about) is after
    /// the edit: `None` when it was deleted.
    fn map(self, index: usize) -> Option<usize> {
        match self {
            Self::InsertRows { at, count } | Self::InsertColumns { at, count } => {
                Some(if index >= at { index + count } else { index })
            }
            Self::DeleteRows { first, last } | Self::DeleteColumns { first, last } => {
                if index < first {
                    Some(index)
                } else if index <= last {
                    None
                } else {
                    Some(index - (last - first + 1))
                }
            }
        }
    }

    /// The span `lo..=hi` of a range after the edit: deleted rows or columns
    /// drop out of it, and `None` when all of them were deleted.
    fn map_span(self, lo: usize, hi: usize) -> Option<(usize, usize)> {
        match self {
            Self::DeleteRows { first, last } | Self::DeleteColumns { first, last } => {
                let gone = last - first + 1;
                let start = if lo < first {
                    lo
                } else if lo <= last {
                    first
                } else {
                    lo - gone
                };
                if hi < first {
                    Some((start, hi))
                } else if hi > last {
                    Some((start, hi - gone))
                } else if lo < first {
                    Some((start, first - 1))
                } else {
                    None
                }
            }
            _ => Some((self.map(lo)?, self.map(hi)?)),
        }
    }
}

/// A formula after a row or column insert or delete, as a spreadsheet keeps
/// it: each cell reference follows its cell, a range grows or shrinks with
/// the rows or columns inside it, and a reference to a deleted cell (a
/// range all of whose cells were deleted) becomes `#REF!`.
pub fn remap_formula_references(formula: &str, edit: TableLineEdit) -> String {
    let chars: Vec<char> = formula.chars().collect();
    // A cell reference starting at `start`: where it ends and its cell.
    let reference_at = |start: usize| -> Option<(usize, (usize, usize))> {
        if !chars.get(start)?.is_ascii_alphabetic() {
            return None;
        }
        if start > 0 {
            let before = chars[start - 1];
            if before.is_ascii_alphanumeric() || before == '_' || before == '.' {
                return None;
            }
        }
        let mut end = start;
        while end < chars.len() && chars[end].is_ascii_alphanumeric() {
            end += 1;
        }
        let word: String = chars[start..end].iter().collect();
        let letters = word.chars().take_while(char::is_ascii_alphabetic).count();
        let is_reference = letters <= 3
            && letters < word.len()
            && word[letters..].chars().all(|ch| ch.is_ascii_digit())
            // a function name such as LOG10( is not a cell
            && chars.get(end) != Some(&'(');
        is_reference
            .then(|| table_cell_reference(&word))
            .flatten()
            .map(|cell| (end, cell))
    };
    let cell_text =
        |(row, column): (usize, usize)| format!("{}{}", column_letters(column), row + 1);
    let mut out = String::with_capacity(formula.len());
    let mut index = 0;
    while index < chars.len() {
        let Some((end, first)) = reference_at(index) else {
            // A word that is no reference is copied whole, so that its tail
            // ("SUM2X") is not read as one.
            let mut next = index + 1;
            if chars[index].is_ascii_alphanumeric() || chars[index] == '_' {
                while next < chars.len()
                    && (chars[next].is_ascii_alphanumeric() || chars[next] == '_')
                {
                    next += 1;
                }
            }
            out.extend(&chars[index..next]);
            index = next;
            continue;
        };
        let range = (chars.get(end) == Some(&':'))
            .then(|| reference_at(end + 1))
            .flatten();
        match range {
            Some((range_end, last)) => {
                let (rows, columns) = (
                    (first.0.min(last.0), first.0.max(last.0)),
                    (first.1.min(last.1), first.1.max(last.1)),
                );
                let moved = if edit.is_rows() {
                    edit.map_span(rows.0, rows.1).map(|rows| (rows, columns))
                } else {
                    edit.map_span(columns.0, columns.1)
                        .map(|columns| (rows, columns))
                };
                match moved {
                    Some((rows, columns)) => {
                        out.push_str(&cell_text((rows.0, columns.0)));
                        out.push(':');
                        out.push_str(&cell_text((rows.1, columns.1)));
                    }
                    None => out.push_str("#REF!"),
                }
                index = range_end;
            }
            None => {
                let (row, column) = first;
                let moved = if edit.is_rows() {
                    edit.map(row).map(|row| (row, column))
                } else {
                    edit.map(column).map(|column| (row, column))
                };
                match moved {
                    Some(cell) => out.push_str(&cell_text(cell)),
                    None => out.push_str("#REF!"),
                }
                index = end;
            }
        }
    }
    out
}

/// A formula field's code (`\AcExpr (D5*515/1000)`, possibly followed by a
/// format) with the references of its expression remapped; `None` when the
/// code holds no expression.
fn remap_expression_code(code: &str, edit: TableLineEdit) -> Option<String> {
    let start = code.find("\\AcExpr")? + "\\AcExpr".len();
    let open = start + code[start..].find('(')?;
    let mut depth = 0usize;
    let mut close = None;
    for (offset, ch) in code[open..].char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(open + offset);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close?;
    Some(format!(
        "{}{}{}",
        &code[..=open],
        remap_formula_references(&code[open + 1..close], edit),
        &code[close..]
    ))
}

/// After a row or column insert or delete made to table `table`: every
/// formula of the table (a formula field or a typed "=A1+B1") reads the same
/// cells it read before, and a formula that read a deleted cell reads
/// `#REF!`, as in a spreadsheet. Returns whether a formula changed.
pub fn remap_table_formulas(
    document: &mut document::Document,
    table: document::Handle,
    edit: TableLineEdit,
) -> bool {
    use document::objects::ObjectType;
    let Some(document::EntityType::Table(source)) = document.get_entity(table) else {
        return false;
    };
    let containers: std::collections::HashSet<document::Handle> = source
        .rows
        .iter()
        .flat_map(|row| &row.cells)
        .flat_map(|cell| &cell.contents)
        .filter_map(|content| content.field_handle)
        .collect();
    let expressions: Vec<(document::Handle, String)> = document
        .fields
        .values()
        .filter(|field| {
            field.evaluator == "AcExpr"
                && (containers.contains(&field.owner) || containers.contains(&field.handle))
        })
        .filter_map(|field| {
            let code = remap_expression_code(&field.code, edit)?;
            (code != field.code).then(|| (field.handle, code))
        })
        .collect();
    let mut changed = !expressions.is_empty();
    // The field is in both stores: the one fields are evaluated from and the
    // object that is saved.
    for (handle, code) in expressions {
        if let Some(field) = document.fields.get_mut(&handle) {
            field.code = code.clone();
        }
        if let Some(ObjectType::Field(field)) = document.objects.get_mut(&handle) {
            field.code = code;
        }
    }
    if let Some(document::EntityType::Table(target)) = document.get_entity_mut(table) {
        for content in target
            .rows
            .iter_mut()
            .flat_map(|row| &mut row.cells)
            .flat_map(|cell| &mut cell.contents)
            .filter(|content| content.field_handle.is_none())
        {
            let raw = format_cell_value(&content.value);
            if !raw.trim_start().starts_with('=') {
                continue;
            }
            let moved = remap_formula_references(&raw, edit);
            if moved != raw {
                content.value.text = moved.clone();
                content.value.formatted_value = moved;
                changed = true;
            }
        }
    }
    changed
}

fn apply_cell_grip_with(
    table: &mut Table,
    range: (usize, usize, usize, usize),
    grip_id: usize,
    point: glam::DVec3,
    formulas: &FillFormulas,
) -> Vec<FillPair> {
    const MIN: f64 = 1.0e-6;
    let mut pairs = Vec::new();
    if table.rows.is_empty() || table.columns.is_empty() {
        return pairs;
    }
    let range = widen_to_merged(table, range);
    let (r0, c0, r1, c1) = range;
    let (origin, horizontal, down) = grip_frame(table);
    let (x0, x1, y0, y1) = cell_range_edges(table, range);
    let along = (point - origin).dot(horizontal);
    let below = (point - origin).dot(down);
    match grip_id {
        CELL_GRIP_RIGHT => {
            let before = x1 - table.columns[c1].width;
            table.columns[c1].width = (along - before).max(MIN);
        }
        CELL_GRIP_BOTTOM => {
            let before = y1 - table.rows[r1].height;
            table.rows[r1].height = (below - before).max(MIN);
        }
        CELL_GRIP_LEFT => {
            let moved = along - x0;
            if c0 > 0 {
                let before = table.columns[c0 - 1].width;
                let after = table.columns[c0].width;
                let moved = shared_edge_shift(moved, before, after, MIN);
                table.columns[c0 - 1].width = before + moved;
                table.columns[c0].width = after - moved;
            } else {
                table.columns[c0].width = (table.columns[c0].width - moved).max(MIN);
            }
        }
        CELL_GRIP_TOP => {
            let moved = below - y0;
            if r0 > 0 {
                let before = table.rows[r0 - 1].height;
                let after = table.rows[r0].height;
                let moved = shared_edge_shift(moved, before, after, MIN);
                table.rows[r0 - 1].height = before + moved;
                table.rows[r0].height = after - moved;
            } else {
                table.rows[r0].height = (table.rows[r0].height - moved).max(MIN);
            }
        }
        CELL_GRIP_FILL => {
            let (to_row, to_column) = fill_cell_at(table, below, along);
            // The fill runs the way the cursor left the range farthest: down,
            // up, right or left; up and left continue a series backwards.
            let down_rows = to_row.saturating_sub(r1);
            let up_rows = r0.saturating_sub(to_row);
            let right_columns = to_column.saturating_sub(c1);
            let left_columns = c0.saturating_sub(to_column);
            let reach = down_rows.max(up_rows).max(right_columns).max(left_columns);
            if reach == 0 {
                return pairs;
            }
            if down_rows == reach || up_rows == reach {
                for column in c0..=c1 {
                    let (sources, targets): (Vec<_>, Vec<_>) = if down_rows == reach {
                        ((r0..=r1).collect(), (r1 + 1..=to_row).collect())
                    } else {
                        ((r0..=r1).rev().collect(), (to_row..r0).rev().collect())
                    };
                    let at = |rows: Vec<usize>| {
                        rows.into_iter()
                            .map(|row| (row, column))
                            .collect::<Vec<_>>()
                    };
                    fill_series(table, &at(sources), &at(targets), formulas, &mut pairs);
                }
            } else {
                for row in r0..=r1 {
                    let (sources, targets): (Vec<_>, Vec<_>) = if right_columns == reach {
                        ((c0..=c1).collect(), (c1 + 1..=to_column).collect())
                    } else {
                        ((c0..=c1).rev().collect(), (to_column..c0).rev().collect())
                    };
                    let at = |columns: Vec<usize>| {
                        columns
                            .into_iter()
                            .map(|column| (row, column))
                            .collect::<Vec<_>>()
                    };
                    fill_series(table, &at(sources), &at(targets), formulas, &mut pairs);
                }
            }
        }
        _ => {}
    }
    pairs
}

/// The cell under a point `below` / `along` the table's first cell corner.
fn fill_cell_at(table: &Table, below: f64, along: f64) -> (usize, usize) {
    let index_at = |sizes: &mut dyn Iterator<Item = f64>, at: f64, last: usize| {
        let mut edge = 0.0;
        for (index, size) in sizes.enumerate() {
            edge += size;
            if at < edge {
                return index;
            }
        }
        last
    };
    (
        index_at(
            &mut table.rows.iter().map(|r| r.height),
            below.max(0.0),
            table.rows.len() - 1,
        ),
        index_at(
            &mut table.columns.iter().map(|c| c.width),
            along.max(0.0),
            table.columns.len() - 1,
        ),
    )
}

/// The picked range and the cells a fill dragged to `point` reaches:
/// shown while dragging the fill diamond.
pub fn fill_span(
    table: &Table,
    range: (usize, usize, usize, usize),
    point: glam::DVec3,
) -> (usize, usize, usize, usize) {
    if table.rows.is_empty() || table.columns.is_empty() {
        return range;
    }
    let (r0, c0, r1, c1) = widen_to_merged(table, range);
    let (origin, horizontal, down) = grip_frame(table);
    let (to_row, to_column) = fill_cell_at(
        table,
        (point - origin).dot(down),
        (point - origin).dot(horizontal),
    );
    let reach = [
        to_row.saturating_sub(r1),
        r0.saturating_sub(to_row),
        to_column.saturating_sub(c1),
        c0.saturating_sub(to_column),
    ];
    let most = reach.iter().copied().max().unwrap_or(0);
    match reach.iter().position(|&r| r == most && most > 0) {
        Some(0) => (r0, c0, to_row, c1),
        Some(1) => (to_row, c0, r1, c1),
        Some(2) => (r0, c0, r1, to_column),
        Some(3) => (r0, to_column, r1, c1),
        _ => (r0, c0, r1, c1),
    }
}

/// Fills `targets` from `sources`: numbers continue their series (a single
/// number counts up by one), texts that differ only in one number that goes
/// up or down evenly continue it, a formula is copied with its references
/// moved by the distance between the source and the target cell, anything
/// else repeats. The source cell formatting goes along; locked targets keep
/// their content. Each target filled from a field cell goes into `pairs`.
fn fill_series(
    table: &mut Table,
    sources: &[(usize, usize)],
    targets: &[(usize, usize)],
    formulas: &FillFormulas,
    pairs: &mut Vec<FillPair>,
) {
    use document::entities::table::CellStateFlags;
    let (origins, cells): (
        Vec<(usize, usize)>,
        Vec<document::entities::table::TableCell>,
    ) = sources
        .iter()
        .filter_map(|&(row, column)| Some(((row, column), table.cell(row, column).cloned()?)))
        .unzip();
    if cells.is_empty() {
        return;
    }
    let has_field = |cell: &document::entities::table::TableCell| {
        cell.contents
            .iter()
            .any(|content| content.field_handle.is_some())
    };
    let any_formula = origins.iter().any(|origin| formulas.contains_key(origin));
    let numbers: Option<Vec<f64>> = cells
        .iter()
        .map(|cell| {
            if any_formula || has_field(cell) {
                return None;
            }
            let value = &cell.contents.first()?.value;
            matches!(
                value.value_type,
                document::entities::table::CellValueType::Long
                    | document::entities::table::CellValueType::Double
            )
            .then(|| cell.text_value().trim().parse::<f64>().ok())
            .flatten()
        })
        .collect();
    let step = match numbers.as_deref() {
        Some([.., a, b]) => Some(b - a),
        Some([_]) => Some(1.0),
        _ => None,
    };
    let decimals = cells
        .iter()
        .map(|cell| {
            let text = cell.text_value();
            text.trim()
                .split_once('.')
                .map_or(0, |(_, fraction)| fraction.len())
        })
        .max()
        .unwrap_or(0);
    let numbered = if numbers.is_none() && !any_formula && !cells.iter().any(has_field) {
        let texts: Vec<&str> = cells.iter().map(|cell| cell.text_value()).collect();
        numbered_text::NumberedText::read(&texts)
    } else {
        None
    };
    for (index, &(row, column)) in targets.iter().enumerate() {
        let source = &cells[index % cells.len()];
        let origin = origins[index % cells.len()];
        let text = match (&numbers, step, formulas.get(&origin)) {
            (_, _, Some(formula)) => {
                let rows = row as isize - origin.0 as isize;
                let columns = column as isize - origin.1 as isize;
                let Some(moved) = shift_formula_references(formula, rows, columns) else {
                    continue;
                };
                moved
            }
            (Some(values), Some(step), None) => {
                let value = values[values.len() - 1] + step * (index as f64 + 1.0);
                format!("{value:.decimals$}")
            }
            _ => numbered
                .as_ref()
                .and_then(|series| series.text(index + 1))
                .unwrap_or_else(|| source.text_value().to_string()),
        };
        let Some(target) = table.cell_mut(row, column) else {
            continue;
        };
        if target
            .state
            .intersects(CellStateFlags::CONTENT_LOCKED | CellStateFlags::CONTENT_READ_ONLY)
        {
            continue;
        }
        let format_locked = target
            .state
            .intersects(CellStateFlags::FORMAT_LOCKED | CellStateFlags::FORMAT_READ_ONLY);
        if !format_locked {
            target.style = source.style.clone();
        }
        target.set_text(&text);
        // The content's own format (text height, text style, colour,
        // alignment, number format) goes along with the cell style.
        if let (false, Some(from), Some(to)) = (
            format_locked,
            source.contents.first(),
            target.contents.first_mut(),
        ) {
            copy_content_format(from, to);
        }
        if has_field(source) {
            pairs.push((origin, (row, column)));
        }
    }
}

/// The data type a cell's value reads as, as the Cell Data Format window
/// lists it (0 Angle, 1 Currency, 2 Date, 3 Decimal Number, 4 General,
/// 5 Percentage, 6 Point, 7 Text, 8 Whole Number), and its picture; `None`
/// when no style of the cell sets a data type.
pub fn cell_data_kind(table: &Table, row: usize, column: usize) -> Option<(usize, String)> {
    let table_row = table.rows.get(row)?;
    let cell = table_row.cells.get(column)?;
    let kind_of = |data_type: i32, unit_type: i32| {
        FORMAT_KINDS
            .iter()
            .position(|name| *name == cell_data_category(data_type, unit_type))
    };
    let (data_type, unit_type) = cell_value_type(table_row, column, table, cell)?;
    Some((
        kind_of(data_type, unit_type)?,
        cell_value_picture(table_row, column, table, cell),
    ))
}

/// Where a cell's content sits in the cell (1 top left … 9 bottom right):
/// the content's own alignment when its format sets one (a file stores
/// an unflagged default there), else the cell, column, row or table style
/// that sets it, else the row's cell style, else middle center.
pub fn cell_content_alignment(
    table: &Table,
    row: &document::entities::table::TableRow,
    column: usize,
    cell: &document::entities::table::TableCell,
    content: Option<&document::entities::table::CellContent>,
    row_style: Option<i32>,
) -> i32 {
    use document::entities::table::CellStylePropertyFlags as P;
    content
        .filter(|content| content.alignment != 0 && content.sets(P::ALIGNMENT))
        .map(|content| content.alignment)
        .or_else(|| {
            style_for_property(table, row, column, cell, P::ALIGNMENT)
                .map(|style| style.alignment)
                .filter(|alignment| *alignment != 0)
        })
        .or(row_style)
        .unwrap_or(5)
}

/// The data type and unit a cell's value is kept as: its content's own
/// format first (other drawings keep them there, and it is the cell's
/// most specific setting), else the cell, column, row or table style that
/// sets them.
pub fn cell_value_type(
    row: &document::entities::table::TableRow,
    column: usize,
    table: &Table,
    cell: &document::entities::table::TableCell,
) -> Option<(i32, i32)> {
    use document::entities::table::CellStylePropertyFlags as P;
    match cell
        .contents
        .first()
        .filter(|content| content.sets(P::DATA_TYPE))
    {
        Some(content) => Some((
            content.format_value_data_type,
            content.format_value_unit_type,
        )),
        None => style_for_property(table, row, column, cell, P::DATA_TYPE)
            .map(|style| (style.value_data_type, style.value_unit_type)),
    }
}

/// The picture a cell's value is shown with, found as [`cell_value_type`]
/// finds the type; empty when nothing sets one.
pub fn cell_value_picture(
    row: &document::entities::table::TableRow,
    column: usize,
    table: &Table,
    cell: &document::entities::table::TableCell,
) -> String {
    use document::entities::table::CellStylePropertyFlags as P;
    match cell
        .contents
        .first()
        .filter(|content| content.sets(P::DATA_FORMAT))
    {
        Some(content) => content.value_format.clone(),
        None => style_for_property(table, row, column, cell, P::DATA_FORMAT)
            .map(|style| style.value_format.clone())
            .unwrap_or_default(),
    }
}

/// Before the cell's own style takes a data type or picture, the content
/// lets go of its own, which would otherwise still win.
pub fn release_content_format(
    cell: &mut document::entities::table::TableCell,
    property: document::entities::table::CellStylePropertyFlags,
) {
    let bits = property.bits() as i32;
    for content in &mut cell.contents {
        content.format_property_flags &= !bits;
        content.format_override_flags &= !bits;
    }
}

/// A typed date and its time, as a date cell reads it: `y-m-d` when the
/// first number has four digits, otherwise the day, month and year in the
/// order of the regional short date (so `11/2/2026` is 11 February where
/// the day comes first), any of `/` `.` `-` between them; an optional
/// `H:mm` or `H:mm:ss` after a space. The flag tells whether a time was
/// given.
fn parse_cell_date(text: &str, short_date: &str) -> Option<((i64, u32, u32, u32, u32, u32), bool)> {
    let mut words = text.split_whitespace();
    let date = words.next()?;
    let time = words.next();
    if words.next().is_some() {
        return None;
    }
    let parts: Vec<&str> = date.split(['/', '.', '-']).collect();
    let numbers: Vec<i64> = parts
        .iter()
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    let [a, b, c] = numbers[..] else { return None };
    let (y, m, d) = if parts[0].len() == 4 {
        (a, b, c)
    } else {
        // The order of d, M and y in the regional picture; month first
        // where it does not tell.
        let at = |letter: char| short_date.find(letter).unwrap_or(usize::MAX);
        let mut order = [('d', at('d')), ('M', at('M')), ('y', at('y'))];
        if order.iter().any(|(_, p)| *p == usize::MAX) {
            order = [('M', 0), ('d', 1), ('y', 2)];
        }
        order.sort_by_key(|(_, p)| *p);
        let at = |letter: char| order.iter().position(|(l, _)| *l == letter).unwrap_or(0);
        let value = |letter: char| [a, b, c][at(letter)];
        // A year of one or two digits: 00–49 is 2000–2049, 50–99 is
        // 1950–1999.
        let y = value('y');
        let y = match (parts[at('y')].len() <= 2, y) {
            (true, 0..=49) => y + 2000,
            (true, 50..=99) => y + 1900,
            _ => y,
        };
        (y, value('M'), value('d'))
    };
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        _ => return None,
    };
    if y <= 0 || !(1..=days).contains(&d) {
        return None;
    }
    let (h, mi, s) = match time {
        None => (0, 0, 0),
        Some(time) => {
            let t: Vec<u32> = time
                .split(':')
                .map(|p| p.parse().ok())
                .collect::<Option<_>>()?;
            match t[..] {
                [h, mi] if h < 24 && mi < 60 => (h, mi, 0),
                [h, mi, s] if h < 24 && mi < 60 && s < 60 => (h, mi, s),
                _ => return None,
            }
        }
    };
    Some(((y, m as u32, d as u32, h, mi, s), time.is_some()))
}

/// A date cell value as the file keeps it: the date and time as sixteen
/// bytes (year, month, weekday from Sunday, day, hour, minute, second,
/// millisecond — two bytes each) and the text the picture shows; an empty
/// picture is the regional short date, or date and time.
fn date_cell_value(
    base: &document::entities::table::CellValue,
    dt: (i64, u32, u32, u32, u32, u32),
    has_time: bool,
    picture: &str,
) -> document::entities::table::CellValue {
    use document::entities::table::{CellValueType as V, ValueUnitType as U};
    let (y, m, d, h, mi, s) = dt;
    let weekday = {
        // Sakamoto: 0 = Sunday.
        let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let yy = if m < 3 { y - 1 } else { y };
        (yy + yy / 4 - yy / 100 + yy / 400 + t[(m - 1) as usize] + d as i64).rem_euclid(7)
    };
    let picture = match picture {
        "" if has_time => "%c",
        "" => "%x",
        picture => picture,
    };
    let mut value = base.clone();
    value.value_type = V::Date;
    value.raw_type_code = V::Date as i32;
    value.unit_type = U::NoUnits;
    value.raw_unit_type_code = U::NoUnits as i32;
    value.flags = 4;
    value.data_size = 16;
    value.binary_value = [
        y, m as i64, weekday, d as i64, h as i64, mi as i64, s as i64, 0,
    ]
    .iter()
    .flat_map(|x| (*x as u16).to_le_bytes())
    .collect();
    value.format = picture.to_string();
    value.formatted_value =
        document::fields::format_dt_in(dt, picture, &crate::entities::field::os_date_locale());
    value.text.clear();
    value.numeric_value = 0.0;
    value
}

/// The date and time a date cell value keeps.
fn stored_cell_date(
    value: &document::entities::table::CellValue,
) -> Option<(i64, u32, u32, u32, u32, u32)> {
    let b = &value.binary_value;
    if value.value_type != document::entities::table::CellValueType::Date || b.len() < 14 {
        return None;
    }
    let w = |k: usize| u16::from_le_bytes([b[2 * k], b[2 * k + 1]]) as u32;
    Some((w(0) as i64, w(1), w(3), w(4), w(5), w(6)))
}

/// A date cell that read as no date: emptied, typed as a date.
pub fn empty_date_cell_value() -> document::entities::table::CellValue {
    use document::entities::table::CellValueType as V;
    let mut value = document::entities::table::CellValue::new();
    value.value_type = V::Date;
    value.raw_type_code = V::Date as i32;
    value.flags = 7;
    value
}

/// A typed point: two or three numbers apart by `,` `;` or `/`.
fn parse_cell_point(text: &str) -> Option<[f64; 3]> {
    let values: Vec<f64> = text
        .split([',', ';', '/'])
        .map(|p| p.trim().parse().ok())
        .collect::<Option<_>>()?;
    match values.as_slice() {
        [x, y] => Some([*x, *y, 0.0]),
        [x, y, z] => Some([*x, *y, *z]),
        _ => None,
    }
}

/// The plain value of text typed into a cell's editor: the formatting codes
/// of the rich text (`{\C1;2}` for a colour, `\H0.3;`, `\L`, braces) are not
/// part of the value, so a data type check reads `2`. The cell keeps the
/// original text, formatting included.
pub fn strip_inline_format_codes(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '{' | '}' => {}
            '\\' => match chars.next() {
                // Codes with an argument up to `;`: colour, height, width,
                // tracking, oblique angle, font, alignment.
                Some('C' | 'c' | 'H' | 'W' | 'T' | 'Q' | 'F' | 'f' | 'A') => {
                    for next in chars.by_ref() {
                        if next == ';' {
                            break;
                        }
                    }
                }
                // Switches without an argument: underline, overline, strike.
                Some('L' | 'l' | 'O' | 'o' | 'K' | 'k') => {}
                Some('~') => plain.push(' '),
                Some(escaped @ ('\\' | '{' | '}')) => plain.push(escaped),
                Some(other) => {
                    plain.push('\\');
                    plain.push(other);
                }
                None => plain.push('\\'),
            },
            _ => plain.push(c),
        }
    }
    plain
}

/// Whether text typed into a cell reads as the cell's data type: any text
/// fits a cell without one (General, Text); otherwise the text has to read
/// as the type, as the cell's editor checks it before it is put in. The
/// formatting codes of rich text are not part of the value.
pub fn typed_text_fits(
    document: &document::Document,
    table: &Table,
    row: usize,
    column: usize,
    text: &str,
) -> bool {
    let typed = text;
    let text = strip_inline_format_codes(text);
    let text = text.as_str();
    let Some((kind, picture)) = cell_data_kind(table, row, column) else {
        return true;
    };
    if matches!(kind, 4 | 7) || text.trim().is_empty() {
        return true;
    }
    // A formula is stored as a formula field whatever the cell's type; the
    // type and picture are for the value it shows. One colour over the whole
    // formula is the cell's text colour; any other code makes it plain text,
    // which has to read as the type.
    let formula = whole_text_formula_color(typed).map_or(typed, |(formula, _)| formula);
    if evaluate_table_formula(table, formula).is_some() {
        return true;
    }
    // Numbers apart by commas are a point, never a number.
    if matches!(kind, 0 | 1 | 3 | 5 | 8) && text.contains(',') {
        return false;
    }
    let value = document::entities::table::CellValue::text(text);
    matches!(
        typed_cell_value(document, &value, kind, &picture),
        TypedValue::Converted(_)
    )
}

/// A typed number's unit sign: `$` before or after it (currency), `%`
/// after it (percentage). Returns the number's text, the unit and the
/// picture affixes (`[$,]`, `[,$]`, `[,%]`).
fn unit_sign(text: &str) -> (&str, i32, &'static str) {
    if let Some(body) = text.strip_prefix('$') {
        (body, 16, "[$,]")
    } else if let Some(body) = text.strip_suffix('$') {
        (body, 16, "[,$]")
    } else if let Some(body) = text.strip_suffix('%') {
        (body, 32, "[,%]")
    } else {
        (text, 0, "")
    }
}

/// The data type, unit and picture of a typed value (measured), which a
/// cell takes when its type changes to fit it and a General cell takes
/// when it is typed in: a whole number Whole, a number Decimal in the
/// current units (scientific when typed with an exponent), a number with a
/// `$` or `%` sign currency or percentage (`$12` Whole `%ps[$,]`, `12.5%`
/// Decimal `%lu2%pr2%ps[,%]`), two or three numbers apart by commas a 3D
/// point, a date Date, else Text.
pub fn entered_value_type(text: &str) -> (i32, i32, String) {
    let text = strip_inline_format_codes(text);
    let text = text.trim();
    let number = |part: &str| {
        let part = part.trim();
        let plain = !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_digit() || "+-.eE".contains(c));
        plain.then(|| part.parse::<f64>().ok()).flatten()
    };
    let (body, unit, affixes) = unit_sign(text);
    if unit != 0 {
        return match number(body) {
            Some(_) if body.parse::<i64>().is_ok() => (1, unit, format!("%ps{affixes}")),
            Some(_) => (2, unit, format!("%lu2%pr2%ps{affixes}")),
            None => (4, 0, String::new()),
        };
    }
    let numbers: Vec<Option<f64>> = text.split(',').map(number).collect();
    let (data_type, unit_type, picture) = match numbers.as_slice() {
        [Some(_)] if text.parse::<i64>().is_ok() => (1, 0, ""),
        [Some(_)] if text.contains(['e', 'E']) => (2, 0, "%lu1"),
        [Some(_)] => (2, 0, "%lu6"),
        [Some(_), Some(_)] | [Some(_), Some(_), Some(_)] => (32, 0, "%lu6%ls[;]"),
        _ if parse_cell_date(text, &crate::entities::field::os_date_locale().short_date)
            .is_some() =>
        {
            (8, 0, "%x")
        }
        _ => (4, 0, ""),
    };
    (data_type, unit_type, picture.to_string())
}

/// A formula with one colour over its whole text, as the cell editor writes
/// it when a colour is picked for all of it: `{\C1;=A1*2}`, `\C1;=A1*2` or
/// the true-colour `\c<rgb>;` form. Returns the formula and the colour; a
/// colour on part of the text, or any other code, gives None.
pub fn whole_text_formula_color(text: &str) -> Option<(&str, document::types::Color)> {
    let body = match text.strip_prefix('{') {
        Some(inner) => inner.strip_suffix('}')?,
        None => text,
    };
    let rest = body.strip_prefix('\\')?;
    let true_color = rest.starts_with('c');
    let rest = rest.strip_prefix(['C', 'c'])?;
    let end = rest.find(';')?;
    let value: u32 = rest[..end].trim().parse().ok()?;
    let formula = &rest[end + 1..];
    if !formula.trim_start().starts_with('=') || formula.contains(['{', '}', '\\']) {
        return None;
    }
    let color = if true_color {
        // The editor writes `\c` red in the low byte (r | g << 8 | b << 16).
        document::types::Color::Rgb {
            r: (value & 0xFF) as u8,
            g: (value >> 8 & 0xFF) as u8,
            b: (value >> 16 & 0xFF) as u8,
        }
    } else {
        document::types::Color::from_index(i16::try_from(value).ok().filter(|i| *i <= 257)?)
    };
    Some((formula, color))
}

/// The data type and picture a cell takes when text is typed into it
/// (measured): a General cell takes the typed value's own (`12` Whole,
/// `abc` Text); a Currency, Decimal, Percentage or Whole cell without a
/// picture takes its type's default picture when the value comes with
/// another unit (`$12` in a Decimal cell shows `%lu6`, `12` in a Currency
/// cell the currency picture), and keeps its picture otherwise. `None`
/// leaves the cell's type as it is.
pub fn typed_entry_type(
    table: &Table,
    row: usize,
    column: usize,
    text: &str,
) -> Option<(i32, i32, String)> {
    let text = strip_inline_format_codes(text);
    let text = text.as_str();
    if text.trim().is_empty() {
        return None;
    }
    let (kind, picture) = cell_data_kind(table, row, column).unwrap_or((4, String::new()));
    if kind == 4 {
        return Some(entered_value_type(text));
    }
    if !picture.is_empty() || !matches!(kind, 1 | 3 | 5 | 8) {
        return None;
    }
    let (_, cell_data_type, cell_unit) = CELL_DATA_CATEGORIES[kind];
    let default = match kind {
        1 => format!(
            "%lu2%pr2%ps[{},]",
            crate::entities::field::os_currency_symbol()
        ),
        3 => "%lu6".to_string(),
        5 => "%lu2%pr2%ps[,%]".to_string(),
        _ => String::new(),
    };
    (entered_value_type(text).1 != cell_unit && !default.is_empty()).then_some((
        cell_data_type,
        cell_unit,
        default,
    ))
}

/// Outcome of reading a cell value as a data type.
pub enum TypedValue {
    /// The value as the type, formatted by the picture.
    Converted(document::entities::table::CellValue),
    /// The type has nothing to convert (General, an empty cell).
    Unchanged,
    /// The text does not read as the type (a date or point that is not one).
    Invalid,
}

/// A cell value read as the data type `kind` and formatted by `picture`:
/// typed numbers become numbers, an angle typed in degrees is kept in
/// radians, a whole number drops its fraction, a date or point is read
/// from its text.
pub fn typed_cell_value(
    document: &document::Document,
    value: &document::entities::table::CellValue,
    kind: usize,
    picture: &str,
) -> TypedValue {
    use document::entities::table::{CellValueType as V, ValueUnitType as U};
    let shown = value.display().trim().to_string();
    if shown.is_empty()
        && !matches!(
            value.value_type,
            V::Long | V::Double | V::Point2D | V::Point3D
        )
    {
        return TypedValue::Unchanged;
    }
    let number = match value.value_type {
        V::Long | V::Double => Some(value.numeric_value),
        // A Currency, Decimal, Percentage or Whole cell reads a number with
        // a `$` or `%` sign (measured; an Angle cell does not).
        _ if kind != 0 => unit_sign(&shown).0.replace(',', "").parse::<f64>().ok(),
        _ => shown.replace(',', "").parse::<f64>().ok(),
    };
    let mut next = value.clone();
    next.format = picture.to_string();
    let mut point = value.point_value;
    let (value_type, unit, numeric, text) = match kind {
        0 => {
            let Some(number) = number else {
                return TypedValue::Unchanged;
            };
            let radians = if value.value_type == V::Double && value.unit_type == U::Angle {
                number
            } else {
                number.to_radians()
            };
            // Without a picture an angle shows in radians, six decimals
            // (measured: 45 typed shows 0.785398; no picture is assigned).
            let text = if picture.is_empty() {
                format!("{radians:.6}")
            } else {
                document.format_with_picture(radians, picture)
            };
            (V::Double, U::Angle, radians, text)
        }
        1 | 3 | 5 => {
            let Some(number) = number else {
                return TypedValue::Unchanged;
            };
            let unit = match kind {
                1 => U::Currency,
                5 => U::Percentage,
                _ => U::NoUnits,
            };
            let text = if picture.is_empty() && kind == 3 {
                // A number without a picture shows six decimals.
                format!("{number:.6}")
            } else if picture.is_empty() {
                shown.clone()
            } else {
                document.format_with_picture(number, picture)
            };
            (V::Double, unit, number, text)
        }
        // A date keeps its date and time, shown by the picture.
        2 => {
            let (dt, has_time) = match stored_cell_date(value) {
                Some(dt) => (dt, dt.3 + dt.4 + dt.5 > 0),
                None => match parse_cell_date(
                    &shown,
                    &crate::entities::field::os_date_locale().short_date,
                ) {
                    Some(parsed) => parsed,
                    None => return TypedValue::Invalid,
                },
            };
            return TypedValue::Converted(date_cell_value(value, dt, has_time, picture));
        }
        6 => {
            let p = match value.value_type {
                V::Point2D | V::Point3D => [point.x, point.y, point.z],
                _ => match parse_cell_point(&shown) {
                    Some(p) => p,
                    None => return TypedValue::Invalid,
                },
            };
            point = document::types::Vector3::new(p[0], p[1], p[2]);
            (
                V::Point3D,
                U::NoUnits,
                0.0,
                document.format_point_with_picture(p, picture),
            )
        }
        7 => (V::String, U::NoUnits, 0.0, value.display().to_string()),
        8 => {
            let Some(number) = number else {
                return TypedValue::Unchanged;
            };
            let whole = number.trunc();
            // A picture with only a sign (`%ps[$,]`) puts it around the number.
            let text = match picture
                .strip_prefix("%ps[")
                .and_then(|p| p.strip_suffix(']'))
                .and_then(|p| p.split_once(','))
            {
                Some((prefix, suffix)) => format!("{prefix}{}{suffix}", whole as i64),
                None => format!("{}", whole as i64),
            };
            (V::Long, U::NoUnits, whole, text)
        }
        _ => return TypedValue::Unchanged,
    };
    next.value_type = value_type;
    next.raw_type_code = value_type as i32;
    next.unit_type = unit;
    next.raw_unit_type_code = unit as i32;
    next.numeric_value = numeric;
    next.point_value = point;
    next.formatted_value = if value_type == V::String {
        String::new()
    } else {
        text.clone()
    };
    next.text = text;
    TypedValue::Converted(next)
}

/// After an edit of a table: text typed into a cell that has a data type
/// is read as that type and shown in its format, and a row lower than the
/// wrapped text of its cells grows to hold it (rows never shrink — the
/// stored height is the row's minimum). Returns whether the table changed.
pub fn settle_table(table: &mut Table, document: &document::Document) -> bool {
    use document::entities::table::CellValueType as V;
    let mut changed = false;
    for row in 0..table.rows.len() {
        for column in 0..table.columns.len() {
            let Some((kind, picture)) = cell_data_kind(table, row, column) else {
                continue;
            };
            if matches!(kind, 4 | 7) {
                continue;
            }
            let Some(content) = table
                .cell(row, column)
                .and_then(|cell| cell.contents.first())
                .filter(|c| c.block_handle.is_none() && c.field_handle.is_none())
                .filter(|c| matches!(c.value.value_type, V::String | V::Unknown))
            else {
                continue;
            };
            if let TypedValue::Converted(value) =
                typed_cell_value(document, &content.value, kind, &picture)
            {
                if value.display() != content.value.display()
                    || value.value_type != content.value.value_type
                {
                    if let Some(content) = table
                        .cell_mut(row, column)
                        .and_then(|cell| cell.contents.first_mut())
                    {
                        content.value = value;
                        changed = true;
                    }
                }
            }
        }
    }
    let needed = fitted_row_heights(table, document);
    for (row, height) in table.rows.iter_mut().zip(needed) {
        if height > row.height + 1e-9 {
            row.height = height;
            changed = true;
        }
    }
    changed
}

/// The laid-out text of a table cell: the cell (first row and column of a
/// merge, and its last row and column), the text block's height by its
/// lines, the width and height of the drawn ink, and the cell's left,
/// right, top and bottom margins.
struct CellTextExtent {
    row: usize,
    column: usize,
    last_row: usize,
    last_column: usize,
    height: f64,
    ink: [f64; 2],
    margins: [f64; 4],
    /// Top and bottom margins the text is drawn between (half the text
    /// height where none is set), which a row is fitted with.
    drawn_margins: [f64; 2],
    /// Left and right margins the text is drawn between.
    side_margins: [f64; 2],
    /// The height of the text itself, and whether the cell shows none.
    text_height: f64,
    empty: bool,
}

/// Lays out the text of every text cell in its wrapped width. A cell
/// whose text content is empty has no ink: no width, one text height.
/// With `blank_cells`, a cell without any content counts as such an empty
/// one (row fitting); without, it is left out (stored cell geometry).
/// With `words`, every word takes a line of its own, so the ink is as wide
/// as the longest word.
// ponytail: lays out every text cell; cache per cell if large tables slow edits.
fn cell_text_extents(
    table: &Table,
    document: &document::Document,
    blank_cells: bool,
    words: bool,
) -> Vec<CellTextExtent> {
    let blank = document::entities::table::CellContent::new();
    use document::entities::table::CellStylePropertyFlags as P;
    let table_style =
        table
            .table_style_handle
            .and_then(|handle| match document.objects.get(&handle) {
                Some(document::objects::ObjectType::TableStyle(style)) => Some(&**style),
                _ => None,
            });
    let title_suppressed = resolved_title_suppressed(table, table_style);
    let header_suppressed = resolved_header_suppressed(table, table_style);
    let (h_margin, v_margin) = resolved_table_margins(table, table_style);
    let fonts = table_style_fonts(document);
    let files = FontFiles::of(document);
    let merged = has_merged_cells(table);
    let mut extents = Vec::new();
    for (ri, row) in table.rows.iter().enumerate() {
        for (ci, cell) in row.cells.iter().enumerate() {
            // Looking up a merged cell goes through the whole table.
            let span = if merged {
                merged_owner_and_span(table, ri, ci)
            } else {
                Some((ri, ci, ri, ci))
            };
            let Some((r0, c0, r1, c1)) = span else {
                continue;
            };
            if r0 != ri || c0 != ci {
                continue;
            }
            let content = match cell.contents.first() {
                Some(content) if content.block_handle.is_some() => continue,
                Some(content) => content,
                None if blank_cells => &blank,
                None => continue,
            };
            let text = cell.text_value();
            let role = table_style.map(|ts| {
                match cell_role_kind(table, title_suppressed, header_suppressed, ri, ci) {
                    0 => &ts.title_row_style,
                    1 => &ts.header_row_style,
                    _ => &ts.data_row_style,
                }
            });
            let height =
                cell_text_height(table, row, ci, cell, content, role.map(|s| s.text_height))
                    .unwrap_or(0.18);
            let style_handle = cell_text_style_or_standard(
                document,
                table,
                row,
                ci,
                cell,
                Some(content),
                role,
                false,
            );
            let font = style_handle
                .and_then(|handle| fonts.get(&handle).cloned())
                .unwrap_or_else(|| "txt".to_string());
            let record =
                style_handle.and_then(|h| document.text_styles.iter().find(|s| s.handle == h));
            let resolved = ResolvedTextStyle {
                font_name: font,
                width_factor: record.map(|s| s.width_factor as f32).unwrap_or(1.0),
                oblique_angle: record.map(|s| s.oblique_angle as f32).unwrap_or(0.0),
                is_backward: false,
                is_upside_down: false,
                is_vertical: false,
                files: files.clone(),
            };
            let margin = |property: P, fallback: f64| {
                style_for_property(table, row, ci, cell, property)
                    .map(|style| match property {
                        P::MARGIN_LEFT => style.margin_left,
                        P::MARGIN_RIGHT => style.margin_right,
                        P::MARGIN_TOP => style.margin_top,
                        _ => style.margin_bottom,
                    })
                    .filter(|margin| margin_in_scale(*margin, height))
                    .unwrap_or(if fallback > 0.0 {
                        side_margin(fallback, height)
                    } else {
                        fallback
                    })
            };
            // The side margins the text is drawn between: the cell's own,
            // else the table's (half the text height when it has none).
            let side = |property: P| {
                style_for_property(table, row, ci, cell, property)
                    .map(|style| match property {
                        P::MARGIN_LEFT => style.margin_left,
                        _ => style.margin_right,
                    })
                    .filter(|margin| *margin > 1e-6 && margin_in_scale(*margin, height))
                    .unwrap_or(side_margin(h_margin, height))
            };
            let width: f64 = table.columns[ci..=c1.min(table.columns.len() - 1)]
                .iter()
                .map(|column| column.width)
                .sum::<f64>()
                - side(P::MARGIN_LEFT)
                - side(P::MARGIN_RIGHT);
            // A box just too wide to count as none: one word to a line.
            let width = if words { 0.11 * height } else { width };
            let layout = layout_mtext(&MTextRenderOpts {
                layer_color: None,
                columns: Default::default(),
                value: text,
                insertion: [0.0; 3],
                height: height as f32,
                rect_w: width.max(0.0) as f32,
                rotation: 0.0,
                style: &resolved,
                attach_h_anchor: 0.0,
                v_anchor: MTextVAnchor::Top,
                line_spacing_factor: 1.0,
                exact_line_spacing: false,
                rectangle_height: 0.0,
                vertical_text: false,
                want_glyph_boxes: false,
                break_long_words: !words,
            });
            let lines = layout.line_count.max(1) as f64;
            // First baseline to last, as the lines are drawn: a line whose ink
            // rises above its capitals (an accent, a round C) sits lower by
            // that much, which adds up over many lines.
            let drop = match (layout.line_baselines.first(), layout.line_baselines.last()) {
                (Some(first), Some(last)) => f64::from(first - last),
                _ => 0.0,
            }
            .max((lines - 1.0) * layout.line_height as f64);
            let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
            for run in &layout.strokes {
                for point in run.strokes.iter().flatten().chain(&run.fill_tris) {
                    for axis in 0..2 {
                        let at = run.origin[axis] + f64::from(point[axis]);
                        low[axis] = low[axis].min(at);
                        high[axis] = high[axis].max(at);
                    }
                }
            }
            // Ink left of the text start (a first glyph's negative side
            // bearing: Arial A, j) is not counted (measured: ABC 4130 units).
            // Upright, the box spans at least the lines' text height, from
            // the first line's top to the last baseline (txt "x": 4.5).
            let lines_height = height + drop;
            let ink = if low[0] <= high[0] && !text.trim().is_empty() {
                [
                    high[0] - low[0].max(0.0),
                    high[1].max(0.0) - low[1].min(-lines_height),
                ]
            } else {
                [0.0, height]
            };
            extents.push(CellTextExtent {
                row: ri,
                column: ci,
                last_row: r1,
                last_column: c1,
                height: height + drop,
                ink,
                text_height: height,
                empty: text.trim().is_empty(),
                margins: [
                    margin(P::MARGIN_LEFT, h_margin),
                    margin(P::MARGIN_RIGHT, h_margin),
                    margin(P::MARGIN_TOP, v_margin),
                    margin(P::MARGIN_BOTTOM, v_margin),
                ],
                side_margins: [side(P::MARGIN_LEFT), side(P::MARGIN_RIGHT)],
                drawn_margins: [P::MARGIN_TOP, P::MARGIN_BOTTOM].map(|property| {
                    let set = margin(property, 0.0);
                    if set > 1e-6 {
                        set
                    } else {
                        side_margin(v_margin, height)
                    }
                }),
            });
        }
    }
    extents
}

/// The height each row needs for the wrapped text of its single-row cells:
/// the text height, the line spacing for each further line, and the
/// cell's top and bottom margins (measured: 4.5 text, 1.5 margins — two
/// lines 15, four 30).
fn fitted_row_heights(table: &Table, document: &document::Document) -> Vec<f64> {
    let mut needed = vec![0.0f64; table.rows.len()];
    // A cell without content counts as one blank line, so an empty row
    // keeps the height of a line and its margins.
    let extents = cell_text_extents(table, document, true, false);
    // Its line is no higher than the text the table does show: the style's
    // own height can be many times that.
    let largest = extents
        .iter()
        .filter(|extent| !extent.empty)
        .map(|extent| extent.text_height)
        .reduce(f64::max);
    for extent in extents {
        if extent.last_row == extent.row {
            let shown = largest.filter(|_| extent.empty).unwrap_or(f64::MAX);
            let need = if extent.height > shown {
                shown + 2.0 * side_margin(0.0, shown).min(extent.drawn_margins[0])
            } else {
                extent.height + extent.drawn_margins[0] + extent.drawn_margins[1]
            };
            needed[extent.row] = needed[extent.row].max(need);
        }
    }
    needed
}

/// Text heights a table lost: its cells set none, so they take the table
/// style's, which is higher than their row, while the table's stored picture
/// shows text that fits. The first edit drops the picture and redraws the
/// table at the style's height, so such cells take the height their picture
/// shows (by their text, else the picture's most common one). Run when a
/// drawing is opened.
pub fn restore_table_text_heights(document: &mut document::Document) {
    use document::entities::table::CellStylePropertyFlags as P;
    use document::EntityType;
    let mut restored = Vec::new();
    for entity in document.entities() {
        let EntityType::Table(table) = entity else {
            continue;
        };
        let Some(record) = table
            .block_record_handle
            .and_then(|handle| document.block_records.iter().find(|r| r.handle == handle))
        else {
            continue;
        };
        let style = table
            .table_style_handle
            .and_then(|handle| match document.objects.get(&handle) {
                Some(document::objects::ObjectType::TableStyle(style)) => Some(&**style),
                _ => None,
            });
        let Some(style) = style else { continue };
        let title = resolved_title_suppressed(table, Some(style));
        let header = resolved_header_suppressed(table, Some(style));
        let mut lost = Vec::new();
        for (ri, row) in table.rows.iter().enumerate() {
            for (ci, cell) in row.cells.iter().enumerate() {
                let blank = document::entities::table::CellContent::new();
                let content = cell.contents.first().unwrap_or(&blank);
                if content.block_handle.is_some()
                    || (content.sets(P::TEXT_HEIGHT) && content.text_height > 1e-6)
                    || style_for_property(table, row, ci, cell, P::TEXT_HEIGHT)
                        .is_some_and(|style| style.text_height > 1e-6)
                {
                    continue;
                }
                let inherited = match cell_role_kind(table, title, header, ri, ci) {
                    0 => style.title_row_style.text_height,
                    1 => style.header_row_style.text_height,
                    _ => style.data_row_style.text_height,
                };
                if inherited > row.height {
                    lost.push((ri, ci));
                }
            }
        }
        if lost.is_empty() {
            continue;
        }
        let shown: Vec<(&str, f64)> = record
            .entity_handles
            .iter()
            .filter_map(|handle| match document.get_entity(*handle) {
                Some(EntityType::MText(text)) => Some((text.value.as_str(), text.height)),
                Some(EntityType::Text(text)) => Some((text.value.as_str(), text.height)),
                _ => None,
            })
            .filter(|(_, height)| *height > 1e-6)
            .collect();
        let Some(common) = shown
            .iter()
            .map(|(_, height)| *height)
            .max_by_key(|h| shown.iter().filter(|(_, o)| (o - h).abs() < 1e-9).count())
        else {
            continue;
        };
        let mut next = (**table).clone();
        let mut changed = false;
        for (ri, ci) in lost {
            let text = table.rows[ri].cells[ci].text_value();
            let height = shown
                .iter()
                .find(|(value, _)| !text.is_empty() && *value == text)
                .map_or(common, |(_, height)| *height);
            if height <= table.rows[ri].height {
                let style = next.rows[ri].cells[ci].style.get_or_insert_with(Default::default);
                style.text_height = height;
                style.property_flags.insert(P::TEXT_HEIGHT);
                changed = true;
            }
        }
        if changed {
            restored.push((table.common.handle, next));
        }
    }
    for (handle, next) in restored {
        if let Some(EntityType::Table(table)) = document.get_entity_mut(handle) {
            **table = next;
        }
    }
}

/// Stores where each cell's content sits, as a DXF file keeps it beside
/// the table (measured): every cell its size with the margins around its
/// text; a text cell its text block too — the box of the drawn ink, the
/// offsets of the box's top left corner and of its alignment point from
/// the cell's top left corner, and the box's width and height. Cells
/// without content keep only the margins. Each cell's flag is 7 when the
/// table changed since it was opened or last saved (`modified`), else the
/// flag it holds (a file's 7 stays until the table changes and saves), 3
/// by default.
pub fn store_cell_geometry(
    table: &mut Table,
    document: &document::Document,
    modified: bool,
) {
    let table_style =
        table
            .table_style_handle
            .and_then(|handle| match document.objects.get(&handle) {
                Some(document::objects::ObjectType::TableStyle(style)) => Some(style.clone()),
                _ => None,
            });
    let (h_margin, v_margin) = resolved_table_margins(table, (table_style.as_ref()).map(|b| &**b));
    let title_suppressed = resolved_title_suppressed(table, (table_style.as_ref()).map(|b| &**b));
    let header_suppressed = resolved_header_suppressed(table, (table_style.as_ref()).map(|b| &**b));
    let mut placed = Vec::new();
    for extent in cell_text_extents(table, document, false, false) {
        let row = &table.rows[extent.row];
        let cell = &row.cells[extent.column];
        let role = table_style.as_ref().map(|ts| {
            match cell_role_kind(
                table,
                title_suppressed,
                header_suppressed,
                extent.row,
                extent.column,
            ) {
                0 => ts.title_row_style.alignment as i32,
                1 => ts.header_row_style.alignment as i32,
                _ => ts.data_row_style.alignment as i32,
            }
        });
        let align =
            cell_content_alignment(table, row, extent.column, cell, cell.contents.first(), role);
        let last_column = extent.last_column.min(table.columns.len() - 1);
        let last_row = extent.last_row.min(table.rows.len() - 1);
        let cell_width: f64 = table.columns[extent.column..=last_column]
            .iter()
            .map(|column| column.width)
            .sum();
        let cell_height: f64 = table.rows[extent.row..=last_row]
            .iter()
            .map(|row| row.height)
            .sum();
        let [left, right, top, bottom] = extent.margins;
        // The stored width runs 0.1 past the ink of any text that has
        // width (measured alike for txt, romans and Arial at heights 2.5 to
        // 10; a single stroke, like txt's "i", stays 0).
        let [ink_width, h] = extent.ink;
        let w = if ink_width > 1e-9 {
            ink_width + 0.1
        } else {
            0.0
        };
        let (column_step, row_step) = ((align - 1).rem_euclid(3), (align - 1).div_euclid(3));
        let x = match column_step {
            0 => left,
            1 => (cell_width - w) / 2.0,
            _ => cell_width - right - w,
        };
        let y = match row_step {
            0 => -top,
            1 => -(cell_height - h) / 2.0,
            _ => -(cell_height - bottom - h),
        };
        placed.push((
            extent.row,
            extent.column,
            w + left + right,
            h + top + bottom,
            document::entities::table::CellContentGeometry {
                distance_to_top_left: document::types::Vector3::new(x, y, 0.0),
                distance_to_center: document::types::Vector3::new(
                    x + w * column_step as f64 / 2.0,
                    y - h * row_step as f64 / 2.0,
                    0.0,
                ),
                width: w,
                height: h,
                outer_width: w,
                outer_height: h,
                flags: 0,
            },
        ));
    }
    for row in &mut table.rows {
        for cell in &mut row.cells {
            cell.geometry_data_flag = if modified || cell.geometry_data_flag & 4 != 0 {
                7
            } else {
                3
            };
            cell.geometry_width_with_gap = 2.0 * h_margin;
            cell.geometry_height_with_gap = 2.0 * v_margin;
            cell.geometries.clear();
        }
    }
    for (ri, ci, width, height, geometry) in placed {
        if let Some(cell) = table.rows.get_mut(ri).and_then(|row| row.cells.get_mut(ci)) {
            cell.geometry_width_with_gap = width;
            cell.geometry_height_with_gap = height;
            cell.geometries = vec![geometry];
        }
    }
}

#[cfg(test)]
#[path = "table/scaling_tests.rs"]
mod scaling_tests;

impl TableCellHit {
    /// Flat cell index, matching the Properties palette ordering.
    pub fn index(&self, table: &document::entities::Table) -> usize {
        self.row * table.column_count() + self.column
    }
}

#[cfg(test)]
mod sum_over_formula_cells_tests {
    use super::*;
    use document::entities::EntityType;

    /// Row 0 holds the source number; row 1 holds `count` formula cells
    /// (`formula` is the AcExpr body; column `skip` stays empty); row 2 holds
    /// the Sum over the formula row. Returns what the Sum cell shows.
    fn shown_total(formula: &str, property: Option<&str>, skip: Option<usize>) -> String {
        let mut document = document::Document::new();
        if let Some(value) = property {
            document.summary_info.custom_properties = vec![("Panou_Putere".into(), value.into())];
        }
        let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 3, 4);
        table.set_cell_text(0, 0, "100");
        let handle = document
            .add_entity(EntityType::Table(Box::new(table)))
            .expect("table");
        for column in 0..4 {
            if skip == Some(column) {
                continue;
            }
            document
                .set_table_cell_field(
                    handle,
                    1,
                    column,
                    r"%<\_FldIdx 0>%",
                    vec![document::fields::NewField::new(
                        format!(r"\AcExpr ({formula})"),
                        "",
                    )],
                )
                .expect("formula cell");
        }
        document
            .set_table_cell_field(
                handle,
                2,
                0,
                r"%<\_FldIdx 0>%",
                vec![document::fields::NewField::new(
                    r"\AcExpr (Sum(A2:D2))",
                    "",
                )],
            )
            .expect("total cell");
        let Some(EntityType::Table(table)) = document.get_entity(handle) else {
            panic!("table");
        };
        shown_cell_text(&document, table, 2, 0)
    }

    #[test]
    fn sum_over_formula_cells_gives_the_sum() {
        assert_eq!(shown_total("A1*2", None, None), "800");
    }

    #[test]
    fn sum_over_formula_cells_skips_an_empty_cell() {
        assert_eq!(shown_total("A1*2", None, Some(2)), "600");
    }

    #[test]
    fn sum_over_formula_cells_with_a_custom_property_field() {
        assert_eq!(
            shown_total(r"(A1*%<\AcVar CustomDP.Panou_Putere>%)/1000", Some("455"), None),
            "182"
        );
        assert_eq!(
            shown_total(r"(A1*%<\AcVar CustomDP.Panou_Putere>%)/1000", Some("455"), Some(1)),
            "136.5"
        );
    }

    /// The total keeps the number format its formula carries after the
    /// expression (`\f "%lu2%pr2"`), over cells that carry one too.
    #[test]
    fn sum_over_formula_cells_keeps_its_number_format() {
        let mut document = document::Document::new();
        document.summary_info.custom_properties = vec![("Panou_Putere".into(), "455".into())];
        let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 3, 4);
        table.set_cell_text(0, 0, "100");
        let handle = document
            .add_entity(EntityType::Table(Box::new(table)))
            .expect("table");
        for column in 0..4 {
            document
                .set_table_cell_field(
                    handle,
                    1,
                    column,
                    r"%<\_FldIdx 0>%",
                    vec![document::fields::NewField::new(
                        r#"\AcExpr ((A1*%<\AcVar CustomDP.Panou_Putere>%)/1000) \f "%lu2%pr1""#,
                        "",
                    )],
                )
                .expect("formula cell");
        }
        document
            .set_table_cell_field(
                handle,
                2,
                0,
                r"%<\_FldIdx 0>%",
                vec![document::fields::NewField::new(
                    r#"\AcExpr (Sum(A2:D2)) \f "%lu2%pr2""#,
                    "",
                )],
            )
            .expect("total cell");
        let Some(EntityType::Table(table)) = document.get_entity(handle) else {
            panic!("table");
        };
        assert_eq!(shown_cell_text(&document, table, 1, 0), "45.5");
        assert_eq!(shown_cell_text(&document, table, 2, 0), "182.00");
    }
}

#[cfg(test)]
mod fill_nested_field_formula_tests {
    use super::*;
    use document::entities::EntityType;

    /// A cell whose content format overrides the text height (0.3 against the
    /// style's 0.11) hands that height, and its text style and colour, to the
    /// cells a fill makes.
    #[test]
    fn a_fill_copies_the_content_format_overrides() {
        use document::entities::table::CellStylePropertyFlags as P;
        let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 2, 4);
        table.set_cell_text(0, 0, "5");
        {
            let content = &mut table.cell_mut(0, 0).unwrap().contents[0];
            content.text_height = 0.3;
            content.format_override_flags = P::TEXT_HEIGHT.bits() as i32;
            content.color = document::types::Color::from_index(1);
            content.alignment = 7;
        }
        let (origin, horizontal, down) = grip_frame(&table);
        let x: f64 = table.columns.iter().take(3).map(|c| c.width).sum::<f64>()
            + table.columns[3].width / 2.0;
        let point = origin + horizontal * x + down * (table.rows[0].height / 2.0);
        apply_cell_grip(&mut table, (0, 0, 0, 0), CELL_GRIP_FILL, point);
        for column in 1..4 {
            let row = &table.rows[0];
            let cell = table.cell(0, column).unwrap();
            let content = &cell.contents[0];
            assert_eq!(
                cell_text_height(&table, row, column, cell, content, Some(0.11)),
                Some(0.3),
                "column {column}"
            );
            assert_eq!(content.color, document::types::Color::from_index(1));
            assert_eq!(content.alignment, 7);
        }
    }

    /// A formula whose body holds a field (`(B1*%<\AcVar CustomDP.Name>%)/1000`,
    /// as a saved drawing stores it) filled to the right moves its
    /// cell references like any formula and keeps the field, each target
    /// showing its own result.
    #[test]
    fn a_filled_formula_with_a_custom_property_field_moves_its_references() {
        let mut document = document::Document::new();
        document.summary_info.custom_properties = vec![("Panou_Putere".into(), "455".into())];
        let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 3, 4);
        for (column, value) in ["100", "200", "300"].iter().enumerate() {
            table.set_cell_text(0, column + 1, value);
        }
        let centre = {
            let (origin, horizontal, down) = grip_frame(&table);
            let x: f64 = table.columns.iter().take(3).map(|c| c.width).sum::<f64>()
                + table.columns[3].width / 2.0;
            let y: f64 = table.rows[0].height + table.rows[1].height / 2.0;
            origin + horizontal * x + down * y
        };
        let handle = document
            .add_entity(EntityType::Table(Box::new(table)))
            .expect("table");
        document
            .set_table_cell_field(
                handle,
                1,
                1,
                r"%<\_FldIdx 0>%",
                vec![document::fields::NewField::new(
                    r#"\AcExpr ((B1*%<\AcVar CustomDP.Panou_Putere>%)/1000) \f "%lu2%pr1""#,
                    "45.5",
                )],
            )
            .expect("formula cell");
        set_prop_cell_range(Some((1, 1, 1, 1)));
        let pairs = apply_fill_grip(&mut document, handle, GripApply::Absolute(centre));
        set_prop_cell_range(None);
        let pairs = pairs.expect("fill pairs");
        assert!(commit_fill_fields(&mut document, handle, &pairs));
        let shown = |document: &document::Document, column: usize| {
            let Some(EntityType::Table(table)) = document.get_entity(handle) else {
                panic!("table");
            };
            shown_cell_text(document, table, 1, column)
        };
        assert_eq!(shown(&document, 1), "45.5");
        assert_eq!(shown(&document, 2), "91.0");
        assert_eq!(shown(&document, 3), "136.5");
        let Some(EntityType::Table(table)) = document.get_entity(handle) else {
            panic!("table");
        };
        let code = |column: usize| {
            let content = &table.cell(1, column).unwrap().contents[0];
            let Some(document::objects::ObjectType::Field(container)) =
                document.objects.get(&content.field_handle?)
            else {
                return None;
            };
            let Some(document::objects::ObjectType::Field(child)) =
                document.objects.get(container.child_fields.first()?)
            else {
                return None;
            };
            Some(child.code.clone())
        };
        assert!(code(3).unwrap().starts_with(r"\AcExpr ((D1*"), "{:?}", code(3));
        // A source cell keeps its own references.
        assert!(code(1).unwrap().starts_with(r"\AcExpr ((B1*"), "{:?}", code(1));
        // The target follows the cell it refers to.
        let Some(EntityType::Table(table)) = document.get_entity_mut(handle) else {
            panic!("table");
        };
        table.set_cell_text(0, 3, "1000");
        assert_eq!(shown(&document, 3), "455.0");
    }

    /// A formula cell drawn at its own 0.3 height (against the row style's
    /// 0.11), a decimal number, fills to the right: once each filled formula
    /// is a formula field again, it still has the source's height, number
    /// format and data type.
    #[test]
    fn a_filled_formula_keeps_the_source_cells_format_after_it_becomes_a_field() {
        use document::entities::table::{CellStylePropertyFlags as P, CellValueType};
        let mut document = document::Document::new();
        let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 3, 4);
        for (column, value) in ["100", "200", "300"].iter().enumerate() {
            table.set_cell_text(0, column + 1, value);
        }
        let centre = {
            let (origin, horizontal, down) = grip_frame(&table);
            let x: f64 = table.columns.iter().take(3).map(|c| c.width).sum::<f64>()
                + table.columns[3].width / 2.0;
            let y: f64 = table.rows[0].height + table.rows[1].height / 2.0;
            origin + horizontal * x + down * y
        };
        let handle = document
            .add_entity(EntityType::Table(Box::new(table)))
            .expect("table");
        document
            .set_table_cell_field(
                handle,
                1,
                1,
                r"%<\_FldIdx 0>%",
                vec![document::fields::NewField::new(
                    r#"\AcExpr (B1*455/1000) \f "%lu2%pr3""#,
                    "45.500",
                )],
            )
            .expect("formula cell");
        {
            let Some(EntityType::Table(table)) = document.get_entity_mut(handle) else {
                panic!("table");
            };
            let content = &mut table.cell_mut(1, 1).unwrap().contents[0];
            content.text_height = 0.3;
            content.format_override_flags = P::TEXT_HEIGHT.bits() as i32;
            content.value.value_type = CellValueType::Double;
            content.value.numeric_value = 45.5;
        }
        set_prop_cell_range(Some((1, 1, 1, 1)));
        let pairs = apply_fill_grip(&mut document, handle, GripApply::Absolute(centre));
        set_prop_cell_range(None);
        assert!(commit_fill_fields(
            &mut document,
            handle,
            &pairs.expect("fill pairs")
        ));
        let Some(EntityType::Table(table)) = document.get_entity(handle) else {
            panic!("table");
        };
        assert_eq!(shown_cell_text(&document, table, 1, 2), "91.000");
        for column in 2..4 {
            let row = &table.rows[1];
            let cell = table.cell(1, column).unwrap();
            let content = &cell.contents[0];
            assert!(
                content.field_handle.is_some(),
                "column {column} is a formula field"
            );
            assert_eq!(
                cell_text_height(table, row, column, cell, content, Some(0.11)),
                Some(0.3),
                "column {column} height"
            );
            assert_eq!(
                content.value.value_type,
                CellValueType::Double,
                "column {column} type"
            );
            assert_eq!(
                cell_value_picture(row, column, table, cell),
                cell_value_picture(row, 1, table, table.cell(1, 1).unwrap()),
                "column {column} format"
            );
        }
    }
}

#[cfg(test)]
mod cell_block_size_tests {
    use super::*;
    use document::entities::table::{CellContent, CellType};
    use document::entities::{Arc, Block, BlockEnd, EntityType, Insert, Line};
    use document::tables::BlockRecord;
    use document::types::Vector3;
    use document::Document;

    fn define(doc: &mut Document, name: &str, members: Vec<EntityType>) -> document::Handle {
        let owner = doc.allocate_handle();
        let mut record = BlockRecord::new(name);
        record.handle = owner;
        doc.block_records.add(record).unwrap();
        let mut block = Block::new(name, Vector3::ZERO);
        block.common.owner_handle = owner;
        let mut end = BlockEnd::new();
        end.common.owner_handle = owner;
        let mut all = vec![EntityType::Block(block)];
        all.extend(members);
        all.push(EntityType::BlockEnd(end));
        for mut entity in all {
            entity.common_mut().owner_handle = owner;
            doc.add_entity(entity).unwrap();
        }
        owner
    }

    /// The box of the block as drawn in the only cell (0..40 by -20..0).
    fn drawn(doc: &Document, block: document::Handle) -> document::types::BoundingBox3D {
        let mut table = Table::new(Vector3::ZERO, 1, 1);
        table.set_column_width(0, 40.0);
        table.set_row_height(0, 20.0);
        let cell = table.cell_mut(0, 0).unwrap();
        cell.contents = vec![CellContent::block(block)];
        cell.cell_type = CellType::Block;
        cell.auto_fit = true;
        let inserts = block_cell_inserts(&table, doc, 1.0);
        assert_eq!(inserts.len(), 1);
        crate::entities::bounds::insert_world_bounds(doc, &inserts[0]).unwrap()
    }

    /// Fills the height between the margins and sits in the middle.
    fn assert_fits(name: &str, b: document::types::BoundingBox3D) {
        let height = b.max.y - b.min.y;
        assert!(height > 10.0 && height <= 20.0, "{name}: {b:?}");
        assert!((b.min.x + b.max.x - 40.0).abs() < 1e-3, "{name}: {b:?}");
        assert!((b.min.y + b.max.y + 20.0).abs() < 1e-3, "{name}: {b:?}");
    }

    #[test]
    fn a_block_of_an_arc_or_of_blocks_fits_its_cell() {
        let mut doc = Document::new();
        let mut arc = Arc::new();
        arc.center = Vector3::new(100.0, 50.0, 0.0);
        arc.radius = 10.0;
        arc.start_angle = 0.0;
        arc.end_angle = std::f64::consts::FRAC_PI_2;
        let quarter = define(&mut doc, "QUARTER", vec![EntityType::Arc(arc)]);
        assert_fits("arc", drawn(&doc, quarter));

        let mut line = Line::new();
        line.end = Vector3::new(3.0, 3.0, 0.0);
        define(&mut doc, "INNER", vec![EntityType::Line(line)]);
        let inner = Insert::new("INNER", Vector3::new(7.0, 7.0, 0.0));
        let outer = define(&mut doc, "OUTER", vec![EntityType::Insert(inner)]);
        assert_fits("nested", drawn(&doc, outer));
    }
}
