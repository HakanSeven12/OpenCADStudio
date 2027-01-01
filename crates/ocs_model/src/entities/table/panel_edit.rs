//! The edits the Properties palette makes on a table or its picked cells.

use super::panel::range_owner_cells;
use super::*;
use crate::entities::common::{parse_prop, PropKind};
use document::entities::table::{
    BreakFlowDirection, BreakOptionFlags, CellStateFlags, CellStyle, CellStylePropertyFlags,
    CellType, CellValueType,
};

/// Sets `field` of the table, or of its current cell or picked cells.
pub(super) fn apply(table: &mut Table, field: &str, value: &str) {
    if apply_to_picked(table, field, value)
        || apply_break_option(table, field, value)
        || apply_style_override(table, field, value)
    {
        return;
    }
    let cell_index = prop_current_cell();
    let columns = table.columns.len();
    let cell_position = (columns > 0).then_some((cell_index / columns, cell_index % columns));
    if let Some(position) = cell_position {
        if apply_to_cell(table, position, field, value) {
            return;
        }
    }
    let kind = match field {
        "tbl_direction" => PropKind::Angle,
        "tbl_rows" | "tbl_cols" => PropKind::Factor,
        _ => PropKind::Length,
    };
    let Some(number) = parse_prop(value, kind) else {
        if field == "tbl_break_direction" {
            set_break_direction(table, value);
        }
        return;
    };
    if field.starts_with("tbl_cell_") {
        if let Some(position) = cell_position {
            apply_cell_number(table, position, field, number);
        }
    } else if field.starts_with("tbl_break_") {
        apply_break_number(table, field, number);
    } else {
        apply_table_number(table, field, number);
    }
}

/// Sets `field` for a picked range of cells. False when no range is picked or
/// the field is not one of a range.
fn apply_to_picked(table: &mut Table, field: &str, value: &str) -> bool {
    // A picked range shows its whole width and height: a new value
    // scales the range's columns (rows) together to reach it.
    if matches!(field, "tbl_cell_width" | "tbl_cell_height")
        && !table.rows.is_empty()
        && !table.columns.is_empty()
    {
        if let (Some(range), Some(number)) = (
            prop_cell_range(),
            parse_prop(value, PropKind::Length).filter(|n| *n > 0.0),
        ) {
            let (r0, c0, r1, c1) = widen_to_merged(table, range);
            let several = range_owner_cells(table, range).len() >= 2;
            let sizes: Vec<&mut f64> = if field == "tbl_cell_width" {
                table.columns[c0..=c1]
                    .iter_mut()
                    .map(|c| &mut c.width)
                    .collect()
            } else {
                table.rows[r0..=r1]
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
                return true;
            }
            let span: f64 = sizes.iter().map(|size| **size).sum();
            if span > 1e-12 {
                for size in sizes {
                    *size *= number / span;
                }
            }
            return true;
        }
    }
    // A picked range: the value goes into every picked cell.
    if field.starts_with("tbl_cell_") && value != "toggle" {
        if let Some(range) = prop_cell_range() {
            let (r0, c0, r1, c1) = widen_to_merged(table, range);
            let columns = table.columns.len();
            if (r0, c0) != (r1, c1) && columns > 0 {
                let saved = prop_current_cell();
                set_prop_cell_range(None);
                for row in r0..=r1 {
                    for column in c0..=c1 {
                        let (o0, oc, _, _) = widen_to_merged(table, (row, column, row, column));
                        if (o0, oc) != (row, column) {
                            continue;
                        }
                        set_prop_current_cell(row * columns + column);
                        apply(table, field, value);
                    }
                }
                set_prop_current_cell(saved);
                set_prop_cell_range(Some(range));
                return true;
            }
        }
    }
    false
}

