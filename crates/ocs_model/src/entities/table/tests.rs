use super::*;

/// The lines along the text of a cell and in its fractions have no letters
/// of their own, and are drawn with the borders.
#[test]
fn the_lines_of_a_cell_text_are_drawn() {
    let document = document::Document::new();
    let points = |text: &str| -> usize {
        let mut table = Table::new(document::types::Vector3::ZERO, 1, 1);
        table.set_column_width(0, 40.0);
        table.rows[0].height = 10.0;
        assert!(table.set_cell_text(0, 0, text));
        let wires = tessellate_table(&table, &document, false, [1.0; 4], 1.0, 1.0, true);
        let points = wires.iter().flat_map(|wire| wire.points.iter());
        points.filter(|point| point[0].is_finite()).count()
    };
    let plain = points("AB");
    for (text, lines) in [("\\LAB", 1), ("\\O\\KAB", 2), ("\\S1/2;", 1), ("\\S1^2;", 0)] {
        assert_eq!(points(text), plain + 2 * lines, "{text}");
    }
}

/// A cell draws in its whole text style, as a paragraph does: also in the big
/// font that the style names and is nowhere. One without a style is plain.
#[test]
fn a_cell_knows_that_its_big_font_is_missing() {
    let mut document = document::Document::new();
    let mut style = document::tables::TextStyle::new("Big");
    style.font_file = "txt.shx".into();
    style.big_font_file = "ocs-nowhere.shx".into();
    style.width_factor = 0.5;
    style.handle = document.allocate_handle();
    let handle = style.handle;
    document.text_styles.add(style).unwrap();
    let styles = CellTextStyles::of(&document);
    let [cell, plain] = [Some(handle), None].map(|handle| styles.get(handle));
    assert_eq!((cell.files.lacks_big, cell.width_factor), (true, 0.5));
    assert_eq!((plain.files.lacks_big, plain.width_factor), (false, 1.0));
    assert_eq!(plain.font_name, "txt");
}

/// The fill diamond also runs up and left, a number series backwards.
#[test]
fn fill_grip_fills_up_and_left_too() {
    let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 6, 6);
    for (row, column, text) in [(3, 3, "5"), (4, 3, "6")] {
        table.set_cell_text(row, column, text);
        let cell = table.cell_mut(row, column).unwrap();
        cell.contents[0].value.value_type = document::entities::table::CellValueType::Long;
    }
    let (origin, horizontal, down) = grip_frame(&table);
    let centre = |t: &Table, row: usize, column: usize| {
        let x: f64 = t.columns.iter().take(column).map(|c| c.width).sum::<f64>()
            + t.columns[column].width / 2.0;
        let y: f64 =
            t.rows.iter().take(row).map(|r| r.height).sum::<f64>() + t.rows[row].height / 2.0;
        origin + horizontal * x + down * y
    };
    let mut up = table.clone();
    apply_cell_grip(&mut up, (3, 3, 4, 3), CELL_GRIP_FILL, centre(&table, 1, 3));
    let text = |t: &Table, r: usize, c: usize| t.cell(r, c).unwrap().text_value().to_string();
    assert_eq!((text(&up, 2, 3), text(&up, 1, 3)), ("4".into(), "3".into()));
    assert_eq!(text(&up, 0, 3), "", "only up to the cursor's row");

    let mut left = table.clone();
    left.set_cell_text(3, 3, "A");
    apply_cell_grip(
        &mut left,
        (3, 3, 3, 3),
        CELL_GRIP_FILL,
        centre(&table, 3, 1),
    );
    assert_eq!(
        (text(&left, 3, 2), text(&left, 3, 1), text(&left, 3, 0)),
        ("A".into(), "A".into(), String::new())
    );
}

/// Two numbered texts dragged on count on, each way and across columns;
/// equal texts repeat, whatever numbers they hold.
#[test]
fn fill_grip_continues_numbered_texts() {
    let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 2, 6);
    for (row, column, text) in [
        (0, 2, "Pump 3"),
        (0, 3, "Pump 4"),
        (1, 2, "X200-M2"),
        (1, 3, "X200-M2"),
    ] {
        table.set_cell_text(row, column, text);
    }
    let (origin, horizontal, down) = grip_frame(&table);
    let centre = |column: usize| {
        let x: f64 = table.columns.iter().take(column).map(|c| c.width).sum::<f64>()
            + table.columns[column].width / 2.0;
        origin + horizontal * x + down * (table.rows[0].height / 2.0)
    };
    let row = |t: &Table, r: usize| -> Vec<String> {
        (0..6).map(|c| t.cell(r, c).unwrap().text_value().to_string()).collect()
    };
    let mut right = table.clone();
    apply_cell_grip(&mut right, (0, 2, 1, 3), CELL_GRIP_FILL, centre(5));
    assert_eq!(row(&right, 0)[2..], ["Pump 3", "Pump 4", "Pump 5", "Pump 6"]);
    assert_eq!(row(&right, 1)[2..], ["X200-M2"; 4]);
    let mut left = table.clone();
    apply_cell_grip(&mut left, (0, 2, 1, 3), CELL_GRIP_FILL, centre(0));
    assert_eq!(row(&left, 0)[..4], ["Pump 1", "Pump 2", "Pump 3", "Pump 4"]);
}

