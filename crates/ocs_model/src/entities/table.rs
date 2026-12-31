mod formula;
mod draw;
mod tessellate;
mod panel;
mod panel_edit;
mod indicator;
mod cell_grips;
mod typed_value;
mod row_heights;
pub use formula::*;
pub use draw::*;
pub use tessellate::*;
pub use indicator::*;
pub use cell_grips::*;
pub use typed_value::*;
pub use row_heights::*;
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
    layout_mtext, resolve_text_style_record, MTextRenderOpts, MTextVAnchor, ResolvedTextStyle,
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
/// `row_style` is the text style of the row style (`row_style_text_style`).
pub fn cell_text_style_or_standard(
    document: &document::Document,
    table: &Table,
    row: &document::entities::table::TableRow,
    column: usize,
    cell: &document::entities::table::TableCell,
    content: Option<&document::entities::table::CellContent>,
    row_style: Option<document::Handle>,
) -> Option<document::Handle> {
    cell_text_style(document, table, row, column, cell, content)
        .or(row_style)
        .or_else(|| {
            document
                .text_styles
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case("Standard"))
                .map(|s| s.handle)
        })
}

/// The text styles of a document by their handles, each resolved the way text of
/// that style is anywhere else (a .shx file on disk before the built-in stroke
/// font of its name), so a table's cells match the text of its picture.
struct CellTextStyles {
    by_handle: rustc_hash::FxHashMap<document::Handle, ResolvedTextStyle>,
    /// That of a cell without a style.
    plain: ResolvedTextStyle,
}

impl CellTextStyles {
    fn of(document: &document::Document) -> Self {
        let resolve = |style: &document::tables::TextStyle| {
            (style.handle, resolve_text_style_record(style, document))
        };
        Self {
            by_handle: document.text_styles.iter().map(resolve).collect(),
            plain: ResolvedTextStyle {
                font_name: "txt".to_string(),
                width_factor: 1.0,
                files: FontFiles::of(document),
                ..Default::default()
            },
        }
    }

    fn get(&self, handle: Option<document::Handle>) -> &ResolvedTextStyle {
        let style = handle.and_then(|handle| self.by_handle.get(&handle));
        style.unwrap_or(&self.plain)
    }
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

/// How the rows of a table run: along `h`, each below the one before by
/// `down`, `row_offsets` from the table's top.
#[derive(Clone, Copy)]
pub struct RowRun<'a> {
    pub h: Vec3,
    pub down: Vec3,
    pub row_offsets: &'a [f32],
    pub scale: f32,
}

pub fn table_break_segments(
    table: &Table,
    document: &document::Document,
    run: RowRun,
) -> Vec<TableBreakSegment> {
    let RowRun { h, down, row_offsets, scale } = run;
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
    run: RowRun,
) -> (Vec3, f32) {
    let row_offsets = run.row_offsets;
    let insertion = v3(&table.insertion_point);
    if let Some(segment) = table_break_segments(table, document, run)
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
    run: RowRun,
    (top_label_rows, bottom_label_rows): (usize, usize),
) -> Vec<(Vec3, f32)> {
    use document::entities::table::BreakOptionFlags;

    let row_offsets = run.row_offsets;

    let segments = table_break_segments(table, document, run);
    let Some((segment_index, segment)) = segments
        .iter()
        .enumerate()
        .find(|(_, segment)| row >= segment.start_row && row <= segment.end_row)
    else {
        return vec![break_frame_for_row(table, document, row, run)];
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
        for row in before.0..=before.2.min(last_row) {
            for column in before.1..=before.3.min(last_column) {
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
mod tests;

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
mod sum_over_formula_cells_tests;

#[cfg(test)]
mod fill_nested_field_formula_tests;

#[cfg(test)]
mod cell_block_size_tests;

#[cfg(test)]
mod panel_tests;

#[cfg(test)]
mod draw_tests;

#[cfg(test)]
mod edit_tests;