/// Switches one of the table break options. False for another field.
fn apply_break_option(table: &mut Table, field: &str, value: &str) -> bool {
    let flag = match field {
        "tbl_break_enabled" => BreakOptionFlags::ENABLE_BREAKS,
        "tbl_break_repeat_top" => BreakOptionFlags::REPEAT_TOP_LABELS,
        "tbl_break_repeat_bottom" => BreakOptionFlags::REPEAT_BOTTOM_LABELS,
        "tbl_break_manual_positions" => BreakOptionFlags::ALLOW_MANUAL_POSITIONS,
        "tbl_break_manual_heights" => BreakOptionFlags::ALLOW_MANUAL_HEIGHTS,
        _ => return false,
    };
    if flag != BreakOptionFlags::ENABLE_BREAKS
        && !table.break_options.contains(BreakOptionFlags::ENABLE_BREAKS)
    {
        return true;
    }
    let on = if value == "toggle" {
        !table.break_options.contains(flag)
    } else {
        value == "true"
    };
    table.break_options.set(flag, on);
    table.break_ranges.clear();
    true
}

fn set_break_direction(table: &mut Table, value: &str) {
    if !table.break_options.contains(BreakOptionFlags::ENABLE_BREAKS)
        || table
            .break_options
            .contains(BreakOptionFlags::ALLOW_MANUAL_POSITIONS)
    {
        return;
    }
    table.break_flow_direction = match value.trim().to_ascii_uppercase().as_str() {
        "LEFT" => BreakFlowDirection::Left,
        "DOWN" | "VERTICAL" => BreakFlowDirection::Vertical,
        _ => BreakFlowDirection::Right,
    };
    table.break_ranges.clear();
}

/// Sets what the table overrides of its style's rows and direction. False
/// for another field.
fn apply_style_override(table: &mut Table, field: &str, value: &str) -> bool {
    match field {
        "tbl_title_suppressed" | "tbl_header_suppressed" => {
            let style = table
                .legacy_style_override
                .get_or_insert_with(Default::default);
            let (bit, suppressed) = if field == "tbl_title_suppressed" {
                (0x0001, &mut style.title_suppressed)
            } else {
                (0x0002, &mut style.header_suppressed)
            };
            *suppressed = Some(if value == "toggle" {
                !suppressed.unwrap_or(false)
            } else {
                value == "true"
            });
            style.flags |= bit;
            table.override_flag = true;
        }
        "tbl_flow_direction" => {
            let up = value.trim().eq_ignore_ascii_case("up");
            let style = table.base_style.get_or_insert_with(Default::default);
            style
                .property_flags
                .set(CellStylePropertyFlags::FLOW_DIRECTION_BOTTOM_TO_TOP, up);
            let legacy = table
                .legacy_style_override
                .get_or_insert_with(Default::default);
            legacy.flags |= 0x0004;
            legacy.flow_direction = Some(if up { 1 } else { 0 });
            table.override_flag = true;
        }
        _ => return false,
    }
    true
}

fn cell_state(table: &Table, (row, column): (usize, usize)) -> CellStateFlags {
    table
        .cell(row, column)
        .map(|cell| cell.state)
        .unwrap_or_default()
}

fn format_editable(state: CellStateFlags) -> bool {
    !state.intersects(CellStateFlags::FORMAT_LOCKED | CellStateFlags::FORMAT_READ_ONLY)
}

