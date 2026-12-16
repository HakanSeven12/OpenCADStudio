use super::grip_mtp_tests::{click, hot_line_end, line_end};
use super::*;
use crate::app::OpenCADStudio;
use crate::snap::SnapType;
use glam::DVec3;

/// Adds a line between two points to the drawing of the active tab.
fn add_line(app: &mut OpenCADStudio, (x0, y0): (f64, f64), (x1, y1): (f64, f64)) {
    let i = app.active_tab;
    let line = document::entities::Line::from_coords(x0, y0, 0.0, x1, y1, 0.0);
    app.tabs[i]
        .scene
        .add_entity(document::EntityType::Line(line));
}

/// Only the asked-for Perpendicular snaps, as after typing `PER`.
fn ask_for_perpendicular(app: &mut OpenCADStudio) {
    app.snapper.snap_enabled = false;
    app.snapper.set_override(SnapType::Perpendicular);
}

#[test]
fn a_stretched_line_end_snaps_perpendicular_from_its_fixed_end() {
    let (mut app, handle) = hot_line_end();
    let i = app.active_tab;
    // A 45° line through (50,-100) and (150,0). The foot of the
    // perpendicular from the fixed end (0,0) is (75,-75); from the grip's
    // own start (100,0) it would be (125,-25).
    add_line(&mut app, (50.0, -100.0), (150.0, 0.0));
    ask_for_perpendicular(&mut app);
    click(&mut app, DVec3::new(77.0, -73.0, 0.0));
    assert!(app.tabs[i].active_grip.is_none(), "the grip was placed");
    let end = line_end(&app, handle);
    assert!(end.distance(DVec3::new(75.0, -75.0, 0.0)) < 1e-6, "{end:?}");
    // The edited line itself is perpendicular to the other one.
    assert!(end.dot(DVec3::new(1.0, 1.0, 0.0)).abs() < 1e-6, "{end:?}");
}

/// The end grip of (0,0)-(100,0) is hot, its fixed end at the origin. Line A
/// runs up x = 60 from y = 40; its perpendicular foot from the origin,
/// (60,0), lies on its extension, far below the cursor. Line B passes just
/// beside the cursor with its own foot, (64,48), right next to it.
fn hot_end_between_two_targets() -> (OpenCADStudio, Handle) {
    let (mut app, handle) = hot_line_end();
    add_line(&mut app, (60.0, 40.0), (60.0, 100.0));
    add_line(&mut app, (52.0, 64.0), (76.0, 32.0));
    (app, handle)
}

#[test]
fn a_requested_perpendicular_answers_for_the_line_under_the_cursor() {
    let (mut app, handle) = hot_end_between_two_targets();
    let i = app.active_tab;
    ask_for_perpendicular(&mut app);
    // On line A, though B's foot lies nearer the cursor.
    click(&mut app, DVec3::new(60.5, 50.0, 0.0));
    assert!(app.tabs[i].active_grip.is_none(), "the grip was placed");
    let end = line_end(&app, handle);
    assert!(end.distance(DVec3::new(60.0, 0.0, 0.0)) < 1e-6, "{end:?}");
}

#[test]
fn a_requested_perpendicular_on_an_extension_draws_its_guide() {
    let (mut app, _) = hot_end_between_two_targets();
    let i = app.active_tab;
    ask_for_perpendicular(&mut app);
    let bounds = iced::Rectangle::with_size(iced::Size::new(800.0, 600.0));
    let p = app.tabs[i]
        .scene
        .view_state
        .camera
        .borrow()
        .project(DVec3::new(60.5, 50.0, 0.0), bounds)
        .unwrap();
    let _ = app.on_viewport_move(Point::new(p.x, p.y));
    let hit = app.tabs[i].snap_result.expect("a snap");
    assert_eq!(hit.snap_type, SnapType::Perpendicular);
    assert!(hit.world.distance(DVec3::new(60.0, 0.0, 0.0)) < 1e-6);
    assert!(hit.extension_base.is_some(), "the extension from (60,40) is drawn");
}

#[test]
fn a_running_perpendicular_osnap_keeps_the_foot_near_the_cursor() {
    let (mut app, handle) = hot_end_between_two_targets();
    // Running osnap, nothing asked for: the foot must fall in the aperture.
    app.snapper.snap_enabled = true;
    app.snapper.enabled = std::iter::once(SnapType::Perpendicular).collect();
    click(&mut app, DVec3::new(60.5, 50.0, 0.0));
    let end = line_end(&app, handle);
    assert!(end.distance(DVec3::new(64.0, 48.0, 0.0)) < 1e-6, "{end:?}");
}

#[test]
fn a_requested_perpendicular_on_a_circle_takes_the_foot_on_the_cursor_side() {
    let (mut app, handle) = hot_line_end();
    let i = app.active_tab;
    // Feet from the fixed end (0,0): (120,0) on the near side, (180,0) on the
    // far side. The cursor sits on the rim up and left, nearer (120,0) but
    // well outside the aperture of either.
    let circle = document::entities::Circle::from_center_radius(
        document::types::Vector3::new(150.0, 0.0, 0.0),
        30.0,
    );
    app.tabs[i]
        .scene
        .add_entity(document::EntityType::Circle(circle));
    ask_for_perpendicular(&mut app);
    click(&mut app, DVec3::new(150.0 - 21.2132, 21.2132, 0.0));
    let end = line_end(&app, handle);
    assert!(end.distance(DVec3::new(120.0, 0.0, 0.0)) < 1e-6, "{end:?}");
}
