//! Several selected layouts, each written to a drawing of its own in one
//! folder.

use super::*;
use crate::app::ModalKind;
use crate::ui::messages::{LayoutMsg, TabMsg};
use crate::ui::window::plugin_dialog::PluginDialogMsg;
use document::entities::{Circle, Line};
use document::types::Vector3;
use document::EntityType;
use std::path::Path;

/// The drawing `Plan.dwg` of `folder` with the layouts A and B, A open. The
/// sheet of A has a line with the length 1, that of B one with the length 2.
fn plan(folder: &Path) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    for (name, length) in [("A", 1.0), ("B", 2.0)] {
        let _ = app.create_layout_named(Some(name.into()));
        let _ = app.update(Message::Layout(LayoutMsg::Switch(name.into())));
        add_line(&mut app, length);
    }
    let _ = app.update(Message::Layout(LayoutMsg::Switch("A".into())));
    app.finish_all_pending_history();
    app.tabs[i].current_path = Some(folder.join("Plan.dwg"));
    app.tabs[i].dirty = false;
    app
}

fn add_line(app: &mut OpenCADStudio, length: f64) {
    let line = Line::from_coords(0.0, 0.0, 0.0, length, 0.0, 0.0);
    let scene = &mut app.tabs[app.active_tab].scene;
    scene.add_entity(EntityType::Line(line));
}

fn to_folder(app: &OpenCADStudio, layouts: &[&str], folder: &Path) -> Message {
    Message::Layout(LayoutMsg::ExportTo {
        tab: app.tabs[app.active_tab].id,
        layouts: layouts.iter().map(|name| name.to_string()).collect(),
        folder: folder.to_path_buf(),
    })
}

/// As the window does it, until the last file is done.
fn run(app: &mut OpenCADStudio, message: Message) {
    let task = app.update(message);
    app.drive_headless_task(task).unwrap();
}

fn answer(app: &mut OpenCADStudio, answer: PluginDialogMsg) {
    run(app, Message::PluginDialog(answer));
}

/// The lengths of the lines in the model space of `file`.
fn lines(file: &Path) -> Vec<f64> {
    let read = crate::io::load_file(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let model = read.header.model_space_block_handle;
    read.entities()
        .filter(|entity| entity.common().owner_handle == model)
        .filter_map(|entity| match entity {
            EntityType::Line(line) => Some(line.end.x - line.start.x),
            _ => None,
        })
        .collect()
}

fn said(app: &OpenCADStudio, text: &str) -> usize {
    let history = app.command_line.history.iter();
    history.filter(|entry| entry.text.contains(text)).count()
}

#[test]
fn each_selected_layout_gets_its_drawing() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = plan(folder.path());
    let i = app.active_tab;
    let steps = app.tabs[i].history.undo_stack.len();
    let message = to_folder(&app, &["A", "B"], folder.path());
    run(&mut app, message);
    assert!(app.tool_form().is_none(), "nothing to ask");
    assert_eq!(lines(&folder.path().join("Plan_A.dwg")), [1.0]);
    assert_eq!(lines(&folder.path().join("Plan_B.dwg")), [2.0]);
    assert_eq!(said(&app, "1/2  "), 1);
    assert_eq!(said(&app, "2 of 2 layouts written"), 1);
    // The open drawing is as it was.
    assert_eq!(app.tabs[i].scene.session.current_layout, "A");
    assert_eq!(app.tabs[i].history.undo_stack.len(), steps);
    assert!(!app.tabs[i].dirty);
}

/// A layout gets its first viewport when it opens. The file has what it
/// shows, and in the open drawing the layout is still to be opened.
#[test]
fn a_layout_never_opened_shows_the_model_too() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = plan(folder.path());
    let i = app.active_tab;
    let _ = app.update(Message::Layout(LayoutMsg::Switch("Model".into())));
    let mut circle = Circle::new();
    circle.center = Vector3::new(50.0, 50.0, 0.0);
    circle.radius = 10.0;
    let scene = &mut app.tabs[i].scene;
    scene.add_entity(EntityType::Circle(circle));
    scene.add_layout("C").unwrap();
    let message = to_folder(&app, &["C"], folder.path());
    run(&mut app, message);
    let read = crate::io::load_file(&folder.path().join("Plan_C.dwg")).unwrap();
    let circles = read
        .entities()
        .filter(|e| matches!(e, EntityType::Circle(_)));
    assert_eq!(circles.count(), 1);
    let setup = &app.tabs[i].scene.layout_setup;
    assert!(setup.unopened_layouts.contains("C"));
}

#[test]
fn files_that_are_there_are_asked_about_once() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = plan(folder.path());
    let (a, b) = (
        folder.path().join("Plan_A.dwg"),
        folder.path().join("Plan_B.dwg"),
    );
    std::fs::write(&a, b"kept").unwrap();
    for replace in [false, true] {
        let message = to_folder(&app, &["A", "B"], folder.path());
        run(&mut app, message);
        assert!(app.tool_form().is_some(), "the question");
        assert!(!b.exists(), "nothing is written before the answer");
        if !replace {
            answer(&mut app, PluginDialogMsg::Cancel);
            assert_eq!(std::fs::read(&a).unwrap(), b"kept");
            assert!(!b.exists());
        } else {
            answer(&mut app, PluginDialogMsg::Submit);
            assert!(app.tool_form().is_none(), "one question for all");
            assert_eq!(lines(&a), [1.0]);
            assert_eq!(lines(&b), [2.0]);
        }
    }
}