/// A row that names the data cell style is a data row wherever it is.
/// Drawn from its cells, the first and second rows of a table of data
/// rows take the data text height, as the rows below them do — also
/// when the table style has its three row styles and no cell styles to
/// look the name up in.
#[test]
fn rows_that_name_the_data_style_are_drawn_as_data_rows_wherever_they_are() {
    use document::types::Vector3;
    let mut document = document::Document::new();
    let mut style = document::objects::TableStyle::standard();
    style.title_row_style.text_height = 6.0;
    style.header_row_style.text_height = 4.5;
    style.data_row_style.text_height = 2.0;
    assert!(
        style.modern_overrides.is_empty(),
        "the style has its three row styles only"
    );
    let handle = document.allocate_handle();
    document
        .objects
        .insert(handle, document::objects::ObjectType::TableStyle(Box::new(style)));
    let mut table = Table::new(Vector3::ZERO, 3, 1);
    table.table_style_handle = Some(handle);
    table.columns[0].width = 60.0;
    for row in &mut table.rows {
        row.height = 12.0;
        // The data cell style, by its id.
        row.style_id = 3;
    }
    // How high the text of `row` is drawn, alone in the table.
    let drawn = |row: usize| {
        let mut table = table.clone();
        table.set_cell_text(row, 0, "H");
        let wires = tessellate_table(&table, &document, false, [1.0; 4], 1.0, 1.0, true);
        let text = wires
            .iter()
            .find(|wire| !wire.text_verts.is_empty())
            .expect("the cell's text is drawn");
        text.aabb[3] - text.aabb[1]
    };
    let (first, second, third) = (drawn(0), drawn(1), drawn(2));
    assert!(
        (first - third).abs() < 1e-3 && (second - third).abs() < 1e-3,
        "the first rows' text is {first} and {second} high, a data row's {third}"
    );
}

/// The band of row numbers and column letters around a table being
/// edited is as high as the smallest text of its rows. A table of data
/// rows measures it by the data style alone: not by the title or header
/// style when it has one or two rows, nor by a smaller title text when
/// it has more.
#[test]
fn the_indicator_of_a_table_of_data_rows_takes_the_data_text_height() {
    use document::types::Vector3;
    // The indicator's text height for `rows` data rows, in a table style
    // with these title, header and data text heights.
    let indicator = |heights: [f64; 3], rows: usize| {
        let mut document = document::Document::new();
        let mut style = document::objects::TableStyle::standard();
        style.title_row_style.text_height = heights[0];
        style.header_row_style.text_height = heights[1];
        style.data_row_style.text_height = heights[2];
        let handle = document.allocate_handle();
        document
            .objects
            .insert(handle, document::objects::ObjectType::TableStyle(Box::new(style)));
        let mut table = Table::new(Vector3::ZERO, rows, 1);
        table.table_style_handle = Some(handle);
        // Cells large enough for the text, so the band is not shrunk to fit them.
        table.columns[0].width = 100.0;
        for row in &mut table.rows {
            row.style_id = 3;
            row.height = 30.0;
        }
        table_indicator(&table, &document, None)
            .expect("the table has cells")
            .text_height
    };
    let small_data = [1, 2, 3].map(|rows| indicator([6.0, 4.5, 2.0], rows));
    let large_data = indicator([2.0, 2.0, 6.0], 3);
    assert!(
        small_data.iter().all(|height| (height - 2.0).abs() < 1e-6)
            && (large_data - 6.0).abs() < 1e-6,
        "data text 2 high: {small_data:?} for one, two and three rows; \
             data text 6 high under a title of 2: {large_data}"
    );
}

/// A cell taller text than its row, top-centred, with no margin of its
/// own: the cell editor puts its text at the table's margin below the
/// cell's top edge, as the table draws it, not half the text height down
/// (which is near the middle of the row and runs the caret into the next).
#[test]
fn the_cell_editor_text_sits_at_the_table_margin_below_the_top_edge() {
    use document::entities::table::CellStylePropertyFlags as P;
    use document::types::Vector3;
    let mut document = document::Document::new();
    let style = document.allocate_handle();
    let standard = document::objects::TableStyle::standard();
    let margin = standard.vertical_margin;
    document
        .objects
        .insert(style, document::objects::ObjectType::TableStyle(Box::new(standard)));
    let mut table = Table::new(Vector3::ZERO, 1, 1);
    table.table_style_handle = Some(style);
    table.columns[0].width = 12.27;
    table.rows[0].height = 4.10;
    table.set_cell_text(0, 0, "Text");
    let cell = table.cell_mut(0, 0).unwrap();
    let own = cell.style.get_or_insert_with(Default::default);
    own.text_height = 4.572;
    own.alignment = 2;
    own.property_flags.insert(P::TEXT_HEIGHT | P::ALIGNMENT);
    table.block_record_handle = None;
    let picture = cell_picture(&document, &table, 0, 0).expect("the cell has a picture");
    assert!(
        margin > 1e-6 && margin < 4.572 * 0.5,
        "a small table margin"
    );
    assert!(
        (picture.text.insertion_point.y.abs() - margin).abs() < 1e-9,
        "the text starts {} below the top, not {margin}",
        picture.text.insertion_point.y.abs()
    );
}

/// A table turned a quarter (direction +Y) as files save it: its picture
/// block already holds the table turned, relative to the insertion point
/// (the top edge runs up from it, the cell text reads along +Y). The
/// picture is drawn there unturned, not turned a second time, and the
/// cell editor still finds the cell's drawn text in it. (#4453)
#[test]
fn a_turned_tables_picture_is_drawn_as_saved() {
    use document::types::Vector3;
    let mut document = document::Document::new();
    let mut text = document::MText::new();
    text.value = "A".into();
    text.height = 0.5;
    // Laid out along +X it would be at (3, -1); turned a quarter, (1, 3).
    text.insertion_point = Vector3::new(1.0, 3.0, 0.0);
    text.rotation = std::f64::consts::FRAC_PI_2;
    let top = document::entities::Line::from_points(Vector3::ZERO, Vector3::new(0.0, 6.0, 0.0));
    crate::entities::doc_edit::define_block_raw_doc(
        &mut document,
        "*T1",
        Vector3::ZERO,
        &[
            document::EntityType::MText(Box::new(text)),
            document::EntityType::Line(top),
        ],
    );
    let record = document.block_records.get("*T1").expect("the picture block");
    let (record_handle, text_handle) = (record.handle, record.entity_handles[0]);
    let mut table = Table::new(Vector3::new(40.0, 0.0, 0.0), 1, 1);
    table.horizontal_direction = Vector3::new(0.0, 1.0, 0.0);
    table.columns[0].width = 6.0;
    table.rows[0].height = 2.0;
    table.set_cell_text(0, 0, "A");
    table.block_name = "*T1".into();
    table.block_record_handle = Some(record_handle);

    let picture = crate::entities::block_ref::entity_render_block_uses(
        &document,
        &document::EntityType::Table(Box::new(table.clone())),
        1.0,
    )
    .into_iter()
    .find(|u| u.active && u.role == crate::entities::block_ref::BlockRole::TablePicture)
    .expect("the table draws its picture");
    let transform = crate::entities::block_ref::insert_transform(&document, &picture.insert);
    let end = transform.apply(Vector3::new(0.0, 6.0, 0.0));
    assert!(
        (end.x - 40.0).abs() < 1e-9 && (end.y - 6.0).abs() < 1e-9,
        "the top edge ends at (40, 6), up from the insertion point, not at ({}, {})",
        end.x,
        end.y
    );
    let cell = cell_picture(&document, &table, 0, 0).expect("the cell has a picture");
    assert_eq!(cell.members, [text_handle], "the cell's drawn text is found");
}

