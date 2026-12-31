use crate::app::{GripPendingValue, Message, OpenCADStudio};
use crate::scene::model::object::GripMenuAction;
use crate::scene::pick::grip::GripEdit;
use document::Handle;
use iced::time::Instant;

fn fresh() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app
}

/// Arm a held box drag.
fn arm_marquee(app: &mut OpenCADStudio) {
    let i = app.active_tab;
    let mut sel = app.tabs[i].scene.selection.borrow_mut();
    sel.input.left_down = true;
    sel.input.left_press_pos = Some(iced::Point::new(10.0, 10.0));
    sel.input.left_press_time = Some(Instant::now());
    sel.input.left_dragging = true;
    sel.gesture.box_anchor = Some(iced::Point::new(10.0, 10.0));
    sel.gesture.box_anchor_world = Some(glam::DVec3::new(1.0, 2.0, 0.0));
    sel.gesture.box_current = Some(iced::Point::new(40.0, 40.0));
    sel.gesture.box_crossing = true;
    sel.gesture.box_crossing_locked = true;
}

/// Arm a held lasso drag.
fn arm_lasso(app: &mut OpenCADStudio) {
    let i = app.active_tab;
    let mut sel = app.tabs[i].scene.selection.borrow_mut();
    sel.input.left_down = true;
    sel.input.left_press_pos = Some(iced::Point::new(10.0, 10.0));
    sel.input.left_press_time = Some(Instant::now());
    sel.input.left_dragging = true;
    sel.gesture.poly_active = true;
    sel.gesture.poly_points = vec![iced::Point::new(10.0, 10.0), iced::Point::new(20.0, 30.0)];
    sel.gesture.poly_crossing = true;
}

#[test]
fn typing_a_command_cancels_a_half_drawn_marquee() {
    let mut app = fresh();
    arm_marquee(&mut app);
    let i = app.active_tab;

    let _ = app.dispatch_command("LINE");

    let sel = app.tabs[i].scene.selection.borrow();
    assert!(!sel.input.left_down);
    assert!(sel.input.left_press_pos.is_none());
    assert!(sel.input.left_press_time.is_none());
    assert!(!sel.input.left_dragging);
    assert!(sel.gesture.box_anchor.is_none());
    assert!(sel.gesture.box_anchor_world.is_none());
    assert!(sel.gesture.box_current.is_none());
    assert!(!sel.gesture.box_crossing);
    assert!(!sel.gesture.box_crossing_locked);
}

#[test]
fn typing_a_command_cancels_a_held_lasso() {
    let mut app = fresh();
    arm_lasso(&mut app);
    let i = app.active_tab;

    let _ = app.dispatch_command("LINE");

    let sel = app.tabs[i].scene.selection.borrow();
    assert!(!sel.input.left_down);
    assert!(sel.input.left_press_pos.is_none());
    assert!(sel.input.left_press_time.is_none());
    assert!(!sel.input.left_dragging);
    assert!(!sel.gesture.poly_active);
    assert!(sel.gesture.poly_points.is_empty());
    assert!(!sel.gesture.poly_crossing);
}

#[test]
fn an_aliased_command_cancels_it_as_well() {
    let mut app = fresh();
    arm_marquee(&mut app);
    let i = app.active_tab;

    let _ = app.dispatch_command("L");

    assert_eq!(
        app.tabs[i].active_cmd.as_deref().map(|cmd| cmd.name()),
        Some("LINE")
    );
    let sel = app.tabs[i].scene.selection.borrow();
    assert!(sel.gesture.box_anchor.is_none());
    assert!(sel.gesture.box_anchor_world.is_none());
}

#[test]
fn a_transparent_command_leaves_the_marquee_alone() {
    let mut app = fresh();
    arm_marquee(&mut app);
    let i = app.active_tab;

    let _ = app.dispatch_command("ORTHO");

    let sel = app.tabs[i].scene.selection.borrow();
    assert!(sel.input.left_down);
    assert!(sel.input.left_press_pos.is_some());
    assert!(sel.input.left_press_time.is_some());
    assert!(sel.input.left_dragging);
    assert!(sel.gesture.box_anchor.is_some());
    assert!(sel.gesture.box_anchor_world.is_some());
    assert!(sel.gesture.box_current.is_some());
    assert!(sel.gesture.box_crossing);
    assert!(sel.gesture.box_crossing_locked);
}

#[test]
fn starting_a_command_cancels_a_grip_value_edit() {
    let mut app = fresh();
    let i = app.active_tab;
    let handle = Handle::new(42);
    app.tabs[i].active_grip =
        Some(GripEdit::radius(handle, 1, glam::DVec3::new(2.0, 0.0, 0.0)));
    app.grip_edit.grip_pending = Some(GripPendingValue {
        handle,
        grip_id: 1,
        action: GripMenuAction::Radius,
        label: "New radius",
        diameter: false,
    });
    app.command_line.input = "5".to_string();

    let _ = app.dispatch_command("LINE");

    assert!(app.tabs[i].active_grip.is_none());
    assert!(app.grip_edit.grip_pending.is_none());
    assert!(app.command_line.input.is_empty());
    assert_eq!(
        app.tabs[i].active_cmd.as_deref().map(|cmd| cmd.name()),
        Some("LINE")
    );
}