/// The question does not stop work in the drawing.
#[test]
fn a_layout_deleted_before_the_answer_is_not_written() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = plan(folder.path());
    let a = folder.path().join("Plan_A.dwg");
    std::fs::write(&a, b"old").unwrap();
    let message = to_folder(&app, &["A", "B"], folder.path());
    run(&mut app, message);
    let _ = app.update(Message::Layout(LayoutMsg::Delete("B".into())));
    answer(&mut app, PluginDialogMsg::Submit);
    assert_eq!(lines(&a), [1.0]);
    assert!(!folder.path().join("Plan_B.dwg").exists());
}

/// A file that came into the folder after the question was not agreed to.
#[test]
fn a_file_that_came_later_is_not_replaced() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = plan(folder.path());
    let message = to_folder(&app, &["A", "B"], folder.path());
    let task = app.update(message);
    let b = folder.path().join("Plan_B.dwg");
    std::fs::write(&b, b"kept").unwrap();
    app.drive_headless_task(task).unwrap();
    assert_eq!(lines(&folder.path().join("Plan_A.dwg")), [1.0]);
    assert_eq!(std::fs::read(&b).unwrap(), b"kept");
    assert_eq!(said(&app, "1 of 2 layouts written"), 1);
}

#[test]
fn one_failure_does_not_stop_the_others() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = plan(folder.path());
    // A folder is in the way, which no answer replaces.
    std::fs::create_dir(folder.path().join("Plan_A.dwg")).unwrap();
    let message = to_folder(&app, &["A", "B"], folder.path());
    run(&mut app, message);
    answer(&mut app, PluginDialogMsg::Submit);
    assert_eq!(lines(&folder.path().join("Plan_B.dwg")), [2.0]);
    assert_eq!(said(&app, "was not written"), 1);
    assert_eq!(said(&app, "1 of 2 layouts written"), 1);
}

#[test]
fn a_drawing_that_is_open_is_not_replaced() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = plan(folder.path());
    let first = app.active_tab;
    let a = folder.path().join("Plan_A.dwg");
    std::fs::write(&a, b"kept").unwrap();
    let _ = app.update(Message::Tab(TabMsg::New));
    let second = app.active_tab;
    app.tabs[second].current_path = Some(a.clone());
    app.active_tab = first;
    let message = to_folder(&app, &["A", "B"], folder.path());
    run(&mut app, message);
    assert!(app.tool_form().is_none(), "there is no choice to give");
    assert_eq!(said(&app, "that drawing is open"), 1);
    assert_eq!(std::fs::read(&a).unwrap(), b"kept");
    assert_eq!(lines(&folder.path().join("Plan_B.dwg")), [2.0]);
}

/// The files have the drawing as it was when the export started.
#[test]
fn an_edit_during_the_export_is_not_in_the_files() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = plan(folder.path());
    let message = to_folder(&app, &["A", "B"], folder.path());
    let task = app.update(message);
    let _ = app.update(Message::Layout(LayoutMsg::Switch("B".into())));
    add_line(&mut app, 3.0);
    app.drive_headless_task(task).unwrap();
    assert_eq!(lines(&folder.path().join("Plan_B.dwg")), [2.0]);
}

#[test]
fn a_second_export_waits_for_the_first() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = plan(folder.path());
    let message = to_folder(&app, &["A"], folder.path());
    let first = app.update(message);
    let message = to_folder(&app, &["B"], folder.path());
    run(&mut app, message);
    assert!(!folder.path().join("Plan_B.dwg").exists());
    assert_eq!(said(&app, "still running"), 1);
    app.drive_headless_task(first).unwrap();
    assert_eq!(lines(&folder.path().join("Plan_A.dwg")), [1.0]);
    let message = to_folder(&app, &["B"], folder.path());
    run(&mut app, message);
    assert_eq!(lines(&folder.path().join("Plan_B.dwg")), [2.0]);
}

/// A fault that stops the worker ends that file, not the whole export.
#[test]
fn an_export_that_broke_off_goes_on_with_the_next() {
    use crate::ui::messages::BackgroundMsg;
    let folder = tempfile::tempdir().unwrap();
    let mut app = plan(folder.path());
    let message = to_folder(&app, &["A", "B"], folder.path());
    drop(app.update(message));
    run(
        &mut app,
        Message::Background(BackgroundMsg::BackgroundTaskFailed {
            context: "EXPORTLAYOUT".into(),
            detail: "broke".into(),
        }),
    );
    assert_eq!(lines(&folder.path().join("Plan_B.dwg")), [2.0]);
    assert_eq!(said(&app, "1 of 2 layouts written"), 1);
}

