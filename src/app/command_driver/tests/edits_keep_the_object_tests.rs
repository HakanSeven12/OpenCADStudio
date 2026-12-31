use super::super::*;
use document::EntityType;

fn drawing(lines: &[&str]) -> (OpenCADStudio, Vec<Handle>) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    for line in lines {
        let _ = app.run_command_line(line);
        assert!(app.command_line.last_error.is_none(), "{line}: {:?}", app.command_line.last_error);
    }
    let handles = app.tabs[app.active_tab]
        .scene
        .session.document
        .entities()
        .map(|entity| entity.common().handle)
        .collect();
    (app, handles)
}

fn entity(app: &OpenCADStudio, handle: Handle) -> &EntityType {
    app.tabs[app.active_tab]
        .scene
        .session.document
        .get_entity(handle)
        .expect("the edited object is still there")
}

fn start(app: &mut OpenCADStudio, command: &str) {
    let task = app.dispatch_command(command);
    app.drive_headless_task(task).unwrap();
}

fn pick(app: &mut OpenCADStudio, handle: Handle, x: f64, y: f64) {
    let _ = app.feed_command(StepInput::EntityPick(handle, glam::DVec3::new(x, y, 0.0)));
}

#[test]
fn fillet_keeps_both_lines() {
    let (mut app, h) = drawing(&["LINE 0,0 100,0 \"\"", "LINE 0,0 0,100 \"\""]);
    start(&mut app, "FILLET");
    let _ = app.feed_active_cmd("R");
    let _ = app.feed_active_cmd("10");
    pick(&mut app, h[0], 50.0, 0.0);
    pick(&mut app, h[1], 0.0, 50.0);
    for handle in [h[0], h[1]] {
        let EntityType::Line(line) = entity(&app, handle) else {
            panic!("a line stays a line");
        };
        let length = (line.end.x - line.start.x).hypot(line.end.y - line.start.y);
        assert!((length - 90.0).abs() < 1e-6, "{length}");
    }
}

#[test]
fn a_polyline_cut_in_two_stays_as_one_of_the_pieces() {
    let (mut app, h) = drawing(&[
        "PLINE 0,0 100,0 100,50 \"\"",
        "LINE 40,-10 40,10 \"\"",
        "LINE 60,-10 60,10 \"\"",
    ]);
    let i = app.active_tab;
    app.tabs[i].scene.select_entity(h[1], false);
    app.tabs[i].scene.select_entity(h[2], false);
    start(&mut app, "TRIM");
    pick(&mut app, h[0], 50.0, 0.0);
    assert!(matches!(entity(&app, h[0]), EntityType::LwPolyline(_)));
    assert_eq!(app.tabs[i].scene.session.document.entities().count(), 4);
}

#[test]
fn join_keeps_the_first_object_and_splinefit_its_layer() {
    let (mut app, h) = drawing(&["LINE 0,0 10,0 \"\"", "LINE 10,0 20,0 \"\""]);
    let _ = app.handle_join_entities(vec![h[0], h[1]]);
    assert!(matches!(entity(&app, h[0]), EntityType::Line(line) if line.length() == 20.0));
    let i = app.active_tab;
    assert_eq!(app.tabs[i].scene.session.document.entities().count(), 1);
    app.undo_active_tab();
    assert_eq!(app.tabs[i].scene.session.document.entities().count(), 2);

    let (mut app, h) = drawing(&["-LAYER M Walls \"\"", "PLINE 0,0 10,0 20,10 \"\""]);
    let i = app.active_tab;
    app.tabs[i].scene.select_entity(h[0], true);
    start(&mut app, "SPLINEFIT");
    let mut entities = app.tabs[i].scene.session.document.entities();
    let spline = entities.next().expect("the spline");
    assert!(matches!(spline, EntityType::Spline(_)));
    assert_eq!(spline.common().layer, "Walls");
    assert!(entities.next().is_none());
}
