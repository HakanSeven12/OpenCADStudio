//! Ctrl+C, Ctrl+X and Ctrl+V on picked table cells.
use super::OpenCADStudio;
use crate::scene::TableCellSelection;
use crate::ui::messages::TableMsg;
use document::entities::Table;
use document::types::Vector3;
use document::{EntityType, Handle};

fn fixture() -> (OpenCADStudio, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let mut table = Table::new(Vector3::ZERO, 4, 4);
    for column in &mut table.columns {
        column.width = 20.0;
    }
    table.set_cell_text(0, 0, "PUMP\\P108kW");
    table.set_cell_text(0, 1, "{\\C1;red}");
    table.set_cell_text(1, 0, "2");
    table.set_cell_text(1, 1, "3");
    for column in 0..2 {
        table.rows[0].cells[column].contents[0].text_height = 0.3;
    }
    let handle = app.tabs[i]
        .scene
        .add_entity(EntityType::Table(Box::new(table)));
    (app, handle)
}

fn pick(app: &mut OpenCADStudio, table: Handle, anchor: (usize, usize), end: (usize, usize)) {
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .select_table_cells(TableCellSelection { table, anchor, end });
}

/// What the task puts on the system clipboard.
fn written(task: iced::Task<super::Message>) -> String {
    use iced::futures::{executor::block_on, StreamExt};
    let mut text = None;
    let mut actions = iced_runtime::task::into_stream(task).expect("a clipboard task");
    while let Some(action) = block_on(actions.next()) {
        if let iced_runtime::Action::Clipboard(iced_runtime::clipboard::Action::Write {
            content,
            ..
        }) = action
        {
            if let iced::clipboard::Content::Text(value) = content {
                text = Some(value);
            }
            break;
        }
    }
    text.expect("text on the clipboard")
}

fn copy(app: &mut OpenCADStudio) -> String {
    let task = app.dispatch_command("COPYCLIP");
    written(task)
}

/// Windows hands the text back with CRLF.
fn paste(app: &mut OpenCADStudio, text: &str) {
    let _ = app.update(super::Message::Table(TableMsg::CellsPaste(Some(
        text.replace('\n', "\r\n"),
    ))));
}

fn cell(app: &OpenCADStudio, handle: Handle, row: usize, column: usize) -> String {
    let document = &app.tabs[app.active_tab].scene.session.document;
    let Some(EntityType::Table(table)) = document.get_entity(handle) else {
        panic!("TABLE")
    };
    crate::entities::table::shown_cell_text(document, table, row, column)
}

#[test]
fn a_copied_cell_pastes_its_text_and_format() {
    let (mut app, handle) = fixture();
    pick(&mut app, handle, (0, 0), (0, 0));
    let text = copy(&mut app);
    assert_eq!(text, "\"PUMP\n108kW\"");
    pick(&mut app, handle, (3, 2), (3, 2));
    paste(&mut app, &text);
    assert_eq!(cell(&app, handle, 3, 2), "PUMP\\P108kW");
    assert_eq!(cell(&app, handle, 0, 0), "PUMP\\P108kW", "the source stays");
    let document = &app.tabs[app.active_tab].scene.session.document;
    let Some(EntityType::Table(table)) = document.get_entity(handle) else {
        panic!("TABLE")
    };
    assert_eq!(table.cell(3, 2).unwrap().contents[0].text_height, 0.3);
}

#[test]
fn one_copied_cell_fills_every_picked_cell() {
    let (mut app, handle) = fixture();
    pick(&mut app, handle, (0, 1), (0, 1));
    let text = copy(&mut app);
    assert_eq!(text, "red");
    pick(&mut app, handle, (2, 0), (3, 3));
    paste(&mut app, &text);
    for row in 2..4 {
        for column in 0..4 {
            assert_eq!(cell(&app, handle, row, column), "{\\C1;red}");
        }
    }
}

#[test]
fn a_copied_range_pastes_from_the_top_left_and_stays_in_the_table() {
    let (mut app, handle) = fixture();
    pick(&mut app, handle, (0, 0), (1, 1));
    let text = copy(&mut app);
    assert_eq!(text, "\"PUMP\n108kW\"\tred\n2\t3");
    pick(&mut app, handle, (2, 2), (2, 2));
    paste(&mut app, &text);
    assert_eq!(cell(&app, handle, 2, 2), "PUMP\\P108kW");
    assert_eq!(cell(&app, handle, 3, 2), "2");
    assert_eq!(cell(&app, handle, 3, 3), "3");
    pick(&mut app, handle, (3, 3), (3, 3));
    paste(&mut app, &text);
    assert_eq!(cell(&app, handle, 3, 3), "PUMP\\P108kW");
}

#[test]
fn a_pasted_formula_moves_its_references() {
    let (mut app, handle) = fixture();
    pick(&mut app, handle, (1, 2), (1, 2));
    paste(&mut app, "=A2+B2");
    assert_eq!(cell(&app, handle, 1, 2).parse::<f64>(), Ok(5.0));
    pick(&mut app, handle, (1, 2), (1, 2));
    let text = copy(&mut app);
    pick(&mut app, handle, (2, 0), (2, 1));
    paste(&mut app, "10\t20");
    pick(&mut app, handle, (2, 2), (2, 2));
    paste(&mut app, &text);
    assert_eq!(cell(&app, handle, 2, 2).parse::<f64>(), Ok(30.0));
}

#[test]
fn cut_cells_are_cleared_and_paste_elsewhere() {
    let (mut app, handle) = fixture();
    pick(&mut app, handle, (0, 0), (0, 0));
    let task = app.dispatch_command("CUTCLIP");
    let text = written(task);
    assert_eq!(cell(&app, handle, 0, 0), "");
    pick(&mut app, handle, (2, 3), (2, 3));
    paste(&mut app, &text);
    assert_eq!(cell(&app, handle, 2, 3), "PUMP\\P108kW");
}

#[test]
fn text_copied_elsewhere_since_is_what_goes_in() {
    let (mut app, handle) = fixture();
    pick(&mut app, handle, (0, 0), (0, 0));
    let _ = copy(&mut app);
    pick(&mut app, handle, (2, 0), (2, 0));
    paste(&mut app, "\"two\nlines\"\tnext");
    assert_eq!(cell(&app, handle, 2, 0), "two\\Plines");
    assert_eq!(cell(&app, handle, 2, 1), "next");
}

/// Copied objects put their picture's markup on the clipboard: it never
/// becomes a cell's text.
#[test]
fn the_markup_of_copied_objects_stays_out_of_the_cells() {
    let (mut app, handle) = fixture();
    let i = app.active_tab;
    let base = glam::DVec3::ZERO;
    app.copy_entities_to_clipboard(i, &[handle], base);
    let markup = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg/>";
    app.copied.system_clipboard_hash = Some(OpenCADStudio::clipboard_text_hash(markup));
    pick(&mut app, handle, (3, 0), (3, 0));
    paste(&mut app, markup);
    assert_eq!(cell(&app, handle, 3, 0), "");
}
