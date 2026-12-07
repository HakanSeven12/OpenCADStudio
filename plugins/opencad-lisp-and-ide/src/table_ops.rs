//! TABLE entities for the `vla-` table functions: how a new one is made and
//! what each [`TableEdit`] and [`TableQuery`] does to it.

use lisp_cad::bridge::{DxfValue, TableEdit, TableQuery};
use ocs_plugin_api::host::codec::entities::table::{
    CellRange, CellStateFlags, CellStyle, CellStylePropertyFlags as Prop, Table, TableCell,
};
use ocs_plugin_api::host::codec::objects::{
    ObjectType, RowCellStyle, TableStyle, DATA_CELL_STYLE, HEADER_CELL_STYLE, TITLE_CELL_STYLE,
};
use ocs_plugin_api::host::codec::types::Vector3;
use ocs_plugin_api::host::{Document, Handle};

/// Row kinds as the `rows` mask of [`TableEdit`] counts them.
const DATA: i64 = 1;
const TITLE: i64 = 2;
const HEADER: i64 = 4;

pub(crate) fn style_named<'a>(doc: &'a Document, name: &str) -> Option<&'a TableStyle> {
    (doc.objects.values().find_map(|object| match object {
        ObjectType::TableStyle(style) if style.name.eq_ignore_ascii_case(name) => Some(style),
        _ => None,
    })).map(|b| &**b)
}

fn style_of<'a>(doc: &'a Document, table: &Table) -> Option<&'a TableStyle> {
    match doc.objects.get(&table.table_style_handle?) {
        Some(ObjectType::TableStyle(style)) => Some(&**style),
        _ => None,
    }
}

fn text_style(doc: &Document, name: &str) -> Result<(Handle, String), String> {
    doc.text_styles
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(name))
        .map(|s| (s.handle, s.name.clone()))
        .ok_or_else(|| format!("Text style '{name}' not found"))
}

/// The kind of a row: the cell style it names, else its place.
fn row_kind(doc: &Document, table: &Table, row: usize) -> i64 {
    match table.rows.get(row).map_or(0, |r| r.style_id) {
        1 => return TITLE,
        2 => return HEADER,
        3 => return DATA,
        _ => {}
    }
    let own = table.legacy_style_override.as_ref();
    let style = style_of(doc, table);
    let no_title = own
        .and_then(|o| o.title_suppressed)
        .or(style.map(|s| s.title_suppressed))
        .unwrap_or(false);
    let no_header = own
        .and_then(|o| o.header_suppressed)
        .or(style.map(|s| s.header_suppressed))
        .unwrap_or(false);
    match (no_title, no_header, row) {
        (false, _, 0) => TITLE,
        (false, false, 1) | (true, false, 0) => HEADER,
        _ => DATA,
    }
}

/// What the table style says about text in rows of one kind.
fn style_row(style: &TableStyle, kind: i64) -> RowCellStyle {
    let (name, row) = match kind {
        TITLE => (TITLE_CELL_STYLE, &style.title_row_style),
        HEADER => (HEADER_CELL_STYLE, &style.header_row_style),
        _ => (DATA_CELL_STYLE, &style.data_row_style),
    };
    style
        .cell_style(name)
        .map_or_else(|| row.clone(), |cell| cell.cell_style.to_row_style())
}

/// A table in the current table style, as the TABLE command makes it.
pub fn make(doc: &Document, point: [f64; 3], rows: usize, cols: usize, row_height: f64, col_width: f64) -> Table {
    let mut table = Table::new(Vector3::new(point[0], point[1], point[2]), rows, cols);
    table.set_uniform_row_height(row_height);
    table.set_uniform_column_width(col_width);
    let style = style_named(doc, &doc.header.current_table_style_name).or_else(|| style_named(doc, "Standard"));
    table.table_style_handle = style.map(|s| s.handle);
    let mut merged = Vec::new();
    for row in 0..rows {
        let kind = row_kind(doc, &table, row);
        let name = match kind {
            TITLE => TITLE_CELL_STYLE,
            HEADER => HEADER_CELL_STYLE,
            _ => DATA_CELL_STYLE,
        };
        // A row names its cell style, so later edits of the style reach the table.
        let cell = style.filter(|s| !s.modern_overrides.is_empty()).and_then(|s| s.cell_style(name));
        let merge = match cell {
            Some(cell) => {
                table.rows[row].style_id = cell.id;
                cell.cell_style.merge_all()
            }
            None => kind == TITLE,
        };
        if merge && cols > 1 {
            merged.push(row);
        }
    }
    for row in merged {
        table.merge_cells(CellRange::new(row, 0, row, cols - 1));
    }
    table
}

