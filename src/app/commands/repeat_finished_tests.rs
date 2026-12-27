//! Enter repeats the command the user ran last, also one that ended at once
//! (ERASE with objects selected first), whether it was typed, picked from the
//! suggestions or clicked in the ribbon.

use crate::app::{Message, OpenCADStudio};
use crate::ui::command_line::CommandLineMsg;
use document::entities::Line;
use document::types::Vector3;
use document::{EntityType, Handle};

/// A drawing with `count` lines, in which LINE was the last command.
fn after_line(count: usize) -> (OpenCADStudio, Vec<Handle>) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let lines = (0..count)
        .map(|row| {
            let y = row as f64 * 5.0;
            app.tabs[i]
                .scene
                .add_entity(EntityType::Line(Line::from_points(
                    Vector3::new(0.0, y, 0.0),
                    Vector3::new(10.0, y, 0.0),
                )))
        })
        .collect();
    type_line(&mut app, "LINE");
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert_eq!(repeats(&app), "LINE");
    (app, lines)
}

fn type_line(app: &mut OpenCADStudio, text: &str) {
    let _ = app.update(Message::CommandInput(text.to_string()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
}

/// The command Enter repeats.
fn repeats(app: &OpenCADStudio) -> &str {
    app.tabs[app.active_tab].last_cmd.as_deref().unwrap_or("")
}

fn select_only(app: &mut OpenCADStudio, handle: Handle) {
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(handle, true);
}

fn exists(app: &OpenCADStudio, handle: Handle) -> bool {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .get_entity(handle)
        .is_some()
}

#[test]
fn enter_erases_the_next_selection_after_a_typed_erase() {
    let (mut app, lines) = after_line(3);
    select_only(&mut app, lines[0]);
    type_line(&mut app, "ERASE");
    assert!(!exists(&app, lines[0]));
    select_only(&mut app, lines[1]);
    type_line(&mut app, "");
    assert!(!exists(&app, lines[1]), "Enter erases again");
    assert!(exists(&app, lines[2]), "and only what is selected");
}

#[test]
fn a_typed_command_that_ends_at_once_is_the_one_enter_repeats() {
    for name in ["ERASE", "EXPLODE", "REVERSE", "REGEN", "UNDO"] {
        let (mut app, lines) = after_line(1);
        select_only(&mut app, lines[0]);
        type_line(&mut app, name);
        assert!(app.tabs[app.active_tab].active_cmd.is_none(), "{name}");
        assert_eq!(repeats(&app), name);
    }
}

#[test]
fn a_part_of_a_name_repeats_the_command_it_ran() {
    let (mut app, lines) = after_line(1);
    select_only(&mut app, lines[0]);
    type_line(&mut app, "REVERS");
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
    assert_eq!(repeats(&app), "REVERSE");
}

#[test]
fn a_clicked_suggestion_is_the_one_enter_repeats() {
    let (mut app, _) = after_line(1);
    let _ = app.update(Message::CommandLine(CommandLineMsg::SuggestionPick(
        "REGEN".into(),
    )));
    assert_eq!(repeats(&app), "REGEN");
}

#[test]
fn a_ribbon_command_that_ends_at_once_is_the_one_enter_repeats() {
    let (mut app, lines) = after_line(1);
    select_only(&mut app, lines[0]);
    let _ = app.dispatch_ribbon_command("ERASE");
    assert!(!exists(&app, lines[0]));
    assert_eq!(repeats(&app), "ERASE");
}

/// As Ctrl+Z: one Enter too many after a click must not undo more work.
#[test]
fn the_ribbon_undo_and_redo_do_not_replace_the_command_enter_repeats() {
    for name in ["UNDO", "U", "REDO", "MREDO"] {
        let (mut app, _) = after_line(1);
        let _ = app.dispatch_ribbon_command(name);
        assert_eq!(repeats(&app), "LINE", "{name}");
    }
}

#[test]
fn a_drafting_aid_does_not_replace_the_command_enter_repeats() {
    let (mut app, _) = after_line(1);
    type_line(&mut app, "ORTHO");
    assert_eq!(repeats(&app), "LINE", "typed");
    let _ = app.dispatch_ribbon_command("ORTHO");
    assert_eq!(repeats(&app), "LINE", "ribbon");
}

/// Commands the program sends are not the user's.
#[test]
fn a_command_the_program_sends_does_not_replace_the_command_enter_repeats() {
    let (mut app, _) = after_line(1);
    let _ = app.dispatch_command("REGEN");
    assert_eq!(repeats(&app), "LINE");
}
