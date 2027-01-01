//! The objects of LIST results, reached from the command history.

use super::*;
use crate::ui::command_line::{CommandHistoryMsg, HistoryObject};
use crate::ui::messages::TabMsg;
use document::entities::Line;
use document::types::Vector3;
use document::EntityType;
use iced::widget::text_editor::{Action, Edit, Motion};

/// Two lines far apart, both listed. The view stands on neither.
fn listed() -> (OpenCADStudio, [document::Handle; 2]) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let lines = [0.0, 1.0e5].map(|x| {
        let line = Line::from_points(Vector3::new(x, 0.0, 0.0), Vector3::new(x + 10.0, 0.0, 0.0));
        app.tabs[i].scene.add_entity(EntityType::Line(line))
    });
    for line in lines {
        app.tabs[i].scene.select_entity(line, false);
    }
    let _ = app.dispatch_command("LIST");
    app.tabs[i].scene.session.deselect_all();
    (app, lines)
}

fn object_of(app: &OpenCADStudio, handle: document::Handle) -> HistoryObject {
    let mut objects = app.command_line.history.iter().filter_map(|e| e.object.clone());
    objects.find(|o| o.handle == handle).expect("the line was listed")
}

fn send(app: &mut OpenCADStudio, msg: CommandHistoryMsg) {
    let _ = app.update(Message::CommandHistory(msg));
}

fn lit(app: &OpenCADStudio) -> Option<document::Handle> {
    app.tabs[app.active_tab].scene.highlights.hover_highlight
}

fn target_x(app: &OpenCADStudio) -> f64 {
    app.tabs[app.active_tab].scene.view_state.camera.borrow().target.x
}

#[test]
fn a_result_lights_its_object_and_zooms_to_it() {
    let (mut app, lines) = listed();
    for (line, x) in lines.into_iter().zip([5.0, 100_005.0]) {
        let object = object_of(&app, line);
        send(&mut app, CommandHistoryMsg::LightObject(Some(object.clone())));
        assert_eq!(lit(&app), Some(line));
        send(&mut app, CommandHistoryMsg::LightObject(None));
        assert_eq!(lit(&app), None);
        send(&mut app, CommandHistoryMsg::ShowObject(object));
        assert!((target_x(&app) - x).abs() < 1.0, "{} is not at {x}", target_x(&app));
    }
}

#[test]
fn the_caret_reaches_the_object_from_the_keyboard() {
    let (mut app, lines) = listed();
    send(&mut app, CommandHistoryMsg::Toggle);
    let text = app.command_line.history_plain_text();
    let wanted = format!("{:X}", lines[1].value());
    let row = text.lines().position(|l| l.contains("Handle:") && l.ends_with(&wanted)).unwrap();
    // Every line of the entry belongs to it, here the one after its handle.
    for _ in 0..=row {
        send(&mut app, CommandHistoryMsg::Edit(Action::Move(Motion::Down)));
    }
    assert_eq!(lit(&app), Some(lines[1]));
    send(&mut app, CommandHistoryMsg::Edit(Action::Edit(Edit::Enter)));
    assert!((target_x(&app) - 100_005.0).abs() < 1.0);
    assert!(app.command_line.history_plain_text().starts_with(&text), "the log stays as it was");
    send(&mut app, CommandHistoryMsg::Toggle);
    assert_eq!(lit(&app), None, "closing the history puts the object out");
}

#[test]
fn a_result_stays_with_the_drawing_it_was_listed_in() {
    let (mut app, lines) = listed();
    let first = app.active_tab;
    let object = object_of(&app, lines[1]);
    let _ = app.update(Message::Tab(TabMsg::New));
    assert_ne!(app.active_tab, first);
    send(&mut app, CommandHistoryMsg::LightObject(Some(object.clone())));
    assert_eq!(lit(&app), None, "another drawing's object is not lit here");
    send(&mut app, CommandHistoryMsg::ShowObject(object.clone()));
    assert_eq!(app.active_tab, first);
    assert!((target_x(&app) - 100_005.0).abs() < 1.0);

    // The same handle in a document put in its place is another object.
    app.tabs[first].document_generation += 1;
    let errors = app.command_line.error_revision;
    let before = target_x(&app);
    send(&mut app, CommandHistoryMsg::ShowObject(object));
    assert!(app.command_line.error_revision > errors);
    assert_eq!(target_x(&app), before);
}

#[test]
fn an_erased_object_is_reported() {
    let (mut app, lines) = listed();
    let object = object_of(&app, lines[0]);
    app.tabs[app.active_tab].scene.erase_entities(&[lines[0]]);
    let errors = app.command_line.error_revision;
    send(&mut app, CommandHistoryMsg::ShowObject(object));
    assert!(app.command_line.error_revision > errors);
}
