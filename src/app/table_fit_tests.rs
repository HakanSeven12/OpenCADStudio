//! Edits of a table whose text just fits its rows: the rows keep their
//! heights, take a typed one, and their grips stop at the text. The table is
//! like those a drawing brings along: rows of 0.8 with 0.2 text, a style
//! with a 4.572 text height, and margins made for that height.
use super::OpenCADStudio;
use crate::scene::{ChangeKind, TableCellSelection};
use document::entities::table::CellStylePropertyFlags as P;
use document::entities::Table;
use document::objects::{ObjectType, TableStyle};
use document::types::Vector3;
use document::{EntityType, Handle};

const ROW: f64 = 0.8;

fn fixture(margin: f64) -> (OpenCADStudio, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let document = &mut app.tabs[i].scene.session.document;
    let mut style = TableStyle::standard();
    style.set_margins(margin);
    for role in [
        &mut style.title_row_style,
        &mut style.header_row_style,
        &mut style.data_row_style,
    ] {
        role.text_height = 4.572;
    }
    let style_handle = document.allocate_handle();
    document
        .objects
        .insert(style_handle, ObjectType::TableStyle(Box::new(style)));
    let mut table = Table::new(Vector3::ZERO, 4, 4);
    table.table_style_handle = Some(style_handle);
    for column in &mut table.columns {
        column.width = 3.5;
    }
    for r in 0..4 {
        for c in 0..3 {
            table.set_cell_text(r, c, &format!("Pump {}", r + c));
        }
    }
    for row in &mut table.rows {
        row.height = ROW;
        for cell in row.cells.iter_mut().take(3) {
            cell.contents[0].text_height = 0.2;
            cell.contents[0].format_property_flags |= P::TEXT_HEIGHT.bits() as i32;
        }
    }
    let handle = app.tabs[i]
        .scene
        .add_entity(EntityType::Table(Box::new(table)));
    (app, handle)
}

fn table(app: &OpenCADStudio, handle: Handle) -> Table {
    match app.tabs[app.active_tab].scene.session.document.get_entity(handle) {
        Some(EntityType::Table(table)) => (**table).clone(),
        _ => panic!("TABLE"),
    }
}

fn heights(app: &OpenCADStudio, handle: Handle) -> Vec<f64> {
    table(app, handle).rows.iter().map(|row| row.height).collect()
}

fn pick(app: &mut OpenCADStudio, handle: Handle, at: (usize, usize)) {
    let i = app.active_tab;
    app.tabs[i].scene.select_table_cells(TableCellSelection {
        table: handle,
        anchor: at,
        end: at,
    });
    app.refresh_properties();
}

/// Drags grip `id` of the picked cell by `right` and `down`.
fn drag(app: &mut OpenCADStudio, handle: Handle, id: usize, right: f64, down: f64) {
    let i = app.active_tab;
    let from = app.tabs[i]
        .selected_grips
        .iter()
        .find(|grip| grip.id == id)
        .expect("the cell shows the grip")
        .world;
    let (_, across, along) = crate::entities::table::grip_frame(&table(app, handle));
    let to = from + across * right + along * down;
    let _ = app
        .perform_grip_drag(i, handle, id, to.to_array())
        .expect("the grip drags");
}

#[test]
fn inserting_rows_and_columns_keeps_the_row_heights() {
    // 146 is no margin at any scale the 0.2 text is drawn at.
    for margin in [0.06, 1.524, 146.0] {
        for command in ["_TCELLCOLLEFT", "_TCELLCOLRIGHT", "_TCELLROWABOVE", "_TCELLROWBELOW"] {
            for at in [(0, 0), (2, 1), (3, 3)] {
                let (mut app, handle) = fixture(margin);
                pick(&mut app, handle, at);
                let i = app.active_tab;
                let _ = app.dispatch_table_cells(command, i);
                let after = table(&app, handle);
                assert_eq!(after.rows.len() + after.columns.len(), 9, "{command}");
                assert!(
                    after.rows.iter().all(|row| (row.height - ROW).abs() < 1e-9),
                    "{command} at {at:?} with margin {margin}: {:?}",
                    heights(&app, handle)
                );
            }
        }
    }
}

#[test]
fn a_typed_cell_height_is_taken() {
    use crate::ui::properties::PropMsg;
    let (mut app, handle) = fixture(1.524);
    for (typed, value) in [("1.4", 1.4), ("0.6", 0.6)] {
        pick(&mut app, handle, (2, 1));
        let field = "tbl_cell_height";
        let value_text = typed.to_string();
        let _ = app.update(super::Message::Prop(PropMsg::GeomInput {
            field,
            value: value_text,
        }));
        let _ = app.update(super::Message::Prop(PropMsg::GeomCommit(field)));
        let after = heights(&app, handle);
        assert!((after[2] - value).abs() < 1e-9, "typed {typed}: {after:?}");
        assert!((after[1] - ROW).abs() < 1e-9, "the row above: {after:?}");
    }
}

#[test]
fn cell_grips_stop_at_the_text() {
    use crate::entities::table as tb;
    for (id, right, down) in [
        (tb::CELL_GRIP_BOTTOM, 0.0, -50.0),
        (tb::CELL_GRIP_TOP, 0.0, 50.0),
        (tb::CELL_GRIP_RIGHT, -50.0, 0.0),
        (tb::CELL_GRIP_LEFT, 50.0, 0.0),
    ] {
        let (mut app, handle) = fixture(0.06);
        pick(&mut app, handle, (2, 1));
        drag(&mut app, handle, id, right, down);
        let after = table(&app, handle);
        let (row, column) = (after.rows[2].height, after.columns[1].width);
        if right == 0.0 {
            assert!((0.2..0.5).contains(&row), "grip {id}: row {row}");
            assert!((column - 3.5).abs() < 1e-9, "grip {id}: column {column}");
        } else {
            // "Pump" at 0.2 is the longest word.
            assert!((0.4..1.5).contains(&column), "grip {id}: column {column}");
        }
        let texts = after.rows[2].cells[1].contents[0].text_height;
        assert_eq!(texts, 0.2, "the text keeps its height");
    }
}

#[test]
fn a_smaller_text_lets_the_row_go_lower() {
    use crate::entities::table::CELL_GRIP_BOTTOM;
    let lowest = |height: f64| {
        let (mut app, handle) = fixture(0.06);
        let i = app.active_tab;
        if let Some(EntityType::Table(table)) =
            app.tabs[i].scene.session.document.get_entity_mut(handle)
        {
            for cell in table.rows.iter_mut().flat_map(|row| row.cells.iter_mut().take(3)) {
                cell.contents[0].text_height = height;
            }
        }
        app.tabs[i]
            .scene
            .bump_entities(&[(handle, ChangeKind::Modified)]);
        pick(&mut app, handle, (2, 1));
        drag(&mut app, handle, CELL_GRIP_BOTTOM, 0.0, -50.0);
        heights(&app, handle)[2]
    };
    let (normal, small) = (lowest(0.2), lowest(0.1));
    assert!(small < normal - 0.05, "{small} against {normal}");
}
