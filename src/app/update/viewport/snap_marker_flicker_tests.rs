//! A marker only the settled pass finds (Apparent Intersection here) stays
//! while the cursor trembles a pixel, instead of blinking off on each move.

use super::*;
use crate::app::OpenCADStudio;
use crate::snap::SnapType;
use crate::ui::messages::ViewportMsg;
use glam::DVec3;
use std::time::Duration;

const W: f32 = 1600.0;
const H: f32 = 900.0;

/// Two lines crossing in plan at the origin, one of them 5 units up: they
/// meet only apparently. LINE waits for its next point with Intersection and
/// Apparent Intersection on.
fn apparent_crossing() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    for (a, b) in [
        (DVec3::new(-50.0, 0.0, 0.0), DVec3::new(50.0, 0.0, 0.0)),
        (DVec3::new(0.0, -50.0, 5.0), DVec3::new(0.0, 50.0, 5.0)),
    ] {
        let line = document::entities::Line::from_coords(a.x, a.y, a.z, b.x, b.y, b.z);
        app.tabs[i].scene.add_entity(document::EntityType::Line(line));
    }
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (W, H);
    let _ = app.run_command_line("ZOOM C 0,0 100");
    app.tabs[i].scene.sync_tiles_from_panes(W, H);
    app.snapper.snap_enabled = true;
    app.snapper.enabled = [SnapType::Intersection, SnapType::ApparentIntersection]
        .into_iter()
        .collect();
    let _ = app.run_command_line("LINE");
    let _ = app.feed_active_cmd("-30,30");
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

/// Moves the cursor to `at` with the live pass due, and returns the marker.
fn move_to(app: &mut OpenCADStudio, at: Point) -> Option<SnapType> {
    app.pointer_pulses.move_pass_due = None;
    if let Some(dwell) = app.snap_ui.snap_dwell.as_mut() {
        dwell.last_preview_snap_at = Instant::now() - Duration::from_secs(1);
    }
    let _ = app.update(Message::Viewport(ViewportMsg::Move(at)));
    app.tabs[app.active_tab].snap_result.map(|s| s.snap_type)
}

/// Lets the cursor rest, so the settled pass runs, and returns the marker.
fn rest(app: &mut OpenCADStudio) -> Option<SnapType> {
    let long_ago = Instant::now() - Duration::from_secs(1);
    if let Some(dwell) = app.snap_ui.snap_dwell.as_mut() {
        dwell.last_move_at = long_ago;
        dwell.full_snap_due = long_ago;
    }
    let _ = app.on_snap_dwell_tick();
    app.tabs[app.active_tab].snap_result.map(|s| s.snap_type)
}

#[test]
fn an_apparent_intersection_does_not_blink_while_the_cursor_trembles() {
    let mut app = apparent_crossing();
    let at = screen(&app, DVec3::ZERO);
    let _ = move_to(&mut app, Point::new(at.x + 80.0, at.y + 50.0));
    let _ = move_to(&mut app, at);
    assert_eq!(rest(&mut app), Some(SnapType::ApparentIntersection));
    // A pixel back and forth, as a still hand does: it stays on.
    for dx in [1.0, 0.0, 1.0, 2.0] {
        let marker = move_to(&mut app, Point::new(at.x + dx, at.y));
        assert_eq!(marker, Some(SnapType::ApparentIntersection), "after a {dx}px move");
    }
    // Leaving the aperture takes it away.
    let marker = move_to(&mut app, Point::new(at.x + 60.0, at.y + 60.0));
    assert_ne!(marker, Some(SnapType::ApparentIntersection));
}

/// A line (0,0)-(100,0), LINE waiting for its next point, with Endpoint,
/// Midpoint, Center and Intersection on, as a user had them.
fn hovered_line() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let line = document::entities::Line::from_coords(0.0, 0.0, 0.0, 100.0, 0.0, 0.0);
    app.tabs[i].scene.add_entity(document::EntityType::Line(line));
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (W, H);
    let _ = app.run_command_line("ZOOM C 50,0 100");
    app.tabs[i].scene.sync_tiles_from_panes(W, H);
    app.snapper.snap_enabled = true;
    app.snapper.enabled = [
        SnapType::Endpoint,
        SnapType::Midpoint,
        SnapType::Center,
        SnapType::Intersection,
    ]
    .into_iter()
    .collect();
    let _ = app.run_command_line("LINE");
    let _ = app.feed_active_cmd("30,40");
    app
}

#[test]
fn the_hovered_objects_offer_does_not_blink_while_the_cursor_trembles() {
    let mut app = hovered_line();
    // On the line, well away from its points: it offers its midpoint (#1914).
    let at = screen(&app, DVec3::new(30.0, 0.0, 0.0));
    let _ = move_to(&mut app, Point::new(at.x, at.y + 80.0));
    let _ = move_to(&mut app, at);
    assert_eq!(rest(&mut app), Some(SnapType::Midpoint));
    for dx in [1.0, 0.0, 1.0, 2.0] {
        let marker = move_to(&mut app, Point::new(at.x + dx, at.y));
        assert_eq!(marker, Some(SnapType::Midpoint), "after a {dx}px move");
    }
    // Off the line, the offer goes.
    let marker = move_to(&mut app, Point::new(at.x, at.y + 60.0));
    assert_eq!(marker, None);
}