/// The picture holds the table turned to its direction: turning the table
/// lets go of it (drawn again from the cells, and written anew along the
/// new direction), moving it keeps the picture.
#[test]
fn turning_a_table_lets_go_of_its_picture_and_moving_keeps_it() {
    use document::types::Vector3;
    let turned_or_moved = |transform: &EntityTransform| {
        let mut table = Table::new(Vector3::ZERO, 1, 1);
        table.block_name = "*T1".into();
        table.block_record_handle = Some(document::Handle::new(0x40));
        table.apply_transform(transform);
        table.block_record_handle
    };
    assert!(
        turned_or_moved(&EntityTransform::Translate(DVec3::new(5.0, 2.0, 0.0))).is_some(),
        "a moved table keeps its picture"
    );
    assert!(
        turned_or_moved(&EntityTransform::Rotate {
            center: DVec3::ZERO,
            axis: DVec3::Z,
            angle_rad: std::f64::consts::FRAC_PI_2,
        })
        .is_none(),
        "a turned table lets go of its picture"
    );
    assert!(
        turned_or_moved(&EntityTransform::Rotate {
            center: DVec3::ZERO,
            axis: DVec3::Z,
            angle_rad: std::f64::consts::TAU,
        })
        .is_some(),
        "a full turn leaves it as it was"
    );
}

/// Text wraps between the margins it is placed against: a long
/// left-aligned line ends inside the cell, not past the
/// cell's edge (with no table margin the text sits half its height in).
#[test]
fn wrapped_cell_text_stays_inside_the_cell() {
    use document::entities::table::CellStylePropertyFlags as P;
    let document = document::Document::new();
    let mut table = Table::new(document::types::Vector3::ZERO, 1, 1);
    table.columns[0].width = 2.0;
    table.rows[0].height = 2.0;
    table.set_cell_text(0, 0, &"l".repeat(200));
    let style = table
        .cell_mut(0, 0)
        .unwrap()
        .style
        .get_or_insert_with(Default::default);
    style.alignment = 4;
    style.property_flags.insert(P::ALIGNMENT);
    let wires = tessellate_table(&table, &document, false, [1.0; 4], 1.0, 1.0, true);
    let text = wires
        .iter()
        .find(|wire| !wire.text_verts.is_empty())
        .expect("the cell's text is drawn");
    // The glyph quads' bounds (a little wider than the ink) stay
    // inside the cell's edges at 0 and 2.
    assert!(
        text.aabb[2] <= 2.0,
        "text ends at {} past the cell's edge",
        text.aabb[2]
    );
    assert!(text.aabb[0] >= 0.0, "text starts at {}", text.aabb[0]);
}

/// The borders a cell shows snap where they meet, never at the middle of a
/// cell; the edges a merge or a hidden border leaves out do not snap. Far
/// from the origin the points stay exact.
#[test]
fn visible_cell_borders_snap_at_their_corners_only() {
    use crate::display::wire_model::SnapHint;
    let document = document::Document::new();
    let at = document::types::Vector3::new(500_000.123, 300_000.456, 0.0);
    let mut table = Table::new(at, 2, 2);
    for column in &mut table.columns {
        column.width = 4.0;
    }
    for row in &mut table.rows {
        row.height = 1.0;
    }
    let snaps = |table: &Table| -> Vec<(glam::DVec3, bool)> {
        tessellate_table(table, &document, false, [1.0; 4], 1.0, 1.0, true)
            .iter()
            .flat_map(|wire| wire.iter_snap_points().collect::<Vec<_>>())
            .filter_map(|(point, hint)| match hint {
                SnapHint::Endpoint => Some((point, false)),
                SnapHint::Midpoint => Some((point, true)),
                _ => None,
            })
            .collect()
    };
    let has = |found: &[(glam::DVec3, bool)], x: f64, y: f64, middle: bool| {
        let want = glam::DVec3::new(at.x + x, at.y - y, 0.0);
        found
            .iter()
            .any(|(point, m)| *m == middle && point.distance(want) < 1e-6)
    };
    let grid = snaps(&table);
    assert_eq!(grid.len(), 9, "nine corners and no middles: {grid:?}");
    assert!(has(&grid, 4.0, 1.0, false), "the inner corner");
    assert!(has(&grid, 8.0, 2.0, false), "the last corner");

    // The line between the top two cells hidden from both sides.
    use document::entities::table::CellEdgeFlags as E;
    let mut hidden = table.clone();
    for (column, edge) in [(0, E::RIGHT), (1, E::LEFT)] {
        let cell = hidden.cell_mut(0, column).unwrap();
        let style = cell.style.get_or_insert_with(Default::default);
        style.applied_border_edges.insert(edge);
        if edge == E::RIGHT {
            style.right_border.invisible = true;
        } else {
            style.left_border.invisible = true;
        }
    }
    let hidden = snaps(&hidden);
    assert!(has(&hidden, 4.0, 1.0, false), "the line below still ends here");

    // The top row merged: its inner line is gone, the edge is one line.
    table.merge_cells(document::entities::table::CellRange::new(0, 0, 0, 1));
    let merged = snaps(&table);
    assert!(!has(&merged, 4.0, 0.0, false), "no corner inside a merge");
    assert!(has(&merged, 4.0, 1.0, false), "the line below starts here");
}

