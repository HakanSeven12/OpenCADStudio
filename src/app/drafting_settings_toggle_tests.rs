//! A click on a drafting toggle of the status bar while the Drafting Settings
//! dialog is open changes the setting and shows in the dialog, and OK does not
//! set the old state back.

use super::*;
use crate::app::ModalKind;
use crate::ui::window::drafting_settings::DraftingSettingsTab;
use crate::ui::window::shortcuts::ShortcutMsg;
use crate::ui::window::drafting_settings::DraftingMsg;
use crate::ui::messages::ViewportMsg;
use crate::ui::messages::StatusBarMsg;

/// The dialog open as the app opens it: a tool window, with the keyboard.
fn app_with_open_dialog() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.snapper.grid_snap_on = false;
    app.panels_shown.show_grid = false;
    let _ = app.update_root(Message::Drafting(DraftingMsg::OpenDraftingSettings(
        DraftingSettingsTab::SnapAndGrid,
    )));
    assert!(app.tool_open(ModalKind::DraftingSettings));
    assert_eq!(app.windows.keyboard_tool, Some(ModalKind::DraftingSettings));
    app
}

fn in_dialog(app: &mut OpenCADStudio, msg: Message) {
    let _ = app.update_root(Message::ToolWindow(
        ModalKind::DraftingSettings,
        Box::new(msg),
    ));
}

fn checkboxes(app: &OpenCADStudio) -> (bool, bool) {
    let state = app.drafting_settings.drafting_settings_state.as_ref().expect("the dialog");
    (state.grid_on, state.snap_on)
}

#[test]
fn a_snap_click_while_the_dialog_has_the_keyboard_shows_in_it() {
    let mut app = app_with_open_dialog();
    let _ = app.update_root(Message::StatusBar(StatusBarMsg::ToggleGridSnap));
    assert!(app.snapper.grid_snap(), "the click turns the snap on");
    assert_eq!(checkboxes(&app), (false, true), "the checkbox follows");
    assert!(
        !app.drafting_settings_dirty(),
        "nothing to confirm on close"
    );

    in_dialog(&mut app, Message::Drafting(DraftingMsg::SettingsOk));
    assert!(!app.tool_open(ModalKind::DraftingSettings));
    assert!(app.snapper.grid_snap(), "OK keeps the snap on");
}

#[test]
fn a_grid_click_while_the_dialog_has_the_keyboard_shows_in_it() {
    let mut app = app_with_open_dialog();
    let _ = app.update_root(Message::StatusBar(StatusBarMsg::ToggleGrid));
    assert!(app.panels_shown.show_grid, "the click turns the grid on");
    assert_eq!(checkboxes(&app), (true, false));

    in_dialog(&mut app, Message::Drafting(DraftingMsg::SettingsOk));
    assert!(app.panels_shown.show_grid, "OK keeps the grid on");
}

#[test]
fn a_snap_click_keeps_a_change_made_in_the_dialog() {
    let mut app = app_with_open_dialog();
    in_dialog(&mut app, Message::Drafting(DraftingMsg::SettingsToggleGrid));
    let _ = app.update_root(Message::StatusBar(StatusBarMsg::ToggleGridSnap));
    assert_eq!(checkboxes(&app), (true, true));
    assert!(
        app.drafting_settings_dirty(),
        "the grid change is still to apply"
    );

    in_dialog(&mut app, Message::Drafting(DraftingMsg::SettingsOk));
    assert!(app.panels_shown.show_grid && app.snapper.grid_snap());
}

#[test]
fn f9_while_the_dialog_has_the_keyboard_does_not_toggle_the_snap() {
    let mut app = app_with_open_dialog();
    let task = app.update_root(Message::Shortcut(ShortcutMsg::Pressed("F9".into())));
    app.drive_headless_task(task).unwrap();
    assert!(!app.snapper.grid_snap(), "the key stays with the dialog");
    assert!(app.tool_open(ModalKind::DraftingSettings));

    // With the keyboard back on the drawing, F9 toggles the snap.
    let _ = app.update_root(Message::Viewport(ViewportMsg::LeftPress));
    let task = app.update_root(Message::Shortcut(ShortcutMsg::Pressed("F9".into())));
    app.drive_headless_task(task).unwrap();
    assert!(app.snapper.grid_snap());
}