/// In open space beside a line no far point of it is offered: a click there
/// went to the midpoint instead of where the cursor was.
#[test]
fn only_an_object_under_the_cursor_offers_a_point_outside_the_aperture() {
    for (beside, offered) in [(6.0, Some(SnapType::Midpoint)), (20.0, None)] {
        let mut app = hovered_line();
        let at = screen(&app, DVec3::new(30.0, 0.0, 0.0));
        let _ = move_to(&mut app, Point::new(at.x, at.y + 80.0));
        let _ = move_to(&mut app, Point::new(at.x, at.y + beside));
        assert_eq!(rest(&mut app), offered, "{beside} px beside the line");
        let marker = move_to(&mut app, Point::new(at.x + 1.0, at.y + beside));
        assert_eq!(marker, offered, "{beside} px beside the line, after a move");
    }
}

/// Tab still steps to the far point of a line in the aperture, and that point
/// does not blink off while the cursor trembles.
#[test]
fn a_far_point_tab_stepped_to_does_not_blink_while_the_cursor_trembles() {
    use crate::ui::command_line::CommandLineMsg;
    let mut app = hovered_line();
    let end = screen(&app, DVec3::ZERO);
    let _ = move_to(&mut app, Point::new(end.x, end.y + 80.0));
    let at = Point::new(end.x + 2.0, end.y + 20.0);
    let _ = move_to(&mut app, at);
    assert_eq!(rest(&mut app), Some(SnapType::Endpoint));
    let _ = app.update(Message::CommandLine(CommandLineMsg::DynTabNext));
    let shown = app.tabs[app.active_tab].snap_result.map(|s| s.snap_type);
    assert_eq!(shown, Some(SnapType::Midpoint), "Tab");
    for dx in [1.0, 0.0, 2.0] {
        let marker = move_to(&mut app, Point::new(at.x + dx, at.y));
        assert_eq!(marker, Some(SnapType::Midpoint), "after a {dx}px move");
    }
}

/// A line (0,0)-(100,0) and LINE at its first point, with `modes` on.
fn first_point_with(modes: &[SnapType]) -> OpenCADStudio {
    let mut app = hovered_line();
    app.tabs[app.active_tab].active_cmd = None;
    app.point_input.last_point = None;
    app.snapper.enabled = modes.iter().copied().collect();
    let _ = app.run_command_line("LINE");
    app
}

/// With PER and TAN running, LINE's first point is the one clicked: they
/// have nothing to measure from yet (#6408).
#[test]
fn running_perpendicular_and_tangent_leave_the_first_point_alone() {
    let mut app = first_point_with(&[SnapType::Perpendicular, SnapType::Tangent]);
    let at = screen(&app, DVec3::new(30.0, 0.0, 0.0));
    let _ = move_to(&mut app, Point::new(at.x, at.y + 80.0));
    assert_eq!(move_to(&mut app, at), None);
    assert_eq!(rest(&mut app), None);
}

/// A deferred PER asked for at LINE's first point goes along with the cursor,
/// whatever modes run, as at rest (#5498).
#[test]
fn a_deferred_perpendicular_does_not_blink_while_the_cursor_moves() {
    for modes in [&[SnapType::Perpendicular][..], &[SnapType::Nearest, SnapType::Endpoint, SnapType::Intersection]] {
        let mut app = first_point_with(modes);
        app.snapper.set_override(SnapType::Perpendicular);
        let at = screen(&app, DVec3::new(30.0, 0.0, 0.0));
        let _ = move_to(&mut app, Point::new(at.x, at.y + 80.0));
        let _ = move_to(&mut app, at);
        assert_eq!(rest(&mut app), Some(SnapType::Perpendicular), "{modes:?}");
        for dx in [1.0, 0.0, 5.0, 12.0] {
            let marker = move_to(&mut app, Point::new(at.x + dx, at.y));
            assert_eq!(marker, Some(SnapType::Perpendicular), "after {dx}px, {modes:?}");
            let shown = app.tabs[app.active_tab].snap_result.unwrap();
            assert!(shown.deferred.is_some());
            assert!((shown.screen.x - (at.x + dx)).abs() < 1.0, "it is under the cursor");
        }
        let marker = move_to(&mut app, Point::new(at.x, at.y + 60.0));
        assert_eq!(marker, None, "{modes:?}");
    }
}

/// With PER alone on, its foot from the last point stays in the aperture too.
#[test]
fn a_perpendicular_foot_does_not_blink_with_perpendicular_alone_on() {
    let mut app = hovered_line();
    app.snapper.enabled = std::iter::once(SnapType::Perpendicular).collect();
    let at = screen(&app, DVec3::new(30.0, 0.0, 0.0));
    let _ = move_to(&mut app, Point::new(at.x, at.y + 80.0));
    let _ = move_to(&mut app, at);
    assert_eq!(rest(&mut app), Some(SnapType::Perpendicular));
    for dx in [1.0, 0.0, 2.0] {
        let marker = move_to(&mut app, Point::new(at.x + dx, at.y));
        assert_eq!(marker, Some(SnapType::Perpendicular), "after a {dx}px move");
    }
    let marker = move_to(&mut app, Point::new(at.x, at.y + 60.0));
    assert_eq!(marker, None);
}
