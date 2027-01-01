//! Editing a table's cells and lines: new rows and columns, copied cells,
//! typed values, picks, and the grips of a picked range.

use super::*;
use document::entities::table::{CellContent, CellRange, CellStateFlags, CellStyle, CellStylePropertyFlags as P, CellValue, CellValueType};
use document::entities::EntityType;
use document::types::{Color, Vector3};
use document::Document;
use glam::DVec3;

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

fn texts(table: &Table) -> Vec<Vec<&str>> {
    table.rows.iter().map(|row| row.cells.iter().map(|cell| cell.text_value()).collect()).collect()
}

fn set_text_height(table: &mut Table, row: usize, column: usize, height: f64) {
    let content = &mut table.cell_mut(row, column).unwrap().contents[0];
    content.text_height = height;
    content.format_property_flags |= P::TEXT_HEIGHT.bits() as i32;
}

fn put(table: Table) -> (Document, document::Handle) {
    let mut doc = Document::new();
    let handle = doc.add_entity(EntityType::Table(Box::new(table))).unwrap();
    (doc, handle)
}

fn table_of(doc: &Document, handle: document::Handle) -> &Table {
    match doc.get_entity(handle) {
        Some(EntityType::Table(table)) => table,
        _ => panic!("the table is in the drawing"),
    }
}

#[test]
fn new_rows_and_columns_take_the_format_but_not_the_text() {
    let mut table = sized(&[10.0, 20.0], &[3.0, 4.0]);
    for (row, column, text) in [(0, 0, "a"), (0, 1, "b"), (1, 0, "c"), (1, 1, "d")] {
        table.set_cell_text(row, column, text);
        set_text_height(&mut table, row, column, 0.5 + row as f64);
    }
    insert_rows_like(&mut table, 1, 1, 2);
    insert_rows_like(&mut table, 0, 4, 1);
    assert_eq!(texts(&table), [["a", "b"], ["", ""], ["", ""], ["c", "d"], ["", ""]]);
    assert_eq!(table.rows.iter().map(|r| r.height).collect::<Vec<_>>(), [3.0, 4.0, 4.0, 4.0, 3.0]);
    let heights: Vec<f64> = table.rows.iter().map(|r| r.cells[0].contents[0].text_height).collect();
    assert_eq!(heights, [0.5, 1.5, 1.5, 1.5, 0.5]);

    table.columns[1].name = "Size".into();
    insert_columns_like(&mut table, 1, 1, 1);
    insert_columns_like(&mut table, 0, 3, 2);
    assert_eq!(table.columns.iter().map(|c| c.width).collect::<Vec<_>>(), [10.0, 20.0, 20.0, 10.0, 10.0]);
    assert_eq!(table.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["", "", "Size", "", ""]);
    assert_eq!(texts(&table)[0], ["a", "", "b", "", ""]);
    // A line the table does not have adds nothing.
    insert_rows_like(&mut table, 9, 0, 1);
    insert_columns_like(&mut table, 9, 0, 1);
    assert_eq!((table.rows.len(), table.columns.len()), (5, 5));
}

#[test]
fn a_row_like_one_under_a_merge_is_written_at_the_merge_s_height() {
    let mut table = sized(&[10.0, 10.0], &[3.0, 3.0]);
    table.set_cell_text(0, 0, "Title");
    set_text_height(&mut table, 0, 0, 0.7);
    table.merge_cells(CellRange::new(0, 0, 1, 1));
    table.cell_mut(1, 1).unwrap().contents.clear();
    let row = row_like(&table, 1);
    assert_eq!(row.cells[1].contents[0].text_height, 0.7);
    assert_eq!(row.cells[1].text_value(), "");
}

