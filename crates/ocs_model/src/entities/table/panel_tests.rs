//! The Properties rows of a table and of its cells: a value typed in a row
//! is what the row shows next, and what the table then has.

use super::*;
use document::entities::table::{
    BorderType, BreakFlowDirection, BreakOptionFlags, CellRange, CellStateFlags, CellStyle,
};
use document::types::{Color, Vector3};

/// A table at the origin with the given column widths and row heights.
fn sized(widths: &[f64], heights: &[f64]) -> Table {
    let mut table = Table::new(Vector3::ZERO, heights.len(), widths.len());
    for (column, width) in table.columns.iter_mut().zip(widths) {
        column.width = *width;
    }
    for (row, height) in table.rows.iter_mut().zip(heights) {
        row.height = *height;
    }
    table
}

fn widths(table: &Table) -> Vec<f64> {
    table.columns.iter().map(|column| column.width).collect()
}

fn heights(table: &Table) -> Vec<f64> {
    table.rows.iter().map(|row| row.height).collect()
}

/// Picks a range of cells, as a click or a drag over them does.
fn pick(table: &Table, range: (usize, usize, usize, usize)) {
    set_prop_cell_range(Some(range));
    set_prop_current_cell(range.0 * table.columns.len() + range.1);
}

/// Steps the panel of a picked table to one of its cells.
fn step_to(table: &Table, row: usize, column: usize) {
    set_prop_cell_range(None);
    set_prop_current_cell_active(true);
    set_prop_current_cell(row * table.columns.len() + column);
}

fn row_value(table: &Table, field: &str) -> PropValue {
    let sections = table.geometry_properties(&["Standard".to_string(), "Notes".to_string()]);
    let row = sections.into_iter().flat_map(|section| section.props).find(|row| row.field == field);
    row.unwrap_or_else(|| panic!("no row {field}")).value
}

/// The text the row `field` shows, and whether it can be edited.
fn shown(table: &Table, field: &str) -> (String, bool) {
    match row_value(table, field) {
        PropValue::ReadOnly(text) => (text, false),
        PropValue::EditNumber(text, _) | PropValue::PlainText(text) => (text, true),
        PropValue::Choice { selected, options } => {
            assert!(options.contains(&selected), "{field}: {selected} is not in its own list");
            (selected, true)
        }
        PropValue::BoolToggle { value, .. } => (if value { "Yes" } else { "No" }.to_string(), true),
        PropValue::ColorChoice(color) => (cell_color_name(color), true),
        other => panic!("{field}: {other:?}"),
    }
}

/// Types each value in its row and reads the row again.
fn check_typed(table: &mut Table, typed: &[(&str, &str, &str)]) {
    for (field, value, expected) in typed {
        table.apply_geom_prop(field, value);
        assert_eq!(shown(table, field), (expected.to_string(), true), "{field} = {value}");
    }
}

#[test]
fn a_typed_table_size_keeps_the_proportions_of_its_grid() {
    let mut table = sized(&[10.0, 30.0], &[2.0, 2.0, 4.0]);
    assert_eq!(shown(&table, "tbl_rows"), ("3".to_string(), false));
    assert_eq!(shown(&table, "tbl_cols"), ("2".to_string(), false));

    table.apply_geom_prop("tbl_width", "80");
    table.apply_geom_prop("tbl_height", "4");
    assert_eq!(widths(&table), [20.0, 60.0]);
    assert_eq!(heights(&table), [1.0, 1.0, 2.0]);
    for wrong in ["0", "-5", "wide"] {
        table.apply_geom_prop("tbl_width", wrong);
        table.apply_geom_prop("tbl_height", wrong);
    }
    assert_eq!((table.total_width(), table.total_height()), (80.0, 4.0));

    table.apply_geom_prop("tbl_column_width", "7");
    table.apply_geom_prop("tbl_row_height", "3");
    assert_eq!(widths(&table), [7.0; 2]);
    assert_eq!(heights(&table), [3.0; 3]);

    for (field, value) in [("tbl_insert_x", "1.5"), ("tbl_insert_y", "-2"), ("tbl_insert_z", "9")] {
        table.apply_geom_prop(field, value);
    }
    assert_eq!(table.insertion_point, Vector3::new(1.5, -2.0, 9.0));
}

