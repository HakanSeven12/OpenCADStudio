//! Point modifiers: mid between points, from, filters and snaps.

use super::*;

#[test]
fn mtp_in_line_command() {
    use crate::app::Message;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    {
        app.tabs[0].scene.selection.borrow_mut().view.vp_size = (1920.0, 1080.0);
        app.tabs[0].scene.sync_tiles_from_panes(1920.0, 1080.0);
    }

    // Start LINE
    let _ = app.update(Message::CommandInput("LINE".to_string()));
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    assert_eq!(
        app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
        Some("LINE")
    );

    // Type M2P
    let _ = app.update(Message::CommandInput("M2P".to_string()));
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    assert_eq!(
        app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
        Some("MTP")
    );
    assert!(app.tabs[0].suspended_cmd.is_some());
    assert_eq!(
        app.tabs[0].suspended_cmd.as_ref().map(|c| c.name()),
        Some("LINE")
    );

    // Point 1: 0,0
    let _ = app.update(Message::CommandInput("0,0".to_string()));
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    assert_eq!(
        app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
        Some("MTP")
    );

    // Point 2: 10,20
    let _ = app.update(Message::CommandInput("10,20".to_string()));
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));

    // MTP should have finished and restored LINE, with midpoint (5, 10, 0)
    assert_eq!(
        app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
        Some("LINE")
    );
    assert!(app.tabs[0].suspended_cmd.is_none());
    assert_eq!(app.point_input.last_point, Some(glam::DVec3::new(5.0, 10.0, 0.0)));

    // Cancel LINE
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
    assert!(app.tabs[0].active_cmd.is_none());
}

#[test]
fn mtp_snap_override_starts_the_existing_modifier() {
    use crate::app::Message;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);

    let _ = app.update(Message::CommandInput("LINE".to_string()));
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    let _ = app.update(Message::Snap(SnapMsg::OverrideMtp));

    assert_eq!(
        app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
        Some("MTP")
    );
    assert_eq!(
        app.tabs[0].suspended_cmd.as_ref().map(|c| c.name()),
        Some("LINE")
    );
}

#[test]
fn mtp_escape_restores_parent() {
    use crate::app::Message;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);

    // Start LINE
    let _ = app.update(Message::CommandInput("LINE".to_string()));
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    assert_eq!(
        app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
        Some("LINE")
    );

    // Type MTP
    let _ = app.update(Message::CommandInput("MTP".to_string()));
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    assert_eq!(
        app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
        Some("MTP")
    );

    // Escape during MTP
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
    // Parent LINE must be restored, not cancelled!
    assert_eq!(
        app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
        Some("LINE")
    );
    assert!(app.tabs[0].suspended_cmd.is_none());

    // Escape again cancels LINE
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
    assert!(app.tabs[0].active_cmd.is_none());
}

#[test]
fn mtp_typing_routing_with_dyn_input() {
    use crate::app::Message;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.prefs.dyn_input = true;

    // Start LINE
    let _ = app.update(Message::CommandInput("LINE".to_string()));
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    assert_eq!(
        app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
        Some("LINE")
    );

    // Simulate typing 'm', '2', 'p' character by character
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::AppendChar("m".to_string())));
    assert_eq!(app.command_line.input, "M");

    // The digit '2' must stay in command_line.input instead of routing to dyn fields!
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::AppendChar("2".to_string())));
    assert_eq!(app.command_line.input, "M2");

    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::AppendChar("p".to_string())));
    assert_eq!(app.command_line.input, "M2P");

    // Submit triggers MTP
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    assert_eq!(
        app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
        Some("MTP")
    );
}

#[test]
fn from_relative_offset_starts_line() {
    let mut app = from_line_test_app();
    for token in ["FROM", "10,10", "@5,0"] {
        from_submit(&mut app, token);
    }
    assert!(app.tabs[0].scene.session.document.entities().next().is_none());
    assert_eq!(
        app.tabs[0].active_cmd.as_ref().unwrap().point_step_details().and_then(|cap| cap.resolved_anchor()),
        Some(glam::DVec3::new(15.0, 10.0, 0.0))
    );
    assert_eq!(app.point_input.last_point, Some(glam::DVec3::new(15.0, 10.0, 0.0)));
    assert!(app.tabs[0].suspended_cmd.is_none());
}