#[test]
fn copied_cells_read_as_a_spreadsheet_and_go_in_from_the_top_left() {
    let mut table = sized(&[10.0; 3], &[3.0; 3]);
    table.set_cell_text(0, 0, "one");
    table.set_cell_text(0, 1, "two\\Plines");
    table.set_cell_text(1, 0, "{\\C1;red}");
    table.set_cell_text(1, 1, "say \"x\"");
    table.cell_mut(2, 2).unwrap().state = CellStateFlags::CONTENT_LOCKED;
    let (mut doc, handle) = put(table);
    let copied = CopiedCells::read(&doc, handle, (0, 0, 1, 1)).unwrap();
    assert_eq!(copied.text(), "one\t\"two\nlines\"\nred\tsay \"x\"");
    assert!(copied.fits(&doc, handle, (1, 1, 1, 1)));
    copied.paste(&mut doc, handle, (1, 1, 1, 1), true);
    let pasted = texts(table_of(&doc, handle));
    assert_eq!(pasted[1], ["{\\C1;red}", "one", "two\\Plines"]);
    // The locked corner keeps what it had.
    assert_eq!(pasted[2], ["", "{\\C1;red}", ""]);
    assert!(!copied.fits(&doc, handle, (2, 2, 2, 2)));

    let one = CopiedCells::read(&doc, handle, (0, 0, 0, 0)).unwrap();
    one.paste(&mut doc, handle, (1, 0, 2, 1), true);
    let filled = texts(table_of(&doc, handle));
    assert_eq!((filled[1][0], filled[1][1], filled[2][0], filled[2][1]), ("one", "one", "one", "one"));
}

#[test]
fn a_copied_formula_counts_the_cells_beside_its_new_place() {
    let mut table = sized(&[10.0; 3], &[3.0; 2]);
    for (row, column, text) in [(0, 0, "1"), (0, 1, "2"), (0, 2, "=A1+B1"), (1, 0, "30"), (1, 1, "40")] {
        table.set_cell_text(row, column, text);
    }
    let (mut doc, handle) = put(table);
    assert!(typed_formula_to_field(&mut doc, handle, 0, 2));
    let copied = CopiedCells::read(&doc, handle, (0, 2, 0, 2)).unwrap();
    copied.paste(&mut doc, handle, (1, 2, 1, 2), true);
    let table = table_of(&doc, handle);
    let formula = |row: usize| cell_formula_text(&doc, table, row, 2).unwrap().replace(' ', "");
    assert_eq!((formula(0), formula(1)), ("=A1+B1".to_string(), "=A2+B2".to_string()));
    let shown = |row: usize| shown_number(&doc, table, row, 2);
    assert_eq!((shown(0), shown(1)), (3.0, 70.0));
}

/// The number a cell shows.
fn shown_number(doc: &Document, table: &Table, row: usize, column: usize) -> f64 {
    let content = &table.cell(row, column).unwrap().contents[0];
    content_display_value(doc, table, content).trim().parse().expect("a number")
}

