//! Which pane of a split model view the pointer works in, and what a change
//! of pane costs.

use crate::app::{Message, OpenCADStudio};
use crate::ui::messages::PaneMsg;
use document::entities::{Line, ViewportRenderMode};
use document::types::Vector3;
use document::EntityType;
use iced::widget::pane_grid::{Axis, Configuration};
use iced::Point;

/// Two panes side by side on an 800 x 600 canvas: a 2D wireframe on the left,
/// a shaded view on the right. The pointer is in the left one.
fn split_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    scene.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(100.0, 100.0, 10.0),
    )));
    scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    scene.set_model_panes(Configuration::Split {
        axis: Axis::Vertical,
        ratio: 0.5,
        a: Box::new(Configuration::Pane(0)),
        b: Box::new(Configuration::Pane(1)),
    });
    scene.sync_tiles_from_panes(800.0, 600.0);
    app.focus_model_pane(1);
    let _ = app.on_set_render_mode(ViewportRenderMode::GouraudShadedWithEdges);
    app.focus_model_pane(0);
    assert_eq!(app.tabs[i].render_mode, ViewportRenderMode::Wireframe2D);
    pane(&mut app, PaneMsg::Move(0, Point::new(200.0, 300.0)));
    app
}

fn pane(app: &mut OpenCADStudio, msg: PaneMsg) {
    let _ = app.update(Message::Pane(msg));
}

fn active(app: &OpenCADStudio) -> usize {
    app.tabs[app.active_tab].scene.view_state.active_model_tile.get()
}

/// Where the camera of pane `idx` looks.
fn target(app: &OpenCADStudio, idx: usize) -> glam::DVec3 {
    let view = &app.tabs[app.active_tab].scene.view_state;
    if view.active_model_tile.get() == idx {
        view.camera.borrow().target
    } else {
        view.model_tiles.borrow()[idx].camera.target
    }
}

/// One move of the pointer as both panes report it during a drag that began
/// in the left pane: that pane, past its edge, and the one under the pointer.
fn drag_move(app: &mut OpenCADStudio, x: f32) {
    let origin = app.pane_canvas_point(1, Point::ORIGIN);
    pane(app, PaneMsg::Move(0, Point::new(x, 300.0)));
    pane(app, PaneMsg::Move(1, Point::new(x - origin.x, 300.0)));
}

#[test]
fn a_pane_with_another_style_does_not_rebuild_the_drawing() {
    let mut app = split_app();
    let i = app.active_tab;
    let epoch = app.tabs[i].scene.epochs.geometry_epoch;

    pane(&mut app, PaneMsg::Move(1, Point::new(100.0, 300.0)));
    assert_eq!(active(&app), 1);
    assert_eq!(app.tabs[i].render_mode, ViewportRenderMode::GouraudShadedWithEdges);
    pane(&mut app, PaneMsg::Move(0, Point::new(200.0, 300.0)));
    assert_eq!(active(&app), 0);
    assert_eq!(app.tabs[i].render_mode, ViewportRenderMode::Wireframe2D);

    assert_eq!(app.tabs[i].scene.epochs.geometry_epoch, epoch);
}

#[test]
fn a_pan_stays_with_the_pane_it_began_in() {
    let mut app = split_app();
    let (left, right) = (target(&app, 0), target(&app, 1));

    pane(&mut app, PaneMsg::MiddlePress(0));
    pane(&mut app, PaneMsg::Move(0, Point::new(380.0, 300.0)));
    let at_the_edge = target(&app, 0);
    for x in [450.0, 500.0, 560.0] {
        drag_move(&mut app, x);
        assert_eq!(active(&app), 0);
    }
    // The pointer went twice as far, and so did the view.
    let whole = (target(&app, 0) - left).length();
    let inside = (at_the_edge - left).length();
    assert!((whole - inside * 2.0).abs() < 1e-3 * whole, "{inside} then {whole}");

    // The release comes from both panes too, in either order.
    pane(&mut app, PaneMsg::MiddleRelease(1));
    pane(&mut app, PaneMsg::MiddleRelease(0));
    assert_eq!(target(&app, 1), right);
    pane(&mut app, PaneMsg::Move(1, Point::new(160.0, 300.0)));
    assert_eq!(active(&app), 1);
    assert_eq!(target(&app, 1), right);
}

/// Presses the left button at `from` in the left pane and drags into the right
/// one.
fn drag_left_button(app: &mut OpenCADStudio, from: Point) {
    pane(app, PaneMsg::PressAt(0, from));
    for x in [300.0, 450.0, 560.0] {
        drag_move(app, x);
        assert_eq!(active(app), 0);
    }
}

#[test]
fn a_selection_window_stays_with_the_pane_it_began_in() {
    let mut app = split_app();
    drag_left_button(&mut app, Point::new(330.0, 120.0));
    let button_down = |app: &OpenCADStudio| {
        app.tabs[app.active_tab].scene.selection.borrow().input.left_down
    };
    assert!(button_down(&app));
    // The pane under the pointer may be the first to report the release.
    pane(&mut app, PaneMsg::Release(1));
    assert_eq!(active(&app), 0);
    assert!(!button_down(&app));
    pane(&mut app, PaneMsg::Move(1, Point::new(160.0, 300.0)));
    assert_eq!(active(&app), 1);
}

/// The drag of the UCS icon is no selection gesture: the press that starts it
/// does not count as a button held for one.
#[test]
fn a_drag_of_the_ucs_icon_stays_with_the_pane_it_began_in() {
    let mut app = split_app();
    let i = app.active_tab;
    let icon = {
        let scene = &app.tabs[i].scene;
        let tile = scene.active_model_tile_bounds(800.0, 600.0);
        let bounds = iced::Rectangle { x: 0.0, y: 0.0, ..tile };
        let origin = scene.view_state.camera.borrow().project(glam::DVec3::ZERO, bounds);
        let origin = origin.expect("the origin in view");
        Point::new(origin.x, origin.y)
    };
    // A click shows the grips of the icon, the next press takes one.
    pane(&mut app, PaneMsg::PressAt(0, icon));
    pane(&mut app, PaneMsg::Release(0));
    drag_left_button(&mut app, icon);
    assert!(app.ucs_icon_ui.ucs_grip_drag.is_some());
    pane(&mut app, PaneMsg::Release(0));
    assert!(app.ucs_icon_ui.ucs_grip_drag.is_none());
    pane(&mut app, PaneMsg::Release(1));
    assert_eq!(active(&app), 1);
}