#[test]
fn a_typed_row_or_column_count_adds_and_removes_at_the_end() {
    let mut table = sized(&[10.0, 30.0], &[2.0, 5.0]);
    table.set_cell_text(0, 0, "first");
    table.set_cell_text(1, 1, "last");
    table.apply_geom_prop("tbl_rows", "4");
    table.apply_geom_prop("tbl_cols", "3");
    assert_eq!(heights(&table), [2.0, 5.0, 5.0, 5.0], "new rows are like the last one");
    assert_eq!(widths(&table), [10.0, 30.0, 30.0]);
    assert!(table.rows.iter().all(|row| row.cells.len() == 3));
    assert_eq!(table.cell_text(1, 1), Some("last"));
    assert_eq!(table.cell(3, 2).unwrap().text_value(), "");

    table.apply_geom_prop("tbl_rows", "1");
    table.apply_geom_prop("tbl_cols", "0");
    assert_eq!((table.rows.len(), table.columns.len()), (1, 1), "a table keeps one cell");
    assert_eq!(table.cell_text(0, 0), Some("first"));
}

#[test]
fn a_typed_direction_turns_the_table_and_lets_go_of_its_picture() {
    let mut table = sized(&[10.0], &[2.0]);
    table.block_record_handle = Some(document::Handle::new(0x99));
    table.apply_geom_prop("tbl_direction", "90");
    let (_, along, down) = grip_frame(&table);
    assert!((along - glam::DVec3::Y).length() < 1e-12);
    assert!((down - glam::DVec3::X).length() < 1e-12);
    assert_eq!(table.block_record_handle, None);
}

/// A table that flows up has its first row at the insertion point and the
/// others above it.
#[test]
fn the_direction_row_flips_the_rows_over_the_insertion_point() {
    let mut table = sized(&[10.0], &[2.0, 2.0]);
    let at = |table: &Table, y: f64| table_cell_at(table, None, glam::DVec3::new(5.0, y, 0.0)).map(|hit| hit.row);
    assert_eq!([at(&table, -1.0), at(&table, -3.0), at(&table, 3.0)], [Some(0), Some(1), None]);
    check_typed(&mut table, &[("tbl_flow_direction", "Up", "Up")]);
    assert_eq!([at(&table, 1.0), at(&table, 3.0), at(&table, -1.0)], [Some(0), Some(1), None]);
    check_typed(&mut table, &[("tbl_flow_direction", "Down", "Down")]);
    assert_eq!(at(&table, -1.0), Some(0));
}

/// Without its title a table starts with the header row, without both with
/// the data rows (0 title, 1 header, 2 data).
#[test]
fn a_suppressed_title_or_header_moves_the_row_roles_up() {
    let mut table = sized(&[10.0], &[2.0, 2.0, 2.0]);
    let roles = |table: &Table| -> Vec<u8> {
        let (title, header) = (resolved_title_suppressed(table, None), resolved_header_suppressed(table, None));
        (0..3).map(|row| cell_role_kind(table, title, header, row, 0)).collect()
    };
    assert_eq!(roles(&table), [0, 1, 2]);
    table.apply_geom_prop("tbl_title_suppressed", "toggle");
    assert_eq!(roles(&table), [1, 2, 2]);
    table.apply_geom_prop("tbl_header_suppressed", "true");
    assert_eq!(roles(&table), [2, 2, 2]);
    table.apply_geom_prop("tbl_title_suppressed", "toggle");
    table.apply_geom_prop("tbl_header_suppressed", "false");
    assert_eq!(roles(&table), [0, 1, 2]);
    assert!(table.override_flag, "the table's own setting, not its style's");
}

#[test]
fn margins_typed_for_the_table_apply_to_cells_without_their_own() {
    let mut table = sized(&[10.0, 10.0], &[2.0]);
    table.apply_geom_prop("tbl_horizontal_margin", "0.5");
    table.apply_geom_prop("tbl_vertical_margin", "0.25");
    assert_eq!(resolved_table_margins(&table, None), (0.5, 0.25));
    table.apply_geom_prop("tbl_horizontal_margin", "-1");
    pick(&table, (0, 0, 0, 0));
    check_typed(&mut table, &[("tbl_cell_hmargin", "0.75", "0.7500"), ("tbl_cell_vmargin", "0.125", "0.1250")]);
    pick(&table, (0, 1, 0, 1));
    assert_eq!(shown(&table, "tbl_cell_hmargin").0, "0.5000");
    assert_eq!(shown(&table, "tbl_cell_vmargin").0, "0.2500");
}

