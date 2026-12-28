//! ZOOM Previous and ZOOM Next through the commands and the wheel.

use document::types::Vector3;
use document::{EntityType, Handle};
use glam::DVec3;

use crate::app::{Message, OpenCADStudio};
use crate::ui::messages::ViewportMsg;

fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.tabs[0].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    app
}

fn run(app: &mut OpenCADStudio, command: &str) {
    let _ = app.dispatch_command(command);
}

fn wheel(app: &mut OpenCADStudio, notches: f32) {
    let _ = app.update(Message::Viewport(ViewportMsg::Scroll(
        iced::mouse::ScrollDelta::Lines { x: 0.0, y: notches },
    )));
}

fn window(app: &mut OpenCADStudio, min: f64, max: f64) {
    app.handle_zoom_to_window(DVec3::new(min, min, 0.0), DVec3::new(max, max, 0.0));
}

/// The target and the distance of the camera.
fn seen(app: &OpenCADStudio) -> (DVec3, f32) {
    let camera = app.tabs[0].scene.view_state.camera.borrow();
    (camera.target, camera.distance)
}

fn last_line(app: &OpenCADStudio) -> String {
    let text = app.command_line.history_plain_text();
    text.lines().last().unwrap_or_default().to_string()
}

#[test]
fn zoom_previous_walks_back_and_zoom_next_forward() {
    let mut app = app();
    let mut views = vec![seen(&app)];
    for (min, max) in [(0.0, 100.0), (10.0, 40.0), (20.0, 25.0)] {
        window(&mut app, min, max);
        views.push(seen(&app));
    }
    for want in views[..3].iter().rev() {
        let drawn = app.tabs[0].scene.epochs.camera_generation;
        run(&mut app, "ZOOM PREVIOUS");
        assert!(
            app.tabs[0].scene.epochs.camera_generation > drawn,
            "drawn again"
        );
        assert_eq!(seen(&app), *want);
    }
    run(&mut app, "ZP");
    assert!(
        last_line(&app).contains("ZOOM: no previous view."),
        "{}",
        last_line(&app)
    );
    assert_eq!(seen(&app), views[0]);
    for (command, want) in ["ZOOM NEXT", "ZOOM N", "ZN"].iter().zip(&views[1..]) {
        run(&mut app, command);
        assert_eq!(seen(&app), *want, "{command}");
        assert!(last_line(&app).contains("Zoom Next"), "{}", last_line(&app));
    }
    run(&mut app, "ZOOM NEXT");
    assert!(
        last_line(&app).contains("ZOOM: no next view."),
        "{}",
        last_line(&app)
    );
}

#[test]
fn the_zoom_prompt_offers_next() {
    let mut app = app();
    let first = seen(&app);
    window(&mut app, 0.0, 100.0);
    let second = seen(&app);
    for (option, want) in [
        ("P", first),
        ("N", second),
        ("PREVIOUS", first),
        ("next", second),
    ] {
        run(&mut app, "ZOOM");
        let _ = app.feed_active_cmd(option);
        assert_eq!(seen(&app), want, "{option}");
    }
}

#[test]
fn quick_wheel_steps_are_one_step_back() {
    let mut app = app();
    window(&mut app, 0.0, 100.0);
    let before = seen(&app);
    for _ in 0..5 {
        wheel(&mut app, 1.0);
    }
    assert_ne!(seen(&app).1, before.1);
    run(&mut app, "ZOOM PREVIOUS");
    assert_eq!(seen(&app), before);
}

#[test]
fn a_trackpad_orbit_and_a_pan_can_be_taken_back() {
    let mut app = app();
    window(&mut app, 0.0, 100.0);
    app.prefs.touchpad_pan = true;
    for shift in [true, false] {
        let before = app.tabs[0].scene.view_state.camera.borrow().clone();
        app.keys.shift_down = shift;
        for _ in 0..3 {
            let _ = app.update(Message::Viewport(ViewportMsg::Scroll(
                iced::mouse::ScrollDelta::Pixels { x: 30.0, y: 20.0 },
            )));
        }
        let moved = app.tabs[0].scene.view_state.camera.borrow().clone();
        assert!(!moved.same_view(&before), "shift {shift}");
        assert_eq!(moved.rotation != before.rotation, shift);
        run(&mut app, "ZOOM PREVIOUS");
        let back = app.tabs[0].scene.view_state.camera.borrow().clone();
        assert!(back.same_view(&before), "shift {shift}");
    }
}

#[test]
fn zoom_next_runs_inside_another_command() {
    let mut app = app();
    window(&mut app, 0.0, 100.0);
    let after = seen(&app);
    run(&mut app, "ZOOM PREVIOUS");
    run(&mut app, "LINE");
    for command in ["'ZN", "'ZP", "'ZOOM N"] {
        let _ = app.run_command_line(command);
        assert_eq!(
            app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
            Some("LINE"),
            "{command}"
        );
    }
    assert_eq!(seen(&app), after);
}

