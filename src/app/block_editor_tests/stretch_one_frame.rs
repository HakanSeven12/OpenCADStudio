//! A Stretch action takes its objects and its parameter end from one frame.

use super::*;
use crate::scene::block_actions::{self as actions, Kind};

/// The block holds a line from 0,0 to 1,0 and a Linear parameter over it.
fn with_length() -> (OpenCADStudio, Handle, String) {
    let (mut app, reference) = fixture();
    begin(&mut app, reference);
    let i = app.active_tab;
    let _ = app.run_command_line("BPARAMETER LINEAR 0,0 1,0 0,2");
    let definition = app.tabs[i].active_block_edit_session().unwrap().br_handle;
    let name = actions::all_parameters(&app.tabs[i].scene.session.document, definition)[0].name.clone();
    (app, definition, name)
}

fn frame(app: &mut OpenCADStudio, name: &str, a: &str, b: &str) {
    let _ = app.dispatch_command("BACTION STRETCH");
    feed(app, name);
    feed(app, a);
    feed(app, b);
}

#[test]
fn one_frame_makes_a_stretch_action_for_what_it_holds() {
    for (a, b, base) in [
        ("0.5,-1", "2,1", false),
        ("-1,-1", "0.5,1", true),
        // Both ends: the parameter's own end point.
        ("-1,-1", "2,1", false),
    ] {
        let (mut app, definition, name) = with_length();
        let i = app.active_tab;
        let depth = app.tabs[i].history.undo_stack.len();
        frame(&mut app, &name, a, b);
        assert!(app.tabs[i].active_cmd.is_none(), "{a} {b}: nothing more to answer");
        let made = actions::actions(&app.tabs[i].scene.session.document, definition);
        assert_eq!(made.len(), 1);
        assert_eq!(made[0].2, Kind::Stretch);
        assert_eq!(made[0].1.dependencies, members(&app));
        assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 1);
        let document::objects::ObjectType::DynamicBlock(object) =
            &app.tabs[i].scene.session.document.objects[&made[0].0]
        else {
            panic!()
        };
        let document::objects::DynamicBlockData::StretchAction(stretch) = &object.data else {
            panic!()
        };
        let end = if base { "BaseXDelta" } else { "EndXDelta" };
        assert_eq!(stretch.connections[0].name, end, "{a} {b}");
    }
}

/// The Stretch started by its type knows the same points as the one started
/// from the parameter: a Flip beside it is no change of the session (#6544).
#[test]
fn a_flip_in_the_block_does_not_stop_a_stretch() {
    let (mut app, definition, name) = with_length();
    let i = app.active_tab;
    let _ = app.run_command_line("BPARAMETER FLIP 0,5 1,5 0,6");
    let parameters = actions::all_parameters(&app.tabs[i].scene.session.document, definition);
    assert_eq!(parameters.iter().filter(|p| p.flip).count(), 1);
    for made in 1..=2 {
        frame(&mut app, &name, "0.5,-1", "2,1");
        assert!(app.tabs[i].active_cmd.is_none(), "{:?}", app.command_line.last_error);
        assert_eq!(
            actions::actions(&app.tabs[i].scene.session.document, definition).len(),
            made
        );
    }
}

#[test]
fn an_empty_stretch_frame_is_refused_and_asked_again() {
    let (mut app, definition, name) = with_length();
    let i = app.active_tab;
    frame(&mut app, &name, "5,5", "6,6");
    let prompt = app.tabs[i].active_cmd.as_ref().expect("still asking").prompt();
    assert!(prompt.contains("first corner"), "{prompt}");
    assert!(app.command_line.last_error.as_deref().unwrap_or("").contains("at least one object"));
    feed(&mut app, "0.5,-1");
    feed(&mut app, "2,1");
    assert!(app.tabs[i].active_cmd.is_none());
    assert_eq!(actions::actions(&app.tabs[i].scene.session.document, definition).len(), 1);
}

#[test]
fn the_marker_is_asked_when_action_bars_are_off() {
    let (mut app, definition, name) = with_length();
    let i = app.active_tab;
    let _ = app.dispatch_command("BACTIONBARMODE 0");
    frame(&mut app, &name, "0.5,-1", "2,1");
    let prompt = app.tabs[i].active_cmd.as_ref().expect("the marker is left").prompt();
    assert!(prompt.contains("marker location"), "{prompt}");
    feed(&mut app, "3,4");
    assert!(app.tabs[i].active_cmd.is_none());
    assert_eq!(actions::actions(&app.tabs[i].scene.session.document, definition).len(), 1);
}