/// The break rows are read only until breaks are on; a manual position or
/// height then takes the place of the direction and spacing, or the height.
#[test]
fn the_break_rows_open_with_the_setting_they_belong_to() {
    const ROWS: [&str; 7] = [
        "tbl_break_direction",
        "tbl_break_repeat_top",
        "tbl_break_repeat_bottom",
        "tbl_break_manual_positions",
        "tbl_break_manual_heights",
        "tbl_break_height",
        "tbl_break_spacing",
    ];
    let open = |table: &Table| ROWS.map(|field| shown(table, field).1);
    let mut table = sized(&[10.0], &[2.0; 6]);
    assert_eq!(open(&table), [false; 7]);
    let whole = table.clone();
    for (field, value) in [
        ("tbl_break_repeat_top", "true"),
        ("tbl_break_direction", "Left"),
        ("tbl_break_height", "5"),
        ("tbl_break_spacing", "3"),
    ] {
        table.apply_geom_prop(field, value);
    }
    assert_eq!(table, whole, "nothing to set on a table that does not break");

    check_typed(
        &mut table,
        &[
            ("tbl_break_enabled", "toggle", "Yes"),
            ("tbl_break_direction", "Left", "Left"),
            ("tbl_break_direction", "Down", "Down"),
            ("tbl_break_direction", "Right", "Right"),
            ("tbl_break_repeat_top", "toggle", "Yes"),
            ("tbl_break_repeat_bottom", "true", "Yes"),
            ("tbl_break_height", "5", "5.0000"),
            ("tbl_break_height", "6", "6.0000"),
            ("tbl_break_spacing", "3", "3.0000"),
        ],
    );
    assert_eq!(open(&table), [true; 7]);
    check_typed(&mut table, &[("tbl_break_manual_positions", "true", "Yes")]);
    assert_eq!(open(&table), [false, true, true, true, true, true, false]);
    table.apply_geom_prop("tbl_break_direction", "Left");
    table.apply_geom_prop("tbl_break_spacing", "9");
    assert_eq!((table.break_flow_direction, table.break_spacing), (BreakFlowDirection::Right, 3.0));
    check_typed(&mut table, &[("tbl_break_manual_heights", "true", "Yes")]);
    assert!(!open(&table)[5]);
    table.apply_geom_prop("tbl_break_height", "1");
    assert_eq!(table.break_data[0].height, 6.0);
    check_typed(&mut table, &[("tbl_break_enabled", "toggle", "No")]);
    assert_eq!(open(&table), [false; 7]);
}

#[test]
fn the_rows_of_a_picked_cell_show_what_was_typed_in_them() {
    let mut table = sized(&[10.0, 30.0], &[2.0, 5.0]);
    pick(&table, (1, 1, 1, 1));
    for place in ["Top", "Middle", "Bottom"] {
        for side in ["Left", "Center", "Right"] {
            let place = format!("{place} {side}");
            check_typed(&mut table, &[("tbl_cell_alignment", &place, &place)]);
        }
    }
    check_typed(
        &mut table,
        &[
            ("tbl_cell_text", "Pump 4", "Pump 4"),
            ("tbl_cell_text_style", "Notes", "Notes"),
            // A style the drawing does not list still shows.
            ("tbl_cell_text_style", "Elsewhere", "Elsewhere"),
            ("tbl_cell_text_height", "0.35", "0.3500"),
            ("tbl_cell_rotation", "90", "90"),
            ("tbl_cell_bg", "Red", "Red"),
            ("tbl_cell_bg", "Color 30", "Color 30"),
            ("tbl_cell_bg", "10,20,30", "10,20,30"),
            // Not a colour: the cell keeps the one it has.
            ("tbl_cell_bg", "zebra", "10,20,30"),
            ("tbl_cell_bg", "none", "None"),
            ("tbl_cell_border_color", "Blue", "Blue"),
            ("tbl_cell_border_color", "zebra", "Blue"),
            ("tbl_cell_format", "%lu2%pr1", "%lu2%pr1"),
            ("tbl_cell_style_name", "Header", "Header"),
            ("tbl_cell_style_name", "By Row/Column", "By Row/Column"),
            ("tbl_cell_row_style", "Title", "Title"),
            ("tbl_cell_column_style", "Data", "Data"),
            ("tbl_cell_column_style", "(none)", "(none)"),
            ("tbl_cell_width", "12.5", "12.5000"),
            ("tbl_cell_height", "4", "4.0000"),
        ],
    );
    for (name, _, _) in CELL_DATA_CATEGORIES {
        check_typed(&mut table, &[("tbl_cell_data_category", name, name)]);
    }
    let untouched = [table.cell(0, 0), table.cell(0, 1), table.cell(1, 0)];
    assert!(untouched.into_iter().flatten().all(|cell| cell.style.is_none() && cell.contents.is_empty()));
    assert_eq!((widths(&table), heights(&table)), (vec![10.0, 12.5], vec![2.0, 4.0]));
}