/// An empty cell shows the height text typed into it will have: the
/// table style's, not a fixed one.
#[test]
fn an_empty_cell_shows_the_text_height_of_its_style() {
    let table = Table::new(document::types::Vector3::ZERO, 3, 2);
    let cell = table.cell(2, 1).unwrap();
    assert!(cell.contents.is_empty(), "a new cell has no content");
    let shown = panel_cell_text_height(&table, &table.rows[2], 1, cell, Some(4.572));
    assert_eq!(shown, 4.572);
}

/// A row fitted to wrapped text holds every line: the last line ends
/// above the cell's bottom edge, as the text is placed against the
/// same margins it is fitted with.
#[test]
fn fitted_row_holds_all_wrapped_lines() {
    let document = document::Document::new();
    let mut table = Table::new(document::types::Vector3::ZERO, 1, 1);
    table.columns[0].width = 2.0;
    table.rows[0].height = 0.1;
    table.set_cell_text(0, 0, &"l ".repeat(40));
    assert!(settle_table(&mut table, &document));
    let wires = tessellate_table(&table, &document, false, [1.0; 4], 1.0, 1.0, true);
    let text = wires
        .iter()
        .find(|wire| !wire.text_verts.is_empty())
        .expect("the cell's text is drawn");
    let bottom = f64::from(text.aabb[1]);
    let height = table.rows[0].height;
    assert!(
        bottom >= -height,
        "text reaches {bottom}, below the cell's bottom edge at {}",
        -height
    );
}

/// An empty row keeps the height of one line of its text and its
/// margins, like a row with text: a row grip dragged onto the row above
/// must not squeeze it to nothing, or its grips sit on the neighbour's
/// and it can no longer be dragged back.
#[test]
fn an_empty_row_squeezed_by_its_grip_keeps_one_line() {
    let document = document::Document::new();
    let mut table = Table::new(document::types::Vector3::ZERO, 2, 1);
    table.columns[0].width = 20.0;
    for row in &mut table.rows {
        row.height = 10.0;
    }
    table.set_cell_text(0, 0, "x");
    let (origin, _, down) = grip_frame(&table);
    apply_cell_grip(
        &mut table,
        (1, 0, 1, 0),
        CELL_GRIP_BOTTOM,
        origin + down * 10.0,
    );
    assert!(table.rows[1].height < 1e-3, "the drag squeezes the row");
    settle_table(&mut table, &document);
    let mut one_line = Table::new(document::types::Vector3::ZERO, 1, 1);
    one_line.columns[0].width = 20.0;
    one_line.rows[0].height = 1e-6;
    one_line.set_cell_text(0, 0, "x");
    settle_table(&mut one_line, &document);
    let need = one_line.rows[0].height;
    assert!(need > 0.1, "a line of text needs {need}");
    assert!(
        (table.rows[1].height - need).abs() < 1e-9,
        "the empty row is {} high, a line needs {need}",
        table.rows[1].height
    );
}

/// A file keeps where each cell's text sat when it was saved. That
/// placement holds only while the table is as the file left it: once
/// the table is edited (its picture block dropped), the cell's
/// alignment places the content again.
#[test]
fn a_files_stored_cell_placement_is_dropped_once_the_table_is_edited() {
    use document::types::{Handle, Vector3};
    let document = document::Document::new();
    let mut table = Table::new(Vector3::ZERO, 2, 2);
    table.set_cell_text(1, 1, "x");
    let at = Vector3::new(1.0, -0.5, 0.0);
    table.cell_mut(1, 1).unwrap().contents[0].geometry =
        Some(document::entities::table::CellContentGeometry {
            distance_to_top_left: at,
            distance_to_center: at,
            width: 0.2,
            height: 0.2,
            outer_width: 0.2,
            outer_height: 0.2,
            flags: 0,
        });
    table.block_record_handle = Some(Handle::new(0x2A));
    let placed = |t: &Table| {
        let cell = t.cell(1, 1).unwrap();
        resolved_content_geometry(&document, t, 1, 1, cell, 0).is_some()
    };
    assert!(placed(&table), "as opened: the file's placement");
    let style = table
        .cell_mut(1, 1)
        .unwrap()
        .style
        .get_or_insert_with(Default::default);
    style.alignment = 1;
    style
        .property_flags
        .insert(document::entities::table::CellStylePropertyFlags::ALIGNMENT);
    table.block_record_handle = None;
    assert!(
        !placed(&table),
        "after an edit the cell's alignment places the text"
    );
}

#[test]
fn table_grips_say_what_they_change() {
    let table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 3, 3);
    let label = |id: usize| table.grip_menu(id)[0].label;
    assert_eq!(label(0), "Move table");
    assert_eq!(label(4), "Break table");
    assert_eq!(label(101), "Column width");
    assert_eq!(label(CELL_GRIP_BOTTOM), "Row height");
    assert_eq!(label(CELL_GRIP_FILL), "Autofill cells");
    for id in table.grips().iter().map(|grip| grip.id) {
        assert_ne!(label(id), "Stretch", "grip {id}");
    }
}

fn grip_at(table: &Table, id: usize) -> glam::DVec3 {
    table
        .grips()
        .into_iter()
        .find(|grip| grip.id == id)
        .expect("grip")
        .world
}

