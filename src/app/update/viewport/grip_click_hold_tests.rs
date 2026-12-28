//! A click on a grip beside its centre moves neither the crosshairs nor the
//! object: the grip holds the pointer until it leaves.

use super::grip_mtp_tests::line_end;
use super::*;
use crate::app::OpenCADStudio;
use glam::DVec3;

/// A selected line (0,0)-(100,0) whose end grip was clicked `dx`, `dy` pixels
/// beside its centre, and where that centre is on the screen.
fn clicked_beside_the_end_grip(dx: f32, dy: f32) -> (OpenCADStudio, Handle, Point) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.snapper.snap_enabled = false;
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    let line = document::entities::Line::from_coords(0.0, 0.0, 0.0, 100.0, 0.0, 0.0);
    let handle = app.tabs[i]
        .scene
        .add_entity(document::EntityType::Line(line));
    let _ = app.run_command_line("ZOOM W -50,-150 350,150");
    app.tabs[i].scene.session.selection_set.selected.insert(handle);
    app.refresh_selected_grips();
    let bounds = iced::Rectangle::with_size(iced::Size::new(800.0, 600.0));
    let at = app.tabs[i]
        .scene
        .view_state
        .camera
        .borrow()
        .project(DVec3::new(100.0, 0.0, 0.0), bounds)
        .unwrap();
    let at = Point::new(at.x, at.y);
    click_at(&mut app, Point::new(at.x + dx, at.y + dy));
    assert!(app.tabs[i].active_grip.is_some(), "the end grip is hot");
    (app, handle, at)
}

fn click_at(app: &mut OpenCADStudio, p: Point) {
    let i = app.active_tab;
    let _ = app.on_viewport_move(p);
    app.tabs[i].scene.selection.borrow_mut().input.last_move_pos = Some(p);
    let _ = app.on_viewport_left_press();
    let _ = app.on_viewport_left_release();
}

#[test]
fn a_click_beside_the_grip_centre_moves_nothing() {
    let (mut app, handle, at) = clicked_beside_the_end_grip(3.0, -5.0);
    let i = app.active_tab;
    let end = DVec3::new(100.0, 0.0, 0.0);
    // The same pointer position again, and a small tremble on the grip.
    for (dx, dy) in [(3.0, -5.0), (4.0, -4.0)] {
        let _ = app.on_viewport_move(Point::new(at.x + dx, at.y + dy));
        assert!(app.grip_edit.grip_held, "the crosshairs stay on the grip");
        assert_eq!(line_end(&app, handle), end);
        assert_eq!(app.tabs[i].last_cursor_world, end);
    }
}

#[test]
fn a_pointer_that_left_the_grip_can_place_it_close_by() {
    let (mut app, handle, at) = clicked_beside_the_end_grip(3.0, -5.0);
    let i = app.active_tab;
    let _ = app.on_viewport_move(Point::new(at.x + 60.0, at.y));
    assert!(!app.grip_edit.grip_held, "the pointer left the grip");
    assert!(line_end(&app, handle).x > 110.0, "the end follows the pointer");
    click_at(&mut app, Point::new(at.x + 4.0, at.y));
    assert!(app.tabs[i].active_grip.is_none(), "the grip was placed");
    let end = line_end(&app, handle);
    assert!(end.x > 100.5 && end.x < 105.0, "{end:?}");
}

#[test]
fn a_cancelled_grip_no_longer_holds_the_pointer() {
    let (mut app, ..) = clicked_beside_the_end_grip(3.0, -5.0);
    app.cancel_active_grip_edit();
    assert!(!app.grip_edit.grip_held);
}

/// #6139: the grip's own start is a point to snap to once the pointer left it.
#[test]
fn a_grip_brought_back_snaps_to_where_it_was() {
    let (mut app, handle, at) = clicked_beside_the_end_grip(3.0, -5.0);
    let i = app.active_tab;
    app.snapper.snap_enabled = true;
    app.snapper.enabled = std::iter::once(crate::snap::SnapType::Endpoint).collect();
    let end = DVec3::new(100.0, 0.0, 0.0);
    // Just past the hold it follows the pointer: the start does not pull yet.
    let hold = crate::scene::pick::grip::GRIP_THRESHOLD_PX;
    if app.snapper.osnap_radius_px > hold + 1.0 {
        let _ = app.on_viewport_move(Point::new(at.x + hold + 0.5, at.y));
        assert!(line_end(&app, handle).distance(end) > 1.0);
    }
    for _ in 0..2 {
        let _ = app.on_viewport_move(Point::new(at.x + 60.0, at.y));
    }
    let _ = app.on_viewport_move(Point::new(at.x + 4.0, at.y + 3.0));
    let hit = app.tabs[i].snap_result.expect("the marker shows on the start");
    assert!(hit.world.distance(end) < 1e-9);
    assert_eq!(line_end(&app, handle), end);
    // A click there ends the edit, with nothing to undo.
    let undo = app.tabs[i].history.undo_stack.len();
    click_at(&mut app, Point::new(at.x + 4.0, at.y + 3.0));
    assert!(app.tabs[i].active_grip.is_none(), "the grip was placed");
    assert_eq!(line_end(&app, handle), end);
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo);
}