/// A border colour goes to all four edges of the cell, over what the edge
/// draws with now.
#[test]
fn a_border_edit_starts_from_the_border_the_edge_draws_with() {
    use document::entities::table::{BorderPropertyFlags, CellEdgeFlags};
    let mut table = sized(&[10.0], &[2.0]);
    let mut style = CellStyle::new();
    style.top_border.border_type = BorderType::Double;
    style.top_border.double_spacing = 0.4;
    style.applied_border_edges = CellEdgeFlags::TOP;
    table.rows[0].style = Some(style);
    pick(&table, (0, 0, 0, 0));
    table.apply_geom_prop("tbl_cell_border_color", "Green");

    let own = table.cell(0, 0).unwrap().style.clone().unwrap();
    for border in [&own.top_border, &own.right_border, &own.bottom_border, &own.left_border] {
        assert_eq!(border.color, Color::Index(3));
        assert_eq!(border.override_flags, BorderPropertyFlags::COLOR);
    }
    assert_eq!((own.top_border.border_type, own.top_border.double_spacing), (BorderType::Double, 0.4));
    assert_eq!(own.bottom_border.border_type, BorderType::Single);

    // One edge only, and none of a cell whose format is locked.
    table.edit_cell_borders_on(0, 0, CellEdgeFlags::LEFT, |border| {
        border.color = Color::Index(1);
        BorderPropertyFlags::COLOR
    });
    let colors = |table: &Table| {
        let own = table.cell(0, 0).unwrap().style.clone().unwrap();
        [own.top_border.color, own.left_border.color]
    };
    assert_eq!(colors(&table), [Color::Index(3), Color::Index(1)]);
    table.apply_geom_prop("tbl_cell_lock", "Format locked");
    table.edit_cell_borders(0, 0, |border| {
        border.color = Color::Index(5);
        BorderPropertyFlags::COLOR
    });
    assert_eq!(colors(&table), [Color::Index(3), Color::Index(1)]);
}

/// A locked content keeps its text, a locked format its look; each lock
/// leaves the other side open, and only the lock row can take them off.
#[test]
fn a_locked_cell_keeps_what_its_lock_covers() {
    const FORMAT: [(&str, &str); 14] = [
        ("tbl_cell_alignment", "Top Left"),
        ("tbl_cell_text_style", "Notes"),
        ("tbl_cell_rotation", "90"),
        ("tbl_cell_data_type", "Integer"),
        ("tbl_cell_format", "%lu1"),
        ("tbl_cell_fill", "true"),
        ("tbl_cell_border_top", "false"),
        ("tbl_cell_style_name", "Title"),
        ("tbl_cell_bg", "Red"),
        ("tbl_cell_border_color", "Red"),
        ("tbl_cell_data_category", "Date"),
        ("tbl_cell_hmargin", "0.5"),
        ("tbl_cell_text_height", "2"),
        ("tbl_cell_margin_left", "0.5"),
    ];
    const CONTENT: [(&str, &str); 2] = [("tbl_cell_text", "new"), ("tbl_cell_type", "Block")];
    let mut table = sized(&[10.0], &[2.0]);
    table.set_cell_text(0, 0, "old");
    pick(&table, (0, 0, 0, 0));
    for (lock, content_open, format_open) in [
        ("Content locked", false, true),
        ("Format locked", true, false),
        ("Content and format locked", false, false),
        ("Unlocked", true, true),
    ] {
        check_typed(&mut table, &[("tbl_cell_lock", lock, lock)]);
        assert_eq!(shown(&table, "tbl_cell_text").1, content_open, "{lock}");
        for row in ["tbl_cell_alignment", "tbl_cell_text_height", "tbl_cell_bg", "tbl_cell_format"] {
            assert_eq!(shown(&table, row).1, format_open, "{lock}: {row}");
        }
        for (edits, open) in [(&CONTENT[..], content_open), (&FORMAT[..], format_open)] {
            for (field, value) in edits {
                let mut edited = table.clone();
                edited.apply_geom_prop(field, value);
                assert_eq!(edited != table, open, "{lock}: {field}");
            }
        }
    }

    // A read-only cell (linked data) cannot even be unlocked here.
    table.cell_mut(0, 0).unwrap().state = CellStateFlags::CONTENT_READ_ONLY;
    assert_eq!(shown(&table, "tbl_cell_lock"), ("Content locked".to_string(), false));
    let linked = table.clone();
    table.apply_geom_prop("tbl_cell_lock", "Unlocked");
    table.apply_geom_prop("tbl_cell_locked", "false");
    assert_eq!(table, linked);
}

