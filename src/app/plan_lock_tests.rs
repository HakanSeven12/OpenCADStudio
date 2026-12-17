//! The 2D lock of the model view (PLANLOCK).

use super::*;
use crate::app::settings::{NavAction, NavButtons};
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::ViewCubeMsg;

fn fresh_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.tabs[app.active_tab]
        .scene
        .selection
        .borrow_mut()
        .view
        .vp_size = (800., 600.);
    app.space_mouse.spacemouse_focused = true;
    app.space_mouse.spacemouse.test_connect();
    app
}

/// A line typed at the command line and ended with Enter. A space already
/// ends a word as Enter does, so a line with a space has gone in once it is
/// typed; Enter then would be one more answer.
fn type_line(app: &mut OpenCADStudio, text: &str) {
    let _ = app.update(Message::CommandInput(text.to_string()));
    if text.is_empty() || !app.command_line.input.is_empty() {
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    }
}

fn on_plane(app: &OpenCADStudio) -> bool {
    app.model_view_on_plane(app.active_tab)
}

fn locked(app: &OpenCADStudio) -> bool {
    app.plan_lock_on(app.active_tab)
}

fn prompt_open(app: &OpenCADStudio) -> bool {
    app.tabs[app.active_tab].active_cmd.is_some()
}

#[test]
fn turning_the_lock_on_puts_a_tilted_view_on_the_plane() {
    let mut app = fresh_app();
    type_line(&mut app, "VIEW SWISO");
    assert!(!on_plane(&app));
    type_line(&mut app, "PLANLOCK 1");
    assert!(locked(&app));
    assert!(on_plane(&app));
    assert!(!prompt_open(&app), "turning the lock on does not ask");
}

#[test]
fn a_view_command_that_tilts_the_view_asks_and_esc_keeps_the_plan_view() {
    let mut app = fresh_app();
    type_line(&mut app, "PLANLOCK 1");
    type_line(&mut app, "VIEW SWISO");
    assert!(
        on_plane(&app),
        "the view stays on the plane while the prompt is open"
    );
    assert!(prompt_open(&app));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert!(on_plane(&app));
    assert!(locked(&app));
}

#[test]
fn allow_once_applies_the_tilt_until_the_view_is_back_on_the_plane() {
    let mut app = fresh_app();
    type_line(&mut app, "PLANLOCK 1");
    type_line(&mut app, "VIEW SWISO");
    type_line(&mut app, "");
    assert!(!on_plane(&app), "Enter takes the default, Allow once");
    assert!(locked(&app), "the lock stays on");
    type_line(&mut app, "VIEW SEISO");
    assert!(
        !on_plane(&app) && !prompt_open(&app),
        "3D stays allowed off the plane"
    );
    type_line(&mut app, "PLAN");
    type_line(&mut app, "");
    assert!(on_plane(&app));
    type_line(&mut app, "VIEW SWISO");
    assert!(
        on_plane(&app) && prompt_open(&app),
        "back on the plane, the lock asks again"
    );
}

#[test]
fn unlock_turns_the_lock_off_and_applies_the_tilt() {
    let mut app = fresh_app();
    type_line(&mut app, "PLANLOCK 1");
    type_line(&mut app, "VIEW SWISO");
    type_line(&mut app, "U");
    assert!(!locked(&app));
    assert!(!on_plane(&app));
}

#[test]
fn orbit_asks_before_it_starts() {
    let mut app = fresh_app();
    type_line(&mut app, "PLANLOCK 1");
    type_line(&mut app, "3DORBIT");
    let i = app.active_tab;
    assert!(prompt_open(&app) && !app.tabs[i].orbit_mode);
    type_line(&mut app, "");
    assert!(app.tabs[i].orbit_mode, "Allow once starts the orbit");
    assert!(locked(&app));
}

#[test]
fn an_orbit_gesture_pans_while_locked() {
    let mut app = fresh_app();
    let i = app.active_tab;
    app.nav_input.nav_held = NavButtons {
        middle: true,
        ..Default::default()
    };
    app.keys.shift_down = true;
    assert_eq!(app.nav_drag_action(i), NavAction::Orbit);
    type_line(&mut app, "PLANLOCK 1");
    app.keys.shift_down = true;
    assert_eq!(app.nav_drag_action(i), NavAction::Pan);
}

#[test]
fn the_spacemouse_does_not_rotate_while_locked() {
    let mut app = fresh_app();
    app.prefs.spacemouse.mode = crate::input::spacemouse::NavigationMode::Full3D;
    let rotates = |app: &OpenCADStudio| {
        app.sync_spacemouse();
        app.space_mouse
            .spacemouse
            .test_view()
            .expect("the driver can describe the view")
            .rotate
    };
    assert!(rotates(&app));
    type_line(&mut app, "PLANLOCK 1");
    assert!(!rotates(&app));
}

#[test]
fn a_cancelled_orbit_does_not_start_with_a_later_answer() {
    let mut app = fresh_app();
    type_line(&mut app, "PLANLOCK 1");
    type_line(&mut app, "3DORBIT");
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    type_line(&mut app, "VIEW SWISO");
    type_line(&mut app, "");
    assert!(!app.tabs[app.active_tab].orbit_mode);
}

#[test]
fn a_tilted_ucs_does_not_make_the_world_plan_view_ask() {
    let mut app = fresh_app();
    type_line(&mut app, "PLANLOCK 1");
    type_line(&mut app, "UCS X 90");
    type_line(&mut app, "ZOOM 2X");
    assert!(!prompt_open(&app), "a zoom in the plan view does not ask");
}

#[test]
fn esc_puts_back_the_view_as_it_was() {
    let mut app = fresh_app();
    type_line(&mut app, "PLANLOCK 1");
    type_line(&mut app, "ZOOM 2X");
    // A roll stays on the plane; PLAN alone would undo it.
    let _ = app.update(Message::ViewCube(ViewCubeMsg::Roll(true)));
    let i = app.active_tab;
    let before = app.tabs[i].scene.view_state.camera.borrow().clone();
    type_line(&mut app, "VIEW SWISO");
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    let after = app.tabs[i].scene.view_state.camera.borrow().clone();
    assert_eq!(after.target, before.target);
    assert_eq!(after.distance, before.distance);
    assert!(
        after.rotation.angle_between(before.rotation) < 1e-6,
        "the roll is kept"
    );
}
