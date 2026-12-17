//! A line drawn to end on another one (a T junction) snaps as an
//! Intersection at every zoom, both while the cursor moves and once it rests.

use super::*;
use crate::app::OpenCADStudio;
use crate::snap::SnapType;
use crate::ui::messages::ViewportMsg;
use glam::DVec3;
use std::time::Duration;

const W: f32 = 1600.0;
const H: f32 = 900.0;

/// The stem's start, which lies on the bar. From a user's drawing, where the
/// arithmetic put it at -5.5e-16 along the stem: just off it.
const STEM_END: DVec3 = DVec3::new(157.54754873438347, 132.08415947461552, 0.0);

/// The T junction seen `height` units tall around the stem's end, LINE waiting
/// for its next point, and only Intersection on.
fn t_junction(height: f64) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    for (a, b) in [
        (STEM_END, DVec3::new(172.74547468328393, 200.61662721025945, 0.0)),
        (
            DVec3::new(214.81979311756214, 119.38332791517972, 0.0),
            DVec3::new(53.475566542064456, 155.16341418371616, 0.0),
        ),
    ] {
        let line = document::entities::Line::from_coords(a.x, a.y, 0.0, b.x, b.y, 0.0);
        app.tabs[i].scene.add_entity(document::EntityType::Line(line));
    }
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (W, H);
    let _ = app.run_command_line(&format!("ZOOM C {},{} {height}", STEM_END.x, STEM_END.y));
    app.tabs[i].scene.sync_tiles_from_panes(W, H);
    app.snapper.snap_enabled = true;
    app.snapper.enabled = [SnapType::Intersection].into_iter().collect();
    let _ = app.run_command_line("LINE");
    let _ = app.feed_active_cmd("127.5,229.9");
    app
}

fn screen(app: &OpenCADStudio, point: DVec3) -> Point {
    let p = app.tabs[app.active_tab]
        .scene
        .view_state
        .camera
        .borrow()
        .project(point, iced::Rectangle::with_size(iced::Size::new(W, H)))
        .unwrap();
    Point::new(p.x, p.y)
}

/// The snap shown while the cursor moves onto `point`, then once it rests.
fn moving_then_resting(app: &mut OpenCADStudio, point: DVec3) -> [Option<(SnapType, DVec3)>; 2] {
    let i = app.active_tab;
    let long_ago = Instant::now() - Duration::from_secs(1);
    let at = screen(app, point);
    // Arrive from elsewhere, so the cursor is moving when it gets there.
    let _ = app.update(Message::Viewport(ViewportMsg::Move(Point::new(at.x + 80.0, at.y + 50.0))));
    app.pointer_pulses.move_pass_due = None;
    if let Some(dwell) = app.snap_ui.snap_dwell.as_mut() {
        dwell.last_preview_snap_at = long_ago;
    }
    let _ = app.update(Message::Viewport(ViewportMsg::Move(at)));
    let moving = app.tabs[i].snap_result.map(|s| (s.snap_type, s.world));
    if let Some(dwell) = app.snap_ui.snap_dwell.as_mut() {
        dwell.last_move_at = long_ago;
        dwell.full_snap_due = long_ago;
    }
    let _ = app.on_snap_dwell_tick();
    let resting = app.tabs[i].snap_result.map(|s| (s.snap_type, s.world));
    [moving, resting]
}

#[test]
fn a_line_ending_on_another_snaps_as_an_intersection_at_every_zoom() {
    // Before the fix neither pass found it at any of these view heights.
    for height in [6.0, 12.0, 30.0, 47.0, 140.0, 220.0] {
        let mut app = t_junction(height);
        let passes = moving_then_resting(&mut app, STEM_END);
        for (pass, hit) in ["moving", "resting"].into_iter().zip(passes) {
            let (kind, world) = hit.unwrap_or_else(|| panic!("no snap {pass} at height {height}"));
            assert_eq!(kind, SnapType::Intersection, "{pass} at height {height}");
            assert!(world.distance(STEM_END) < 1e-6, "{pass} at height {height}: {world:?}");
        }
    }
}
