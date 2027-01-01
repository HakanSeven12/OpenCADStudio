//! Grips of a picked cell range: moving its edges and filling cells from it.

use super::*;

/// Grip ids of a picked cell range: its left, right, top and bottom edge
/// midpoints (column width / row height) and the fill diamond at the
/// bottom-right corner. Far above the column grips (`101 + column`).
pub const CELL_GRIP_LEFT: usize = 0x7fff_ff00;
pub const CELL_GRIP_RIGHT: usize = CELL_GRIP_LEFT + 1;
pub const CELL_GRIP_TOP: usize = CELL_GRIP_LEFT + 2;
pub const CELL_GRIP_BOTTOM: usize = CELL_GRIP_LEFT + 3;
pub const CELL_GRIP_FILL: usize = CELL_GRIP_LEFT + 4;

/// The picked range's edges along and down the table: (x0, x1, y0, y1).
pub(super) fn cell_range_edges(table: &Table, range: (usize, usize, usize, usize)) -> (f64, f64, f64, f64) {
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
pub(super) fn cell_grip_point(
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
pub(super) fn copy_content_format(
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