/// The bottom-middle arrow breaks the table where it is left, then sits
/// on the first piece's bottom; left below the table it joins it again.
#[test]
fn break_grip_sits_on_the_first_piece_and_joins_below_the_table() {
    use document::entities::table::BreakOptionFlags;
    let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 8, 2);
    let total = table.total_height();
    let (origin, _, down) = grip_frame(&table);
    let depth = |p: glam::DVec3| (p - origin).dot(down);
    assert!((depth(grip_at(&table, 4)) - total).abs() < 1e-9);

    let row = table.rows[0].height;
    table.apply_grip(4, GripApply::Absolute(origin + down * (row * 2.4)));
    assert!(table
        .break_options
        .contains(BreakOptionFlags::ENABLE_BREAKS));
    for id in [2, 3, 4] {
        assert!(
            (depth(grip_at(&table, id)) - row * 2.0).abs() < 1e-9,
            "grip {id}"
        );
    }
    // dragging it again moves the break instead of doing nothing
    table.apply_grip(4, GripApply::Translate(down * row));
    assert!((depth(grip_at(&table, 4)) - row * 3.0).abs() < 1e-9);

    table.apply_grip(4, GripApply::Absolute(origin + down * (total + 1.0)));
    assert!(!table
        .break_options
        .contains(BreakOptionFlags::ENABLE_BREAKS));
    assert!((depth(grip_at(&table, 4)) - total).abs() < 1e-9);
}

/// The top and left grips of a picked cell move the edge it shares with
/// the row above / the column to its left: dragging the third row's top
/// edge up shrinks the second row by what the third gains, and the
/// table keeps its height (and width for the left edge).
#[test]
fn a_cells_top_and_left_grips_move_the_edge_shared_with_its_neighbour() {
    let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 4, 3);
    for row in &mut table.rows {
        row.height = 10.0;
    }
    for column in &mut table.columns {
        column.width = 20.0;
    }
    let (origin, horizontal, down) = grip_frame(&table);
    let at = |x: f64, y: f64| origin + horizontal * x + down * y;
    let heights = |table: &Table| table.rows.iter().map(|row| row.height).collect::<Vec<_>>();
    let widths = |table: &Table| {
        table
            .columns
            .iter()
            .map(|column| column.width)
            .collect::<Vec<_>>()
    };

    // Third row's top edge (y = 20) dragged up by 4.
    apply_cell_grip(&mut table, (2, 1, 2, 1), CELL_GRIP_TOP, at(30.0, 16.0));
    assert_eq!(heights(&table), vec![10.0, 6.0, 14.0, 10.0]);
    // Second column's left edge (x = 20) dragged left by 5.
    apply_cell_grip(&mut table, (2, 1, 2, 1), CELL_GRIP_LEFT, at(15.0, 23.0));
    assert_eq!(widths(&table), vec![15.0, 25.0, 20.0]);
    // Dragged down past the cell's own bottom: the edge stops just short
    // of it, and the total height still holds.
    apply_cell_grip(&mut table, (2, 1, 2, 1), CELL_GRIP_TOP, at(30.0, 60.0));
    let h = heights(&table);
    assert!(h[2] > 0.0 && h[2] < 1.0e-3, "{h:?}");
    assert!((h.iter().sum::<f64>() - 40.0).abs() < 1.0e-9, "{h:?}");
    // The first row has no neighbour above: its top edge still narrows it.
    apply_cell_grip(&mut table, (0, 0, 0, 0), CELL_GRIP_TOP, at(10.0, 3.0));
    assert_eq!(table.rows[0].height, 7.0);
}

fn sample_table() -> Table {
    let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 2, 2);
    table.set_cell_text(0, 0, "10");
    table.set_cell_text(0, 1, "20");
    table.set_cell_text(1, 0, "30");
    table.set_cell_text(1, 1, "40");
    table
}

/// One clicked cell, as the viewport sets it: a one-cell range.
fn pick_cell(row: usize, column: usize) {
    set_prop_cell_range(Some((row, column, row, column)));
    set_prop_current_cell(row * 2 + column);
}

/// The panel row `field` as debug text (any value kind).
fn panel_value(table: &Table, field: &str) -> String {
    table
        .geometry_properties(&[])
        .iter()
        .flat_map(|section| section.props.iter())
        .find(|prop| prop.field == field)
        .map(|prop| format!("{:?}", prop.value))
        .unwrap_or_else(|| panic!("no panel row {field}"))
}

/// Cell size and margins are typed into the same input rows as the text
/// height, not shown as read-only text.
#[test]
fn cell_size_and_margin_rows_are_editable_inputs() {
    let table = sample_table();
    pick_cell(1, 1);
    for field in [
        "tbl_cell_width",
        "tbl_cell_height",
        "tbl_cell_hmargin",
        "tbl_cell_vmargin",
        "tbl_cell_text_height",
    ] {
        assert!(
            panel_value(&table, field).starts_with("EditNumber"),
            "{field}: {}",
            panel_value(&table, field)
        );
    }
    set_prop_cell_range(None);
}

/// Several picked cells: a row whose values differ shows *VARIES*, one
/// whose values agree keeps it; the first cell no longer stands for all.
#[test]
fn picked_cells_show_varies_where_they_differ() {
    let table = sample_table();
    set_prop_cell_range(Some((0, 0, 1, 1)));
    set_prop_current_cell(0);
    let contents = panel_value(&table, "tbl_cell_text");
    let width = panel_value(&table, "tbl_cell_width");
    set_prop_cell_range(None);
    assert!(
        contents.contains(crate::entities::common::VARIES_LABEL),
        "{contents}"
    );
    assert!(
        !width.contains(crate::entities::common::VARIES_LABEL),
        "{width}"
    );
    // A single cell still shows its own value.
    pick_cell(1, 1);
    assert!(panel_value(&table, "tbl_cell_text").contains("40"));
    set_prop_cell_range(None);
}

/// A height typed for a picked column of cells goes to each row, as the
/// reference does; it used to scale the span to the typed total.
#[test]
fn picked_cells_height_sets_each_row() {
    let mut table = sample_table();
    for row in table.rows.iter_mut() {
        row.height = 4.5;
    }
    set_prop_cell_range(Some((0, 0, 1, 0)));
    set_prop_current_cell(0);
    table.apply_geom_prop("tbl_cell_height", "0.8");
    set_prop_cell_range(None);
    let heights: Vec<f64> = table.rows.iter().map(|row| row.height).collect();
    assert_eq!(heights, vec![0.8, 0.8]);
}