/// The panel of a picked table stepped to one cell: every row it lists.
#[test]
fn the_rows_of_a_stepped_cell_show_what_was_typed_in_them() {
    let mut table = sized(&[10.0, 30.0], &[2.0, 5.0]);
    table.set_cell_text(1, 0, "12");
    step_to(&table, 1, 0);
    assert_eq!(
        row_value(&table, "tbl_current_cell"),
        PropValue::Stepper { field: "tbl_current_cell", display: "1,0  (3 / 4)".to_string() }
    );
    assert_eq!(shown(&table, "tbl_cell_row"), ("1".to_string(), false));
    assert_eq!(shown(&table, "tbl_cell_column"), ("0".to_string(), false));

    // Where the cell's look comes from, the nearest one first.
    assert_eq!(shown(&table, "tbl_cell_style").0, "Table style");
    table.columns[0].style = Some(CellStyle::new());
    assert_eq!(shown(&table, "tbl_cell_style").0, "Column override");
    table.rows[1].style = Some(CellStyle::new());
    assert_eq!(shown(&table, "tbl_cell_style").0, "Row override");

    check_typed(
        &mut table,
        &[
            ("tbl_cell_type", "Block", "Block"),
            ("tbl_cell_type", "Text", "Text"),
            ("tbl_cell_text", "14", "14"),
            ("tbl_cell_alignment", "Bottom Right", "Bottom Right"),
            ("tbl_cell_text_style", "Notes", "Notes"),
            ("tbl_cell_rotation", "270", "270"),
            ("tbl_cell_text_height", "0.35", "0.3500"),
            ("tbl_cell_format", "%lu2", "%lu2"),
            ("tbl_cell_fill", "toggle", "Yes"),
            ("tbl_cell_fill", "toggle", "No"),
            ("tbl_cell_fill", "true", "Yes"),
            ("tbl_cell_margin_left", "0.1", "0.1000"),
            ("tbl_cell_margin_top", "0.2", "0.2000"),
            ("tbl_cell_margin_right", "0.3", "0.3000"),
            ("tbl_cell_margin_bottom", "0.4", "0.4000"),
            // The four sides do not write over each other.
            ("tbl_cell_margin_left", "-1", "0.1000"),
            ("tbl_cell_border_top", "toggle", "No"),
            ("tbl_cell_border_right", "false", "No"),
            ("tbl_cell_border_bottom", "false", "No"),
            ("tbl_cell_border_left", "false", "No"),
            ("tbl_cell_border_top", "toggle", "Yes"),
            ("tbl_cell_border_right", "false", "No"),
        ],
    );
    for kind in ["Integer", "Decimal", "Date", "Point 2D", "Point 3D", "Handle", "Text"] {
        check_typed(&mut table, &[("tbl_cell_data_type", kind, kind)]);
    }
    assert_eq!(shown(&table, "tbl_cell_style").0, "Cell override");
    let style = table.cell(1, 0).unwrap().style.clone().unwrap();
    assert_eq!((style.margin_left, style.margin_top), (0.1, 0.2));
    assert_eq!((style.margin_right, style.margin_bottom), (0.3, 0.4));

    check_typed(&mut table, &[("tbl_cell_locked", "toggle", "Yes")]);
    assert!(cell_locked(&table, 1, 0));
    assert!(!shown(&table, "tbl_cell_text").1 && !shown(&table, "tbl_cell_margin_left").1);
    check_typed(&mut table, &[("tbl_cell_locked", "toggle", "No")]);
    assert!(!cell_locked(&table, 1, 0));
    set_prop_current_cell_active(false);
}