#[test]
fn from_polar_offset_starts_line() {
    let mut app = from_line_test_app();
    for token in ["_FROM", "0,0", "@10<90"] {
        from_submit(&mut app, token);
    }
    assert!(app.tabs[0].scene.session.document.entities().next().is_none());
    let anchor = app.tabs[0]
        .active_cmd
        .as_ref()
        .unwrap()
        .point_step_details().and_then(|cap| cap.resolved_anchor())
        .unwrap();
    assert!((anchor - glam::DVec3::new(0.0, 10.0, 0.0)).length() < 1e-9);
}

/// A command that ends without dropping its preview leaves no tracking
/// line in the drawing (#6374).
#[test]
fn a_tracking_guide_goes_with_the_command_that_showed_it() {
    let mut app = from_line_test_app();
    let wire = |name: &str| {
        crate::scene::WireModel::solid_f64(name.into(), vec![[0.0; 3], [1.0, 0.0, 0.0]], [1.0; 4], false)
    };
    let i = app.active_tab;
    app.tabs[i].scene.set_preview_wires(vec![wire("kept"), wire("__otrack_guide__")]);
    let left = |app: &OpenCADStudio| app.tabs[i].scene.previews.preview_wires.len();
    let _ = app.update(Message::Noop);
    assert_eq!(left(&app), 2, "the running command keeps it");
    app.tabs[i].active_cmd = None;
    let _ = app.update(Message::Noop);
    assert_eq!(left(&app), 1);
}

#[test]
fn from_direct_distance_starts_line() {
    for tracked in [false, true] {
        let mut app = from_line_test_app();
        for token in ["FROM", "0,0"] {
            from_submit(&mut app, token);
        }
        app.tabs[0].last_cursor_world = glam::DVec3::new(20.0, 0.0, 0.0);
        if tracked {
            app.otrack.otrack_active = Some((glam::DVec3::splat(100.0), glam::DVec3::Y));
        }
        from_submit(&mut app, "7");
        assert!(app.tabs[0].scene.session.document.entities().next().is_none());
        assert_eq!(
            app.tabs[0].active_cmd.as_ref().unwrap().point_step_details().and_then(|cap| cap.resolved_anchor()),
            Some(glam::DVec3::new(7.0, 0.0, 0.0))
        );
    }
}

#[test]
fn from_escape_offset_restores_parent() {
    let mut app = from_line_test_app();
    for previous in [None, Some(glam::DVec3::new(3.0, 4.0, 0.0))] {
        app.point_input.last_point = previous;
        let prompt = app.tabs[0].active_cmd.as_ref().unwrap().prompt();
        for token in ["FROM", "10,10"] {
            from_submit(&mut app, token);
        }
        let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
        assert_eq!(
            app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
            Some("LINE")
        );
        assert_eq!(app.tabs[0].active_cmd.as_ref().unwrap().prompt(), prompt);
        assert!(
            app.tabs[0]
                .active_cmd
                .as_ref()
                .unwrap()
                .point_step_details().and_then(|cap| cap.resolved_anchor())
                .is_none()
        );
        assert_eq!(app.point_input.last_point, previous);
        assert!(app.tabs[0].suspended_cmd.is_none());
        assert!(app.tabs[0].scene.session.document.entities().next().is_none());
    }
}

