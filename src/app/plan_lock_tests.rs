//! The 2D lock of the model view (PLANLOCK).

use super::*;
use crate::app::settings::{NavAction, NavButtons};
use crate::input::spacemouse::NavigationMode;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::{PaneMsg, SpaceMouseMsg, ViewCubeMsg};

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

fn rotates(app: &OpenCADStudio) -> bool {
    app.sync_spacemouse();
    app.space_mouse
        .spacemouse
        .test_view()
        .expect("the driver can describe the view")
        .rotate
}

#[test]
fn the_spacemouse_does_not_rotate_while_locked() {
    let mut app = fresh_app();
    app.prefs.spacemouse.mode = NavigationMode::ThreeD;
    assert!(rotates(&app));
    type_line(&mut app, "PLANLOCK 1");
    assert!(!rotates(&app));
}

fn pick(app: &mut OpenCADStudio, mode: NavigationMode) {
    let _ = app.update(Message::SpaceMouse(SpaceMouseMsg::Mode(mode)));
}

/// The mode the menu marks, and the status bar text.
fn shown(app: &OpenCADStudio) -> (NavigationMode, String) {
    (app.spacemouse_mode(), app.spacemouse_label())
}

#[test]
fn the_spacemouse_menu_and_the_status_bar_show_what_the_device_does() {
    use NavigationMode::{ThreeD, TwoD};
    let mut app = fresh_app();
    assert_eq!(shown(&app), (ThreeD, "3D".into()));
    type_line(&mut app, "PLANLOCK 1");
    assert_eq!(shown(&app), (TwoD, "2D (locked)".into()));
    // "Allow once" frees the device until the view is in plan again.
    type_line(&mut app, "VIEW SWISO");
    type_line(&mut app, "");
    assert_eq!(shown(&app), (ThreeD, "3D".into()));
    // The mode from before the lock comes back with the unlock.
    type_line(&mut app, "PLANLOCK 1");
    type_line(&mut app, "PLANLOCK 0");
    assert_eq!(shown(&app), (ThreeD, "3D".into()));
    let i = app.active_tab;
    app.tabs[i].scene.session.current_layout = "Layout1".into();
    assert_eq!(shown(&app), (TwoD, "2D (paper)".into()));
    pick(&mut app, TwoD);
    assert_eq!(shown(&app), (TwoD, "2D".into()));
}

/// Model space only: a viewport's view belongs to the sheet.
#[test]
fn inside_a_viewport_the_lock_does_nothing() {
    let mut app = fresh_app();
    type_line(&mut app, "PLANLOCK 1");
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let viewport = document::EntityType::Viewport(Box::default());
    let viewport = scene.add_entity(viewport);
    scene.session.current_layout = "Layout1".into();
    scene.session.active_viewport = Some(viewport);
    app.nav_input.nav_held = NavButtons {
        middle: true,
        ..Default::default()
    };
    app.keys.shift_down = true;
    assert_eq!(app.nav_drag_action(i), NavAction::Orbit);
    assert_eq!(shown(&app), (NavigationMode::ThreeD, "3D".into()));
    pick(&mut app, NavigationMode::ThreeD);
    assert!(locked(&app), "3D already works here");
    app.tabs[i].scene.session.active_viewport = None;
    app.tabs[i].scene.session.current_layout = "Model".into();
    assert_eq!(shown(&app), (NavigationMode::TwoD, "2D (locked)".into()));
}

#[test]
fn the_lock_changes_only_the_drawing_where_it_is_set() {
    let mut app = fresh_app();
    let first = app.active_tab;
    type_line(&mut app, "VIEW SWISO");
    let mut other = OpenCADStudio::new_for_test().tabs.remove(0);
    other.is_start = false;
    app.tabs.push(other);
    let second = app.tabs.len() - 1;
    app.active_tab = second;
    type_line(&mut app, "PLANLOCK 1");
    assert!(app.plan_lock_on(second) && !app.plan_lock_on(first));
    assert!(
        !app.model_view_on_plane(first),
        "the other view stays tilted"
    );
    app.active_tab = first;
    type_line(&mut app, "PLANLOCK 0");
    assert!(app.plan_lock_on(second));
    assert!(!on_plane(&app) && !prompt_open(&app));
}

#[test]
fn the_option_is_the_start_state_of_drawings_opened_later() {
    use crate::ui::window::options::OptionsMsg;
    let mut app = fresh_app();
    type_line(&mut app, "PLANLOCK 0");
    let first = app.active_tab;
    let _ = app.update(Message::Options(OptionsMsg::PlanLockChanged(true)));
    assert!(!locked(&app), "an open drawing keeps its state");
    let mut other = OpenCADStudio::new_for_test().tabs.remove(0);
    other.is_start = false;
    app.tabs.push(other);
    app.active_tab = app.tabs.len() - 1;
    // The message that opens a drawing ends with the lock's check.
    app.enforce_plan_lock();
    assert!(locked(&app));
    // Its own state from here on, also when the option changes again.
    let _ = app.update(Message::Options(OptionsMsg::PlanLockChanged(false)));
    assert!(locked(&app) && !app.plan_lock_on(first));
    type_line(&mut app, "PLANLOCK 0");
    assert!(!app.prefs.plan_lock);
}