/// The panel's text height is the drawn one: a whole-text inline height
/// or the content's own format outrank the style chain. Typing a height
/// replaces both, so the typed value is what gets drawn.
#[test]
fn panel_text_height_is_the_drawn_height() {
    use document::entities::table::CellStylePropertyFlags as P;
    let mut table = sample_table();
    table.set_cell_text(0, 0, "{\\H2.5;Invertor}");
    pick_cell(0, 0);
    assert!(panel_value(&table, "tbl_cell_text_height").contains("2.5"));
    table.apply_geom_prop("tbl_cell_text_height", "0.3");
    assert_eq!(table.cell(0, 0).unwrap().text_value(), "Invertor");
    assert!(panel_value(&table, "tbl_cell_text_height").contains("0.3"));

    let content = &mut table.cell_mut(0, 1).unwrap().contents[0];
    content.format_property_flags |= P::TEXT_HEIGHT.bits() as i32;
    content.text_height = 1.25;
    pick_cell(0, 1);
    assert!(panel_value(&table, "tbl_cell_text_height").contains("1.25"));
    table.apply_geom_prop("tbl_cell_text_height", "0.4");
    assert_eq!(table.cell(0, 1).unwrap().contents[0].text_height, 0.4);
    set_prop_cell_range(None);
    set_prop_current_cell(0);
}

/// A text height set on the cell content (what the reference stores when
/// the cell's Text height is edited) is drawn, so the panel with a
/// drawing's row style shows it, not the row style's height.
#[test]
fn the_panel_with_a_row_style_shows_the_content_text_height() {
    use document::entities::table::CellStylePropertyFlags as P;
    let mut table = sample_table();
    {
        let content = &mut table.cell_mut(0, 0).unwrap().contents[0];
        content.text_height = 0.3;
        content.format_override_flags = P::TEXT_HEIGHT.bits() as i32;
    }
    let shown = |table: &Table, row: usize, column: usize| {
        panel_cell_text_height(
            table,
            &table.rows[row],
            column,
            table.cell(row, column).unwrap(),
            Some(0.110186),
        )
    };
    assert_eq!(shown(&table, 0, 0), 0.3);
    // A cell without an override still shows the row style's height.
    assert_eq!(shown(&table, 0, 1), 0.110186);
    // An inline factor scales the height the style gives; an absolute
    // inline height is the height.
    table.set_cell_text(0, 1, "\\H0.5x;abc");
    assert!((shown(&table, 0, 1) - 0.055093).abs() < 1e-9);
    table.set_cell_text(1, 1, "{\\H0.25;abc}");
    assert_eq!(shown(&table, 1, 1), 0.25);
}

#[test]
fn whole_text_inline_height_only_reads_absolute_whole_text() {
    assert_eq!(whole_text_inline_height("\\H2;abc"), Some(2.0));
    assert_eq!(whole_text_inline_height("{\\H0.25;abc}"), Some(0.25));
    assert_eq!(whole_text_inline_height("\\H2x;abc"), None);
    assert_eq!(whole_text_inline_height("\\H2;a\\H3;b"), None);
    assert_eq!(whole_text_inline_height("abc"), None);
    assert_eq!(
        strip_whole_text_inline_height("{\\H2;abc}").as_deref(),
        Some("abc")
    );
    assert_eq!(
        strip_whole_text_inline_height("\\H2;abc").as_deref(),
        Some("abc")
    );
}

/// A colour picked in a cell's editor wraps the value as `{\C1;2}`; the
/// data type check reads the value `2`, not the formatting codes.
#[test]
fn the_data_type_check_ignores_formatting_codes() {
    use document::entities::table::{CellStyle, CellStylePropertyFlags as P};
    let document = document::Document::new();
    let mut table = sample_table();
    let mut style = CellStyle::default();
    style.property_flags.insert(P::DATA_TYPE);
    style.value_data_type = 2;
    table.cell_mut(0, 0).unwrap().style = Some(style);
    assert!(typed_text_fits(&document, &table, 0, 0, "2"));
    assert!(typed_text_fits(&document, &table, 0, 0, "{\\C1;2}"));
    assert!(typed_text_fits(&document, &table, 0, 0, "\\H0.3;\\C3;4.5"));
    assert!(!typed_text_fits(&document, &table, 0, 0, "{\\C1;word}"));
    assert_eq!(strip_inline_format_codes("{\\C1;2}"), "2");
    assert_eq!(strip_inline_format_codes("a\\\\b\\{c"), "a\\b{c");
    // The value typed into a General cell is typed by its plain text.
    assert_eq!(entered_value_type("{\\C1;2}"), entered_value_type("2"));
}

/// A formula fits a cell of any data type: it is stored as a formula
/// field, and the type is for the value it shows. One colour over the
/// whole formula is the cell's text colour; a code inside the formula,
/// or text that is not a formula, has to read as the type.
#[test]
fn a_formula_fits_a_cell_of_any_data_type() {
    use document::entities::table::{CellStyle, CellStylePropertyFlags as P};
    let document = document::Document::new();
    let mut table = sample_table();
    let mut style = CellStyle::default();
    style.property_flags.insert(P::DATA_TYPE);
    style.value_data_type = 2;
    table.cell_mut(0, 0).unwrap().style = Some(style);
    assert!(typed_text_fits(&document, &table, 0, 0, "=B1*2"));
    assert!(typed_text_fits(&document, &table, 0, 0, "=B1"));
    assert!(typed_text_fits(&document, &table, 0, 0, "{\\C1;=B1*2}"));
    assert!(!typed_text_fits(&document, &table, 0, 0, "=B1{\\C1;*2}"));
    assert!(!typed_text_fits(&document, &table, 0, 0, "=B1*"));
}

