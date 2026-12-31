use super::super::*;
use document::entities::{Circle, Line};
use document::types::Vector3;

#[test]
fn one_to_one_edits_keep_identity_but_type_changes_do_not() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    let handle = app.tabs[tab]
        .scene
        .add_entity(document::EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(1.0, 0.0, 0.0),
        )));
    let owner = app.tabs[tab]
        .scene
        .session.document
        .get_entity(handle)
        .unwrap()
        .common()
        .owner_handle;

    let kept = app.replace_command_entity(
        tab,
        handle,
        vec![document::EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(3.0, 0.0, 0.0),
        ))],
    );
    assert_eq!(kept, vec![handle]);
    let edited = app.tabs[tab].scene.session.document.get_entity(handle).unwrap();
    assert_eq!(edited.common().owner_handle, owner);
    assert!(matches!(edited, document::EntityType::Line(line) if line.end.x == 3.0));

    let allocated = app.replace_command_entity(
        tab,
        handle,
        vec![document::EntityType::Circle(Circle::from_coords(
            0.0, 0.0, 0.0, 2.0,
        ))],
    );
    assert_eq!(allocated.len(), 1);
    assert_ne!(allocated[0], handle);
    assert!(app.tabs[tab].scene.session.document.get_entity(handle).is_none());
}

#[test]
fn live_geometry_updates_keep_document_identity_and_display_properties() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    let handle = app.tabs[tab]
        .scene
        .add_entity(document::EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(1.0, 0.0, 0.0),
        )));
    let expected = {
        let entity = app.tabs[tab].scene.session.document.get_entity_mut(handle).unwrap();
        entity.common_mut().layer = "LIVE".to_string();
        entity.common_mut().invisible = true;
        entity.common_mut().linetype_scale = 2.5;
        entity.common().clone()
    };

    let _ = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::UpdateLiveEntity {
        handle,
        entity: document::EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(4.0, 0.0, 0.0),
        )),
        finish: false,
    }));

    let updated = app.tabs[tab].scene.session.document.get_entity(handle).unwrap();
    assert_eq!(updated.common().handle, expected.handle);
    assert_eq!(updated.common().owner_handle, expected.owner_handle);
    assert_eq!(updated.common().layer, expected.layer);
    assert_eq!(updated.common().invisible, expected.invisible);
    assert_eq!(updated.common().linetype_scale, expected.linetype_scale);
    assert!(matches!(updated, document::EntityType::Line(line) if line.end.x == 4.0));
}
