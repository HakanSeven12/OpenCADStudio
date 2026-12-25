//! Undo of a step that opened a sheet shows the model where it was, and redo
//! shows the sheet again.

use crate::app::OpenCADStudio;

const PLACE: glam::DVec3 = glam::DVec3::new(94_000.0, 463_000.0, 0.0);

fn target(app: &OpenCADStudio) -> glam::DVec3 {
    app.tabs[0].scene.view_state.camera.borrow().target
}

#[test]
fn undo_of_a_new_layout_shows_the_model_where_it_was() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.tabs[0].scene.view_state.camera.borrow_mut().target = PLACE;
    app.tabs[0].scene.epochs.camera_generation += 1;
    app.tabs[0].scene.sync_camera_to_document();

    let _ = app.create_layout_named(Some("Situatie".into()));
    let _ = app.on_layout_switch("Situatie".into());
    app.tabs[0].history.end_command_run();
    assert_eq!(app.tabs[0].scene.session.current_layout, "Situatie");
    let sheet = target(&app);
    assert!(sheet.distance(PLACE) > 1_000.0);

    app.undo_steps(1);
    assert_eq!(app.tabs[0].scene.session.current_layout, "Model");
    assert!(target(&app).distance(PLACE) < 1.0, "{:?}", target(&app));

    app.redo_steps(1);
    assert_eq!(app.tabs[0].scene.session.current_layout, "Situatie");
    assert!(target(&app).distance(sheet) < 1.0, "{:?}", target(&app));
}

/// Undo can go back to another sheet. The drawing then says that one is open,
/// for a save, and each sheet keeps its own limits.
#[test]
fn undo_back_to_a_sheet_leaves_the_drawing_on_it() {
    use document::objects::ObjectType;
    use document::types::Vector2;

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    for (sheet, size) in [("A", 100.0), ("B", 200.0)] {
        let _ = app.create_layout_named(Some(sheet.into()));
        let _ = app.on_layout_switch(sheet.into());
        let session = &mut app.tabs[0].scene.session;
        session.document.header.paper_space_limits_max = Vector2::new(size, size);
        session.persist_current_layout_state();
    }
    let _ = app.on_layout_switch("A".into());
    app.push_undo_snapshot(0, "LINE");
    let line = document::entities::Line::from_coords(0.0, 0.0, 0.0, 1.0, 1.0, 0.0);
    app.tabs[0].scene.add_entity(document::EntityType::Line(line));
    app.finish_pending_history(0);
    app.tabs[0].history.end_command_run();
    let _ = app.on_layout_switch("B".into());

    app.undo_steps(1);
    let session = &app.tabs[0].scene.session;
    assert_eq!(session.current_layout, "A");
    assert_eq!(crate::io::saved_active_layout(&session.document).as_deref(), Some("A"));

    let _ = app.on_layout_switch("Model".into());
    let limits = |sheet: &str| {
        app.tabs[0].scene.session.document.objects.values().find_map(|object| match object {
            ObjectType::Layout(layout) if layout.name == sheet => Some(layout.max_limits),
            _ => None,
        })
    };
    assert_eq!(limits("A"), Some((100.0, 100.0)));
    assert_eq!(limits("B"), Some((200.0, 200.0)));
}

/// The last sheet deleted leaves an empty one in its place, and undo brings it
/// back as it was: with its lines, and not as a sheet never opened.
#[test]
fn undo_of_deleting_the_last_sheet_brings_it_back() {
    use crate::ui::messages::LayoutMsg;

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let _ = app.create_layout_named(Some("Only".into()));
    for name in app.tabs[0].scene.layout_names() {
        if name != "Model" && name != "Only" {
            let _ = app.update(crate::app::Message::Layout(LayoutMsg::Delete(name)));
        }
    }
    let _ = app.on_layout_switch("Only".into());
    let line = document::entities::Line::from_coords(0.0, 0.0, 0.0, 1.0, 1.0, 0.0);
    app.tabs[0].scene.add_entity(document::EntityType::Line(line));
    app.tabs[0].history.end_command_run();
    let lines = |app: &OpenCADStudio| {
        let entities = app.tabs[0].scene.session.document.entities();
        entities.filter(|entity| matches!(entity, document::EntityType::Line(_))).count()
    };

    let _ = app.update(crate::app::Message::Layout(LayoutMsg::Delete("Only".into())));
    app.tabs[0].history.end_command_run();
    assert_eq!(app.tabs[0].scene.layout_names(), ["Model", "Layout1"]);
    assert_eq!(lines(&app), 0);

    app.undo_steps(1);
    assert_eq!(app.tabs[0].scene.layout_names(), ["Model", "Only"]);
    assert_eq!(lines(&app), 1);
    assert!(!app.tabs[0].scene.layout_setup.unopened_layouts.contains("Only"));
}
