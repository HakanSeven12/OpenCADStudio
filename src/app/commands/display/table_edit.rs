//! TABLE: the structure and the cells of the selected tables.

use super::*;

/// One edit TABLE makes to the selected tables.
enum TableAction {
    Cell(usize, usize, String),
    InsertRow(usize),
    DeleteRow(usize),
    InsertColumn(usize),
    DeleteColumn(usize),
    Merge(usize, usize, usize, usize),
    Unmerge(usize, usize),
    RowHeight(usize, f64),
    ColumnWidth(usize, f64),
    Lock(usize, usize, bool),
    Block(usize, usize, String),
    Formula(usize, usize, String),
    Field(usize, usize, document::Handle),
}

impl TableAction {
    /// The edit the words after TABLE ask for.
    fn parse(rest: &str) -> Option<Self> {
        let words: Vec<&str> = rest.split_whitespace().collect();
        // Row and column numbers are counts; heights and widths lengths.
        let integer = |index: usize| {
            words.get(index).and_then(|value| {
                crate::entities::entry::parse_entry(value, crate::entities::entry::EntryKind::Count)
                    .ok()
                    .filter(|n| *n >= 0.0)
                    .map(|n| n as usize)
            })
        };
        let real = |index: usize| {
            words
                .get(index)
                .and_then(|value| crate::entities::common::parse_length(value))
        };
        match words
            .first()
            .map(|word| word.to_ascii_uppercase())
            .as_deref()
        {
            Some("CELL") => {
                let parts: Vec<&str> = rest.splitn(4, char::is_whitespace).collect();
                match (integer(1), integer(2)) {
                    (Some(row), Some(column)) => Some(Self::Cell(
                        row,
                        column,
                        parts.get(3).copied().unwrap_or("").to_string(),
                    )),
                    _ => None,
                }
            }
            Some("INSERTROW") => integer(1).map(Self::InsertRow),
            Some("DELETEROW") => integer(1).map(Self::DeleteRow),
            Some("INSERTCOLUMN") | Some("INSERTCOL") => integer(1).map(Self::InsertColumn),
            Some("DELETECOLUMN") | Some("DELETECOL") => integer(1).map(Self::DeleteColumn),
            Some("MERGE") => match (integer(1), integer(2), integer(3), integer(4)) {
                (Some(r1), Some(c1), Some(r2), Some(c2)) => Some(Self::Merge(r1, c1, r2, c2)),
                _ => None,
            },
            Some("UNMERGE") => match (integer(1), integer(2)) {
                (Some(row), Some(column)) => Some(Self::Unmerge(row, column)),
                _ => None,
            },
            Some("ROWHEIGHT") => match (integer(1), real(2)) {
                (Some(row), Some(height)) if height > 0.0 => Some(Self::RowHeight(row, height)),
                _ => None,
            },
            Some("COLUMNWIDTH") | Some("COLWIDTH") => match (integer(1), real(2)) {
                (Some(column), Some(width)) if width > 0.0 => {
                    Some(Self::ColumnWidth(column, width))
                }
                _ => None,
            },
            Some("LOCK") => match (integer(1), integer(2), words.get(3)) {
                (Some(row), Some(column), Some(value)) => Some(Self::Lock(
                    row,
                    column,
                    !value.eq_ignore_ascii_case("OFF"),
                )),
                _ => None,
            },
            Some("BLOCK") => {
                let parts: Vec<&str> = rest.splitn(4, char::is_whitespace).collect();
                match (integer(1), integer(2), parts.get(3)) {
                    (Some(row), Some(column), Some(name)) if !name.trim().is_empty() => {
                        Some(Self::Block(row, column, name.trim().to_string()))
                    }
                    _ => None,
                }
            }
            Some("FORMULA") => {
                let parts: Vec<&str> = rest.splitn(4, char::is_whitespace).collect();
                match (integer(1), integer(2), parts.get(3)) {
                    (Some(row), Some(column), Some(expression)) if !expression.trim().is_empty() => {
                        Some(Self::Formula(
                            row,
                            column,
                            expression.trim().to_string(),
                        ))
                    }
                    _ => None,
                }
            }
            Some("FIELD") => match (integer(1), integer(2), words.get(3)) {
                (Some(row), Some(column), Some(value)) => {
                    u64::from_str_radix(value.trim_start_matches("0x"), 16)
                        .ok()
                        .map(|handle| Self::Field(row, column, document::Handle::new(handle)))
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// Makes the edit; whether it changed the table. `block` is the
    /// definition a BLOCK edit places.
    fn apply(&self, table: &mut document::entities::Table, block: Option<document::Handle>) -> bool {
        let mut changed = false;
        match self {
            Self::Cell(row, column, text) => {
                if let Some(cell) = table.cell_mut(*row, *column) {
                    use document::entities::table::CellStateFlags;
                    if !cell.state.intersects(
                        CellStateFlags::CONTENT_LOCKED | CellStateFlags::CONTENT_READ_ONLY,
                    ) {
                        cell.set_text(text);
                        changed = true;
                    }
                }
            }
            Self::InsertRow(row) if *row <= table.row_count() => {
                if table.row_count() == 0 {
                    table.insert_row(*row);
                    table.set_row_height(*row, 0.5);
                } else {
                    let source = (*row).min(table.row_count() - 1);
                    crate::entities::table::insert_rows_like(table, source, *row, 1);
                }
                changed = true;
            }
            Self::DeleteRow(row) if table.row_count() > 1 && *row < table.row_count() => {
                table.remove_row(*row);
                changed = true;
            }
            Self::InsertColumn(column) if *column <= table.column_count() => {
                if table.column_count() == 0 {
                    table.insert_column(*column, 2.0);
                } else {
                    let source = (*column).min(table.column_count() - 1);
                    crate::entities::table::insert_columns_like(table, source, *column, 1);
                }
                changed = true;
            }
            Self::DeleteColumn(column)
                if table.column_count() > 1 && *column < table.column_count() =>
            {
                table.remove_column(*column);
                changed = true;
            }
            Self::Merge(r1, c1, r2, c2)
                if *r1 < table.row_count()
                    && *r2 < table.row_count()
                    && *c1 < table.column_count()
                    && *c2 < table.column_count() =>
            {
                table.merge_cells(document::entities::table::CellRange::new(
                    (*r1).min(*r2),
                    (*c1).min(*c2),
                    (*r1).max(*r2),
                    (*c1).max(*c2),
                ));
                changed = true;
            }
            Self::Unmerge(row, column) => {
                table.unmerge_cell(*row, *column);
                changed = true;
            }
            Self::RowHeight(row, height) if *row < table.row_count() => {
                table.set_row_height(*row, *height);
                changed = true;
            }
            Self::ColumnWidth(column, width) if *column < table.column_count() => {
                table.set_column_width(*column, *width);
                changed = true;
            }
            Self::Lock(row, column, locked) => {
                if let Some(cell) = table.cell_mut(*row, *column) {
                    use document::entities::table::CellStateFlags;
                    cell.state.set(CellStateFlags::CONTENT_LOCKED, *locked);
                    cell.state.set(CellStateFlags::FORMAT_LOCKED, *locked);
                    changed = true;
                }
            }
            Self::Block(row, column, _) => {
                if let (Some(handle), Some(cell)) = (block, table.cell_mut(*row, *column)) {
                    use document::entities::table::{CellContent, CellStateFlags, CellType};
                    if !cell.state.intersects(
                        CellStateFlags::CONTENT_LOCKED | CellStateFlags::CONTENT_READ_ONLY,
                    ) {
                        cell.contents.clear();
                        cell.contents.push(CellContent::block(handle));
                        cell.cell_type = CellType::Block;
                        changed = true;
                    }
                }
            }
            Self::Formula(row, column, expression) => {
                if let Some(cell) = table.cell_mut(*row, *column) {
                    use document::entities::table::CellStateFlags;
                    if !cell.state.intersects(
                        CellStateFlags::CONTENT_LOCKED | CellStateFlags::CONTENT_READ_ONLY,
                    ) {
                        let formula = if expression.starts_with('=') {
                            expression.clone()
                        } else {
                            format!("={expression}")
                        };
                        cell.set_text(&formula);
                        changed = true;
                    }
                }
            }
            Self::Field(row, column, field_handle) => {
                let mut attached = false;
                if let Some(cell) = table.cell_mut(*row, *column) {
                    use document::entities::table::{CellContent, CellStateFlags, CellType};
                    if !cell.state.intersects(
                        CellStateFlags::CONTENT_LOCKED | CellStateFlags::CONTENT_READ_ONLY,
                    ) {
                        let mut content = CellContent::text("");
                        content.field_handle = Some(*field_handle);
                        cell.contents.clear();
                        cell.contents.push(content);
                        cell.cell_type = CellType::Text;
                        attached = true;
                    }
                }
                if attached {
                    if !table.field_handles.contains(field_handle) {
                        table.field_handles.push(*field_handle);
                    }
                    changed = true;
                }
            }
            _ => {}
        }
        changed
    }

    /// The rows or columns that moved, for the formulas that point at them.
    fn line_edit(&self) -> Option<crate::entities::table::TableLineEdit> {
        use crate::entities::table::TableLineEdit;
        match self {
            Self::InsertRow(row) => {
                Some(TableLineEdit::InsertRows { at: *row, count: 1 })
            }
            Self::DeleteRow(row) => Some(TableLineEdit::DeleteRows {
                first: *row,
                last: *row,
            }),
            Self::InsertColumn(column) => Some(TableLineEdit::InsertColumns {
                at: *column,
                count: 1,
            }),
            Self::DeleteColumn(column) => Some(TableLineEdit::DeleteColumns {
                first: *column,
                last: *column,
            }),
            _ => None,
        }
    }
}

/// ── TABLE structure and cell editing ───────────────────────────────
pub(super) fn start_table_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd.trim_start_matches("TABLE").trim();
    let Some(action) = TableAction::parse(rest) else {
        app.command_line.push_error(
            crate::t!("Usage: TABLE CELL | INSERTROW | DELETEROW | INSERTCOL | DELETECOL | MERGE | UNMERGE | ROWHEIGHT | COLWIDTH | LOCK | BLOCK | FORMULA | FIELD").as_ref(),
        );
        return Some(Task::none());
    };
    let selected_handles: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .map(|(handle, _)| *handle)
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .collect();
    if selected_handles.is_empty() {
        app.command_line
            .push_error(crate::t!("TABLE: select a table first.").as_ref());
        return Some(Task::none());
    }
    let block_handle = if let TableAction::Block(_, _, name) = &action {
        app.tabs[i]
            .scene
            .session
            .document
            .block_records
            .iter()
            .find(|record| record.name.eq_ignore_ascii_case(name))
            .map(|record| record.handle)
    } else {
        None
    };
    if matches!(action, TableAction::Block(_, _, _)) && block_handle.is_none() {
        app.command_line
            .push_error(crate::t!("TABLE: block definition not found.").as_ref());
        return Some(Task::none());
    }
    if let TableAction::Field(_, _, field_handle) = &action {
        if !app.tabs[i]
            .scene
            .session
            .document
            .fields
            .contains_key(field_handle)
        {
            app.command_line
                .push_error(crate::t!("TABLE: field handle not found.").as_ref());
            return Some(Task::none());
        }
    }
    app.push_undo_snapshot(i, "TABLE EDIT");
    let mut changed = false;
    for handle in &selected_handles {
        let Some(document::EntityType::Table(table)) =
            app.tabs[i].scene.session.document.get_entity_mut(*handle)
        else {
            continue;
        };
        if action.apply(table, block_handle) {
            // The stored picture no longer shows the cells: draw
            // from them, and redraw the picture.
            table.block_record_handle = None;
            // The table's formulas follow their cells, as in a
            // spreadsheet.
            if let Some(edit) = action.line_edit() {
                crate::entities::table::remap_table_formulas(
                    &mut app.tabs[i].scene.session.document,
                    *handle,
                    edit,
                );
            }
            changed = true;
        }
    }
    if changed {
        app.invalidate_property_targets(i, &selected_handles);
        app.tabs[i].dirty = true;
        app.refresh_properties();
        app.command_line
            .push_output(crate::t!("TABLE: edit applied.").as_ref());
    } else {
        app.command_line.push_error(
            crate::t!("TABLE: row/column is out of range or the cell is locked.").as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}