/// Sets a property of one cell that is no plain number. False for a field
/// that is none of these; a locked cell keeps what it has.
fn apply_to_cell(
    table: &mut Table,
    position: (usize, usize),
    field: &str,
    value: &str,
) -> bool {
    let (row, column) = position;
    let state = cell_state(table, position);
    match field {
        "tbl_cell_text" | "tbl_cell_type" => {
            let locked = CellStateFlags::CONTENT_LOCKED | CellStateFlags::CONTENT_READ_ONLY;
            if !state.intersects(locked) {
                if let Some(cell) = table.cell_mut(row, column) {
                    if field == "tbl_cell_text" {
                        cell.set_text(value);
                    } else {
                        cell.cell_type = if value.trim().eq_ignore_ascii_case("block") {
                            CellType::Block
                        } else {
                            CellType::Text
                        };
                    }
                }
            }
        }
        "tbl_cell_lock" | "tbl_cell_locked" => {
            let immutable = CellStateFlags::CONTENT_READ_ONLY | CellStateFlags::FORMAT_READ_ONLY;
            if !state.intersects(immutable) {
                lock_cell(table, position, field, value);
            }
        }
        "tbl_cell_style_name" | "tbl_cell_row_style" | "tbl_cell_column_style" => {
            let id = match value.trim().to_ascii_lowercase().as_str() {
                "title" => 1,
                "header" => 2,
                "data" => 3,
                _ => 0,
            };
            match field {
                "tbl_cell_style_name" if format_editable(state) => {
                    if let Some(cell) = table.cell_mut(row, column) {
                        cell.style_id = id;
                    }
                }
                "tbl_cell_row_style" if id > 0 => {
                    if let Some(target) = table.rows.get_mut(row) {
                        target.style_id = id;
                    }
                }
                "tbl_cell_column_style" => {
                    if let Some(target) = table.columns.get_mut(column) {
                        target.style_id = id;
                    }
                }
                _ => {}
            }
        }
        "tbl_cell_alignment" | "tbl_cell_text_style" | "tbl_cell_rotation"
        | "tbl_cell_data_type" | "tbl_cell_data_category" | "tbl_cell_format" => {
            if format_editable(state) {
                format_cell_text(table, position, field, value);
            }
        }
        "tbl_cell_fill" | "tbl_cell_bg" => {
            if format_editable(state) {
                fill_cell(table, position, field, value);
            }
        }
        "tbl_cell_border_top"
        | "tbl_cell_border_right"
        | "tbl_cell_border_bottom"
        | "tbl_cell_border_left" => {
            if format_editable(state) {
                show_cell_border(table, position, field, value);
            }
        }
        "tbl_cell_border_color" => {
            if let Some(color) = parse_cell_color(value).filter(|_| format_editable(state)) {
                table.edit_cell_borders(row, column, |border| {
                    border.color = color;
                    document::entities::table::BorderPropertyFlags::COLOR
                });
            }
        }
        _ => return false,
    }
    true
}

/// Locks the content or the format of a cell, or both.
fn lock_cell(table: &mut Table, (row, column): (usize, usize), field: &str, value: &str) {
    let Some(cell) = table.cell_mut(row, column) else {
        return;
    };
    let (content, format) = if field == "tbl_cell_lock" {
        let text = value.trim().to_ascii_lowercase();
        let both = text.starts_with("content and");
        (
            both || text.starts_with("content"),
            both || text.starts_with("format"),
        )
    } else {
        let locked = if value == "toggle" {
            !cell
                .state
                .intersects(CellStateFlags::CONTENT_LOCKED | CellStateFlags::FORMAT_LOCKED)
        } else {
            value == "true"
        };
        (locked, locked)
    };
    cell.state.set(CellStateFlags::CONTENT_LOCKED, content);
    cell.state.set(CellStateFlags::FORMAT_LOCKED, format);
}