fn cell(table: &mut Table, row: usize, col: usize, locked: CellStateFlags) -> Result<&mut TableCell, String> {
    let cell = table
        .cell_mut(row, col)
        .ok_or_else(|| format!("The table has no cell at row {row}, column {col}"))?;
    if cell.state.intersects(locked) {
        return Err(format!("The cell at row {row}, column {col} is locked"));
    }
    Ok(cell)
}

fn range(table: &Table, min_row: usize, max_row: usize, min_col: usize, max_col: usize) -> Result<CellRange, String> {
    if min_row > max_row || min_col > max_col || max_row >= table.rows.len() || max_col >= table.columns.len() {
        return Err(format!(
            "The table has no cells in rows {min_row}-{max_row}, columns {min_col}-{max_col}"
        ));
    }
    Ok(CellRange::new(min_row, min_col, max_row, max_col))
}

pub fn edit(doc: &Document, table: &mut Table, edit: &TableEdit) -> Result<(), String> {
    let content = CellStateFlags::CONTENT_LOCKED | CellStateFlags::CONTENT_READ_ONLY;
    let format = CellStateFlags::FORMAT_LOCKED | CellStateFlags::FORMAT_READ_ONLY;
    match edit {
        TableEdit::Text { row, col, text } => cell(table, *row, *col, content)?.set_text(text),
        TableEdit::RowHeight { row, height } => {
            table.rows.get_mut(*row).ok_or_else(|| format!("The table has no row {row}"))?.height = *height;
            table.break_ranges.clear();
        }
        TableEdit::ColumnWidth { col, width } => {
            table.columns.get_mut(*col).ok_or_else(|| format!("The table has no column {col}"))?.width = *width;
            table.break_ranges.clear();
        }
        TableEdit::CellTextHeight { row, col, height } => {
            let cell = cell(table, *row, *col, format)?;
            let style = cell.style.get_or_insert_with(CellStyle::new);
            style.text_height = *height;
            style.property_flags.insert(Prop::TEXT_HEIGHT);
            // A height of the content itself comes before the cell's.
            for part in cell.contents.iter_mut().filter(|c| c.sets(Prop::TEXT_HEIGHT)) {
                part.text_height = *height;
            }
        }
        TableEdit::CellTextStyle { row, col, name } => {
            let (handle, name) = text_style(doc, name)?;
            let cell = cell(table, *row, *col, format)?;
            let style = cell.style.get_or_insert_with(CellStyle::new);
            style.text_style_handle = Some(handle);
            style.text_style_name = name;
            style.property_flags.insert(Prop::TEXT_STYLE);
            for part in cell.contents.iter_mut().filter(|c| c.sets(Prop::TEXT_STYLE)) {
                part.text_style_handle = Some(handle);
            }
        }
        TableEdit::CellAlignment { row, col, alignment } => {
            let style = cell(table, *row, *col, format)?.style.get_or_insert_with(CellStyle::new);
            style.alignment = *alignment;
            style.property_flags.insert(Prop::ALIGNMENT);
        }
        TableEdit::Merge { min_row, max_row, min_col, max_col } => {
            let range = range(table, *min_row, *max_row, *min_col, *max_col)?;
            table.merge_cells(range);
        }
        TableEdit::Unmerge { min_row, max_row, min_col, max_col } => {
            range(table, *min_row, *max_row, *min_col, *max_col)?;
            for row in *min_row..=*max_row {
                for col in *min_col..=*max_col {
                    table.unmerge_cell(row, col);
                }
            }
        }
        TableEdit::KindTextStyle { rows, name } => {
            let (handle, name) = text_style(doc, name)?;
            for row in 0..table.rows.len() {
                if row_kind(doc, table, row) & rows != 0 {
                    let style = table.rows[row].style.get_or_insert_with(CellStyle::new);
                    style.text_style_handle = Some(handle);
                    style.text_style_name = name.clone();
                    style.property_flags.insert(Prop::TEXT_STYLE);
                }
            }
        }
        TableEdit::KindTextHeight { rows, height } => {
            for row in 0..table.rows.len() {
                if row_kind(doc, table, row) & rows != 0 {
                    let style = table.rows[row].style.get_or_insert_with(CellStyle::new);
                    style.text_height = *height;
                    style.property_flags.insert(Prop::TEXT_HEIGHT);
                    // The row's cells and their contents keep the new
                    // height too, so one set of their own can't win over it.
                    for cell in &mut table.rows[row].cells {
                        if let Some(style) = cell.style.as_mut().filter(|s| s.sets(Prop::TEXT_HEIGHT)) {
                            style.text_height = *height;
                        }
                        for part in &mut cell.contents {
                            part.text_height = *height;
                        }
                    }
                }
            }
        }
        TableEdit::HorzMargin(margin) => {
            let style = table.base_style.get_or_insert_with(Default::default);
            style.margin_left = *margin;
            style.margin_right = *margin;
            style.property_flags.insert(Prop::MARGIN_LEFT | Prop::MARGIN_RIGHT);
            let own = table.legacy_style_override.get_or_insert_with(Default::default);
            own.flags |= 0x0008;
            own.horizontal_cell_margin = Some(*margin);
            table.override_flag = true;
        }
        TableEdit::VertMargin(margin) => {
            let style = table.base_style.get_or_insert_with(Default::default);
            style.margin_top = *margin;
            style.margin_bottom = *margin;
            style.property_flags.insert(Prop::MARGIN_TOP | Prop::MARGIN_BOTTOM);
            let own = table.legacy_style_override.get_or_insert_with(Default::default);
            own.flags |= 0x0010;
            own.vertical_cell_margin = Some(*margin);
            table.override_flag = true;
        }
        TableEdit::Style(name) => {
            let style = style_named(doc, name).ok_or_else(|| format!("Table style '{name}' not found"))?;
            table.table_style_handle = Some(style.handle);
        }
        TableEdit::InsertionPoint(p) => table.insertion_point = Vector3::new(p[0], p[1], p[2]),
    }
    // The stored picture shows the table before the change.
    table.block_record_handle = None;
    Ok(())
}