/// Each toggle that is not the grid or the snap: its message and its key.
const OTHER_TOGGLES: [(StatusBarMsg, &str); 6] = [
    (StatusBarMsg::ToggleSnapEnabled, "F3"),
    (StatusBarMsg::ToggleSnap3dEnabled, "F4"),
    (StatusBarMsg::ToggleOrtho, "F8"),
    (StatusBarMsg::TogglePolar, "F10"),
    (StatusBarMsg::ToggleOTrack, "F11"),
    (StatusBarMsg::ToggleDynInput, "F12"),
];

/// The settings of `OTHER_TOGGLES`, in that order.
fn settings(app: &OpenCADStudio) -> [bool; 6] {
    [
        app.snapper.snap_enabled,
        app.snapper.snap3d_enabled,
        app.drafting_settings.ortho_mode,
        app.prefs.polar,
        app.snapper.otrack_enabled,
        app.prefs.dyn_input,
    ]
}

/// The dialog's checkboxes for `OTHER_TOGGLES`, in that order.
fn other_checkboxes(app: &OpenCADStudio) -> [bool; 6] {
    let state = app
        .drafting_settings
        .drafting_settings_state
        .as_ref()
        .expect("the dialog");
    [
        state.osnap_on,
        state.osnap3d_on,
        state.ortho_on,
        state.polar_on,
        state.otrack_on,
        state.dyn_input_on,
    ]
}

/// The dialog open with all of `OTHER_TOGGLES` off.
fn app_with_toggles_off() -> OpenCADStudio {
    let mut app = app_with_open_dialog();
    in_dialog(&mut app, Message::Drafting(DraftingMsg::SettingsOk));
    app.snapper.snap_enabled = false;
    app.snapper.snap3d_enabled = false;
    app.drafting_settings.ortho_mode = false;
    app.prefs.polar = false;
    app.snapper.otrack_enabled = false;
    app.set_dyn_input(false);
    reopen(&mut app);
    app
}

fn reopen(app: &mut OpenCADStudio) {
    let _ = app.update_root(Message::Drafting(DraftingMsg::OpenDraftingSettings(
        DraftingSettingsTab::SnapAndGrid,
    )));
    assert_eq!(app.windows.keyboard_tool, Some(ModalKind::DraftingSettings));
}

fn only(index: usize) -> [bool; 6] {
    std::array::from_fn(|i| i == index)
}

#[test]
fn a_click_on_each_other_toggle_shows_in_the_dialog_and_ok_keeps_it() {
    for (index, (toggle, key)) in OTHER_TOGGLES.into_iter().enumerate() {
        let mut app = app_with_toggles_off();
        let _ = app.update_root(Message::StatusBar(toggle.clone()));
        assert_eq!(settings(&app), only(index), "{key}: the click turns it on");
        assert_eq!(
            other_checkboxes(&app),
            only(index),
            "{key}: the checkbox follows"
        );
        assert!(
            !app.drafting_settings_dirty(),
            "{key}: nothing to confirm on close"
        );
        in_dialog(&mut app, Message::Drafting(DraftingMsg::SettingsOk));
        assert_eq!(settings(&app), only(index), "{key}: OK keeps it on");

        reopen(&mut app);
        let _ = app.update_root(Message::StatusBar(toggle));
        assert_eq!(
            other_checkboxes(&app),
            [false; 6],
            "{key}: the checkbox clears"
        );
        in_dialog(&mut app, Message::Drafting(DraftingMsg::SettingsOk));
        assert_eq!(settings(&app), [false; 6], "{key}: OK keeps it off");
    }
}

#[test]
fn the_key_of_each_other_toggle_stays_with_the_dialog() {
    for (index, (_, key)) in OTHER_TOGGLES.into_iter().enumerate() {
        let mut app = app_with_toggles_off();
        let task = app.update_root(Message::Shortcut(ShortcutMsg::Pressed(key.into())));
        app.drive_headless_task(task).unwrap();
        assert_eq!(
            settings(&app),
            [false; 6],
            "{key}: the key stays with the dialog"
        );

        // With the keyboard back on the drawing, the key toggles, and shows.
        let _ = app.update_root(Message::Viewport(ViewportMsg::LeftPress));
        let task = app.update_root(Message::Shortcut(ShortcutMsg::Pressed(key.into())));
        app.drive_headless_task(task).unwrap();
        assert_eq!(settings(&app), only(index), "{key}");
        assert_eq!(
            other_checkboxes(&app),
            only(index),
            "{key}: the checkbox follows"
        );
    }
}

