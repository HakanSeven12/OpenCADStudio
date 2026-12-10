//! A Properties number row that cannot read its text keeps the text, says
//! why, and leaves the object and the undo history as they were.

use crate::app::{Message, OpenCADStudio};
use crate::ui::properties::{FieldKey, PropMsg};
use document::entities::Circle;
use document::EntityType;

/// A new millimetre drawing with one circle of radius 5, selected.
fn circle_selected() -> (OpenCADStudio, document::Handle) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = 4;
    // An update seeds this thread's unit context from the drawing.
    let _ = app.update(Message::CommandInput(String::new()));
    let mut circle = Circle::new();
    circle.radius = 5.0;
    let handle = app.tabs[i].scene.add_entity(EntityType::Circle(circle));
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(handle, true);
    app.tabs[i].selected_handle = Some(handle);
    app.refresh_properties();
    (app, handle)
}

fn commit(app: &mut OpenCADStudio, field: &'static str, value: &str) {
    let _ = app.update(Message::Prop(PropMsg::GeomInput {
        field,
        value: value.into(),
    }));
    let _ = app.update(Message::Prop(PropMsg::GeomCommit(field)));
}

fn radius(app: &OpenCADStudio, handle: document::Handle) -> f64 {
    match app.tabs[app.active_tab]
        .scene
        .session
        .document
        .get_entity(handle)
    {
        Some(EntityType::Circle(circle)) => circle.radius,
        _ => panic!("the circle is gone"),
    }
}

fn typed(app: &OpenCADStudio, field: &'static str) -> Option<String> {
    app.tabs[app.active_tab]
        .properties
        .edit_buf
        .get(&FieldKey::Geom(field))
        .cloned()
}

#[test]
fn a_row_keeps_text_that_does_not_read_and_changes_nothing() {
    let (mut app, circle) = circle_selected();
    let i = app.active_tab;
    let depth = app.tabs[i].history.undo_stack.len();
    // An angle is no radius: the text stays, the circle and the undo
    // history do not change, and the row stays the active one.
    commit(&mut app, "radius", "45d");
    assert_eq!(radius(&app, circle), 5.0);
    assert_eq!(typed(&app, "radius").as_deref(), Some("45d"));
    assert_eq!(app.tabs[i].history.undo_stack.len(), depth);
    assert_eq!(
        app.tabs[i].properties.active_field,
        Some(FieldKey::Geom("radius"))
    );
    // Text that reads applies, and the row lets go of the text.
    commit(&mut app, "radius", "1cm");
    assert_eq!(radius(&app, circle), 10.0);
    assert_eq!(typed(&app, "radius"), None);
    assert_eq!(app.tabs[i].history.undo_stack.len(), depth + 1);
}

#[test]
fn an_empty_row_changes_nothing_and_keeps_no_text() {
    let (mut app, circle) = circle_selected();
    commit(&mut app, "radius", "  ");
    assert_eq!(radius(&app, circle), 5.0);
    assert_eq!(typed(&app, "radius"), None);
}

#[test]
fn leaving_a_row_drops_text_it_cannot_read() {
    let (mut app, circle) = circle_selected();
    let i = app.active_tab;
    let _ = app.update(Message::Prop(PropMsg::GeomInput {
        field: "radius",
        value: "45d".into(),
    }));
    app.tabs[i].properties.active_field = Some(FieldKey::Geom("radius"));
    // The focus left the panel: the caret goes where the user put it.
    let _ = app.update(Message::Prop(PropMsg::SyncActive(None)));
    assert_eq!(radius(&app, circle), 5.0);
    assert_eq!(typed(&app, "radius"), None);
    assert_eq!(app.tabs[i].properties.active_field, None);
}

#[test]
fn a_row_that_varies_is_still_checked() {
    let (mut app, first) = circle_selected();
    let i = app.active_tab;
    let mut circle = Circle::new();
    circle.radius = 6.0;
    let second = app.tabs[i].scene.add_entity(EntityType::Circle(circle));
    // Not exclusive: the first circle stays selected.
    app.tabs[i].scene.select_entity(second, false);
    app.refresh_properties();
    commit(&mut app, "radius", "45d");
    assert_eq!(typed(&app, "radius").as_deref(), Some("45d"));
    assert_eq!((radius(&app, first), radius(&app, second)), (5.0, 6.0));
}

#[test]
fn a_press_in_the_drawing_drops_text_a_row_cannot_read() {
    let (mut app, circle) = circle_selected();
    let i = app.active_tab;
    let _ = app.update(Message::Prop(PropMsg::GeomInput {
        field: "radius",
        value: "45d".into(),
    }));
    app.tabs[i].properties.active_field = Some(FieldKey::Geom("radius"));
    let _ = app.commit_active_prop_field();
    assert_eq!(radius(&app, circle), 5.0);
    assert_eq!(typed(&app, "radius"), None);
    assert_eq!(app.tabs[i].properties.active_field, None);
}

#[test]
fn escape_drops_text_a_row_kept() {
    let (mut app, circle) = circle_selected();
    commit(&mut app, "radius", "45d");
    assert_eq!(typed(&app, "radius").as_deref(), Some("45d"));
    let _ = app.update(Message::CommandLine(
        crate::ui::command_line::CommandLineMsg::Escape,
    ));
    let _ = app.update(Message::Prop(PropMsg::SyncActive(None)));
    assert_eq!(typed(&app, "radius"), None);
    assert_eq!(radius(&app, circle), 5.0);
}