#[test]
fn a_lock_set_from_a_sheet_does_not_stop_an_orbit_in_its_viewport() {
    let mut app = fresh_app();
    let i = app.active_tab;
    app.tabs[i].scene.session.current_layout = "Layout1".into();
    app.tabs[i].orbit_mode = true;
    app.set_plan_lock(true);
    assert!(app.tabs[i].orbit_mode);
    app.tabs[i].scene.session.current_layout = "Model".into();
    app.set_plan_lock(true);
    assert!(!app.tabs[i].orbit_mode);
}

/// A file opens in the tab of an untouched blank drawing.
#[test]
fn a_drawing_loaded_into_a_used_tab_starts_with_its_own_lock() {
    let mut app = fresh_app();
    type_line(&mut app, "PLANLOCK 1");
    assert!(locked(&app));
    app.automation_op(r#"{"op":"new"}"#);
    assert!(!locked(&app), "the option is off");
    type_line(&mut app, "PLANLOCK 0");
    app.prefs.plan_lock = true;
    app.automation_op(r#"{"op":"new"}"#);
    assert!(locked(&app), "the option is on");
}

#[test]
fn the_start_page_has_no_lock() {
    let mut app = fresh_app();
    app.prefs.plan_lock = true;
    let i = app.active_tab;
    app.tabs[i].plan_lock = Default::default();
    app.tabs[i].is_start = true;
    assert!(!locked(&app));
    assert_eq!(shown(&app), (NavigationMode::ThreeD, "3D".into()));
}

#[test]
fn a_2d_mode_picked_under_the_lock_stays_after_it() {
    let mut app = fresh_app();
    type_line(&mut app, "PLANLOCK 1");
    pick(&mut app, NavigationMode::TwoD);
    assert!(locked(&app), "2D leaves the lock alone");
    type_line(&mut app, "PLANLOCK 0");
    assert_eq!(shown(&app), (NavigationMode::TwoD, "2D".into()));
}

#[test]
fn picking_3d_turns_the_lock_off_and_says_so() {
    let said = |app: &OpenCADStudio| {
        app.command_line
            .history
            .iter()
            .filter(|line| line.text.contains("2D lock turned off"))
            .count()
    };
    let mut app = fresh_app();
    type_line(&mut app, "PLANLOCK 1");
    pick(&mut app, NavigationMode::ThreeD);
    assert!(!locked(&app));
    assert_eq!(shown(&app), (NavigationMode::ThreeD, "3D".into()));
    assert_eq!(said(&app), 1);
    pick(&mut app, NavigationMode::ThreeD);
    assert_eq!(said(&app), 1, "nothing to turn off");
    // A new lock keeps the choice for when it is released again.
    type_line(&mut app, "PLANLOCK 1");
    assert_eq!(shown(&app), (NavigationMode::TwoD, "2D (locked)".into()));
    type_line(&mut app, "PLANLOCK 0");
    assert_eq!(shown(&app), (NavigationMode::ThreeD, "3D".into()));
}

#[test]
fn the_older_mode_commands_pick_the_mode_and_the_zoom() {
    use NavigationMode::{ThreeD, TwoD};
    let mut app = fresh_app();
    for (command, mode, zoom) in [
        ("SPACEMOUSEPAN", TwoD, false),
        ("SPACEMOUSE3D", ThreeD, false),
        ("SPACEMOUSEPANZOOM", TwoD, true),
        ("SPACEMOUSEAUTO", ThreeD, true),
    ] {
        type_line(&mut app, command);
        let prefs = app.prefs.spacemouse;
        assert_eq!((prefs.mode, prefs.zoom), (mode, zoom), "{command}");
    }
}

#[test]
fn the_zoom_switch_acts_only_while_the_device_is_in_2d() {
    let zooms = |app: &OpenCADStudio| {
        app.sync_spacemouse();
        app.space_mouse.spacemouse.test_view().unwrap().zoom
    };
    let mut app = fresh_app();
    let _ = app.update(Message::SpaceMouse(SpaceMouseMsg::Zoom(false)));
    assert!(zooms(&app), "3D always zooms");
    type_line(&mut app, "PLANLOCK 1");
    assert!(!zooms(&app));
    let _ = app.update(Message::SpaceMouse(SpaceMouseMsg::Zoom(true)));
    assert!(zooms(&app));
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

/// Two model views side by side; the first one is active.
fn split_app() -> OpenCADStudio {
    let mut app = fresh_app();
    split(&mut app);
    app
}

fn split(app: &mut OpenCADStudio) {
    let scene = &mut app.tabs[app.active_tab].scene;
    scene.split_active_pane(false);
    scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    scene.sync_tiles_from_panes(800.0, 600.0);
    assert_eq!(scene.view_state.model_tiles.borrow().len(), 2);
    assert_eq!(scene.view_state.active_model_tile.get(), 0);
}

/// The cursor enters a view, which makes it the active one.
fn move_into(app: &mut OpenCADStudio, pane: usize) {
    let position = iced::Point::new(40.0, 40.0);
    let _ = app.update(Message::Pane(PaneMsg::Move(pane, position)));
    let scene = &app.tabs[app.active_tab].scene;
    assert_eq!(scene.view_state.active_model_tile.get(), pane);
}

#[test]
fn a_lock_in_one_view_of_a_split_leaves_the_other_view_tilted() {
    let mut app = split_app();
    move_into(&mut app, 1);
    type_line(&mut app, "VIEW SWISO");
    move_into(&mut app, 0);
    type_line(&mut app, "PLANLOCK 1");
    assert!(locked(&app) && !rotates(&app));
    move_into(&mut app, 1);
    assert!(!prompt_open(&app), "moving the cursor does not ask");
    assert!(!locked(&app) && !on_plane(&app) && rotates(&app));
    move_into(&mut app, 0);
    assert!(locked(&app) && on_plane(&app));
}

#[test]
fn a_new_view_starts_with_the_lock_of_the_view_it_came_from() {
    let mut app = fresh_app();
    type_line(&mut app, "PLANLOCK 1");
    split(&mut app);
    move_into(&mut app, 1);
    assert!(locked(&app));
    type_line(&mut app, "PLANLOCK 0");
    type_line(&mut app, "VIEW SWISO");
    assert!(!prompt_open(&app) && !on_plane(&app));
    move_into(&mut app, 0);
    assert!(locked(&app) && on_plane(&app), "its lock is its own");
}

#[test]
fn a_viewport_arrangement_keeps_the_lock_in_each_view() {
    use iced::widget::pane_grid::{Axis, Configuration};
    let mut app = fresh_app();
    type_line(&mut app, "PLANLOCK 1");
    let i = app.active_tab;
    app.tabs[i].scene.set_model_panes(Configuration::Split {
        axis: Axis::Vertical,
        ratio: 0.5,
        a: Box::new(Configuration::Pane(0)),
        b: Box::new(Configuration::Pane(1)),
    });
    assert!(locked(&app));
    move_into(&mut app, 1);
    assert!(locked(&app));
}

#[test]
fn allow_once_is_for_the_view_that_asked() {
    let mut app = fresh_app();
    type_line(&mut app, "PLANLOCK 1");
    split(&mut app);
    type_line(&mut app, "VIEW SWISO");
    assert!(prompt_open(&app));
    // The cursor leaves the view before the answer.
    move_into(&mut app, 1);
    type_line(&mut app, "");
    assert!(
        on_plane(&app) && !rotates(&app),
        "the other view is untouched"
    );
    type_line(&mut app, "VIEW SEISO");
    assert!(prompt_open(&app), "it asks for itself");
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    move_into(&mut app, 0);
    assert!(!on_plane(&app) && !prompt_open(&app) && rotates(&app));
    assert!(locked(&app));
}

#[test]
fn unlock_is_for_the_view_that_asked() {
    let mut app = fresh_app();
    type_line(&mut app, "PLANLOCK 1");
    split(&mut app);
    type_line(&mut app, "VIEW SWISO");
    move_into(&mut app, 1);
    type_line(&mut app, "U");
    assert!(locked(&app) && on_plane(&app));
    move_into(&mut app, 0);
    assert!(!locked(&app) && !on_plane(&app));
}

#[test]
fn the_locks_of_a_split_survive_a_visit_to_a_layout() {
    let mut app = split_app();
    type_line(&mut app, "PLANLOCK 1");
    move_into(&mut app, 1);
    type_line(&mut app, "VIEW SWISO");
    let _ = app.on_layout_switch("Layout1".into());
    let _ = app.on_layout_switch("Model".into());
    // The active view comes back as the first one.
    let scene = &app.tabs[app.active_tab].scene;
    assert_eq!(scene.view_state.active_model_tile.get(), 0);
    assert!(!locked(&app) && !on_plane(&app) && !prompt_open(&app));
    move_into(&mut app, 1);
    assert!(locked(&app) && on_plane(&app));
}

#[test]
fn closing_a_view_leaves_the_lock_of_the_other_one() {
    let mut app = split_app();
    move_into(&mut app, 1);
    type_line(&mut app, "PLANLOCK 1");
    move_into(&mut app, 0);
    type_line(&mut app, "VIEW SWISO");
    app.tabs[app.active_tab].scene.close_active_pane();
    assert!(locked(&app) && on_plane(&app));
}

#[test]
fn the_option_locks_every_view_of_a_drawing_that_opens() {
    let mut app = fresh_app();
    app.prefs.plan_lock = true;
    app.automation_op(r#"{"op":"new"}"#);
    let scene = &mut app.tabs[app.active_tab].scene;
    scene.split_active_pane(false);
    for tile in scene.view_state.model_tiles.borrow_mut().iter_mut() {
        tile.plan_lock = Default::default();
    }
    app.enforce_plan_lock();
    app.prefs.plan_lock = false;
    assert!(locked(&app));
    move_into(&mut app, 1);
    assert!(locked(&app));
}