/// A value typed for several picked cells goes into each of them, a merged
/// block once, and nowhere else.
#[test]
fn a_value_typed_for_a_picked_range_reaches_every_cell_of_it() {
    let mut table = sized(&[10.0; 3], &[2.0; 3]);
    table.merge_cells(CellRange::new(0, 0, 0, 1));
    pick(&table, (0, 0, 1, 1));
    table.apply_geom_prop("tbl_cell_text", "x");
    table.apply_geom_prop("tbl_cell_alignment", "Top Left");
    let texts: Vec<Vec<&str>> = table
        .rows
        .iter()
        .map(|row| row.cells.iter().map(|cell| cell.text_value()).collect())
        .collect();
    assert_eq!(texts, [["x", "", ""], ["x", "x", ""], ["", "", ""]]);
    assert_eq!(prop_cell_range(), Some((0, 0, 1, 1)), "the cells stay picked");
    assert_eq!(shown(&table, "tbl_cell_alignment").0, "Top Left");

    // Where the cells differ each kind of row says so.
    pick(&table, (1, 1, 1, 1));
    for (field, value) in [
        ("tbl_cell_alignment", "Top Right"),
        ("tbl_cell_hmargin", "0.5"),
        ("tbl_cell_text", "y"),
    ] {
        table.apply_geom_prop(field, value);
    }
    let cell = table.cell_mut(1, 1).unwrap();
    let style = cell.style.get_or_insert_with(CellStyle::new);
    style.content_color = Color::Index(1);
    style.property_flags.insert(document::entities::table::CellStylePropertyFlags::CONTENT_COLOR);
    pick(&table, (0, 0, 1, 1));
    let varies = crate::entities::common::VARIES_LABEL.to_string();
    let kind = crate::entities::common::PropKind::Length;
    assert_eq!(row_value(&table, "tbl_cell_text"), PropValue::PlainText(varies.clone()));
    assert_eq!(row_value(&table, "tbl_cell_hmargin"), PropValue::EditNumber(varies.clone(), kind));
    assert_eq!(row_value(&table, "tbl_cell_content_color"), PropValue::ColorVaries);
    let PropValue::Choice { selected, options } = row_value(&table, "tbl_cell_alignment") else {
        panic!("a list of places");
    };
    assert_eq!((selected, options.len()), (varies, 9));
}

/// A width typed for one merged block is the width of the whole block.
#[test]
fn a_size_typed_for_a_merged_block_is_the_size_of_the_block() {
    let mut table = sized(&[10.0, 30.0, 5.0], &[2.0, 6.0]);
    table.merge_cells(CellRange::new(0, 0, 1, 1));
    pick(&table, (0, 0, 0, 0));
    assert_eq!(shown(&table, "tbl_cell_width").0, "40.0000");
    assert_eq!(shown(&table, "tbl_cell_height").0, "8.0000");
    table.apply_geom_prop("tbl_cell_width", "80");
    table.apply_geom_prop("tbl_cell_height", "4");
    assert_eq!(widths(&table), [20.0, 60.0, 5.0]);
    assert_eq!(heights(&table), [1.0, 3.0]);
    // Stepped to the block instead: its last column and row take the change.
    step_to(&table, 0, 0);
    table.apply_geom_prop("tbl_cell_width", "100");
    table.apply_geom_prop("tbl_cell_height", "6");
    assert_eq!(widths(&table), [20.0, 80.0, 5.0]);
    assert_eq!(heights(&table), [1.0, 5.0]);
    set_prop_current_cell_active(false);
}

/// The fill and border rows of a cell without a style of its own show what
/// its row's style draws.
#[test]
fn a_cell_shows_the_fill_and_the_border_its_row_sets() {
    use document::entities::table::{CellEdgeFlags, CellStylePropertyFlags};
    let mut table = sized(&[10.0], &[2.0]);
    let mut style = CellStyle::new();
    style.fill_enabled = true;
    style.background_color = Color::Index(1);
    style.property_flags.insert(CellStylePropertyFlags::BACKGROUND_COLOR);
    style.top_border.invisible = true;
    style.applied_border_edges = CellEdgeFlags::TOP;
    table.rows[0].style = Some(style);
    step_to(&table, 0, 0);
    assert_eq!(shown(&table, "tbl_cell_fill").0, "Yes");
    assert_eq!(shown(&table, "tbl_cell_border_top").0, "No");
    set_prop_current_cell_active(false);
}

/// A drawing can hold a broken table without a break height.
#[test]
fn breaks_without_a_height_leave_the_table_whole() {
    let mut table = sized(&[10.0], &[2.0; 3]);
    table.break_options = BreakOptionFlags::ENABLE_BREAKS;
    assert_eq!(first_piece_height(&table), None);
    assert_eq!(shown(&table, "tbl_break_height"), ("0.0000".to_string(), true));
}