#[test]
fn command_finalize_repeats_last_cmd() {
    let mut app = fresh();
    let i = app.active_tab;
    assert_eq!(app.tabs[i].last_cmd, None);

    // Run LINE command
    let _ = app.dispatch_command("LINE");
    assert_eq!(app.tabs[i].last_cmd.as_deref(), Some("LINE"));

    // Cancel LINE with Escape
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
    assert!(app.tabs[i].active_cmd.is_none());
    assert_eq!(app.tabs[i].last_cmd.as_deref(), Some("LINE"));

    // Press Enter (CommandFinalize) on empty command line repeats LINE
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Finalize));
    assert_eq!(
        app.tabs[i].active_cmd.as_deref().map(|cmd| cmd.name()),
        Some("LINE")
    );
}

#[test]
fn plugin_panel_toggle_by_command_and_title() {
    use ocs_plugin_api::dialog::PanelDef;
    use ocs_plugin_api::host::HostApi;

    let mut app = fresh();
    let i = app.active_tab;

    // Register a panel
    let panel_def = PanelDef::new("sample_palette", "Sample Palette")
        .with_width(360.0)
        .with_command("SAMPLEPALETTE");

    {
        let mut host = crate::app::plugin_host::HostSession::new(&mut app, i);
        assert!(host.register_panel(panel_def));
    }

    // Initially panel is registered and not visible
    assert!(!app.plugin_panels.get("sample_palette").unwrap().visible);
    assert!(app
        .command_line
        .dynamic_commands
        .contains(&"SAMPLEPALETTE".to_string()));

    // A name a LISP file registers runs from the menus until it goes;
    // an expression always, answered at the command line without LISP.
    use crate::ui::runnable::runs;
    assert!(runs("SAMPLEPALETTE") && runs("_ENDP") && !runs("^C^CMYLISPCMD"));
    crate::app::plugin_host::HostSession::new(&mut app, i).register_command_name("mylispcmd");
    assert!(runs("^C^CMYLISPCMD"));
    app.rebuild_ribbon_modules();
    assert!(runs("^C^CMYLISPCMD"));
    crate::app::plugin_host::HostSession::new(&mut app, i).unregister_command_name("mylispcmd");
    assert!(!runs("^C^CMYLISPCMD"));
    for line in ["(princ)", "(alert \"hi\")", "^C^C(princ);LINE"] {
        assert!(runs(line));
    }
    let before = app.command_line.history.len();
    let _ = app.update(Message::MenuCommand("(princ)".into()));
    assert!(app.command_line.history.len() > before);

    // Dispatch SAMPLEPALETTE command to toggle on
    let _ = app.dispatch_command("SAMPLEPALETTE");
    assert!(app.plugin_panels.get("sample_palette").unwrap().visible);

    // Dispatch SAMPLEPALETTE command to toggle off
    let _ = app.dispatch_command("SAMPLEPALETTE");
    assert!(!app.plugin_panels.get("sample_palette").unwrap().visible);

    // Dispatch with spaces or lowercase "sample palette"
    let _ = app.dispatch_command("sample palette");
    assert!(app.plugin_panels.get("sample_palette").unwrap().visible);

    let _ = app.dispatch_command("samplepalette");
    assert!(!app.plugin_panels.get("sample_palette").unwrap().visible);
}

#[test]
fn plugin_show_dialog_opens_modal() {
    use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow};
    use ocs_plugin_api::host::HostApi;

    let mut app = fresh();
    let i = app.active_tab;

    let dialog =
        DialogDef::new("Test Modal").with_row(DialogRow::single(DialogControl::Text {
            id: "name".to_string(),
            label: "Name".to_string(),
            default: "DefaultVal".to_string(),
        }));

    {
        let mut host = crate::app::plugin_host::HostSession::new(&mut app, i);
        let resp = host.show_dialog(dialog);
        assert!(matches!(resp, DialogResponse::Cancelled));
    }

    assert!(app.plugins.plugin_dialog_state.is_some());
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::PluginDialog));
    assert_eq!(
        app.plugins.plugin_dialog_state.as_ref().unwrap().title(),
        "Test Modal"
    );
}

