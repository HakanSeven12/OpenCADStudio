//! "Point cloud node": a point pick takes a point that the view draws, with
//! its own height.

use super::las_attach_tests::{attach, flight, E, N};
use super::test_support::new_app;
use super::*;
use crate::scene::model::point_cloud;
use crate::snap::SnapType;
use crate::ui::messages::ViewportMsg;
use document::entities::ViewportRenderMode;
use glam::DVec3;
use iced::{Point, Rectangle, Size};

const SIZE: Size = Size::new(1600.0, 900.0);

/// Draws the view once in `mode`: the snap is among what a view draws.
fn draw(app: &OpenCADStudio, mode: ViewportRenderMode) {
    let scene = &app.tabs[app.active_tab].scene;
    let _ = scene.build_offscreen_primitive(Rectangle::with_size(SIZE), mode, None, false);
}

/// The marker with the cursor a few pixels beside `at`.
fn hover(app: &mut OpenCADStudio, at: DVec3) -> Option<crate::snap::SnapResult> {
    let i = app.active_tab;
    let p = app.tabs[i].scene.view_state.camera.borrow().project(at, Rectangle::with_size(SIZE)).unwrap();
    app.snap_ui.snap_dwell = None;
    app.pointer_pulses.move_pass_due = None;
    let _ = app.update(Message::Viewport(ViewportMsg::Move(Point::new(p.x + 1.0, p.y - 1.0))));
    app.tabs[i].snap_result
}

#[test]
fn a_pick_takes_the_topmost_drawn_point_of_a_cloud() {
    let _held = point_cloud::test_held_lock();
    let mut app = new_app();
    let path = flight().write("cloud-snap.las");
    attach(&mut app, "-POINTCLOUDATTACH", &path);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (SIZE.width, SIZE.height);
    let _ = app.run_command_line(&format!("ZOOM W {},{} {},{}", E + 10.0, N + 10.0, E + 20.0, N + 20.0));
    app.snapper.snap_enabled = true;
    app.snapper.enabled.clear();
    let _ = app.run_command_line("LINE");
    draw(&app, ViewportRenderMode::FlatShaded);

    // A tree of 62 m stands over ground of 54 m.
    let top = DVec3::new(E + 15.0, N + 15.0, 62.0);
    assert!(hover(&mut app, top).is_none(), "off until it is asked for");
    app.snapper.enabled3d.insert(SnapType::CloudNode);
    let hit = hover(&mut app, top).expect("a point of the cloud");
    assert_eq!(hit.snap_type, SnapType::CloudNode);
    assert!(hit.world.distance(top) < 1e-3, "{} instead of {top}", hit.world);

    // Of the ground's class alone it is the ground under the tree, and there is
    // no point of class 9.
    app.snapper.cloud_classes = vec![2];
    let ground = hover(&mut app, top).expect("the ground").world;
    assert!((ground.z - 54.0).abs() < 1e-3, "{ground}");
    app.snapper.cloud_classes = vec![9];
    assert!(hover(&mut app, top).is_none());
    app.snapper.cloud_classes.clear();

    // What a slice of the view cuts away is not found: here all above 60 m.
    let tile = app.tabs[i].scene.view_state.active_model_tile.get();
    let slice = |planes| crate::scene::cloud_look::CloudLook { planes, ..Default::default() };
    assert!(app.tabs[i].scene.set_cloud_look_of(tile, slice(vec![[0.0, 0.0, -1.0, 60.0]])));
    let ground = hover(&mut app, top).expect("the ground").world;
    assert!((ground.z - 54.0).abs() < 1e-3, "{ground}");
    assert!(app.tabs[i].scene.set_cloud_look_of(tile, slice(Vec::new())));

    // 2D Wireframe draws no points, so there are none to find.
    draw(&app, ViewportRenderMode::Wireframe2D);
    assert!(hover(&mut app, top).is_none());
    point_cloud::release(&path);
    let _ = std::fs::remove_file(path);
}
