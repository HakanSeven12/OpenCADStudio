//! One UNDO takes back one command: every change a command makes while it
//! runs is one undo step, and U inside the command still takes back one
//! change at a time.

use crate::app::{Message, OpenCADStudio};
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::HistoryMsg;
use document::EntityType;

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app
}

fn type_line(app: &mut OpenCADStudio, text: &str) {
    let _ = app.update(Message::CommandInput(text.to_string()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

fn lines(app: &OpenCADStudio) -> usize {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter(|entity| matches!(entity, EntityType::Line(_)))
        .count()
}

fn running(app: &OpenCADStudio) -> bool {
    app.tabs[app.active_tab].active_cmd.is_some()
}

/// LINE through `points`, then Enter to end it.
fn draw_lines(app: &mut OpenCADStudio, points: &[&str]) {
    type_line(app, "LINE");
    for point in points {
        type_line(app, point);
    }
    type_line(app, "");
    assert!(!running(app), "Enter ends LINE");
}

fn undo(app: &mut OpenCADStudio) {
    let _ = app.update(Message::History(HistoryMsg::Undo));
}

fn redo(app: &mut OpenCADStudio) {
    let _ = app.update(Message::History(HistoryMsg::Redo));
}

#[test]
fn one_undo_takes_back_all_segments_of_a_line_command() {
    let mut app = new_app();
    draw_lines(&mut app, &["0,0", "10,0", "10,10", "0,10", "0,20", "5,25"]);
    assert_eq!(lines(&app), 5);

    undo(&mut app);
    assert_eq!(lines(&app), 0, "one UNDO takes back the whole LINE");
    redo(&mut app);
    assert_eq!(lines(&app), 5, "one REDO brings the whole LINE back");
}

#[test]
fn two_line_commands_are_two_undo_steps() {
    let mut app = new_app();
    draw_lines(&mut app, &["0,0", "10,0", "10,10"]);
    draw_lines(&mut app, &["20,0", "30,0"]);
    assert_eq!(lines(&app), 3);

    undo(&mut app);
    assert_eq!(
        lines(&app),
        2,
        "the first UNDO takes back the second LINE only"
    );
    undo(&mut app);
    assert_eq!(lines(&app), 0);
    redo(&mut app);
    assert_eq!(lines(&app), 2, "REDO brings back the first LINE only");
}

#[test]
fn enter_repeats_the_command_as_a_new_undo_step() {
    let mut app = new_app();
    draw_lines(&mut app, &["0,0", "10,0", "10,10"]);
    // Enter at an empty prompt repeats LINE.
    type_line(&mut app, "");
    assert!(running(&app), "Enter repeats LINE");
    type_line(&mut app, "20,0");
    type_line(&mut app, "30,0");
    type_line(&mut app, "");
    assert_eq!(lines(&app), 3);

    undo(&mut app);
    assert_eq!(lines(&app), 2, "the repeated LINE is a step of its own");
}

#[test]
fn undo_inside_a_running_line_takes_back_one_segment() {
    let mut app = new_app();
    type_line(&mut app, "LINE");
    for point in ["0,0", "10,0", "10,10", "0,10"] {
        type_line(&mut app, point);
    }
    assert_eq!(lines(&app), 3);

    type_line(&mut app, "U");
    assert!(running(&app), "the Undo option keeps LINE running");
    assert_eq!(lines(&app), 2, "the Undo option takes back one segment");
    undo(&mut app);
    assert_eq!(lines(&app), 1, "Ctrl+Z inside LINE takes back one segment");

    type_line(&mut app, "");
    undo(&mut app);
    assert_eq!(
        lines(&app),
        0,
        "after LINE ends, one UNDO takes back what is left"
    );
}

#[test]
fn a_transparent_command_stays_in_the_running_command_step() {
    let mut app = new_app();
    type_line(&mut app, "LINE");
    type_line(&mut app, "0,0");
    type_line(&mut app, "10,0");
    let _ = app.dispatch_command_or_suggest("'ZOOM E");
    assert!(running(&app), "LINE runs on after 'ZOOM");
    type_line(&mut app, "10,10");
    type_line(&mut app, "");
    assert_eq!(lines(&app), 2);

    undo(&mut app);
    assert_eq!(
        lines(&app),
        0,
        "the segments before and after 'ZOOM are one step"
    );
}

#[test]
fn the_history_list_shows_one_row_for_each_command() {
    let mut app = new_app();
    draw_lines(&mut app, &["0,0", "10,0", "10,10"]);
    draw_lines(&mut app, &["20,0", "30,0", "30,10"]);
    let history = &app.tabs[app.active_tab].history;
    assert_eq!(
        history.undo_stack.len(),
        4,
        "each segment is still its own entry"
    );
    let labels = super::history_dropdown_labels(&history.undo_stack, None);
    assert_eq!(labels.len(), 2, "one row for each LINE: {labels:?}");

    // Picking the first row takes back one command.
    let _ = app.update(Message::History(HistoryMsg::UndoMany(1)));
    assert_eq!(lines(&app), 2);
    let history = &app.tabs[app.active_tab].history;
    let labels = super::history_dropdown_labels(&history.redo_stack, None);
    assert_eq!(
        labels.len(),
        1,
        "one redo row for the LINE taken back: {labels:?}"
    );
}

#[test]
fn a_change_after_the_command_ends_is_a_step_of_its_own() {
    let mut app = new_app();
    // One call, no message boundary: LINE runs and ends inside it.
    let _ = app.run_command_line("LINE 0,0 10,0 10,10");
    assert!(!running(&app));
    assert_eq!(lines(&app), 2);
    let i = app.active_tab;
    app.push_undo_snapshot(i, "ADD");
    app.tabs[i]
        .scene
        .add_entity(EntityType::Line(document::entities::Line::default()));
    app.finish_pending_history(i);
    assert_eq!(lines(&app), 3);

    app.undo_steps(1);
    assert_eq!(lines(&app), 2, "UNDO takes back the later change only");
    app.undo_steps(1);
    assert_eq!(lines(&app), 0, "then the whole LINE");
}

#[test]
fn one_undo_takes_back_all_copies_of_a_copy_command() {
    let mut app = new_app();
    let i = app.active_tab;
    let original =
        app.tabs[i]
            .scene
            .add_entity(EntityType::Line(document::entities::Line::from_points(
                document::types::Vector3::new(0.0, 0.0, 0.0),
                document::types::Vector3::new(5.0, 0.0, 0.0),
            )));
    app.tabs[i].scene.select_entity(original, false);
    type_line(&mut app, "COPY");
    for point in ["0,0", "0,10", "0,20", "0,30"] {
        type_line(&mut app, point);
    }
    type_line(&mut app, "");
    assert!(!running(&app), "Enter ends COPY");
    assert_eq!(lines(&app), 4, "three copies and the original");

    undo(&mut app);
    assert_eq!(lines(&app), 1, "one UNDO takes back all three copies");
}

#[test]
fn while_a_command_runs_the_history_list_has_a_row_for_each_of_its_changes() {
    let mut app = new_app();
    draw_lines(&mut app, &["0,0", "10,0", "10,10"]);
    type_line(&mut app, "LINE");
    for point in ["20,0", "30,0", "30,10", "20,10"] {
        type_line(&mut app, point);
    }
    assert!(running(&app));
    assert_eq!(lines(&app), 5);
    let i = app.active_tab;
    let labels =
        super::history_dropdown_labels(&app.tabs[i].history.undo_stack, app.open_command_run(i));
    assert_eq!(
        labels.len(),
        4,
        "three rows for the running LINE, one for the first: {labels:?}"
    );

    // Picking the first row takes back one segment of the running LINE,
    // not the whole LINE.
    let _ = app.update(Message::History(HistoryMsg::UndoMany(1)));
    assert_eq!(lines(&app), 4);
}

/// Entities whose owner is no block record of the drawing, or whose owner
/// does not list them.
fn lost_entities(app: &OpenCADStudio) -> usize {
    let document = &app.tabs[app.active_tab].scene.session.document;
    document
        .entities()
        .filter(|entity| {
            let common = entity.common();
            !document.block_records.iter().any(|record| {
                record.handle == common.owner_handle
                    && record.entity_handles.contains(&common.handle)
            })
        })
        .count()
}

/// The lines and texts of a table live in a block of their own. Undoing the
/// table took that block away and left them in the drawing without an owner:
/// they were saved with it, and AUDIT reported each one.
#[test]
fn undoing_a_table_takes_its_picture_with_it() {
    let mut app = new_app();
    let entities = |app: &OpenCADStudio| {
        app.tabs[app.active_tab].scene.session.document.entities().count()
    };
    let empty = entities(&app);
    let _ = app.run_command_line("-TABLE 2 2 0,0");
    let made = entities(&app);
    assert!(made > empty + 1, "a table and the lines of its picture");
    assert_eq!(lost_entities(&app), 0);

    undo(&mut app);
    assert_eq!(entities(&app), empty, "the picture goes with the table");

    redo(&mut app);
    assert_eq!(entities(&app), made);
    assert_eq!(lost_entities(&app), 0, "the picture is back in its block");
}

/// A copy of a table gets a picture of its own; undoing the copy takes only
/// that one away.
#[test]
fn undoing_a_copied_table_leaves_the_first_one_whole() {
    let mut app = new_app();
    let entities = |app: &OpenCADStudio| {
        app.tabs[app.active_tab].scene.session.document.entities().count()
    };
    let _ = app.run_command_line("-TABLE 2 2 0,0");
    let one = entities(&app);
    let i = app.active_tab;
    let table = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .find(|entity| matches!(entity, EntityType::Table(_)))
        .map(|entity| entity.common().handle)
        .expect("a table");
    app.tabs[i].scene.select_entity(table, true);
    for text in ["COPY", "0,0", "200,0", ""] {
        type_line(&mut app, text);
    }
    assert!(!running(&app), "Enter ends COPY");
    assert!(entities(&app) > one, "the table is copied");
    assert_eq!(lost_entities(&app), 0);

    undo(&mut app);
    assert_eq!(entities(&app), one);
    assert_eq!(lost_entities(&app), 0);
}

/// #5934: `U` ends at once, and Enter after it takes back another step.
#[test]
fn enter_after_u_repeats_u() {
    let mut app = new_app();
    for y in ["0", "5", "9"] {
        type_line(&mut app, "LINE");
        type_line(&mut app, &format!("0,{y}"));
        type_line(&mut app, &format!("10,{y}"));
        type_line(&mut app, "");
    }
    assert_eq!(lines(&app), 3);
    type_line(&mut app, "U");
    assert_eq!(lines(&app), 2);
    type_line(&mut app, "");
    assert!(!running(&app), "Enter does not start LINE again");
    assert_eq!(lines(&app), 1);
}