#[test]
fn from_script_offset_uses_rotated_ucs() {
    let mut app = from_line_test_app();
    let mut ucs = document::tables::Ucs::new("FROM-test");
    ucs.origin = document::types::Vector3::new(100.0, 200.0, 0.0);
    ucs.x_axis = document::types::Vector3::new(0.0, 1.0, 0.0);
    ucs.y_axis = document::types::Vector3::new(-1.0, 0.0, 0.0);
    app.tabs[0].active_ucs = Some(ucs);
    for token in ["_FROM", "0,0", "@5,0"] {
        let _ = app.feed_active_cmd(token);
    }
    assert!(app.tabs[0].scene.session.document.entities().next().is_none());
    assert_eq!(
        app.tabs[0].active_cmd.as_ref().unwrap().point_step_details().and_then(|cap| cap.resolved_anchor()),
        Some(glam::DVec3::new(100.0, 205.0, 0.0))
    );
}

#[test]
fn from_cancel_preserves_existing_line_anchor() {
    for enter in [false, true] {
        for pick_base in [false, true] {
            let mut app = from_line_test_app();
            from_submit(&mut app, "3,4");
            let prompt = app.tabs[0].active_cmd.as_ref().unwrap().prompt();
            from_submit(&mut app, "FROM");
            if pick_base {
                from_submit(&mut app, "10,10");
            }
            if enter {
                from_submit(&mut app, "");
            } else {
                let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
            }
            assert_eq!(
                app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
                Some("LINE")
            );
            assert_eq!(app.tabs[0].active_cmd.as_ref().unwrap().prompt(), prompt);
            assert_eq!(
                app.tabs[0].active_cmd.as_ref().unwrap().point_step_details().and_then(|cap| cap.resolved_anchor()),
                Some(glam::DVec3::new(3.0, 4.0, 0.0))
            );
            assert_eq!(app.point_input.last_point, Some(glam::DVec3::new(3.0, 4.0, 0.0)));
            assert!(app.tabs[0].scene.session.document.entities().next().is_none());
        }
    }
}

/// A point filter typed at LINE's first point: the filtered axes come
/// from the first point, the others from the second.
#[test]
fn point_filters_combine_two_typed_points() {
    for (filter, expected) in [
        (".X", glam::DVec3::new(10.0, 40.0, 7.0)),
        (".Y", glam::DVec3::new(30.0, 20.0, 7.0)),
        (".Z", glam::DVec3::new(30.0, 40.0, 5.0)),
        (".XY", glam::DVec3::new(10.0, 20.0, 7.0)),
        (".XZ", glam::DVec3::new(10.0, 40.0, 5.0)),
        (".yz", glam::DVec3::new(30.0, 20.0, 5.0)),
    ] {
        let mut app = from_line_test_app();
        for token in [filter, "10,20,5", "30,40,7"] {
            from_submit(&mut app, token);
        }
        let line = app.tabs[0].active_cmd.as_ref().unwrap();
        assert_eq!(line.name(), "LINE", "{filter}");
        assert_eq!(line.point_step_details().and_then(|cap| cap.resolved_anchor()), Some(expected), "{filter}");
        assert_eq!(app.point_input.last_point, Some(expected), "{filter}");
        assert!(app.tabs[0].suspended_cmd.is_none(), "{filter}");
    }
}

/// A script's point filter takes the axes of the active UCS.
#[test]
fn point_filter_script_uses_rotated_ucs() {
    let mut app = from_line_test_app();
    let mut ucs = document::tables::Ucs::new("FILTER-test");
    ucs.origin = document::types::Vector3::new(100.0, 200.0, 0.0);
    ucs.x_axis = document::types::Vector3::new(0.0, 1.0, 0.0);
    ucs.y_axis = document::types::Vector3::new(-1.0, 0.0, 0.0);
    app.tabs[0].active_ucs = Some(ucs);
    for token in [".X", "3,4", "6,8"] {
        let _ = app.feed_active_cmd(token);
    }
    // UCS (3, 8): 3 along the UCS X axis (WCS +Y), 8 along its Y axis
    // (WCS -X).
    assert_eq!(
        app.tabs[0].active_cmd.as_ref().unwrap().point_step_details().and_then(|cap| cap.resolved_anchor()),
        Some(glam::DVec3::new(92.0, 203.0, 0.0))
    );
}

