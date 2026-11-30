use super::*;

use super::*;
use crate::app::settings::{NavAction, NavButtons, NavigationStyle};
use crate::ui::messages::ViewportMsg;

fn app(style: NavigationStyle) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    app.prefs.navigation_style = style;
    let _ = app.update(Message::Viewport(ViewportMsg::Move(Point::new(400.0, 300.0))));
    app
}

fn rotation(app: &OpenCADStudio) -> glam::Quat {
    app.tabs[app.active_tab].scene.view_state.camera.borrow().rotation
}

#[test]
fn the_cad_default_still_pans_and_orbits_with_shift() {
    let middle = NavButtons {
        middle: true,
        ..Default::default()
    };
    let cad = NavigationStyle::Cad;
    assert_eq!(
        cad.action(middle, false, false, false, true),
        Some(NavAction::Pan)
    );
    assert_eq!(
        cad.action(middle, true, false, false, true),
        Some(NavAction::Orbit)
    );
    let left = NavButtons {
        left: true,
        ..Default::default()
    };
    assert_eq!(cad.action(left, false, false, false, false), None);
}

#[test]
fn a_gesture_left_drag_orbits_and_a_left_click_stays_a_click() {
    let mut app = app(NavigationStyle::Gesture);
    let before = rotation(&app);
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
    let _ = app.update(Message::Viewport(ViewportMsg::Move(Point::new(440.0, 300.0))));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
    assert_ne!(rotation(&app), before);
    {
        let sel = app.tabs[app.active_tab].scene.selection.borrow();
        assert!(!sel.input.middle_down && !sel.input.left_down);
        assert!(sel.gesture.box_anchor.is_none());
    }
    let turned = rotation(&app);
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
    assert!(app.nav_input.nav_pending.is_some());
    let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
    assert!(app.nav_input.nav_pending.is_none() && app.nav_input.nav_held == NavButtons::default());
    assert_eq!(rotation(&app), turned);
}

#[test]
fn a_catia_right_click_during_a_middle_drag_zooms() {
    let mut app = app(NavigationStyle::Catia);
    let i = app.active_tab;
    let _ = app.update(Message::Viewport(ViewportMsg::MiddlePress));
    let _ = app.update(Message::Viewport(ViewportMsg::RightPress));
    let _ = app.update(Message::Viewport(ViewportMsg::RightRelease));
    assert_eq!(app.nav_drag_action(i), NavAction::Zoom);
    let distance = app.tabs[i].scene.view_state.camera.borrow().distance;
    let _ = app.update(Message::Viewport(ViewportMsg::Move(Point::new(400.0, 260.0))));
    assert_ne!(app.tabs[i].scene.view_state.camera.borrow().distance, distance);
    let _ = app.update(Message::Viewport(ViewportMsg::MiddleRelease));
    assert!(!app.nav_input.nav_zoom_latched);
    assert!(!app.tabs[i].scene.selection.borrow().input.middle_down);
}
