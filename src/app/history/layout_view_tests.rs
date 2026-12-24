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
