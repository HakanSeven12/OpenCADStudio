//! Table cells copied with Ctrl+C and put into other cells with Ctrl+V: the
//! cells as they are, and their text as a spreadsheet reads it.

use document::entities::mtext_format::parse_mtext;
use document::entities::table::{CellContent, CellStateFlags, TableCell, TableCellContentType};
use document::{Document, EntityType, Handle};

use super::{
    cell_formula_format, cell_formula_text, content_display_value, copy_content_format,
    shift_formula_references, typed_formula_to_field_with_format, widen_to_merged,
};

/// A range of cells (top row, left column, bottom row, right column).
type Range = (usize, usize, usize, usize);

#[derive(Clone, Debug)]
struct CopiedCell {
    /// Where it was copied from.
    at: (usize, usize),
    cell: TableCell,
    /// The text the cell shows, with its formatting codes.
    shown: String,
    /// A formula cell's formula and number format.
    formula: Option<(String, Option<String>)>,
}

/// Cells copied from a table, by row. A cell hidden under a merge is `None`.
#[derive(Clone, Debug)]
pub struct CopiedCells {
    rows: Vec<Vec<Option<CopiedCell>>>,
}

impl CopiedCells {
    /// The cells of `range` in the table `handle`.
    pub fn read(document: &Document, handle: Handle, range: Range) -> Option<Self> {
        let EntityType::Table(table) = document.get_entity(handle)? else {
            return None;
        };
        let (r0, c0, r1, c1) = widen_to_merged(table, range);
        let copy = |row: usize, column: usize| {
            let cell = table.cell(row, column)?;
            let owner = widen_to_merged(table, (row, column, row, column));
            if (owner.0, owner.1) != (row, column) {
                return None;
            }
            Some(CopiedCell {
                at: (row, column),
                cell: cell.clone(),
                shown: match cell.contents.first() {
                    Some(content) if content.block_handle.is_none() => {
                        content_display_value(document, table, content)
                    }
                    _ => String::new(),
                },
                formula: cell_formula_text(document, table, row, column)
                    .map(|formula| (formula, cell_formula_format(document, table, row, column))),
            })
        };
        Some(Self {
            rows: (r0..=r1)
                .map(|row| (c0..=c1).map(|column| copy(row, column)).collect())
                .collect(),
        })
    }

    /// The cells as tabbed lines, the way a spreadsheet copies them: a cell
    /// with a line break or a tab is in quotes.
    pub fn text(&self) -> String {
        let cell = |cell: &Option<CopiedCell>| {
            let text = cell
                .as_ref()
                .map(|cell| parse_mtext(&cell.shown, true).to_plain_text())
                .unwrap_or_default();
            if text.contains(['\t', '\n', '\r']) {
                format!("\"{}\"", text.replace('"', "\"\""))
            } else {
                text
            }
        };
        let rows: Vec<String> = self
            .rows
            .iter()
            .map(|row| row.iter().map(cell).collect::<Vec<_>>().join("\t"))
            .collect();
        rows.join("\n")
    }

    /// The cells each copied cell goes into when pasted over `range`: one
    /// cell fills the range, more go in from its top left. Cells outside
    /// the table, hidden under a merge or locked are left out.
    fn targets(&self, document: &Document, handle: Handle, range: Range) -> Vec<(usize, usize, &CopiedCell)> {
        let Some(EntityType::Table(table)) = document.get_entity(handle) else {
            return Vec::new();
        };
        let (r0, c0, r1, c1) = widen_to_merged(table, range);
        let cells: Vec<&CopiedCell> = self.rows.iter().flatten().flatten().collect();
        let places: Vec<(usize, usize, &CopiedCell)> = match cells.as_slice() {
            [only] => (r0..=r1)
                .flat_map(|row| (c0..=c1).map(move |column| (row, column, *only)))
                .collect(),
            _ => self
                .rows
                .iter()
                .enumerate()
                .flat_map(|(r, row)| {
                    row.iter()
                        .enumerate()
                        .filter_map(move |(c, cell)| Some((r0 + r, c0 + c, cell.as_ref()?)))
                })
                .collect(),
        };
        places
            .into_iter()
            .filter(|&(row, column, _)| {
                let owner = widen_to_merged(table, (row, column, row, column));
                (owner.0, owner.1) == (row, column)
                    && table.cell(row, column).is_some_and(|cell| {
                        !cell.state.intersects(
                            CellStateFlags::CONTENT_LOCKED | CellStateFlags::CONTENT_READ_ONLY,
                        )
                    })
            })
            .collect()
    }

    /// Whether pasting over `range` changes a cell.
    pub fn fits(&self, document: &Document, handle: Handle, range: Range) -> bool {
        !self.targets(document, handle, range).is_empty()
    }

    /// Puts the cells into the table `handle` over `range`. A formula goes
    /// in with its references moved along, as a fill does. The format comes
    /// along in the drawing the cells were copied from (`same_drawing`);
    /// another drawing has other text styles and blocks, so there the cells
    /// keep their own format and a block is left out.
    pub fn paste(&self, document: &mut Document, handle: Handle, range: Range, same_drawing: bool) {
        let targets: Vec<(usize, usize, CopiedCell)> = self
            .targets(document, handle, range)
            .into_iter()
            .map(|(row, column, cell)| (row, column, cell.clone()))
            .collect();
        for (row, column, source) in &targets {
            let Some(EntityType::Table(table)) = document.get_entity_mut(handle) else {
                return;
            };
            table.block_record_handle = None;
            let Some(target) = table.cell_mut(*row, *column) else {
                continue;
            };
            let from = source.cell.contents.first();
            let block = from.is_some_and(|content| content.block_handle.is_some());
            let keeps_format = !same_drawing
                || target
                    .state
                    .intersects(CellStateFlags::FORMAT_LOCKED | CellStateFlags::FORMAT_READ_ONLY);
            if !keeps_format {
                target.style = source.cell.style.clone();
            }
            if block {
                if same_drawing {
                    target.contents = source.cell.contents.clone();
                    target.cell_type = source.cell.cell_type;
                }
                continue;
            }
            let moved = source.formula.as_ref().and_then(|(formula, _)| {
                shift_formula_references(
                    formula,
                    *row as isize - source.at.0 as isize,
                    *column as isize - source.at.1 as isize,
                )
            });
            target.set_text(moved.as_deref().unwrap_or(&source.shown));
            if let (Some(from), Some(to)) = (from, target.contents.first_mut()) {
                if !keeps_format {
                    copy_content_format(from, to);
                }
                if is_value(from) {
                    to.value = from.value.clone();
                }
            }
        }
        document.prune_table_fields(handle);
        // Once every cell is in, so the formulas count the pasted values.
        for (row, column, source) in &targets {
            if let Some((_, format)) = &source.formula {
                typed_formula_to_field_with_format(
                    document,
                    handle,
                    *row,
                    *column,
                    format.as_deref(),
                );
            }
        }
    }
}

/// Content that holds its value itself, not through a field.
fn is_value(content: &CellContent) -> bool {
    content.content_type == TableCellContentType::Value && content.field_handle.is_none()
}