/// Sets how a cell shows its text and value.
fn format_cell_text(table: &mut Table, (row, column): (usize, usize), field: &str, value: &str) {
    let Some(cell) = table.cell_mut(row, column) else {
        return;
    };
    match field {
        "tbl_cell_alignment" => {
            let style = cell.style.get_or_insert_with(CellStyle::new);
            style.alignment = match value.trim().to_ascii_uppercase().as_str() {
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
            style
                .property_flags
                .insert(CellStylePropertyFlags::ALIGNMENT);
        }
        "tbl_cell_text_style" => {
            let style = cell.style.get_or_insert_with(CellStyle::new);
            style.text_style_name = value.trim().to_string();
            style
                .property_flags
                .insert(CellStylePropertyFlags::TEXT_STYLE);
        }
        "tbl_cell_rotation" => {
            if let Some(rotation) = parse_prop(value, PropKind::Angle) {
                let style = cell.style.get_or_insert_with(CellStyle::new);
                style.rotation = rotation.to_radians();
                style
                    .property_flags
                    .insert(CellStylePropertyFlags::ROTATION);
            }
        }
        "tbl_cell_data_type" => {
            if cell.contents.is_empty() {
                cell.set_text("");
            }
            if let Some(content) = cell.contents.first_mut() {
                content.value.value_type = match value.trim().to_ascii_uppercase().as_str() {
                    "INTEGER" => CellValueType::Long,
                    "DECIMAL" => CellValueType::Double,
                    "DATE" => CellValueType::Date,
                    "POINT 2D" => CellValueType::Point2D,
                    "POINT 3D" => CellValueType::Point3D,
                    "HANDLE" => CellValueType::Handle,
                    _ => CellValueType::String,
                };
                content.value.raw_type_code = content.value.value_type as i32;
            }
            let style = cell.style.get_or_insert_with(CellStyle::new);
            style
                .property_flags
                .insert(CellStylePropertyFlags::DATA_TYPE);
        }
        "tbl_cell_data_category" => {
            let Some((_, data_type, unit_type)) = CELL_DATA_CATEGORIES
                .iter()
                .find(|(name, _, _)| name.eq_ignore_ascii_case(value.trim()))
            else {
                return;
            };
            release_content_format(cell, CellStylePropertyFlags::DATA_TYPE);
            let style = cell.style.get_or_insert_with(CellStyle::new);
            style.value_data_type = *data_type;
            style.value_unit_type = *unit_type;
            style
                .property_flags
                .insert(CellStylePropertyFlags::DATA_TYPE);
        }
        "tbl_cell_format" => {
            release_content_format(cell, CellStylePropertyFlags::DATA_FORMAT);
            let style = cell.style.get_or_insert_with(CellStyle::new);
            style.value_format = value.to_string();
            style
                .property_flags
                .insert(CellStylePropertyFlags::DATA_FORMAT);
        }
        _ => {}
    }
}

/// Switches a cell's background fill, or sets its colour (`None` for no fill).
fn fill_cell(table: &mut Table, (row, column): (usize, usize), field: &str, value: &str) {
    let color = parse_cell_color(value);
    if field == "tbl_cell_bg" && color.is_none() && !value.trim().eq_ignore_ascii_case("none") {
        return;
    }
    let Some(cell) = table.cell_mut(row, column) else {
        return;
    };
    let style = cell.style.get_or_insert_with(CellStyle::new);
    if field == "tbl_cell_bg" {
        style.fill_enabled = color.is_some();
        if let Some(color) = color {
            style.background_color = color;
        }
    } else {
        style.fill_enabled = if value == "toggle" {
            !style.fill_enabled
        } else {
            value == "true"
        };
    }
    style
        .property_flags
        .insert(CellStylePropertyFlags::BACKGROUND_COLOR);
}

/// Shows or hides one border of a cell.
fn show_cell_border(table: &mut Table, (row, column): (usize, usize), field: &str, value: &str) {
    use document::entities::table::{BorderPropertyFlags, CellEdgeFlags};
    let Some(cell) = table.cell_mut(row, column) else {
        return;
    };
    let style = cell.style.get_or_insert_with(CellStyle::new);
    let (border, edge) = match field {
        "tbl_cell_border_top" => (&mut style.top_border, CellEdgeFlags::TOP),
        "tbl_cell_border_right" => (&mut style.right_border, CellEdgeFlags::RIGHT),
        "tbl_cell_border_bottom" => (&mut style.bottom_border, CellEdgeFlags::BOTTOM),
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

/// Sets a place, count or size of the table as a whole.
fn apply_table_number(table: &mut Table, field: &str, number: f64) {
    match field {
        "tbl_insert_x" => table.insertion_point.x = number,
        "tbl_insert_y" => table.insertion_point.y = number,
        "tbl_insert_z" => table.insertion_point.z = number,
        "tbl_direction" => {
            let radians = number.to_radians();
            table.horizontal_direction.x = radians.cos();
            table.horizontal_direction.y = radians.sin();
            table.horizontal_direction.z = 0.0;
            // The picture block holds the table turned to its direction.
            table.block_record_handle = None;
        }
        "tbl_rows" => set_row_count(table, number.round().max(1.0) as usize),
        "tbl_cols" => set_column_count(table, number.round().max(1.0) as usize),
        "tbl_column_width" if number > 0.0 => {
            for column in &mut table.columns {
                column.width = number;
            }
            table.break_ranges.clear();
        }
        "tbl_row_height" if number > 0.0 => {
            for row in &mut table.rows {
                row.height = number;
            }
            table.break_ranges.clear();
        }
        "tbl_width" if number > 0.0 => {
            let current = table.total_width();
            if current > 1.0e-12 {
                for column in &mut table.columns {
                    column.width *= number / current;
                }
            }
            table.break_ranges.clear();
        }
        "tbl_height" if number > 0.0 => {
            let current = table.total_height();
            if current > 1.0e-12 {
                for row in &mut table.rows {
                    row.height *= number / current;
                }
            }
            table.break_ranges.clear();
        }
        "tbl_horizontal_margin" if number >= 0.0 => {
            let style = table.base_style.get_or_insert_with(Default::default);
            style.margin_left = number;
            style.margin_right = number;
            style
                .property_flags
                .insert(CellStylePropertyFlags::MARGIN_LEFT | CellStylePropertyFlags::MARGIN_RIGHT);
            let legacy = table
                .legacy_style_override
                .get_or_insert_with(Default::default);
            legacy.flags |= 0x0008;
            legacy.horizontal_cell_margin = Some(number);
            table.override_flag = true;
        }
        "tbl_vertical_margin" if number >= 0.0 => {
            let style = table.base_style.get_or_insert_with(Default::default);
            style.margin_top = number;
            style.margin_bottom = number;
            style
                .property_flags
                .insert(CellStylePropertyFlags::MARGIN_TOP | CellStylePropertyFlags::MARGIN_BOTTOM);
            let legacy = table
                .legacy_style_override
                .get_or_insert_with(Default::default);
            legacy.flags |= 0x0010;
            legacy.vertical_cell_margin = Some(number);
            table.override_flag = true;
        }
        _ => {}
    }
}

fn set_row_count(table: &mut Table, requested: usize) {
    // Grow only up to the cell budget (`requested` may be
    // 1e15): the grow loop is an iteration count, not
    // geometry, and used to push rows until the allocator
    // failed. Shrinking to a smaller requested count stays
    // exact — `grow_to` is never above `requested`, so the
    // two loops cannot fight.
    let grow_to = requested.min(MAX_TABLE_CELLS / table.columns.len().max(1));
    let rows = table.rows.len();
    if rows == 0 {
        while table.rows.len() < grow_to {
            table.add_row();
        }
    } else if grow_to > rows {
        insert_rows_like(table, rows - 1, rows, grow_to - rows);
    }
    while table.rows.len() > requested {
        table.remove_row(table.rows.len() - 1);
    }
    table.break_ranges.clear();
}

fn set_column_count(table: &mut Table, requested: usize) {
    let grow_to = requested.min(MAX_TABLE_CELLS / table.rows.len().max(1));
    let columns = table.columns.len();
    if columns == 0 {
        while table.columns.len() < grow_to {
            table.add_column(2.0);
        }
    } else if grow_to > columns {
        insert_columns_like(table, columns - 1, columns, grow_to - columns);
    }
    while table.columns.len() > requested {
        table.remove_column(table.columns.len() - 1);
    }
    table.break_ranges.clear();
}

/// Sets the height of the table's fragments or the space between them.
fn apply_break_number(table: &mut Table, field: &str, number: f64) {
    let editable =
        number >= 0.0 && table.break_options.contains(BreakOptionFlags::ENABLE_BREAKS);
    if !editable {
        return;
    }
    match field {
        "tbl_break_height"
            if !table
                .break_options
                .contains(BreakOptionFlags::ALLOW_MANUAL_HEIGHTS) =>
        {
            if table.break_data.is_empty() {
                table
                    .break_data
                    .push(document::entities::table::TableBreakData {
                        position: document::types::Vector3::ZERO,
                        height: number,
                        flags: 0,
                    });
            } else {
                for data in &mut table.break_data {
                    data.height = number;
                }
            }
            table.break_ranges.clear();
        }
        "tbl_break_spacing"
            if !table
                .break_options
                .contains(BreakOptionFlags::ALLOW_MANUAL_POSITIONS) =>
        {
            table.break_spacing = number;
            table.break_ranges.clear();
        }
        _ => {}
    }
}

/// Sets a size, margin or text height of one cell.
fn apply_cell_number(table: &mut Table, position: (usize, usize), field: &str, number: f64) {
    let (row, column) = position;
    if matches!(field, "tbl_cell_width" | "tbl_cell_height") {
        if number > 0.0 {
            size_cell(table, position, field, number);
        }
        return;
    }
    if !format_editable(cell_state(table, position)) {
        return;
    }
    let Some(cell) = table.cell_mut(row, column) else {
        return;
    };
    if field == "tbl_cell_text_height" && number > 0.0 {
        let style = cell.style.get_or_insert_with(CellStyle::new);
        style.text_height = number;
        style
            .property_flags
            .insert(CellStylePropertyFlags::TEXT_HEIGHT);
        // The content's own height and a whole-text inline
        // height outrank the cell style: the typed height
        // used to be stored but never drawn.
        for content in cell.contents.iter_mut() {
            if content.sets(CellStylePropertyFlags::TEXT_HEIGHT) {
                content.text_height = number;
            }
        }
        let plain = cell
            .contents
            .first()
            .is_some_and(|c| c.field_handle.is_none());
        if plain {
            if let Some(stripped) = strip_whole_text_inline_height(cell.text_value()) {
                cell.set_text(&stripped);
            }
        }
        return;
    }
    let flags = match field {
        "tbl_cell_hmargin" => {
            CellStylePropertyFlags::MARGIN_LEFT | CellStylePropertyFlags::MARGIN_RIGHT
        }
        "tbl_cell_vmargin" => {
            CellStylePropertyFlags::MARGIN_TOP | CellStylePropertyFlags::MARGIN_BOTTOM
        }
        "tbl_cell_margin_left" => CellStylePropertyFlags::MARGIN_LEFT,
        "tbl_cell_margin_top" => CellStylePropertyFlags::MARGIN_TOP,
        "tbl_cell_margin_right" => CellStylePropertyFlags::MARGIN_RIGHT,
        "tbl_cell_margin_bottom" => CellStylePropertyFlags::MARGIN_BOTTOM,
        _ => return,
    };
    if number >= 0.0 {
        let style = cell.style.get_or_insert_with(CellStyle::new);
        for (flag, margin) in [
            (CellStylePropertyFlags::MARGIN_LEFT, &mut style.margin_left),
            (CellStylePropertyFlags::MARGIN_TOP, &mut style.margin_top),
            (CellStylePropertyFlags::MARGIN_RIGHT, &mut style.margin_right),
            (CellStylePropertyFlags::MARGIN_BOTTOM, &mut style.margin_bottom),
        ] {
            if flags.contains(flag) {
                *margin = number;
            }
        }
        style.property_flags.insert(flags);
    }
}

/// Makes a cell `number` wide or high by its last column or row.
fn size_cell(table: &mut Table, (row, column): (usize, usize), field: &str, number: f64) {
    let (r0, c0, r1, c1) = widen_to_merged(table, (row, column, row, column));
    if field == "tbl_cell_width" {
        let others: f64 = table.columns[c0..c1].iter().map(|column| column.width).sum();
        if let Some(last) = table.columns.get_mut(c1) {
            last.width = (number - others).max(1e-6);
        }
    } else {
        let others: f64 = table.rows[r0..r1].iter().map(|row| row.height).sum();
        if let Some(last) = table.rows.get_mut(r1) {
            last.height = (number - others).max(1e-6);
        }
    }
}