#[test]
fn a_step_back_keeps_the_depth_of_the_drawing_now() {
    let mut app = app();
    window(&mut app, 0.0, 100.0);
    let grown = (DVec3::splat(-500.0), DVec3::splat(500.0));
    app.tabs[0]
        .scene
        .view_state
        .camera
        .borrow_mut()
        .model_bounds = Some(grown);
    run(&mut app, "ZOOM PREVIOUS");
    let camera = app.tabs[0].scene.view_state.camera.borrow();
    assert_eq!(camera.model_bounds, Some(grown));
}

/// A layout with a viewport, and the viewport active.
fn in_viewport() -> (OpenCADStudio, Handle) {
    let mut app = app();
    let scene = &mut app.tabs[0].scene;
    scene.session.document.add_layout("Plan").unwrap();
    scene.set_current_layout("Plan".into());
    let mut viewport = document::entities::Viewport::new();
    viewport.id = 2;
    viewport.center = Vector3::new(150.0, 100.0, 0.0);
    viewport.width = 200.0;
    viewport.height = 100.0;
    viewport.view_height = 200.0;
    viewport.custom_scale = 0.5;
    viewport.view_direction = Vector3::UNIT_Z;
    viewport.turn_on();
    let handle = scene.add_entity(EntityType::Viewport(Box::new(viewport)));
    scene.session.active_viewport = Some(handle);
    scene.normalize_active_viewport_view();
    (app, handle)
}

fn viewport(app: &mut OpenCADStudio, handle: Handle) -> &mut document::entities::Viewport {
    match app.tabs[0].scene.session.document.get_entity_mut(handle) {
        Some(EntityType::Viewport(viewport)) => viewport,
        _ => panic!("missing viewport"),
    }
}

#[test]
fn a_viewport_and_its_sheet_step_back_on_their_own() {
    let (mut app, handle) = in_viewport();
    for command in ["ZOOM IN", "ZOOM IN"] {
        run(&mut app, command);
    }
    assert!((viewport(&mut app, handle).view_height - 200.0 / 2.25).abs() < 1e-3);
    app.tabs[0].scene.session.active_viewport = None;
    let sheet = seen(&app);
    run(&mut app, "ZOOM PREVIOUS");
    assert_eq!(
        seen(&app),
        sheet,
        "the sheet did not move, so it has no step back"
    );
    assert!((viewport(&mut app, handle).view_height - 200.0 / 2.25).abs() < 1e-3);

    app.tabs[0].scene.session.active_viewport = Some(handle);
    for (command, height) in [
        ("ZOOM PREVIOUS", 200.0 / 1.5),
        ("ZOOM PREVIOUS", 200.0),
        ("ZOOM NEXT", 200.0 / 1.5),
    ] {
        run(&mut app, command);
        let viewport = viewport(&mut app, handle);
        assert!(
            (viewport.view_height - height).abs() < 1e-3,
            "{command} {}",
            viewport.view_height
        );
        assert!((viewport.custom_scale - 100.0 / height).abs() < 1e-5);
    }
    assert_eq!(seen(&app), sheet);
}

#[test]
fn in_a_locked_viewport_the_sheet_steps_back() {
    let (mut app, handle) = in_viewport();
    viewport(&mut app, handle).status.locked = true;
    let sheet = seen(&app);
    wheel(&mut app, 3.0);
    assert_ne!(seen(&app).1, sheet.1, "the wheel zooms the sheet");
    run(&mut app, "ZOOM PREVIOUS");
    assert_eq!(seen(&app), sheet);
    assert_eq!(viewport(&mut app, handle).view_height, 200.0);
}

#[test]
fn a_layout_keeps_its_list_while_another_one_is_shown() {
    let (mut app, _) = in_viewport();
    app.tabs[0].scene.session.active_viewport = None;
    let sheet = seen(&app);
    window(&mut app, 0.0, 50.0);
    app.tabs[0].scene.set_current_layout("Model".into());
    let model = seen(&app);
    run(&mut app, "ZOOM PREVIOUS");
    assert_eq!(app.tabs[0].scene.session.current_layout, "Model");
    assert_eq!(seen(&app), model);
    app.tabs[0].scene.set_current_layout("Plan".into());
    app.tabs[0].scene.rename_layout("Plan", "Sheet 1");
    app.tabs[0].scene.session.current_layout = "Sheet 1".into();
    run(&mut app, "ZOOM PREVIOUS");
    assert_eq!(seen(&app), sheet);
}

#[test]
fn a_tile_of_model_space_keeps_its_own_list() {
    let mut app = app();
    let first = seen(&app);
    window(&mut app, 0.0, 100.0);
    let scene = &mut app.tabs[0].scene;
    scene.view_state.active_model_tile.set(1);
    assert!(!scene.restore_previous_view());
    scene.view_state.active_model_tile.set(0);
    assert!(scene.restore_previous_view());
    assert_eq!(seen(&app), first);
}

#[test]
fn a_deleted_layout_leaves_no_list_to_a_new_one_of_its_name() {
    let (mut app, _) = in_viewport();
    app.tabs[0].scene.session.active_viewport = None;
    window(&mut app, 0.0, 50.0);
    let scene = &mut app.tabs[0].scene;
    scene.set_current_layout("Model".into());
    assert!(scene.delete_layout("Plan"));
    scene.session.document.add_layout("Plan").unwrap();
    scene.set_current_layout("Plan".into());
    assert!(!scene.restore_previous_view());
}