/// Delimiters located independently (`find('(')` forward, `rfind(')')`
/// backward) must not produce a reversed slice: `=)(` used to build
/// `&body[2..0]` — `slice index starts at 2 but ends at 0` — killing the
/// render pass from a single pasted cell value.
#[test]
fn malformed_formula_is_ignored_instead_of_panicking() {
    let table = sample_table();
    for expression in ["=)(", "=a)b(c", "=)"] {
        assert_eq!(
            evaluate_table_formula(&table, expression),
            None,
            "{expression} should not evaluate"
        );
    }
}

/// Well-formed formulas keep evaluating across the whole file — the
/// guard must only reject malformed delimiters.
#[test]
fn well_formed_formulas_still_evaluate() {
    let table = sample_table();
    assert_eq!(
        evaluate_table_formula(&table, "=SUM(A1:B2)"),
        Some("100".to_string())
    );
    assert_eq!(
        evaluate_table_formula(&table, "=AVERAGE(A1:B2)"),
        Some("25".to_string())
    );
    assert_eq!(
        evaluate_table_formula(&table, "=A1"),
        Some("10".to_string())
    );
    assert_eq!(evaluate_table_formula(&table, "not a formula"), None);
}

/// M048: a table formula is an expression, not just a lone aggregate.
/// The reference accepts cell references, numbers, parentheses and the
/// `+ - * / ^` operators (with `SUM`/`AVERAGE`/… callable inside them);
/// this build only understood a single `SUM(A1:B2)`-shaped call, so
/// `=A1*B1` or `=SUM(A1:B2)*2` showed their literal text in the cell.
#[test]
fn formula_arithmetic_combines_cells_numbers_and_aggregates() {
    let table = sample_table();
    for (expression, expected) in [
        ("=A1+B1", "30"),
        ("=A1*B1-A2", "170"),
        ("=(A1+B1)/2", "15"),
        ("=SUM(A1:B2)*2", "200"),
        ("=-A1", "-10"),
        ("=2^3", "8"),
        ("=A1+B1*2", "50"),
        ("=A1 * (B1 - A2)", "-100"),
    ] {
        assert_eq!(
            evaluate_table_formula(&table, expression),
            Some(expected.to_string()),
            "{expression}"
        );
    }
}

/// A table inside a block is drawn by `to_render`: a formula cell shows
/// its result there too, not the formula as typed.
#[test]
fn a_table_drawn_inside_a_block_shows_a_formula_result() {
    let document = document::Document::new();
    let drawn = |third: &str| -> Vec<[u64; 3]> {
        let mut table = Table::new(document::types::Vector3::ZERO, 2, 2);
        table.set_cell_text(0, 0, "2");
        table.set_cell_text(0, 1, "3");
        table.set_cell_text(1, 0, third);
        match table.to_render(&document).map(|entity| entity.object) {
            Some(RenderObject::Lines(points)) => points
                .iter()
                .map(|p| [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()])
                .collect(),
            _ => panic!("a table draws as lines"),
        }
    };
    assert_ne!(
        drawn("6"),
        drawn("7"),
        "the cell text is part of the drawing"
    );
    assert_eq!(drawn("=A1*B1"), drawn("6"));
}

/// The same expression reaches the rendered cell text: `content_display_value`
/// is what the tessellator draws for the cell.
#[test]
fn formula_arithmetic_is_what_the_cell_draws() {
    let document = document::Document::new();
    let mut table = Table::new(document::types::Vector3::ZERO, 2, 2);
    table.set_cell_text(0, 0, "2");
    table.set_cell_text(0, 1, "3");
    table.set_cell_text(1, 0, "=A1*B1");
    let cell = table.cell(1, 0).unwrap();
    assert_eq!(
        content_display_value(&document, &table, &cell.contents[0]),
        "6"
    );
}

/// A cell range can name any `usize` — `A1:A18446744073709551615`
/// parses to row ≈ 1.8e19. `cell()` returns None for out-of-bounds
/// indices, but the range loop still *walked* every index on the
/// render path. Clamping the walk to the table's own rows/columns
/// must collect exactly the same values (each skipped cell would
/// have been None) and stay instant; the elapsed guard keeps a
/// future un-clamped loop from creeping back in.
#[test]
fn a_filled_formula_moves_its_cell_references_with_the_cell() {
    assert_eq!(
        shift_formula_references("=SUM(A5:C5)", 1, 0).as_deref(),
        Some("=SUM(A6:C6)")
    );
    assert_eq!(
        shift_formula_references("=a1*Z2+3.5e2-AVERAGE(B1:B3)", 2, 1).as_deref(),
        Some("=B3*AA4+3.5e2-AVERAGE(C3:C5)")
    );
    assert_eq!(
        shift_formula_references("=SUM(B2:B4)", -1, -1).as_deref(),
        Some("=SUM(A1:A3)")
    );
    assert_eq!(shift_formula_references("=A1+1", -1, 0), None);
    assert_eq!(shift_formula_references("=B1+1", 0, -2), None);
    assert_eq!(column_letters(0), "A");
    assert_eq!(column_letters(25), "Z");
    assert_eq!(column_letters(26), "AA");
    assert_eq!(column_letters(701), "ZZ");
    assert_eq!(column_letters(702), "AAA");
}