#[test]
fn plugin_quad_pick_delivers_to_owner_and_unknown_panel_errors() {
    use ocs_plugin_api::dialog::{QuadActionDef, QuadItemDef, QuadPanelDef};
    use ocs_plugin_api::host::CustomGripResponse;
    use ocs_plugin_api::ribbon::owned::OwnedIconKind;

    let mut app = fresh();
    let i = app.active_tab;
    // Test liveness: the in-process sink marks the plugin loaded+alive in
    // the grips' visibility predicate (thread-local, so no cross-test
    // bleed), and the global quad store keys the registration by plugin.
    crate::plugin::grip_points::install_in_process_sink("quadtest.plugin", |_, _| {
        CustomGripResponse::default()
    });
    let plugin_id = "quadtest.plugin";
    let callback_panel = QuadPanelDef::new("align", "Align").with_item(QuadItemDef {
        control_id: "flip".to_string(),
        label: "Flip".to_string(),
        icon: OwnedIconKind::Glyph("F".to_string()),
        action: QuadActionDef::Callback,
    });
    let command_panel = QuadPanelDef::new("cmds", "Commands").with_item(QuadItemDef {
        control_id: "line".to_string(),
        label: "Line".to_string(),
        icon: OwnedIconKind::Glyph("L".to_string()),
        action: QuadActionDef::Command("LINE".to_string()),
    });

    // Register through the host session (the wire path's storage).
    {
        let mut host = crate::app::plugin_host::HostSession::new(&mut app, i);
        assert_eq!(
            host.register_quad_panels(plugin_id, &[callback_panel, command_panel]),
            vec![true, true]
        );
    }

    // The model feed: namespaced id, the title as tab label, and the
    // `quadplugin:` command on the item.
    let feed = crate::app::plugin_host::plugin_quad_panels(&app.plugin_ui.disabled_plugins);
    let registered = feed
        .iter()
        .find(|panel| panel.id == "plugin:quadtest.plugin:align")
        .expect("registered quad panel joins the model feed");
    assert_eq!(registered.label, "Align");
    assert_eq!(
        registered.items[0].command,
        "quadplugin:quadtest.plugin:align:flip"
    );

    // The pick dispatch: a Callback item is delivered to the owner as a
    // quad action notification and never started as a command.
    let _ = app.quad_plugin_action("quadplugin:quadtest.plugin:align:flip");
    let log = crate::plugin::v4_support::take_test_dispatch_log();
    assert_eq!(
        log.iter()
            .filter(|entry| entry.starts_with("QuadAction"))
            .count(),
        1,
        "exactly one owner-targeted quad action: {log:?}"
    );
    assert!(log
        .iter()
        .any(|entry| entry == "QuadAction(align.flip, 0 handles)"));
    assert!(app.tabs[i].active_cmd.is_none());

    // The dead-tile fix: a Command item's verb dispatches host-side,
    // exactly like a plain quad item.
    let _ = app.quad_plugin_action("quadplugin:quadtest.plugin:cmds:line");
    assert_eq!(
        app.tabs[i].active_cmd.as_deref().map(|cmd| cmd.name()),
        Some("LINE")
    );
    let _ = app.update(crate::app::Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
    assert!(app.tabs[i].active_cmd.is_none());

    // The scheme is the pick path's own: the generic dispatcher treats
    // even a REGISTERED triple as an unknown command (no notification),
    // so command line / automation / script can never reach the surface.
    let _ = app.dispatch_command("quadplugin:quadtest.plugin:align:flip");
    let log = crate::plugin::v4_support::take_test_dispatch_log();
    assert!(
        log.iter().all(|entry| !entry.starts_with("QuadAction")),
        "the dispatcher must not deliver quad actions: {log:?}"
    );
    assert!(
        app.command_line
            .last_error
            .as_deref()
            .is_some_and(|error| error.contains("Unknown command")),
        "a dispatcher quadplugin: line must answer the unknown-command error"
    );

    // An unknown panel answers the same way on both doors.
    let _ = app.dispatch_command("quadplugin:quadtest.plugin:nope:flip");
    let log = crate::plugin::v4_support::take_test_dispatch_log();
    assert!(
        log.iter().all(|entry| !entry.starts_with("QuadAction")),
        "an unknown panel must deliver nothing: {log:?}"
    );
    assert!(
        app.command_line
            .last_error
            .as_deref()
            .is_some_and(|error| error.contains("Unknown command")),
        "unknown panel must answer the unknown-command error"
    );

    // The raw dispatch probe: None, no notification, no error.
    assert!(app
        .try_dispatch_command("quadplugin:a:b:c", super::CommandSource::Program)
        .is_none());
    assert!(crate::plugin::v4_support::take_test_dispatch_log().is_empty());

    // A pick whose owner turned invisible (died/disabled since the quad
    // was built) delivers nothing but the honest error.
    crate::plugin::grip_points::remove_in_process_sink(plugin_id);
    let _ = app.quad_plugin_action("quadplugin:quadtest.plugin:align:flip");
    let log = crate::plugin::v4_support::take_test_dispatch_log();
    assert!(
        log.iter().all(|entry| !entry.starts_with("QuadAction")),
        "an invisible owner must deliver nothing: {log:?}"
    );
    assert!(
        app.command_line
            .last_error
            .as_deref()
            .is_some_and(|error| error.contains("Unknown command")),
        "an invisible owner's pick must answer the unknown-command error"
    );

    // Teardown parity: unregister removes only the owner's ids.
    {
        let mut host = crate::app::plugin_host::HostSession::new(&mut app, i);
        assert_eq!(
            host.unregister_quad_panels(plugin_id, &["align", "nope"]),
            vec![true, false]
        );
    }
    let feed = crate::app::plugin_host::plugin_quad_panels(&app.plugin_ui.disabled_plugins);
    assert!(feed
        .iter()
        .all(|panel| panel.id != "plugin:quadtest.plugin:align"));
}
