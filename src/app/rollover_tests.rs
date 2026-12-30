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
    app.automation_op(r#"{"op":"undo"}"#);
    assert_eq!((radius(&app, selected), radius(&app, pointed)), (1.0, 1.0));
}
