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
