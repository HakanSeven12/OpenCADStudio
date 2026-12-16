//! New table rows and columns made like the ones beside them. Every way of
//! adding rows or columns goes through here: a bare new cell sets no text
//! height of its own, so it takes the table style's, which can be many times
//! the height of the table's rows.

use document::entities::table::{CellRange, TableCell, TableRow};
use document::entities::Table;

/// A blank cell carrying `cell`'s own style and state, not its content.
/// A text or field cell's format stays (its text height among it), as
/// empty text: without it the blank cell is measured at the table style's
/// height and its row grows. A field (a formula column's sum) is not copied.
fn blank_like(cell: &TableCell) -> TableCell {
    use document::entities::table::TableCellContentType as Kind;
    let mut blank = TableCell::new();
    blank.style = cell.style.clone();
    blank.state = cell.state;
    if let Some(content) = cell.contents.first().filter(|content| {
        content.block_handle.is_none() && matches!(content.content_type, Kind::Value | Kind::Field)
    }) {
        let mut content = content.clone();
        content.content_type = Kind::Value;
        content.field_handle = None;
        blank.contents = vec![content];
        blank.set_text("");
    }
    blank
}

/// The blank cell for a new row or column beside cell (`row`, `column`).
/// A cell hidden under a merge holds no content: its blank takes the format
/// of the merge's first cell, which shows there. Without one the new cell,
/// no longer under the merge, was measured at the table style's height
/// and its row grew several times over.
fn blank_at(t: &Table, merged: &[CellRange], row: usize, column: usize) -> TableCell {
    let Some(cell) = t.cell(row, column) else {
        return TableCell::default();
    };
    let mut blank = blank_like(cell);
    if blank.contents.is_empty() {
        if let Some(owner) = merged
            .iter()
            .find(|range| range.contains(row, column))
            .and_then(|range| t.cell(range.top_row, range.left_col))
        {
            blank.contents = blank_like(owner).contents;
        }
    }
    blank
}

/// A row like row `source` (height, style, cell styles) without its content.
pub fn row_like(t: &Table, source: usize) -> TableRow {
    let merged = t.canonical_merged_ranges();
    let mut row = t.rows[source].clone();
    for (column, cell) in row.cells.iter_mut().enumerate() {
        *cell = blank_at(t, &merged, source, column);
    }
    row
}

/// `n` rows like row `source` (no content) inserted at `at`: as many rows
/// as the picked cells span.
pub fn insert_rows_like(t: &mut Table, source: usize, at: usize, n: usize) {
    if source >= t.rows.len() {
        return;
    }
    let row = row_like(t, source);
    // At the end no merge or break moves: thousands of rows go in at once.
    if at == t.rows.len() {
        t.rows.extend(std::iter::repeat_n(row, n));
        return;
    }
    for _ in 0..n {
        t.insert_row(at);
        t.rows[at] = row.clone();
    }
}

/// `n` columns like column `source` (width, style, blank cells) inserted at
/// `at`: as many columns as the picked cells span.
pub fn insert_columns_like(t: &mut Table, source: usize, at: usize, n: usize) {
    if source >= t.columns.len() {
        return;
    }
    let mut column = t.columns[source].clone();
    column.name.clear();
    // Rows read from a file can be short of cells.
    let merged = t.canonical_merged_ranges();
    let cells: Vec<TableCell> = (0..t.rows.len())
        .map(|row| blank_at(t, &merged, row, source))
        .collect();
    if at == t.columns.len() {
        for (row, cell) in t.rows.iter_mut().zip(cells) {
            row.cells.resize(at, TableCell::new());
            row.cells.extend(std::iter::repeat_n(cell, n));
        }
        t.columns.extend(std::iter::repeat_n(column, n));
        return;
    }
    for _ in 0..n {
        t.insert_column(at, column.width);
        t.columns[at] = column.clone();
        for (row, cell) in t.rows.iter_mut().zip(&cells) {
            if let Some(slot) = row.cells.get_mut(at) {
                *slot = cell.clone();
            }
        }
    }
}