pub fn get(doc: &Document, table: &Table, query: TableQuery) -> Result<DxfValue, String> {
    let style = style_of(doc, table);
    let own = table.legacy_style_override.as_ref();
    // The first row of the kind that sets the property, else the table style.
    let kind_style = |rows: i64, property: Prop| {
        (0..table.rows.len())
            .filter(|row| row_kind(doc, table, *row) & rows != 0)
            .find_map(|row| table.rows[row].style.as_ref().filter(|s| s.sets(property)))
    };
    let kind_of = |rows: i64| [DATA, TITLE, HEADER].into_iter().find(|kind| rows & kind != 0).unwrap_or(DATA);
    Ok(match query {
        TableQuery::Rows => DxfValue::Int(table.rows.len() as i64),
        TableQuery::Columns => DxfValue::Int(table.columns.len() as i64),
        TableQuery::Width => DxfValue::Real(table.total_width()),
        TableQuery::Height => DxfValue::Real(table.total_height()),
        TableQuery::HorzMargin => DxfValue::Real(
            own.and_then(|o| o.horizontal_cell_margin)
                .or(style.map(|s| s.horizontal_margin))
                .unwrap_or(0.0),
        ),
        TableQuery::VertMargin => DxfValue::Real(
            own.and_then(|o| o.vertical_cell_margin)
                .or(style.map(|s| s.vertical_margin))
                .unwrap_or(0.0),
        ),
        TableQuery::Style => DxfValue::Str(style.map_or_else(|| "Standard".into(), |s| s.name.clone())),
        TableQuery::InsertionPoint => {
            let p = &table.insertion_point;
            DxfValue::Point([p.x, p.y, p.z])
        }
        TableQuery::Text { row, col } => DxfValue::Str(
            table
                .cell_text(row, col)
                .ok_or_else(|| format!("The table has no cell at row {row}, column {col}"))?
                .to_string(),
        ),
        TableQuery::CellAlignment { row, col } => {
            let cell = table
                .rows
                .get(row)
                .and_then(|r| r.cells.get(col))
                .ok_or_else(|| format!("The table has no cell at row {row}, column {col}"))?;
            // The cell's own, else its row's, else the table style's row kind.
            let own = [cell.style.as_ref(), table.rows[row].style.as_ref()]
                .into_iter()
                .flatten()
                .find(|s| s.sets(Prop::ALIGNMENT))
                .map(|s| i64::from(s.alignment));
            DxfValue::Int(own.unwrap_or_else(|| {
                style.map_or(5, |s| style_row(s, row_kind(doc, table, row)).alignment as i64)
            }))
        }
        TableQuery::RowHeight(row) => {
            DxfValue::Real(table.rows.get(row).ok_or_else(|| format!("The table has no row {row}"))?.height)
        }
        TableQuery::ColumnWidth(col) => {
            DxfValue::Real(table.columns.get(col).ok_or_else(|| format!("The table has no column {col}"))?.width)
        }
        TableQuery::KindTextStyle(rows) => {
            let from_style = style.map(|s| style_row(s, kind_of(rows)));
            let (handle, name) = match kind_style(rows, Prop::TEXT_STYLE) {
                Some(s) => (s.text_style_handle, s.text_style_name.clone()),
                None => from_style.map_or((None, String::new()), |s| (s.text_style_handle, s.text_style_name)),
            };
            let by_handle = doc.text_styles.iter().find(|s| Some(s.handle) == handle).map(|s| s.name.clone());
            DxfValue::Str(by_handle.or(Some(name).filter(|n| !n.is_empty())).unwrap_or_else(|| "Standard".into()))
        }
        TableQuery::KindTextHeight(rows) => DxfValue::Real(match kind_style(rows, Prop::TEXT_HEIGHT) {
            Some(s) => s.text_height,
            None => style.map_or(0.0, |s| style_row(s, kind_of(rows)).text_height),
        }),
    })
}

