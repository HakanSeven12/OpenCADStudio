use super::*;
use document::entities::Line;
use document::types::Vector3;
use glam::DVec3;

fn fresh() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

#[test]
fn narrow_crossing_at_survey_coordinates_only_stretches_the_picked_end() {
    let mut app = fresh();
    let i = app.active_tab;
    let start = DVec3::new(6_517_635.886_6, 6_568_362.499_7, 0.0);
    let end = start + DVec3::new(2.51, 0.29, 0.0);
    let line =
        document::EntityType::Line(Line::from_coords(start.x, start.y, 0.0, end.x, end.y, 0.0));
    let handle = app.tabs[i].scene.add_entity(line);
    app.tabs[i].scene.select_entities(&[handle]);
    app.tabs[i].last_crossing_window = Some((
        [start.x - 0.04, start.y - 0.04],
        [start.x + 0.04, start.y + 0.04],
    ));
    let _ = app.dispatch_command("STRETCH");
    let target = start + DVec3::new(0.12, 0.16, 0.0);
    let tab = &mut app.tabs[i];
    let cmd = tab.active_cmd.as_mut().unwrap();
    cmd.on_point(start);
    let preview = cmd
        .preview_extras_mut()
        .unwrap()
        .preview_entities(&tab.scene.session.document, target);
    let check = |entity: &document::EntityType| {
        let document::EntityType::Line(line) = entity else {
            panic!("expected line");
        };
        assert_eq!(line.start, Vector3::new(target.x, target.y, 0.0));
        assert_eq!(line.end, Vector3::new(end.x, end.y, 0.0));
    };
    check(&preview[0]);
    let result = cmd.on_point(target);
    let _ = app.apply_cmd_result(result);
    let document = &app.tabs[i].scene.session.document;
    check(document.get_entity(handle).unwrap());
}

#[test]
fn preselected_crossing_window_stretches_only_contained_endpoints() {
    let mut app = fresh();
    let i = app.active_tab;
    let line = document::EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    ));
    let handle = app.tabs[i].scene.session.document.add_entity(line).unwrap();
    app.tabs[i].scene.select_entities(&[handle]);
    app.tabs[i].last_crossing_window = Some(([5.0, -2.0], [15.0, 2.0]));

    let _ = app.dispatch_command("STRETCH");

    assert!(app.tabs[i].active_cmd.is_some());
    let cmd_prompt = app.tabs[i].active_cmd.as_ref().unwrap().prompt();
    assert_eq!(cmd_prompt, "STRETCH  Specify base point:");

    // Pick base point
    let res = app.tabs[i]
        .active_cmd
        .as_mut()
        .unwrap()
        .on_point(DVec3::new(10.0, 0.0, 0.0));
    let _ = app.apply_cmd_result(res);

    // Pick destination point
    let res = app.tabs[i]
        .active_cmd
        .as_mut()
        .unwrap()
        .on_point(DVec3::new(15.0, 0.0, 0.0));
    let _ = app.apply_cmd_result(res);

    // Check line: start (0,0,0) didn't move; end (10,0,0) moved to (15,0,0)
    let ent = app.tabs[i].scene.session.document.get_entity(handle).unwrap();
    let document::EntityType::Line(l) = ent else {
        panic!("expected line");
    };
    assert_eq!(l.start, Vector3::new(0.0, 0.0, 0.0));
    assert_eq!(l.end, Vector3::new(15.0, 0.0, 0.0));
}

#[test]
fn a_crossing_window_stretches_a_wipeout_frame() {
    let mut app = fresh();
    let i = app.active_tab;
    let wipeout = document::EntityType::Wipeout(Box::new(document::entities::Wipeout::rectangular(
        Vector3::new(0.0, 0.0, 0.0),
        4.0,
        2.0,
    )));
    let handle = app.tabs[i].scene.session.document.add_entity(wipeout).unwrap();
    app.tabs[i].scene.select_entities(&[handle]);
    app.tabs[i].last_crossing_window = Some(([3.0, -1.0], [5.0, 3.0]));

    let _ = app.dispatch_command("STRETCH");
    for point in [DVec3::new(4.0, 0.0, 0.0), DVec3::new(6.0, 0.0, 0.0)] {
        let res = app.tabs[i].active_cmd.as_mut().unwrap().on_point(point);
        let _ = app.apply_cmd_result(res);
    }

    let ent = app.tabs[i].scene.session.document.get_entity(handle).unwrap();
    let document::EntityType::Wipeout(w) = ent else {
        panic!("expected wipeout");
    };
    let xs: Vec<f64> = w
        .world_boundary_vertices()
        .iter()
        .map(|p| (p.x * 1e6).round() / 1e6)
        .collect();
    assert!(xs.contains(&0.0), "left side stays: {xs:?}");
    assert!(xs.contains(&6.0), "right side moves to x = 6: {xs:?}");
    assert!(!xs.contains(&4.0), "no corner left at x = 4: {xs:?}");
}

