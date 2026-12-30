use document::entities::Circle;
use document::EntityType;
use iced::Point;

use crate::app::OpenCADStudio;
use crate::ui::message::Message;
use crate::ui::properties::{FieldKey, PropMsg, RolloverMsg};

/// A change in the tooltip is made to the object under the pointer and not
/// to the selected one, and one undo takes it back.
#[test]
fn an_edit_in_the_tooltip_changes_the_object_under_the_pointer() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let circle = || {
        EntityType::Circle(Circle {
            radius: 1.0,
            ..Circle::default()
        })
    };
    let selected = app.tabs[0].scene.add_entity(circle());
    let pointed = app.tabs[0].scene.add_entity(circle());
    app.tabs[0].scene.select_entity(selected, true);
    app.refresh_properties();
    app.tabs[0].last_cursor_screen = Point::new(200.0, 150.0);
    app.tabs[0].scene.highlights.hover_highlight = Some(pointed);
    app.rollover_rest(0);
    assert!(app.rollover_open());
    // The keyboard in a field of the one is not in the same of the other.
    let field = FieldKey::Geom("radius");
    let tip = app.rollover.tip.as_ref().expect("the tooltip");
    let (there, here) = (tip.panel.field_id(&field), &app.tabs[0].properties);
    assert_eq!(tip.panel.prop_field_key_for_id(&there), Some(field));
    assert_eq!(here.prop_field_key_for_id(&there), None);
    for msg in [
        PropMsg::GeomInput {
            field: "radius",
            value: "5".into(),
        },
        PropMsg::GeomCommit("radius"),
    ] {
        let _ = app.update(Message::Rollover(RolloverMsg::Row(msg)));
    }
    let radius =
        |app: &OpenCADStudio, handle| match app.tabs[0].scene.session.document.get_entity(handle) {
            Some(EntityType::Circle(circle)) => circle.radius,
            _ => 0.0,
        };
    assert_eq!((radius(&app, selected), radius(&app, pointed)), (1.0, 5.0));
    // The palette still has the selected one.
    assert_eq!(app.tabs[0].properties.source_handles, [selected]);
    assert!(app.rollover_open());
    // A change from elsewhere shows in the open tooltip.
    let scene = &mut app.tabs[0].scene;
    if let Some(EntityType::Circle(circle)) = scene.session.document.get_entity_mut(pointed) {
        circle.radius = 3.0;
    }
    scene.bump_entities(&[(pointed, crate::scene::ChangeKind::Modified)]);
    let _ = app.rollover_check();
    let tip = app.rollover.tip.as_ref().expect("the tooltip stays");
    let rows = tip.panel.sections.iter().flat_map(|section| &section.props);
    let shown: Vec<_> =
        rows.filter(|row| row.field == "radius").map(|row| format!("{:?}", row.value)).collect();
    assert!(shown.len() == 1 && shown[0].contains('3'), "{shown:?}");
    app.automation_op(r#"{"op":"undo"}"#);
    assert_eq!((radius(&app, selected), radius(&app, pointed)), (1.0, 1.0));
}

fn two_circles() -> (OpenCADStudio, [document::Handle; 2]) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let handles = [1.0, 2.0].map(|radius| {
        app.tabs[0].scene.add_entity(EntityType::Circle(Circle { radius, ..Circle::default() }))
    });
    app.tabs[0].last_cursor_screen = Point::new(200.0, 150.0);
    (app, handles)
}

/// An object on a locked layer shows its values, to read only.
#[test]
fn an_object_on_a_locked_layer_has_a_tooltip() {
    let (mut app, [first, _]) = two_circles();
    let doc = &mut app.tabs[0].scene.session.document;
    doc.layers.get_mut("0").expect("layer 0").lock();
    app.tabs[0].scene.highlights.hover_highlight = Some(first);
    app.rollover_rest(0);
    let tip = app.rollover.tip.as_ref().expect("the tooltip");
    let mut rows = tip.panel.sections.iter().flat_map(|section| &section.props);
    assert!(rows.any(|row| row.field == "radius"));
}

/// The tooltip of a selection has fields of its own, not the palette's, and
/// goes when another selection takes its place.
#[test]
fn the_tooltip_of_a_selection_is_apart_from_the_palette() {
    let (mut app, [first, second]) = two_circles();
    app.tabs[0].scene.select_entity(first, true);
    app.tabs[0].scene.select_entity(second, false);
    app.refresh_properties();
    app.tabs[0].scene.highlights.hover_highlight = Some(first);
    app.rollover_rest(0);
    let tip = app.rollover.tip.as_ref().expect("the tooltip");
    let field = FieldKey::Geom("radius");
    let (there, here) = (tip.panel.field_id(&field), app.tabs[0].properties.field_id(&field));
    assert_ne!(there, here);
    app.tabs[0].scene.select_entity(second, true);
    let _ = app.rollover_check();
    assert!(!app.rollover_open());
}

/// Between the two clicks of a selection window nothing opens in the way.
#[test]
fn no_tooltip_opens_between_the_clicks_of_a_window() {
    let (mut app, [first, _]) = two_circles();
    app.tabs[0].scene.highlights.hover_highlight = Some(first);
    app.tabs[0].scene.selection.borrow_mut().gesture.box_anchor = Some(Point::new(10.0, 10.0));
    app.rollover_rest(0);
    assert!(!app.rollover_open());
    app.tabs[0].scene.selection.borrow_mut().gesture.box_anchor = None;
    app.rollover_rest(0);
    assert!(app.rollover_open());
}

/// The key of Quick Properties leaves the running command alone.
#[test]
fn the_quick_properties_key_does_not_end_a_command() {
    let (mut app, _) = two_circles();
    let _ = app.run_command_line("LINE");
    assert!(app.tabs[0].active_cmd.is_some());
    let was = app.prefs.quick_properties;
    let key = format!("{}+SHIFT+P", ocs_prefs::shortcuts::ACCEL);
    let _ = app.update(Message::Shortcut(crate::ui::window::shortcuts::ShortcutMsg::Pressed(key)));
    assert_ne!(app.prefs.quick_properties, was);
    assert!(app.tabs[0].active_cmd.is_some());
}
