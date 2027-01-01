//! `update_guarded`: a panic in a message handler is caught, the command is
//! cancelled, its changes are taken back, and the session goes on.

use super::panic_guard::{TestPanicAt, CAUGHT_PANIC_LIMIT, TEST_PANIC};
use crate::app::{Message, OpenCADStudio};
use crate::ui::messages::TabMsg;
use crate::ui::messages::ScriptMsg;

/// An app with one drawing that holds one circle, made by a command, so
/// the undo stack has one record.
fn app_with_a_circle() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.update_root(Message::Script(ScriptMsg::Line("CIRCLE 0,0 5".to_string())));
    assert_eq!(entities(&app), 1, "the circle");
    assert_eq!(undo_depth(&app), 1, "one undo record");
    app
}

fn entities(app: &OpenCADStudio) -> usize {
    app.tabs[app.active_tab].scene.session.document.entities().count()
}

fn undo_depth(app: &OpenCADStudio) -> usize {
    app.tabs[app.active_tab].history.undo_stack.len()
}

fn redo_depth(app: &OpenCADStudio) -> usize {
    app.tabs[app.active_tab].history.redo_stack.len()
}

/// The handles of the entities, in order: the drawing as the user sees it.
fn handles(app: &OpenCADStudio) -> Vec<u64> {
    let mut handles: Vec<u64> = app.tabs[app.active_tab]
        .scene
        .session.document
        .entities()
        .map(|entity| entity.common().handle.value())
        .collect();
    handles.sort_unstable();
    handles
}

fn last_error(app: &OpenCADStudio) -> String {
    app.command_line
        .history
        .iter()
        .rev()
        .find(|entry| entry.text.contains("Internal error"))
        .map(|entry| entry.text.clone())
        .unwrap_or_default()
}

/// Sends `LINE` with a panic at `at`, and returns the app after it and the
/// entity handles from before it.
fn line_with_a_panic(at: TestPanicAt) -> (OpenCADStudio, Vec<u64>) {
    let mut app = app_with_a_circle();
    let before = handles(&app);
    assert_eq!(before.len(), 1, "the circle's handle");
    TEST_PANIC.with(|point| point.set(Some(at)));
    let _ = app.update_root(Message::Script(ScriptMsg::Line("LINE 0,0 10,0 ".to_string())));
    assert_eq!(
        TEST_PANIC.with(|point| point.get()),
        None,
        "the panic point was reached"
    );
    (app, before)
}

#[test]
fn a_panic_before_the_handler_changes_nothing_and_the_session_goes_on() {
    let (mut app, before) = line_with_a_panic(TestPanicAt::BeforeHandler);
    assert_eq!(handles(&app), before);
    assert_eq!(undo_depth(&app), 1);
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
    let error = last_error(&app);
    assert!(error.contains("test panic at BeforeHandler"), "{error}");
    assert!(error.contains("was cancelled."), "{error}");

    // The next command works, and the earlier undo record is still good.
    let _ = app.update_root(Message::Script(ScriptMsg::Line("LINE 0,0 10,0 ".to_string())));
    assert_eq!(entities(&app), 2);
    app.undo_steps(2);
    assert_eq!(entities(&app), 0);
}

#[test]
fn a_panic_with_an_open_undo_record_takes_the_change_back() {
    let (mut app, before) = line_with_a_panic(TestPanicAt::BeforeMessageEnd);
    assert_eq!(handles(&app), before, "the line is gone");
    assert_eq!(undo_depth(&app), 1, "only the circle's record");
    assert_eq!(redo_depth(&app), 0, "REDO cannot bring the line back");
    let error = last_error(&app);
    assert!(error.contains("its changes were undone"), "{error}");

    // The circle's record still works.
    app.undo_steps(1);
    assert_eq!(entities(&app), 0);
    assert_eq!(redo_depth(&app), 1);
    app.redo_steps(1);
    assert_eq!(handles(&app), before);
}

#[test]
fn a_panic_after_the_handler_takes_its_complete_record_back() {
    let (app, before) = line_with_a_panic(TestPanicAt::AfterHandler);
    assert_eq!(handles(&app), before);
    assert_eq!(undo_depth(&app), 1);
    assert_eq!(redo_depth(&app), 0);
    assert!(last_error(&app).contains("its changes were undone"));
}

#[test]
fn a_handler_with_no_panic_is_not_changed_by_the_guard() {
    let mut app = app_with_a_circle();
    let _ = app.update_root(Message::Script(ScriptMsg::Line("LINE 0,0 10,0 ".to_string())));
    assert_eq!(entities(&app), 2);
    assert_eq!(handles(&app).len(), 2);
    assert_eq!(undo_depth(&app), 2);
    assert!(last_error(&app).is_empty());
    assert_eq!(app.lifecycle.caught_panics, 0);
}

/// The handler made a different drawing active before the panic: its undo
/// records are not the failed command's, and stay.
#[test]
fn a_panic_after_a_tab_switch_takes_nothing_back_in_the_other_drawing() {
    let mut app = app_with_a_circle();
    let circle_tab = app.tabs[app.active_tab].id;
    let _ = app.update_root(Message::Tab(TabMsg::New));
    assert_ne!(
        app.tabs[app.active_tab].id, circle_tab,
        "a second drawing is active"
    );
    assert_eq!(undo_depth(&app), 0);
    let with_circle = app
        .tabs
        .iter()
        .position(|tab| tab.id == circle_tab)
        .expect("the first drawing");

    TEST_PANIC.with(|point| point.set(Some(TestPanicAt::AfterHandler)));
    let _ = app.update_root(Message::Tab(TabMsg::Switch(with_circle)));
    assert_eq!(TEST_PANIC.with(|point| point.get()), None);
    assert_eq!(app.tabs[app.active_tab].id, circle_tab);
    assert_eq!(entities(&app), 1, "the circle stays");
    assert_eq!(undo_depth(&app), 1, "and its undo record");
    assert!(last_error(&app).contains("was cancelled."));
}