#[test]
fn a_typed_text_becomes_a_value_of_its_type() {
    let doc = Document::new();
    let read = |text: &str, kind: &str, picture: &str| {
        let kind = FORMAT_KINDS.iter().position(|k| *k == kind).unwrap();
        typed_cell_value(&doc, &CellValue::text(text), kind, picture)
    };
    let value = |text: &str, kind: &str, picture: &str| match read(text, kind, picture) {
        TypedValue::Converted(value) => value,
        _ => panic!("{text} reads as {kind}"),
    };
    let angle = value("180", "Angle", "");
    assert!((angle.numeric_value - std::f64::consts::PI).abs() < 1e-12);
    assert_eq!(angle.display(), "3.141593");
    assert_eq!(value("$1,234.5", "Currency", "").numeric_value, 1234.5);
    assert_eq!(value("2.5", "Decimal Number", "").display(), "2.500000");
    let whole = value("7.9", "Whole Number", "%ps[$,]");
    assert_eq!((whole.numeric_value, whole.display(), whole.value_type), (7.0, "$7", CellValueType::Long));
    let point = value("1; 2.5; -3", "Point", "");
    assert_eq!((point.point_value, point.value_type), (Vector3::new(1.0, 2.5, -3.0), CellValueType::Point3D));
    assert_eq!(value("12", "Text", "").value_type, CellValueType::String);

    // A date is sixteen bytes: year, month, weekday from Sunday, day, hour,
    // minute, second and millisecond. 11 February 2026 is a Wednesday.
    let words = |value: &CellValue| value.binary_value.chunks(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>();
    let date = value("2026-02-11 14:05:09", "Date", "");
    assert_eq!(words(&date), [2026, 2, 3, 11, 14, 5, 9, 0]);
    // The date it keeps reads again under another picture.
    let TypedValue::Converted(again) = typed_cell_value(&doc, &date, 2, "yyyy-MM-dd") else { panic!("a date") };
    assert_eq!((words(&again), again.display()), (words(&date), "2026-02-11"));
    assert_eq!(words(&value("2024-2-29", "Date", ""))[..4], [2024, 2, 4, 29]);
    for wrong in ["2023-02-29", "2026-13-01", "2026-02-11 24:00", "2026-02", "soon"] {
        assert!(matches!(read(wrong, "Date", ""), TypedValue::Invalid), "{wrong}");
    }
    assert!(matches!(read("1;2;3;4", "Point", ""), TypedValue::Invalid));
    for (text, kind) in [("abc", "Decimal Number"), ("abc", "Angle"), ("12", "General"), ("", "Date")] {
        assert!(matches!(read(text, kind, ""), TypedValue::Unchanged), "{text} as {kind}");
    }
}

#[test]
fn a_typed_entry_sets_the_type_a_general_cell_takes() {
    let mut table = sized(&[10.0; 2], &[3.0]);
    assert_eq!(typed_entry_type(&table, 0, 0, "12"), Some((1, 0, String::new())));
    assert_eq!(typed_entry_type(&table, 0, 0, "{\\C1;abc}"), Some((4, 0, String::new())));
    assert_eq!(typed_entry_type(&table, 0, 0, "  "), None);
    // A percentage cell without a picture takes one when a bare number comes
    // in, and leaves a percentage as it is.
    let mut style = CellStyle::new();
    style.property_flags.insert(P::DATA_TYPE);
    (style.value_data_type, style.value_unit_type) = (2, 32);
    table.cell_mut(0, 1).unwrap().style = Some(style);
    assert_eq!(typed_entry_type(&table, 0, 1, "12"), Some((2, 32, "%lu2%pr2%ps[,%]".to_string())));
    assert_eq!(typed_entry_type(&table, 0, 1, "12%"), None);
    // Its own content's type wins until it is released.
    let cell = table.cell_mut(0, 1).unwrap();
    let mut content = CellContent::text("x");
    content.format_property_flags = P::DATA_TYPE.bits() as i32;
    content.format_value_data_type = 8;
    cell.contents = vec![content];
    let kind = |table: &Table| cell_data_kind(table, 0, 1).map(|k| FORMAT_KINDS[k.0]);
    assert_eq!(kind(&table), Some("Date"));
    release_content_format(table.cell_mut(0, 1).unwrap(), P::DATA_TYPE);
    assert_eq!(kind(&table), Some("Percentage"));
}

#[test]
fn one_colour_over_a_whole_formula_is_the_cell_s() {
    assert_eq!(whole_text_formula_color("{\\C1;=A1*2}"), Some(("=A1*2", Color::Index(1))));
    // A true colour is stored with red in the low byte.
    assert_eq!(whole_text_formula_color("\\c16711935;=A1"), Some(("=A1", Color::Rgb { r: 255, g: 0, b: 255 })));
    assert_eq!(whole_text_formula_color("\\c33023;=A1"), Some(("=A1", Color::Rgb { r: 255, g: 128, b: 0 })));
    for other in ["=A1*2", "{\\C1;=A1}*2", "{\\C1;=A1\\H2;*2}", "{\\C1;text}", "{\\C300;=A1}"] {
        assert_eq!(whole_text_formula_color(other), None, "{other}");
    }
    assert_eq!(strip_inline_format_codes("{\\fArial|b1;\\C1;2\\~m\\\\ \\Lx\\l}"), "2 m\\ x");
}

#[test]
fn colours_and_references_read_back_as_they_are_written() {
    for color in [Color::ByBlock, Color::ByLayer, Color::Index(1), Color::Index(7), Color::Index(42), Color::Rgb { r: 1, g: 20, b: 255 }] {
        assert_eq!(parse_cell_color(&cell_color_name(color)), Some(color));
    }
    assert_eq!(parse_cell_color("no colour"), None);
    for (column, label) in [(0, "A"), (25, "Z"), (26, "AA"), (701, "ZZ"), (702, "AAA")] {
        assert_eq!(column_label(column), label);
        assert_eq!(table_cell_reference(&format!("{label}10")), Some((9, column)));
    }
    for wrong in ["A0", "A", "10", "A-1", "A1B"] {
        assert_eq!(table_cell_reference(wrong), None, "{wrong}");
    }
}

#[test]
fn a_pick_takes_a_cell_only_away_from_its_lines() {
    let mut table = sized(&[10.0, 10.0, 10.0], &[4.0, 4.0]);
    table.merge_cells(CellRange::new(0, 0, 0, 1));
    let pick = |table: &Table, x: f64, y: f64| table_cell_inside(table, None, DVec3::new(x, y, 0.0), 0.5);
    // The line at x = 10 is inside the merged cell.
    assert_eq!(pick(&table, 10.0, -2.0), Some((0, 0)));
    assert_eq!(pick(&table, 20.2, -2.0), None);
    assert_eq!(pick(&table, 21.0, -2.0), Some((0, 2)));
    assert_eq!(pick(&table, 15.0, -4.3), None);
    assert_eq!(pick(&table, 15.0, -6.0), Some((1, 1)));
    assert_eq!(pick(&table, 31.0, -2.0), None);
    table.apply_geom_prop("tbl_flow_direction", "Up");
    assert_eq!(pick(&table, 15.0, 6.0), Some((1, 1)));
    assert_eq!(pick(&table, 15.0, -6.0), None);
}

fn grip(table: &Table, range: (usize, usize, usize, usize), id: usize) -> DVec3 {
    cell_range_grips(table, range).into_iter().find(|g| g.id == id).expect("the grip").world
}

#[test]
fn a_picked_range_s_grips_size_its_lines() {
    let range = (1, 1, 1, 1);
    let start = sized(&[10.0, 20.0, 30.0], &[4.0, 6.0, 8.0]);
    assert_eq!(grip(&start, range, CELL_GRIP_LEFT), DVec3::new(10.0, -7.0, 0.0));
    assert_eq!(grip(&start, range, CELL_GRIP_FILL), DVec3::new(30.0, -10.0, 0.0));
    let drag = |id: usize, by: DVec3| {
        let mut table = start.clone();
        let to = grip(&table, range, id) + by;
        apply_cell_grip(&mut table, range, id, to);
        let widths: Vec<f64> = table.columns.iter().map(|c| c.width).collect();
        let heights: Vec<f64> = table.rows.iter().map(|r| r.height).collect();
        (widths, heights)
    };
    assert_eq!(drag(CELL_GRIP_RIGHT, DVec3::X * 5.0).0, [10.0, 25.0, 30.0]);
    assert_eq!(drag(CELL_GRIP_BOTTOM, DVec3::Y * 2.0).1, [4.0, 4.0, 8.0]);
    // An edge between two lines gives one what it takes from the other.
    assert_eq!(drag(CELL_GRIP_LEFT, DVec3::X * 5.0).0, [15.0, 15.0, 30.0]);
    assert_eq!(drag(CELL_GRIP_TOP, DVec3::Y * 1.0).1, [3.0, 7.0, 8.0]);
}

#[test]
fn the_fill_grip_continues_a_series_the_way_it_is_dragged() {
    let mut table = sized(&[10.0; 4], &[4.0; 4]);
    for (row, number) in [(1, 10), (2, 15)] {
        table.cell_mut(row, 1).unwrap().contents = vec![CellContent { value: CellValue::integer(number), ..CellContent::text("") }];
    }
    table.set_cell_text(0, 2, "Door 6");
    table.set_cell_text(1, 2, "Door 7");
    table.cell_mut(3, 2).unwrap().state = CellStateFlags::CONTENT_LOCKED;
    // The middle of a cell.
    let at = |row: usize, column: usize| DVec3::new(column as f64 * 10.0 + 5.0, -(row as f64 * 4.0 + 2.0), 0.0);
    let range = (1, 1, 2, 1);
    assert_eq!(fill_span(&table, range, at(3, 1)), (1, 1, 3, 1));
    assert_eq!(fill_span(&table, range, at(0, 1)), (0, 1, 2, 1));
    assert_eq!(fill_span(&table, range, at(1, 3)), (1, 1, 2, 3));
    assert_eq!(fill_span(&table, range, at(1, 0)), (1, 0, 2, 1));
    assert_eq!(fill_span(&table, range, at(2, 1)), range);
    // Down goes on counting, up counts back.
    apply_cell_grip(&mut table, range, CELL_GRIP_FILL, at(3, 1));
    apply_cell_grip(&mut table, range, CELL_GRIP_FILL, at(0, 1));
    assert_eq!((0..4).map(|row| table.cell_text(row, 1).unwrap()).collect::<Vec<_>>(), ["5", "10", "15", "20"]);
    // Two texts count on by their number; a locked cell is passed over.
    apply_cell_grip(&mut table, (0, 2, 1, 2), CELL_GRIP_FILL, at(3, 2));
    assert_eq!((table.cell_text(2, 2), table.cell_text(3, 2)), (Some("Door 8"), Some("")));
    // The number of a single text may be part of its name: it repeats.
    apply_cell_grip(&mut table, (1, 2, 1, 2), CELL_GRIP_FILL, at(1, 3));
    assert_eq!(table.cell_text(1, 3), Some("Door 7"));
}

#[test]
fn a_grip_stops_at_the_text() {
    let mut before = sized(&[100.0, 50.0], &[20.0, 20.0]);
    before.set_cell_text(0, 0, "Reinforcement");
    set_text_height(&mut before, 0, 0, 5.0);
    let doc = Document::new();
    let drag = |width: f64, height: f64| {
        let mut table = before.clone();
        table.columns[0].width = width;
        table.rows[0].height = height;
        keep_grip_off_text(&before, &mut table, 101, None, &doc);
        (table.columns[0].width, table.rows[0].height)
    };
    // Room enough: the drag stands.
    assert_eq!(drag(90.0, 19.0), (90.0, 19.0));
    // The word and one line of it stay whole, however far the drag went.
    let (width, height) = drag(1.0, 1.0);
    assert!(width > 5.0 && width < 90.0, "{width}");
    assert!((5.0..20.0).contains(&height), "{height}");
    assert_eq!(drag(0.1, 0.1), (width, height));
}

#[test]
fn stored_cell_geometry_places_the_text_in_the_cell() {
    let mut table = sized(&[40.0, 60.0], &[20.0]);
    for column in 0..2 {
        table.set_cell_text(0, column, "Beam");
        set_text_height(&mut table, 0, column, 2.5);
    }
    // The first bottom right, the second middle centre.
    for (column, alignment) in [(0, 9), (1, 5)] {
        let content = &mut table.cell_mut(0, column).unwrap().contents[0];
        content.alignment = alignment;
        content.format_property_flags |= P::ALIGNMENT.bits() as i32;
    }
    let doc = Document::new();
    store_cell_geometry(&mut table, &doc, true);
    let margins = resolved_table_margins(&table, None);
    let geometry = |column: usize| table.cell(0, column).unwrap().geometries[0].clone();
    let corner = geometry(0);
    assert!(corner.width > 2.5 && (corner.height - 2.5).abs() < 1.0);
    let (right, bottom) = (corner.distance_to_top_left.x + corner.width, corner.distance_to_top_left.y - corner.height);
    assert!((right - (40.0 - margins.0)).abs() < 1e-6, "{right}");
    assert!((bottom + (20.0 - margins.1)).abs() < 1e-6, "{bottom}");
    let centre = geometry(1).distance_to_center;
    assert!((centre.x - 30.0).abs() < 1e-6 && (centre.y + 10.0).abs() < 1e-6, "{centre:?}");
    assert!(table.rows[0].cells.iter().all(|cell| cell.geometry_data_flag == 7));
}

#[test]
fn a_scripted_merge_reaches_the_cells() {
    let old = sized(&[10.0; 3], &[4.0; 3]);
    let mut new = old.clone();
    new.merged_ranges = vec![CellRange::new(0, 1, 1, 2)];
    normalize_scripted_table(Some(&old), &mut new);
    let spans = |table: &Table| table.rows.iter().flat_map(|r| &r.cells).map(|c| (c.merge_width, c.merge_height)).filter(|s| *s != (1, 1)).collect::<Vec<_>>();
    assert_eq!(spans(&new), [(2, 2)]);
    assert!(new.cell(0, 1).unwrap().is_merged());
    assert_eq!(widen_to_merged(&new, (1, 2, 1, 2)), (0, 1, 1, 2));
    let merged = new.clone();
    new.merged_ranges.clear();
    normalize_scripted_table(Some(&merged), &mut new);
    assert!(spans(&new).is_empty());
}