/// The cell under `point`, seen along the table's normal: rows run down from the
/// insertion point, columns along the horizontal direction. A merged cell answers
/// with its top-left cell.
pub(crate) fn hit_test(table: &Table, point: Vector3) -> Option<(usize, usize)> {
    let normal = unit(table.normal).unwrap_or(Vector3::new(0.0, 0.0, 1.0));
    let across = unit(table.horizontal_direction).unwrap_or(Vector3::new(1.0, 0.0, 0.0));
    let up = normal.cross(&across);
    let offset = point - table.insertion_point;
    let x = offset.dot(&across);
    let y = -offset.dot(&up);
    let col = slot(table.columns.iter().map(|c| c.width), x)?;
    let row = slot(table.rows.iter().map(|r| r.height), y)?;
    let anchor = table
        .canonical_merged_ranges()
        .into_iter()
        .find(|r| (r.top_row..=r.bottom_row).contains(&row) && (r.left_col..=r.right_col).contains(&col))
        .map_or((row, col), |r| (r.top_row, r.left_col));
    Some(anchor)
}

fn unit(v: Vector3) -> Option<Vector3> {
    let length = v.dot(&v).sqrt();
    (length > 1e-12).then(|| Vector3::new(v.x / length, v.y / length, v.z / length))
}

/// Index of the span that holds `at`, the spans laid end to end from 0.
fn slot(sizes: impl Iterator<Item = f64>, at: f64) -> Option<usize> {
    if at < 0.0 {
        return None;
    }
    let mut end = 0.0;
    for (i, size) in sizes.enumerate() {
        end += size;
        if at <= end {
            return Some(i);
        }
    }
    None
}