#[test]
fn ortho_and_polar_clear_each_other_in_the_dialog() {
    let (ortho, polar) = (2, 3);
    let mut app = app_with_toggles_off();
    let _ = app.update_root(Message::StatusBar(StatusBarMsg::TogglePolar));
    let _ = app.update_root(Message::StatusBar(StatusBarMsg::ToggleOrtho));
    assert_eq!(other_checkboxes(&app), only(ortho));
    let _ = app.update_root(Message::StatusBar(StatusBarMsg::TogglePolar));
    assert_eq!(other_checkboxes(&app), only(polar));
    in_dialog(&mut app, Message::Drafting(DraftingMsg::SettingsOk));
    assert_eq!(settings(&app), only(polar));
}

#[test]
fn ortho_or_polar_off_keeps_the_other_as_ticked_in_the_dialog() {
    let (ortho, polar) = (2, 3);
    for (toggle, tick, ticked) in [
        (
            StatusBarMsg::ToggleOrtho,
            DraftingMsg::SettingsTogglePolar,
            polar,
        ),
        (
            StatusBarMsg::TogglePolar,
            DraftingMsg::SettingsToggleOrtho,
            ortho,
        ),
    ] {
        let mut app = app_with_toggles_off();
        let _ = app.update_root(Message::StatusBar(toggle.clone()));
        assert_ne!(settings(&app), [false; 6], "the click turns it on");
        in_dialog(&mut app, Message::Drafting(tick));
        let _ = app.update_root(Message::StatusBar(toggle));
        assert_eq!(other_checkboxes(&app), only(ticked));
        assert!(app.drafting_settings_dirty(), "the tick is still to apply");
    }
}

#[test]
fn a_polar_angle_from_the_status_bar_shows_in_the_dialog() {
    let mut app = app_with_toggles_off();
    let _ = app.update_root(Message::StatusBar(StatusBarMsg::ToggleOrtho));
    let _ = app.update_root(Message::StatusBar(StatusBarMsg::SetPolarAngle(22.5)));
    assert_eq!(other_checkboxes(&app), only(3), "Polar on, Ortho off");
    assert!(!app.drafting_settings_dirty());
    in_dialog(&mut app, Message::Drafting(DraftingMsg::SettingsOk));
    assert_eq!(settings(&app), only(3));
    assert_eq!(app.prefs.polar_increment_deg, 22.5, "OK keeps the angle");
}

/// DYNMODE 0 has no input type to turn on, so the toggle turns on both. The
/// dialog must show them: with neither ticked, OK turns Dynamic Input off.
#[test]
fn dynamic_input_from_dynmode_0_stays_on_after_ok() {
    let mut app = app_with_toggles_off();
    in_dialog(&mut app, Message::Drafting(DraftingMsg::SettingsOk));
    app.prefs.dyn_mode = 0;
    reopen(&mut app);
    let _ = app.update_root(Message::StatusBar(StatusBarMsg::ToggleDynInput));
    assert!(!app.drafting_settings_dirty());
    in_dialog(&mut app, Message::Drafting(DraftingMsg::SettingsOk));
    assert!(app.prefs.dyn_input);
    assert_eq!(app.prefs.dyn_mode, 3);
}

#[test]
fn a_dynamic_input_click_keeps_the_input_types_ticked_in_the_dialog() {
    let mut app = app_with_toggles_off();
    let mut prefs = app
        .drafting_settings
        .drafting_settings_state
        .as_ref()
        .unwrap()
        .dyn_prefs;
    prefs.pointer = false;
    prefs.dimension = true;
    in_dialog(
        &mut app,
        Message::Drafting(DraftingMsg::SettingsDynPrefs(prefs)),
    );
    let _ = app.update_root(Message::StatusBar(StatusBarMsg::ToggleDynInput));
    in_dialog(&mut app, Message::Drafting(DraftingMsg::SettingsOk));
    assert!(app.prefs.dyn_input);
    assert_eq!(app.prefs.dyn_mode, 2, "dimension input only, as ticked");
}