#[test]
fn point_filter_cancel_restores_the_line_prompt() {
    for enter in [false, true] {
        let mut app = from_line_test_app();
        from_submit(&mut app, "3,4");
        let prompt = app.tabs[0].active_cmd.as_ref().unwrap().prompt();
        for token in [".X", "10,10"] {
            from_submit(&mut app, token);
        }
        if enter {
            from_submit(&mut app, "");
        } else {
            let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
        }
        let line = app.tabs[0].active_cmd.as_ref().unwrap();
        assert_eq!(line.name(), "LINE");
        assert_eq!(line.prompt(), prompt);
        assert_eq!(app.point_input.last_point, Some(glam::DVec3::new(3.0, 4.0, 0.0)));
        assert!(app.tabs[0].suspended_cmd.is_none());
        assert!(app.tabs[0].scene.session.document.entities().next().is_none());
    }
}

/// At a prompt that reads a name, `.X` is the name, not a filter.
#[test]
fn point_filter_is_text_at_a_name_prompt() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    for token in ["-LAYOUT", "N", ".X"] {
        from_submit(&mut app, token);
    }
    assert!(app.tabs[0].scene.layout_names().contains(&".X".to_string()));
}

fn from_submit(app: &mut OpenCADStudio, token: &str) {
    let _ = app.update(Message::CommandInput(token.to_string()));
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
}

fn from_line_test_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.tabs[0].scene.selection.borrow_mut().view.vp_size = (1920.0, 1080.0);
    app.tabs[0].scene.sync_tiles_from_panes(1920.0, 1080.0);
    from_submit(&mut app, "LINE");
    app
}

#[test]
fn snap_override_typed_in_line_command() {
    use crate::app::Message;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    {
        app.tabs[0].scene.selection.borrow_mut().view.vp_size = (1920.0, 1080.0);
        app.tabs[0].scene.sync_tiles_from_panes(1920.0, 1080.0);
    }

    // Start LINE
    let _ = app.update(Message::CommandInput("LINE".to_string()));
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    assert_eq!(
        app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
        Some("LINE")
    );

    // Turn running osnap off to prove override temporarily enables snapping
    app.snapper.snap_enabled = false;
    assert!(!app.snapper.snap_enabled);

    // Type MID at first point prompt
    let _ = app.update(Message::CommandInput("MID".to_string()));
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));

    // LINE remains the active command
    assert_eq!(
        app.tabs[0].active_cmd.as_ref().map(|c| c.name()),
        Some("LINE")
    );
    // Snapper is now forced on with only Midpoint enabled
    assert!(app.snapper.snap_enabled);
    assert_eq!(app.snapper.enabled.len(), 1);
    assert!(
        app.snapper
            .enabled
            .contains(&crate::snap::SnapType::Midpoint)
    );

    // Submit first point (0,0)
    let _ = app.update(Message::CommandInput("0,0".to_string()));
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));

    // Override is consumed by the point commit, restoring snap_enabled == false
    assert!(!app.snapper.snap_enabled);

    // At next point prompt, type END
    let _ = app.update(Message::CommandInput("END".to_string()));
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));
    assert!(app.snapper.snap_enabled);
    assert!(
        app.snapper
            .enabled
            .contains(&crate::snap::SnapType::Endpoint)
    );

    // Escape cancels LINE and clears unconsumed snap override
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
    assert!(app.tabs[0].active_cmd.is_none());
    assert!(!app.snapper.snap_enabled);
}

#[test]
fn snap_override_feed_token() {
    use crate::app::Message;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.update(Message::CommandInput("LINE".to_string()));
    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Submit));

    app.snapper.snap_enabled = false;
    let _ = app.feed_active_cmd("CEN");
    assert!(app.snapper.snap_enabled);
    assert_eq!(app.snapper.enabled.len(), 1);
    assert!(app.snapper.enabled.contains(&crate::snap::SnapType::Center));

    let _ = app.feed_active_cmd("5,5");
    assert!(!app.snapper.snap_enabled);

    let _ = app.update(Message::CommandLine(crate::ui::command_line::CommandLineMsg::Escape));
}