/// STRETCH's crossing window keeps its first corner on the drawing when
/// the view pans before the second corner: the marquee was left at the
/// pixel the corner had, so it covered other objects than the window
/// that the second pick selects.
#[test]
fn the_crossing_window_marquee_follows_the_drawing_on_pan() {
    let mut app = fresh();
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    let _ = app.dispatch_command("STRETCH");
    let first = DVec3::new(3.0, 4.0, 0.0);
    let res = app.tabs[i].active_cmd.as_mut().unwrap().on_point(first);
    let _ = app.apply_cmd_result(res);
    assert_eq!(
        app.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|cmd| cmd.drag_selection().and_then(|c| c.window_first_corner())),
        Some(first),
        "STRETCH waits for the second corner"
    );
    let bounds = iced::Rectangle {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 600.0,
    };
    let on_screen = |app: &OpenCADStudio| {
        let p = app.tabs[i]
            .scene
            .view_state.camera
            .borrow()
            .project(first, bounds)
            .unwrap();
        iced::Point::new(p.x, p.y)
    };
    let before = on_screen(&app);
    // the marquee as the last cursor move drew it
    app.tabs[i].scene.selection.borrow_mut().gesture.preview_box =
        Some((before, iced::Point::new(700.0, 500.0), true));

    app.pan_active_view(i, 120.0, -80.0, std::time::Instant::now());

    let after = on_screen(&app);
    assert!(
        (after.x - before.x).abs() > 50.0,
        "the pan moved the drawing: {before:?} {after:?}"
    );
    let (anchor, _, _) = app.tabs[i]
        .scene
        .selection
        .borrow()
        .gesture
        .preview_box
        .unwrap();
    assert!(
        (anchor.x - after.x).abs() < 0.5 && (anchor.y - after.y).abs() < 0.5,
        "marquee corner {anchor:?}, first corner now at {after:?}"
    );
}

/// The window's far corner is the cursor: a pan or zoom before the next
/// cursor move leaves it at the cursor's place, not where the last
/// move drew it.
#[test]
fn the_crossing_window_far_corner_stays_at_the_cursor_on_pan() {
    let mut app = fresh();
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    let _ = app.dispatch_command("STRETCH");
    let first = DVec3::new(3.0, 4.0, 0.0);
    let res = app.tabs[i].active_cmd.as_mut().unwrap().on_point(first);
    let _ = app.apply_cmd_result(res);
    let cursor = iced::Point::new(300.0, 200.0);
    app.tabs[i].scene.selection.borrow_mut().input.last_move_pos = Some(cursor);
    app.tabs[i].scene.selection.borrow_mut().gesture.preview_box = Some((
        iced::Point::new(10.0, 10.0),
        iced::Point::new(700.0, 500.0),
        true,
    ));

    app.pan_active_view(i, 120.0, -80.0, std::time::Instant::now());

    let (_, far, _) = app.tabs[i]
        .scene
        .selection
        .borrow()
        .gesture
        .preview_box
        .unwrap();
    assert!(
        (far.x - cursor.x).abs() < 0.5 && (far.y - cursor.y).abs() < 0.5,
        "far corner {far:?}, cursor {cursor:?}"
    );
}

#[test]
fn preselected_without_crossing_window_moves_rigidly() {
    let mut app = fresh();
    let i = app.active_tab;
    let line = document::EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(10.0, 0.0, 0.0),
    ));
    let handle = app.tabs[i].scene.session.document.add_entity(line).unwrap();
    app.tabs[i].scene.select_entities(&[handle]);
    app.tabs[i].last_crossing_window = None;

    let _ = app.dispatch_command("S");

    assert!(app.tabs[i].active_cmd.is_some());
    let cmd_prompt = app.tabs[i].active_cmd.as_ref().unwrap().prompt();
    assert_eq!(cmd_prompt, "STRETCH  Specify base point:");

    // Pick base point
    let res = app.tabs[i]
        .active_cmd
        .as_mut()
        .unwrap()
        .on_point(DVec3::new(0.0, 0.0, 0.0));
    let _ = app.apply_cmd_result(res);

    // Pick destination point
    let res = app.tabs[i]
        .active_cmd
        .as_mut()
        .unwrap()
        .on_point(DVec3::new(5.0, 3.0, 0.0));
    let _ = app.apply_cmd_result(res);

    // Check line: start moved to (5,3,0); end moved to (15,3,0)
    let ent = app.tabs[i].scene.session.document.get_entity(handle).unwrap();
    let document::EntityType::Line(l) = ent else {
        panic!("expected line");
    };
    assert_eq!(l.start, Vector3::new(5.0, 3.0, 0.0));
    assert_eq!(l.end, Vector3::new(15.0, 3.0, 0.0));
}

#[test]
fn stretch_without_preselection_starts_in_crossing_window_step() {
    let mut app = fresh();
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    let _ = app.dispatch_command("STRETCH");
    assert!(app.tabs[i].active_cmd.is_some());
    let cmd_prompt = app.tabs[i].active_cmd.as_ref().unwrap().prompt();
    assert_eq!(
        cmd_prompt,
        "STRETCH  Specify first corner of crossing window:"
    );
}