/// A row or column inserted or deleted moves the references of the
/// table's formulas as a spreadsheet does: a reference follows its cell,
/// a range follows the rows inside it, a deleted cell becomes #REF!.
#[test]
fn a_formula_keeps_its_cells_across_an_inserted_or_deleted_row_or_column() {
    use TableLineEdit::*;
    let remap = remap_formula_references;
    // D5 is row 4, column 3.
    let above = InsertRows { at: 4, count: 1 };
    assert_eq!(remap("=(D5*515)/1000", above), "=(D6*515)/1000");
    assert_eq!(
        remap("=(D5*515)/1000", InsertRows { at: 5, count: 2 }),
        "=(D5*515)/1000"
    );
    assert_eq!(remap("=D5+D3", InsertRows { at: 3, count: 2 }), "=D7+D3");
    assert_eq!(remap("=D5*2", DeleteRows { first: 4, last: 4 }), "=#REF!*2");
    assert_eq!(remap("=D5*2", DeleteRows { first: 1, last: 2 }), "=D3*2");
    // A range grows with a row inserted inside it, moves with one above
    // it and shrinks to the cells that are left.
    assert_eq!(
        remap("=SUM(A2:A5)", InsertRows { at: 2, count: 1 }),
        "=SUM(A2:A6)"
    );
    assert_eq!(
        remap("=SUM(A2:A5)", InsertRows { at: 1, count: 1 }),
        "=SUM(A3:A6)"
    );
    assert_eq!(
        remap("=SUM(A2:A5)", DeleteRows { first: 1, last: 2 }),
        "=SUM(A2:A3)"
    );
    assert_eq!(
        remap("=SUM(A2:A5)", DeleteRows { first: 0, last: 1 }),
        "=SUM(A1:A3)"
    );
    assert_eq!(
        remap("=SUM(A2:A5)", DeleteRows { first: 3, last: 5 }),
        "=SUM(A2:A3)"
    );
    assert_eq!(
        remap("=SUM(A2:A3)+1", DeleteRows { first: 1, last: 2 }),
        "=SUM(#REF!)+1"
    );
    // Columns.
    assert_eq!(remap("=B1+C1", InsertColumns { at: 1, count: 1 }), "=C1+D1");
    assert_eq!(
        remap("=B1+C1", DeleteColumns { first: 2, last: 2 }),
        "=B1+#REF!"
    );
    assert_eq!(
        remap("=AVERAGE(A1:C1)", DeleteColumns { first: 0, last: 0 }),
        "=AVERAGE(A1:B1)"
    );
    // A row edit leaves the columns alone, and function names stay.
    assert_eq!(
        remap("=ATAN2(A1,B1)", InsertColumns { at: 0, count: 1 }),
        "=ATAN2(B1,C1)"
    );
    assert_eq!(
        remap("=SUM(B1:B2)", InsertRows { at: 5, count: 1 }),
        "=SUM(B1:B2)"
    );
    // A field's code: only the expression moves, not its format.
    assert_eq!(
        remap_expression_code(r#"\AcExpr (D5*515/1000) \f "%lu2%pr2""#, above).as_deref(),
        Some(r#"\AcExpr (D6*515/1000) \f "%lu2%pr2""#)
    );
    assert_eq!(remap_expression_code(r"\AcVar Date", above), None);
    // A field nested in the formula stays a field; only the cell moves.
    assert_eq!(
        remap_expression_code(
            r"\AcExpr ((B5*%<\_FldIdx 0>%)/1000)",
            InsertColumns { at: 1, count: 1 }
        )
        .as_deref(),
        Some(r"\AcExpr ((C5*%<\_FldIdx 0>%)/1000)")
    );
    assert_eq!(
        remap(
            r"=(B5*%<\AcVar CustomDP.P_W1>%)/1000",
            InsertColumns { at: 1, count: 1 }
        ),
        r"=(C5*%<\AcVar CustomDP.P_W1>%)/1000"
    );
}

#[test]
fn formula_range_evaluation_is_bounded_by_the_table() {
    let table = sample_table();
    let start = std::time::Instant::now();
    assert_eq!(
        evaluate_table_formula(&table, "=SUM(A1:A18446744073709551615)"),
        Some("40".to_string()),
        "A1:A… is column A only: 10 + 30"
    );
    assert_eq!(
        evaluate_table_formula(&table, "=COUNT(A1:A1000000000)"),
        Some("2".to_string()),
        "column A holds two numeric cells"
    );
    assert_eq!(
        evaluate_table_formula(&table, "=SUM(A1:Z999999999)"),
        Some("100".to_string())
    );
    assert_eq!(
        evaluate_table_formula(&table, "=AVERAGE(A1:ZZ18446744073709551615)"),
        Some("25".to_string())
    );
    let elapsed = start.elapsed();
    assert!(
        elapsed < std::time::Duration::from_secs(5),
        "formula evaluation took {elapsed:?} — the range walk is unbounded again"
    );
}

/// A column count driven to `MAX_TYPED_MAGNITUDE` (1e15) grows one
/// column per loop iteration until the allocator fails: the magnitude
/// check bounds geometry, not iteration counts. Bound the cell grid
/// instead — column growth is limited by the rows already present.
#[test]
fn tbl_column_count_stays_within_budget() {
    let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 1, 1);
    let cap = MAX_TABLE_CELLS / table.rows.len().max(1);
    table.apply_geom_prop("tbl_cols", &(cap + 10).to_string());
    assert!(
        table.columns.len() <= cap,
        "tbl_cols grew to {} columns (budget {} cells over {} rows)",
        table.columns.len(),
        MAX_TABLE_CELLS,
        table.rows.len()
    );
    table.apply_geom_prop("tbl_cols", "1000000000000000");
    assert!(
        table.columns.len() <= cap,
        "tbl_cols grew to {} columns from a hostile value",
        table.columns.len()
    );
}

/// Same budget applied to row growth: with 10 columns the table may
/// hold `MAX_TABLE_CELLS / 10` rows, never the requested 1e15.
#[test]
fn tbl_row_count_stays_within_budget() {
    let mut table = Table::new(document::types::Vector3::new(0.0, 0.0, 0.0), 1, 1);
    table.apply_geom_prop("tbl_cols", "10");
    let cap = MAX_TABLE_CELLS / table.columns.len().max(1);
    table.apply_geom_prop("tbl_rows", &(cap + 10).to_string());
    assert!(
        table.rows.len() <= cap,
        "tbl_rows grew to {} rows (budget {} cells over {} columns)",
        table.rows.len(),
        MAX_TABLE_CELLS,
        table.columns.len()
    );
    table.apply_geom_prop("tbl_rows", "1000000000000000");
    assert!(
        table.rows.len() <= cap,
        "tbl_rows grew to {} rows from a hostile value",
        table.rows.len()
    );
}
