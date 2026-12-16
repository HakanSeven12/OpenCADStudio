//! How far a table's grips move: a row stops at the height of its text with
//! its margins, a column at its longest word. A smaller cell needs a smaller
//! text first.

use document::entities::Table;

use super::{cell_text_extents, fitted_row_heights, grip_frame, has_merged_cells, CellTextExtent};
use super::{CELL_GRIP_FILL, CELL_GRIP_LEFT, CELL_GRIP_TOP};

/// Glyph advances run a little past the ink the width is measured from.
const WORD_SLACK: f64 = 0.1;

/// Puts back what a grip drag took from `table` (dragged from `before`) past
/// its text, and grows the rows whose text wraps onto more lines in the
/// narrower columns, as the finished edit does. Lines the drag leaves alone
/// or that were already too small are not made larger for their words.
pub fn keep_grip_off_text(
    before: &Table,
    table: &mut Table,
    grip_id: usize,
    range: Option<(usize, usize, usize, usize)>,
    document: &document::Document,
) {
    if matches!(grip_id, 0 | 4 | CELL_GRIP_FILL)
        || before.rows.len() != table.rows.len()
        || before.columns.len() != table.columns.len()
    {
        return;
    }
    let first = range.map(|range| super::widen_to_merged(before, range));

    let old: Vec<f64> = before.columns.iter().map(|c| c.width).collect();
    let mut widths: Vec<f64> = table.columns.iter().map(|c| c.width).collect();
    if shrank(&old, &widths) {
        let dragged = widths.clone();
        let words = cell_text_extents(table, document, true, true);
        let mut floors = vec![0.0f64; widths.len()];
        let mut spans = Vec::new();
        for extent in &words {
            let need = word_width(extent);
            if extent.last_column == extent.column {
                floors[extent.column] = floors[extent.column].max(need);
            } else {
                spans.push((extent.column, extent.last_column, need));
            }
        }
        let shared = first
            .filter(|range| grip_id == CELL_GRIP_LEFT && range.1 > 0)
            .map(|range| range.1);
        hold(&old, &mut widths, &floors, &spans, shared);
        // The left line of the table moves its corner with the first column.
        if grip_id == 100 {
            let (_, horizontal, _) = grip_frame(table);
            let back = horizontal * (dragged[0] - widths[0]);
            table.insertion_point.x += back.x;
            table.insertion_point.y += back.y;
            table.insertion_point.z += back.z;
        }
        for (column, width) in table.columns.iter_mut().zip(&widths) {
            column.width = *width;
        }
    }

    let needed = fitted_row_heights(table, document);
    let old: Vec<f64> = before.rows.iter().map(|r| r.height).collect();
    let mut heights: Vec<f64> = table.rows.iter().map(|r| r.height).collect();
    if shrank(&old, &heights) {
        // `needed` has the single cells; only merged ones need another look.
        let extents = if has_merged_cells(table) {
            cell_text_extents(table, document, false, false)
        } else {
            Vec::new()
        };
        let spans: Vec<_> = extents
            .iter()
            .filter(|extent| extent.last_row > extent.row && !extent.empty)
            .map(|extent| {
                let margins = extent.drawn_margins[0] + extent.drawn_margins[1];
                (extent.row, extent.last_row, extent.height + margins)
            })
            .collect();
        let shared = first
            .filter(|range| grip_id == CELL_GRIP_TOP && range.0 > 0)
            .map(|range| range.0);
        hold(&old, &mut heights, &needed, &spans, shared);
    }
    for ((row, height), need) in table.rows.iter_mut().zip(heights).zip(needed) {
        row.height = height.max(need);
    }
}

/// The narrowest column that keeps a cell's words whole.
fn word_width(extent: &CellTextExtent) -> f64 {
    let ink = if extent.empty {
        extent.text_height
    } else {
        extent.ink[0] + WORD_SLACK * extent.text_height
    };
    ink + extent.side_margins[0] + extent.side_margins[1]
}

fn shrank(before: &[f64], after: &[f64]) -> bool {
    before.iter().zip(after).any(|(b, a)| *a < b - 1e-9)
}

/// Raises the lines (row heights or column widths) the drag shrank to their
/// floor, or to their old size when that was already less. `spans` are the
/// merged cells: first line, last line and the size they need together.
/// `shared` is the line after an edge two lines share: what one gets back,
/// the other gives.
fn hold(
    before: &[f64],
    after: &mut [f64],
    floors: &[f64],
    spans: &[(usize, usize, f64)],
    shared: Option<usize>,
) {
    let dragged = after.to_vec();
    for line in 0..after.len() {
        if after[line] < before[line] {
            after[line] = after[line].max(floors[line].min(before[line]));
        }
    }
    for &(first, last, need) in spans {
        let last = last.min(after.len() - 1);
        let mut missing = need - after[first..=last].iter().sum::<f64>();
        for line in (first..=last).rev() {
            if missing <= 0.0 {
                break;
            }
            let back = (before[line] - after[line]).clamp(0.0, missing);
            after[line] += back;
            missing -= back;
        }
    }
    if let Some(line) = shared {
        let back = [line - 1, line].map(|at| after[at] - dragged[at]);
        after[line - 1] -= back[1];
        after[line] -= back[0];
    }
}