#[test]
fn after_the_limit_a_panic_is_not_caught() {
    let mut app = app_with_a_circle();
    for count in 1..=CAUGHT_PANIC_LIMIT {
        TEST_PANIC.with(|point| point.set(Some(TestPanicAt::BeforeHandler)));
        let _ = app.update_root(Message::Noop);
        assert_eq!(app.lifecycle.caught_panics, count);
    }
    TEST_PANIC.with(|point| point.set(Some(TestPanicAt::BeforeHandler)));
    let escaped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = app.update_root(Message::Noop);
    }));
    assert!(escaped.is_err(), "the panic after the limit ends the app");
    assert_eq!(
        entities(&app),
        1,
        "the drawing is still there for the crash path"
    );
}

/// The wires of the display of the active drawing.
fn wires(app: &OpenCADStudio) -> usize {
    app.tabs[app.active_tab].scene.entity_wires().len()
}

/// A panic in the middle of a change: the scene put the line into the
/// document and stopped before it made its wire. The undo record of the
/// line is written directly after the document has it, and the guard closes
/// the undo recording that the command left open. So the guard takes the
/// line back, and the display shows the drawing as it was.
#[test]
fn a_panic_in_the_middle_of_a_change_is_taken_back() {
    let mut app = app_with_a_circle();
    let before = handles(&app);
    assert_eq!(wires(&app), 1, "the circle's wire");
    crate::scene::TEST_PANIC_AFTER_DOCUMENT_ADD
        .set(Some(|| panic!("test panic after the document add")));

    let _ = app.update_root(Message::Script(ScriptMsg::Line("LINE 0,0 10,0 ".to_string())));

    let error = last_error(&app);
    assert!(error.contains("test panic after the document add"));
    assert!(error.contains("its changes were undone"), "{error}");
    assert!(app.tabs[app.active_tab].active_cmd.is_none(), "LINE ended");
    assert_eq!(handles(&app), before, "the line is not in the document");
    assert_eq!(undo_depth(&app), 1, "only the circle's record");
    assert_eq!(
        redo_depth(&app),
        0,
        "the failed command cannot be done again"
    );
    assert!(
        !app.tabs[app.active_tab].scene.session.is_recording_undo(),
        "no undo recording stays open"
    );
    assert_eq!(wires(&app), 1, "the display shows the circle only");

    // The session goes on: the next command has its own undo record.
    let _ = app.update_root(Message::Script(ScriptMsg::Line("LINE 0,0 10,0 ".to_string())));
    assert_eq!(entities(&app), 2);
    assert_eq!(undo_depth(&app), 2);
    assert_eq!(wires(&app), 2);
}

/// A change that has no undo record at all: the document has an entity that
/// the display does not know. The guard cannot take it back. It builds the
/// display again, so what a save writes is on the screen.
#[test]
fn a_change_with_no_undo_record_is_on_the_display_after_a_caught_panic() {
    let mut app = app_with_a_circle();
    assert_eq!(wires(&app), 1, "the circle's wire");
    let line = document::entities::Line::from_points(
        document::types::Vector3::ZERO,
        document::types::Vector3::new(10.0, 0.0, 0.0),
    );
    // Into the document only, as a handler that stopped before the display.
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .session.document
        .add_entity(document::EntityType::Line(line))
        .expect("the line is added");
    TEST_PANIC.with(|point| point.set(Some(TestPanicAt::BeforeHandler)));

    let _ = app.update_root(Message::Script(ScriptMsg::Line("REGENAUTO ".to_string())));

    assert!(last_error(&app).contains("Internal error"));
    assert_eq!(entities(&app), 2, "the line stays in the document");
    assert_eq!(undo_depth(&app), 1, "it has no undo record");
    assert_eq!(wires(&app), 2, "so the display must show it");
}

/// Only a recording that holds a change, and that an entity delta can
/// restore, is closed into an undo record.
#[test]
fn only_a_plain_delta_recording_is_closed_into_an_undo_record() {
    let mut app = app_with_a_circle();
    let i = app.active_tab;
    let circle = document::Handle::new(handles(&app)[0]);
    let scene = &mut app.tabs[i].scene;
    assert!(
        !scene.session.open_undo_recording_is_a_plain_delta(),
        "no recording"
    );

    scene.begin_undo_recording();
    assert!(!scene.session.open_undo_recording_is_a_plain_delta(), "empty");

    scene.record_undo_before(circle, None);
    assert!(scene.session.open_undo_recording_is_a_plain_delta(), "one change");

    scene.session.poison_undo_recording();
    assert!(!scene.session.open_undo_recording_is_a_plain_delta(), "poisoned");
    let _ = scene.session.take_undo_recording();

    // An empty recording and a poisoned one are dropped, with no undo record.
    for poisoned in [false, true] {
        let scene = &mut app.tabs[i].scene;
        scene.begin_undo_recording();
        if poisoned {
            scene.record_undo_before(circle, None);
            scene.session.poison_undo_recording();
        }
        app.close_abandoned_undo_recording(i);
        assert!(!app.tabs[i].scene.session.is_recording_undo());
        assert_eq!(undo_depth(&app), 1, "no new undo record");
    }
}