#[test]
fn a_read_only_session_writes_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = plan(folder.path());
    app.lifecycle.read_only = true;
    let message = to_folder(&app, &["A"], folder.path());
    run(&mut app, message);
    assert!(!folder.path().join("Plan_A.dwg").exists());
    assert_eq!(said(&app, "Read-only session"), 1);
}

#[test]
fn no_folder_is_asked_for_in_a_read_only_session() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = plan(folder.path());
    let asks = app.export_layouts(vec!["A".into()]);
    assert_eq!(asks.units(), 1);
    app.lifecycle.read_only = true;
    let asks = app.export_layouts(vec!["A".into()]);
    assert_eq!(asks.units(), 0);
    assert_eq!(said(&app, "Read-only session"), 1);
}

/// The answer is for the drawing that asked, whichever is in front by then.
#[test]
fn the_answer_exports_the_drawing_that_asked() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = plan(folder.path());
    let (a, b) = (
        folder.path().join("Plan_A.dwg"),
        folder.path().join("Plan_B.dwg"),
    );
    std::fs::write(&a, b"old").unwrap();
    let asked = app.active_tab;
    let _ = app.update_root(Message::Tab(TabMsg::New));
    let other = app.active_tab;
    let _ = app.create_layout_named(Some("A".into()));
    add_line(&mut app, 9.0);
    let _ = app.update_root(Message::Tab(TabMsg::Switch(asked)));
    let message = to_folder(&app, &["A", "B"], folder.path());
    let _ = app.update_root(message);
    // The question is a window beside the drawings, and stays there.
    let _ = app.update_root(Message::Tab(TabMsg::Switch(other)));
    assert_eq!(app.active_tab, other);
    let yes = Message::PluginDialog(PluginDialogMsg::Submit);
    let task = app.update_root(Message::ToolWindow(ModalKind::PluginDialog, Box::new(yes)));
    app.drive_headless_task(task).unwrap();
    assert_eq!(lines(&a), [1.0]);
    assert_eq!(lines(&b), [2.0]);
    assert_eq!(app.active_tab, other, "that one stays in front");
}

/// The folder is for the drawing that asked, too.
#[test]
fn the_folder_exports_the_drawing_that_asked() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = plan(folder.path());
    let message = to_folder(&app, &["B"], folder.path());
    let _ = app.update_root(Message::Tab(TabMsg::New));
    let other = app.active_tab;
    run(&mut app, message);
    assert_eq!(lines(&folder.path().join("Plan_B.dwg")), [2.0]);
    assert_eq!(app.active_tab, other, "that one stays in front");
}

#[test]
fn an_answer_during_another_export_replaces_nothing() {
    let (folder, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = plan(folder.path());
    let a = folder.path().join("Plan_A.dwg");
    std::fs::write(&a, b"kept").unwrap();
    let message = to_folder(&app, &["A"], folder.path());
    run(&mut app, message);
    let message = to_folder(&app, &["B"], second.path());
    let other = app.update(message);
    answer(&mut app, PluginDialogMsg::Submit);
    assert_eq!(said(&app, "still running"), 1);
    app.drive_headless_task(other).unwrap();
    assert_eq!(std::fs::read(&a).unwrap(), b"kept");
    assert_eq!(lines(&second.path().join("Plan_B.dwg")), [2.0]);
}

/// EXPORTLAYOUT itself, for the open layout.
#[test]
fn the_command_writes_the_open_layout() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = plan(folder.path());
    let sheet = folder.path().join("sheet.dwg");
    let command = format!("EXPORTLAYOUT \"{}\"", sheet.display());
    run(&mut app, Message::Command(command));
    assert_eq!(lines(&sheet), [1.0]);
    let own = folder.path().join("Plan.dwg");
    let command = format!("EXPORTLAYOUT \"{}\"", own.display());
    run(&mut app, Message::Command(command));
    assert!(!own.exists(), "the open drawing");
}

/// The drawing opens with the sheet in view, not looking past it.
#[test]
fn the_drawing_opens_with_the_sheet_in_view() {
    let folder = tempfile::tempdir().unwrap();
    let mut app = plan(folder.path());
    let i = app.active_tab;
    let line = Line::from_coords(4000.0, 3000.0, 0.0, 4200.0, 3100.0, 0.0);
    app.tabs[i].scene.add_entity(EntityType::Line(line));
    let message = to_folder(&app, &["A"], folder.path());
    run(&mut app, message);
    let read = crate::io::load_file(&folder.path().join("Plan_A.dwg")).unwrap();
    let view = read.vports.iter().find(|view| view.name.eq_ignore_ascii_case("*Active")).unwrap();
    // From the line of the sheet at the origin to the far one.
    let at = (view.view_target.x + view.view_center.x, view.view_target.y + view.view_center.y);
    assert!((at.0 - 2100.0).abs() < 1.0 && (at.1 - 1550.0).abs() < 1.0, "{at:?}");
    assert!(view.view_height > 3099.0, "{}", view.view_height);
}
