//! Undo groups a plugin opens over several calls.

use super::*;

#[test]
fn host_api_entity_bounds_returns_glyph_accurate_text_extents() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let host = HostSession::new(&mut app, 0);

    let mut narrow = document::entities::Text::with_value("IIII", document::types::Vector3::ZERO);
    narrow.height = 10.0;
    let mut wide = document::entities::Text::with_value("WWWW", document::types::Vector3::ZERO);
    wide.height = 10.0;
    let (n_min, n_max) = host
        .entity_bounds(&EntityType::Text(Box::new(narrow)))
        .expect("entity_bounds supported")
        .expect("narrow text has extents");
    let (w_min, w_max) = host
        .entity_bounds(&EntityType::Text(Box::new(wide)))
        .expect("entity_bounds supported")
        .expect("wide text has extents");
    assert!(
        (w_max[0] - w_min[0]) > (n_max[0] - n_min[0]) + 1.0,
        "WWWW ({w_min:?}..{w_max:?}) should be wider than IIII ({n_min:?}..{n_max:?})"
    );

    let empty = document::entities::Text::with_value("", document::types::Vector3::new(10.0, 20.0, 0.0));
    assert_eq!(
        host.entity_bounds(&EntityType::Text(Box::new(empty)))
            .expect("entity_bounds supported"),
        None,
        "empty text has no extents"
    );

    let ray = document::entities::Ray::default();
    assert_eq!(
        host.entity_bounds(&EntityType::Ray(ray))
            .expect("entity_bounds supported"),
        None,
        "ray has no extents"
    );
}

#[test]
fn undo_group_keeps_execute_command_and_entity_writes_in_one_step() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.finish_all_pending_history();
    let undo_before = app.tabs[0].history.undo_stack.len();

    {
        let mut host = HostSession::new(&mut app, 0);
        host.begin_undo_group("LISP batch");
        let h = host.add_entity(EntityType::Line(Line::from_points(
            document::types::Vector3::new(0.0, 0.0, 0.0),
            document::types::Vector3::new(1.0, 0.0, 0.0),
        )));
        assert!(!h.is_null());
    }
    // Simulate a message boundary between IPC requests while the group is held.
    app.finish_all_pending_history();
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(host.execute_command("LINE 0,0 10,0\n"));
    }
    app.finish_all_pending_history();
    {
        let mut host = HostSession::new(&mut app, 0);
        assert!(host.execute_command("POINT 5,5\n"));
        host.end_undo_group();
    }

    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 3);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 1,
        "direct entity writes and execute_command calls inside begin_undo_group must produce one undo step"
    );
    assert_eq!(
        app.tabs[0]
            .history
            .undo_stack
            .last()
            .unwrap()
            .display_label(),
        "LISP batch"
    );

    app.undo_active_tab();
    assert_eq!(
        app.tabs[0].scene.session.document.entities().count(),
        0,
        "one undo must remove every entity created in the group"
    );

    app.redo_active_tab();
    assert_eq!(
        app.tabs[0].scene.session.document.entities().count(),
        3,
        "one redo must restore every entity created in the group"
    );
}

#[test]
fn undo_group_keeps_push_undo_snapshot_and_layer_commands_in_one_step() {
    use ocs_plugin_api::host::{LayerConfig, TableOperation};

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.finish_all_pending_history();
    let undo_before = app.tabs[0].history.undo_stack.len();
    let layer0_color_before = app.tabs[0].scene.session.document.layers.get("0").unwrap().color;

    {
        let mut host = HostSession::new(&mut app, 0);
        host.begin_undo_group("LISP layer batch");
        host.table_operation(TableOperation::LayerCreate {
            config: LayerConfig {
                name: "WALLS".to_owned(),
                ..Default::default()
            },
        })
        .unwrap();
        assert!(host.execute_command("CLAYER WALLS\n"));
        assert!(host.execute_command("LINE 0,0 10,0\n"));

        // Exercise commands that use begin_layer_undo / commit_layer_undo and
        // push_undo_snapshot / finish_pending_history while a plugin request is active.
        {
            let mut req = PluginRequest::new(&mut host, false);
            let undo = req.app.begin_layer_undo(0, "LAYER COLOR", &["0".to_owned()]);
            req.app.tabs[0]
                .scene
                .session.document
                .layers
                .get_mut("0")
                .unwrap()
                .color = document::types::Color::Index(1);
            req.app.commit_layer_undo(0, undo);

            req.app.push_undo_snapshot(0, "INNER SNAPSHOT");
            req.app.finish_pending_history(0);
        }

        host.end_undo_group();
    }

    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 1);
    assert_eq!(
        app.tabs[0].scene.session.document.header.current_layer_name,
        "WALLS"
    );
    assert!(app.tabs[0].scene.session.document.layers.contains("WALLS"));
    assert_eq!(
        app.tabs[0].scene.session.document.layers.get("0").unwrap().color,
        document::types::Color::Index(1)
    );
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 1,
        "mixed table, CLAYER, LINE, layer delta, and snapshot edits must stay in one undo step"
    );

    app.undo_active_tab();
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 0);
    assert_eq!(app.tabs[0].scene.session.document.header.current_layer_name, "0");
    assert!(!app.tabs[0].scene.session.document.layers.contains("WALLS"));
    assert_eq!(
        app.tabs[0].scene.session.document.layers.get("0").unwrap().color,
        layer0_color_before
    );

    app.redo_active_tab();
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 1);
    assert_eq!(
        app.tabs[0].scene.session.document.header.current_layer_name,
        "WALLS"
    );
    assert!(app.tabs[0].scene.session.document.layers.contains("WALLS"));
    assert_eq!(
        app.tabs[0].scene.session.document.layers.get("0").unwrap().color,
        document::types::Color::Index(1)
    );
}

#[test]
fn undo_group_survives_refused_block_table_operation() {
    use ocs_plugin_api::host::TableOperation;

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.finish_all_pending_history();
    let undo_before = app.tabs[0].history.undo_stack.len();

    {
        let mut host = HostSession::new(&mut app, 0);
        host.begin_undo_group("LISP block batch");
        assert!(!host
            .add_entity(EntityType::Line(Line::from_points(
                document::types::Vector3::new(0.0, 0.0, 0.0),
                document::types::Vector3::new(1.0, 0.0, 0.0),
            )))
            .is_null());
        assert!(host
            .table_operation(TableOperation::BlockDelete {
                name: "NoSuchBlock".to_owned(),
            })
            .is_err());
        assert!(!host
            .add_entity(EntityType::Line(Line::from_points(
                document::types::Vector3::new(0.0, 1.0, 0.0),
                document::types::Vector3::new(1.0, 1.0, 0.0),
            )))
            .is_null());
        host.end_undo_group();
    }

    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 2);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 1);

    app.undo_active_tab();
    assert_eq!(
        app.tabs[0].scene.session.document.entities().count(),
        0,
        "refused BlockDelete inside begin_undo_group must not discard the held undo group"
    );

    app.redo_active_tab();
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 2);
}

#[test]
fn undo_group_keeps_interactive_plugin_command_commit_in_one_step() {
    use ocs_plugin_api::host::{CommandStep, InteractiveCommand};

    struct OneShotPluginCommand;

    impl InteractiveCommand for OneShotPluginCommand {
        fn prompt(&self) -> String {
            "Pick point: ".to_owned()
        }
        fn on_point(&mut self, pt: [f64; 3]) -> CommandStep {
            CommandStep::CommitManyAndEnd(vec![EntityType::Point(Point::at(
                document::types::Vector3::new(pt[0], pt[1], pt[2]),
            ))])
        }
        fn on_enter(&mut self) -> CommandStep {
            CommandStep::Cancel
        }
    }

    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    app.finish_all_pending_history();
    let undo_before = app.tabs[0].history.undo_stack.len();

    {
        let mut host = HostSession::new(&mut app, 0);
        host.begin_undo_group("LISP interactive batch");
        assert!(!host
            .add_entity(EntityType::Line(Line::from_points(
                document::types::Vector3::new(0.0, 0.0, 0.0),
                document::types::Vector3::new(5.0, 0.0, 0.0),
            )))
            .is_null());
        host.start_interactive(Box::new(OneShotPluginCommand));
    }
    app.finish_all_pending_history();

    let step = app.tabs[0]
        .active_cmd
        .as_mut()
        .expect("plugin interactive command must be active")
        .on_point(glam::DVec3::new(3.0, 4.0, 0.0));
    let _ = app.apply_cmd_result(step);
    app.finish_all_pending_history();

    {
        let mut host = HostSession::new(&mut app, 0);
        host.end_undo_group();
    }

    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 2);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 1,
        "entities committed by an interactive plugin command while an undo group is held must join that group"
    );
    assert_eq!(
        app.tabs[0]
            .history
            .undo_stack
            .last()
            .unwrap()
            .display_label(),
        "LISP interactive batch"
    );

    app.undo_active_tab();
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 0);

    app.redo_active_tab();
    assert_eq!(app.tabs[0].scene.session.document.entities().count(), 2);
}

#[test]
fn undo_group_control_stays_with_the_opening_plugin() {
    use ocs_plugin_api::host::HostApi as _;
    use ocs_plugin_api::ipc::protocol::{PluginRequest as Request, PluginResponse as Reply};
    use ocs_plugin_api::ipc::server::handle_plugin_request;

    for joining in [false, true] {
        let mut app = OpenCADStudio::new_for_test();
        app.tabs[0].is_start = false;
        let line = |x| EntityType::Line(Line::from_coords(x, 0., 0., x + 1., 0., 0.));
        let original = {
            let mut host = HostSession::new(&mut app, 0);
            host.push_undo("Draw");
            host.add_entity(line(0.))
        };
        app.finish_pending_history(0);
        let _ = app.tabs[0].take_document_boundary(None, false);
        let version = app.tabs[0].scene.epochs.geometry_epoch;
        let mut host = HostSession::new(&mut app, 0);
        let tab_id = host.tab_id();
        let begin = || Request::BeginUndoGroup { label: "edit".into() };
        let join = || Request::BeginUndoGroupJoining { label: "repair".into(), tab_id, version };
        let send = |host: &mut HostSession<'_>, caller, request| {
            handle_plugin_request(host, caller, request, &mut |_| {}, true)
        };

        let opening = if joining { join() } else { begin() };
        assert!(matches!(send(&mut host, "A", opening), Reply::Ok));
        let identity = host.op_open_group_identity().unwrap();
        let added = host.add_entity(line(2.));
        for request in [begin(), join(), Request::EndUndoGroup] {
            assert!(matches!(send(&mut host, "B", request), Reply::Error(_)));
            assert_eq!(host.op_open_group_identity(), Some(identity));
            assert!(crate::plugin::writes::op_group_owned_by("A", &host));
        }
        host.close_plugin_undo_groups("B");
        assert!(host.undo_group_open());
        assert!(matches!(send(&mut host, "A", Request::EndUndoGroup), Reply::Ok));
        assert!(!host.undo_group_open());
        drop(host);

        // A rejected begin must not clear the original follow-up's join target.
        app.undo_steps(1);
        let doc = &app.tabs[0].scene.session.document;
        assert!(doc.get_entity(added).is_none());
        assert_eq!(doc.get_entity(original).is_none(), joining);

        // A dead plugin's group still lands as one step through the host cleanup hook.
        let mut host = HostSession::new(&mut app, 0);
        assert!(matches!(send(&mut host, "B", begin()), Reply::Ok));
        let before = host.undo_stack_len();
        host.add_entity(line(4.));
        host.close_plugin_undo_groups("B");
        assert!(!host.undo_group_open());
        assert_eq!(host.undo_stack_len(), before + 1);
    }
}

/// S05c: teardown of an open undo group, through the host's own hooks.
/// (a) a group left open is closed when the plugin's command is cancelled:
/// the step lands and a later write of another plugin is not refused for an
/// open foreign group; (b) the hook the drain loop runs for a plugin whose
/// process went away closes the group the same way; (c) a group with
/// changes closed by teardown lands one step containing them, and undo
/// removes it.
#[test]
fn op_invoke_teardown_closes_an_open_plugin_group() {
    use crate::command::CmdResult;
    use ocs_plugin_api::host::HostApi as _;
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1","entity.write.tin_surface@1"]}"#,
        ),
    );
    let _other = crate::plugin::writes::install_test_declarations(
        "test.other.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1","entity.write.tin_surface@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer =
        |host: &mut HostSession<'_>, plugin_id: &'static str, args_json: String| {
            let request = OpRequest {
                request_id: 97,
                op_id: ocs_plugin_api::ops::OP_UPDATE.to_owned(),
                undo: Some(OpUndo {
                    label: "Plugin change".to_owned(),
                    mode: OpUndoMode::Auto,
                }),
                apply: OpApply::AllOrNothing,
                items: vec![OpItem {
                    item_id: 1,
                    args_json,
                }],
            };
            ocs_plugin_api::ipc::server::handle_plugin_request(
                host,
                plugin_id,
                PluginRequest::OpInvoke {
                    request: Box::new(request),
                },
                &mut |_| {},
                true,
            )
        };
    // Two points: one the first plugin changes inside its gesture, one the
    // second plugin changes afterwards.
    let create = OpRequest {
        request_id: 96,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "test points".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![
            OpItem {
                item_id: 1,
                args_json: r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#
                    .to_owned(),
            },
            OpItem {
                item_id: 2,
                args_json: r#"{"kind":"cogo_point","params":{"/civil/position":[3,4,null]}}"#
                    .to_owned(),
            },
        ],
    };
    let PluginResponse::OpResult(created) = ocs_plugin_api::ipc::server::handle_plugin_request(
        &mut host,
        "test.civil.plugin",
        PluginRequest::OpInvoke {
            request: Box::new(create),
        },
        &mut |_| {},
        true,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let handle_of = |outcome: &OpItemOutcome| match outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    let first = handle_of(&created.results[0].outcome);
    let second = handle_of(&created.results[1].outcome);
    // (a) The gesture is left open and the plugin's command is cancelled:
    // the group closes, its step lands, and the other plugin's write goes
    // through (not refused for an open foreign group).
    host.begin_undo_group_for_plugin("test.civil.plugin", "Cancelled gesture");
    let steps_open = host.undo_stack_len();
    let args = format!(
        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","path":"/civil/description","value":"left open"}}]}}"#,
        first.value(),
        host.revision()
    );
    let PluginResponse::OpResult(one) = answer(&mut host, "test.civil.plugin", args) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(&one.results[0].outcome, OpItemOutcome::Applied { .. }));
    assert!(one.undo_step.is_some(), "the gesture's step is named");
    assert_eq!(
        host.undo_stack_len(),
        steps_open,
        "no step lands while the group is held"
    );
    drop(host);
    let _ = app.apply_cmd_result(CmdResult::Cancel);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        steps_open + 1,
        "the cancelled gesture's group closed with its step"
    );
    let mut host = HostSession::new(&mut app, 0);
    let args = format!(
        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","path":"/civil/description","value":"after cancel"}}]}}"#,
        second.value(),
        host.revision()
    );
    let PluginResponse::OpResult(two) = answer(&mut host, "test.other.plugin", args) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(
        matches!(&two.results[0].outcome, OpItemOutcome::Applied { .. }),
        "the other plugin's write is not refused: {:?}",
        two.results[0].outcome
    );
    // (c) A group with changes closed by teardown lands one step containing
    // them, and undo removes it.
    host.begin_undo_group_for_plugin("test.civil.plugin", "Abandoned gesture");
    let args = format!(
        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","path":"/civil/description","value":"in teardown"}}]}}"#,
        first.value(),
        host.revision()
    );
    let PluginResponse::OpResult(three) = answer(&mut host, "test.civil.plugin", args) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(&three.results[0].outcome, OpItemOutcome::Applied { .. }));
    let teardown_before = host.undo_stack_len();
    host.close_plugin_undo_groups("test.civil.plugin");
    assert_eq!(
        host.undo_stack_len(),
        teardown_before + 1,
        "the teardown's step landed"
    );
    drop(host);
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    let points = document::classes::aec::civil::cogo_points(host.document());
    assert_eq!(
        points
            .iter()
            .find(|p| p.number == 1)
            .unwrap()
            .description
            .as_deref(),
        Some("left open"),
        "undo removed only the teardown's step"
    );
    drop(host);
    // (b) The hook the drain loop runs for a plugin whose process went
    // away, with no group open: it does nothing.
    let mut host = HostSession::new(&mut app, 0);
    let before = host.undo_stack_len();
    host.close_plugin_undo_groups("test.gone.plugin");
    assert_eq!(host.undo_stack_len(), before);
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 3,
        "the create, the cancelled gesture, the other plugin's write and the \
         teardown's step landed four, undo took one back");
}

/// S05c: teardown on a command's end. A gesture a plugin left open is
/// closed when a command ends that no plugin request is driving: the step
/// lands under the group's label, and a later write of another plugin is
/// not refused for an open foreign group. The cancelled end is covered by
/// `op_invoke_teardown_closes_an_open_plugin_group`.
#[test]
fn op_invoke_command_end_closes_a_left_open_plugin_group() {
    use crate::command::CmdResult;
    use ocs_plugin_api::host::HostApi as _;
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1","entity.write.tin_surface@1"]}"#,
        ),
    );
    let _other = crate::plugin::writes::install_test_declarations(
        "test.other.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1","entity.write.tin_surface@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer =
        |host: &mut HostSession<'_>, plugin_id: &'static str, args_json: String| {
            let request = OpRequest {
                request_id: 97,
                op_id: ocs_plugin_api::ops::OP_UPDATE.to_owned(),
                undo: Some(OpUndo {
                    label: "Plugin change".to_owned(),
                    mode: OpUndoMode::Auto,
                }),
                apply: OpApply::AllOrNothing,
                items: vec![OpItem {
                    item_id: 1,
                    args_json,
                }],
            };
            ocs_plugin_api::ipc::server::handle_plugin_request(
                host,
                plugin_id,
                PluginRequest::OpInvoke {
                    request: Box::new(request),
                },
                &mut |_| {},
                true,
            )
        };
    // One point the gesture changes and one the later write of the other
    // plugin changes.
    let create = OpRequest {
        request_id: 96,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "test points".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![
            OpItem {
                item_id: 1,
                args_json: r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#
                    .to_owned(),
            },
            OpItem {
                item_id: 2,
                args_json: r#"{"kind":"cogo_point","params":{"/civil/position":[3,4,null]}}"#
                    .to_owned(),
            },
        ],
    };
    let PluginResponse::OpResult(created) = ocs_plugin_api::ipc::server::handle_plugin_request(
        &mut host,
        "test.civil.plugin",
        PluginRequest::OpInvoke {
            request: Box::new(create),
        },
        &mut |_| {},
        true,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let handle_of = |outcome: &OpItemOutcome| match outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    let first = handle_of(&created.results[0].outcome);
    let second = handle_of(&created.results[1].outcome);
    // The gesture is left open (no `end_undo_group`) and a command ends
    // that no plugin request is driving: the group closes, its step lands
    // under the group's label, and the other plugin's write goes through.
    host.begin_undo_group_for_plugin("test.civil.plugin", "Ended gesture");
    let steps_open = host.undo_stack_len();
    let args = format!(
        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","path":"/civil/description","value":"left open"}}]}}"#,
        first.value(),
        host.revision()
    );
    let PluginResponse::OpResult(one) = answer(&mut host, "test.civil.plugin", args) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(&one.results[0].outcome, OpItemOutcome::Applied { .. }));
    assert!(one.undo_step.is_some(), "the gesture's step is named");
    assert_eq!(
        host.undo_stack_len(),
        steps_open,
        "no step lands while the group is held"
    );
    drop(host);
    let _ = app.apply_cmd_result(CmdResult::Done);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        steps_open + 1,
        "the ended command closed the left-open group with its step"
    );
    assert_eq!(
        app.tabs[0]
            .history
            .undo_stack
            .last()
            .unwrap()
            .display_label(),
        "Ended gesture"
    );
    let mut host = HostSession::new(&mut app, 0);
    let args = format!(
        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","path":"/civil/description","value":"after end"}}]}}"#,
        second.value(),
        host.revision()
    );
    let PluginResponse::OpResult(two) = answer(&mut host, "test.other.plugin", args) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(
        matches!(&two.results[0].outcome, OpItemOutcome::Applied { .. }),
        "the other plugin's write is not refused: {:?}",
        two.results[0].outcome
    );
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 3,
        "the create, the ended gesture and the other plugin's write landed \
         three steps"
    );
}

/// S05c: a grouped, pipelined gesture through the host dispatch —
/// several requests with `JoinExisting` (and one with `Auto`, which joins
/// the open group like the host's one-open-group rule says) land exactly
/// one undo step when the plugin ends the group; every answer names the
/// group's step; a refusal in one of them leaves the others applied; a
/// request whose writes change nothing reports no step; a group that saw
/// only a refusal closes without a step. Undo removes the whole gesture in
/// one step and redo brings it back. The group's label is multi-byte text
/// and rides every answer whole.
#[test]
fn op_invoke_grouped_pipelined_requests_land_exactly_one_undo_step() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    const LABEL: &str = "Gruppiert é € 🚀";
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1","entity.write.tin_surface@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>,
                 op_id: &'static str,
                 items: Vec<OpItem>,
                 undo: Option<OpUndo>,
                 apply: OpApply| {
        let request = OpRequest {
            request_id: 95,
            op_id: op_id.to_owned(),
            undo,
            apply,
            items,
        };
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        )
    };
    let item = |item_id: u32, args_json: String| OpItem { item_id, args_json };
    let auto = |label: &str| OpUndo {
        label: label.to_owned(),
        mode: OpUndoMode::Auto,
    };
    let joined = |label: &str| OpUndo {
        label: label.to_owned(),
        mode: OpUndoMode::JoinExisting,
    };
    let handle_of = |outcome: &OpItemOutcome| match outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    // The objects the gesture changes: two points.
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(1, r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#.to_owned()),
            item(2, r#"{"kind":"cogo_point","params":{"/civil/position":[3,4,null]}}"#.to_owned()),
        ],
        Some(auto("test points")),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let first = handle_of(&created.results[0].outcome);
    let second = handle_of(&created.results[1].outcome);
    let revision = host.revision();
    let update_json = |host: &HostSession<'_>, handle: document::Handle, value: &str| {
        format!(
            concat!(
                r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                r#""path":"/civil/description","value":{v}}}]}}"#
            ),
            handle.value(),
            host.revision(),
            v = value,
        )
    };
    // The gesture: the plugin opens one group and pipelines its requests
    // into it.
    host.begin_undo_group(LABEL);
    let steps_open = host.undo_stack_len();
    let one_items = vec![item(1, update_json(&host, first, r#""één""#))];
    let PluginResponse::OpResult(one) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        one_items,
        Some(joined(LABEL)),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(
        matches!(&one.results[0].outcome, OpItemOutcome::Applied { .. }),
        "the joined change applies: {:?}",
        one.results[0].outcome
    );
    let group_step = one.undo_step.as_ref().expect("the group's step").clone();
    assert_eq!(group_step.label, LABEL);
    // A request with mode Auto joins the same group while it is open.
    let two_items = vec![item(1, update_json(&host, second, r#""twee""#))];
    let PluginResponse::OpResult(two) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        two_items,
        Some(auto(LABEL)),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(&two.results[0].outcome, OpItemOutcome::Applied { .. }));
    assert_eq!(
        two.undo_step.as_ref().map(|step| step.step_id),
        Some(group_step.step_id),
        "Auto joins the open group and names its step"
    );
    // A refusal in one pipelined request leaves the others applied: the
    // request is all-or-nothing, so its valid item is answered with the
    // note, and the gesture goes on.
    let mixed = vec![item(
        2,
        format!(
            concat!(
                r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                r#""path":"/civil/number","value":0}}]}}"#
            ),
            first.value(),
            host.revision()
        ),
    )];
    let PluginResponse::OpResult(three) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        mixed,
        Some(joined(LABEL)),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    // The refused request applied nothing and names no step; the requests
    // before it stay applied.
    assert_eq!(three.undo_step, None);
    assert!(matches!(
        &three.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "InvalidParams"
    ));
    assert_eq!(
        host.undo_stack_len(),
        steps_open,
        "no step lands while the group is held"
    );
    // Closing the group lands the gesture's single step.
    host.end_undo_group();
    assert_eq!(
        host.undo_stack_len(),
        steps_open + 1,
        "exactly one step for the whole gesture"
    );
    assert!(host.revision() > revision, "the gesture moved the drawing");
    // A group that saw only a refusal closes without a step.
    host.begin_undo_group("Empty gesture");
    let refused_item = item(
        1,
        format!(
            concat!(
                r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                r#""path":"/civil/number","value":0}}]}}"#
            ),
            first.value(),
            host.revision()
        ),
    );
    let PluginResponse::OpResult(refused) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        vec![refused_item],
        Some(joined("Empty gesture")),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert_eq!(refused.undo_step, None);
    host.end_undo_group();
    assert_eq!(
        host.undo_stack_len(),
        steps_open + 1,
        "the empty group lands no step"
    );
    // Undo removes the whole gesture in one step; redo brings it back.
    drop(host);
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    let points = document::classes::aec::civil::cogo_points(host.document());
    assert!(
        points.iter().all(|p| p.description.is_none()),
        "undo removed the whole gesture"
    );
    drop(host);
    app.redo_steps(1);
    let host = HostSession::new(&mut app, 0);
    let points = document::classes::aec::civil::cogo_points(host.document());
    assert_eq!(
        points.iter().find(|p| p.number == 1).unwrap().description.as_deref(),
        Some("één"),
        "redo brought the gesture back"
    );
    assert_eq!(
        points.iter().find(|p| p.number == 2).unwrap().description.as_deref(),
        Some("twee")
    );
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 2,
        "the setup request and the gesture: two steps"
    );
}

/// S05c: the stage's bulk test — a best-effort gesture of 1,000
/// changes pipelined across several requests that join one open group lands
/// exactly one undo step, and every item is applied or refused with a
/// reason.
#[test]
fn op_invoke_grouped_best_effort_bulk_lands_exactly_one_undo_step() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    const POINTS: u32 = 1_000;
    const PER_REQUEST: usize = 250;
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1","entity.write.tin_surface@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>,
                 op_id: &'static str,
                 items: Vec<OpItem>,
                 undo: Option<OpUndo>,
                 apply: OpApply| {
        let request = OpRequest {
            request_id: 96,
            op_id: op_id.to_owned(),
            undo,
            apply,
            items,
        };
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        )
    };
    // The 1,000 points the bulk edit changes, created in four requests.
    let mut handles: Vec<document::Handle> = Vec::with_capacity(POINTS as usize);
    for batch in 0..(POINTS as usize / PER_REQUEST) {
        let items: Vec<OpItem> = (0..PER_REQUEST)
            .map(|slot| OpItem {
                item_id: slot as u32,
                args_json: r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#
                    .to_owned(),
            })
            .collect();
        let _ = batch;
        let PluginResponse::OpResult(created) = answer(
            &mut host,
            ocs_plugin_api::ops::OP_CREATE,
            items,
            Some(OpUndo {
                label: "bulk points".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            OpApply::AllOrNothing,
        ) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        for result in &created.results {
            assert!(
                matches!(&result.outcome, OpItemOutcome::Applied { .. }),
                "the point is created: {:?}",
                result.outcome
            );
        }
        for result in &created.results {
            match &result.outcome {
                OpItemOutcome::Applied { summary_json } => {
                    let summary: serde_json::Value =
                        serde_json::from_str(summary_json).unwrap();
                    handles.push(document::Handle::new(
                        u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
                    ));
                }
                other => panic!("expected an applied item, got {other:?}"),
            }
        }
    }
    assert_eq!(handles.len(), POINTS as usize);
    assert_eq!(document::classes::aec::civil::cogo_points(host.document()).len(), POINTS as usize);
    // The bulk edit: four pipelined best-effort requests of 250 items each,
    // every one joining the same open group. One item of the third request
    // is invalid and is refused with its reason while the rest apply.
    host.begin_undo_group("Bulk import");
    let steps_open = host.undo_stack_len();
    let revision = host.revision();
    let mut refused_seen = 0;
    for batch in 0..(POINTS as usize / PER_REQUEST) {
        let items: Vec<OpItem> = (0..PER_REQUEST)
            .map(|slot| {
                let index = batch * PER_REQUEST + slot;
                let writes = if index == 600 {
                    r#"[{"op":"set","path":"/civil/number","value":0}]"#.to_owned()
                } else {
                    format!(
                        r#"[{{"op":"set","path":"/civil/description","value":"bulk {index}"}}]"#
                    )
                };
                OpItem {
                    item_id: slot as u32,
                    args_json: format!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":{writes}}}"#,
                        handles[index].value(),
                        revision
                    ),
                }
            })
            .collect();
        let PluginResponse::OpResult(response) = answer(
            &mut host,
            ocs_plugin_api::ops::OP_UPDATE,
            items,
            Some(OpUndo {
                label: "Bulk import".to_owned(),
                mode: OpUndoMode::JoinExisting,
            }),
            OpApply::BestEffort,
        ) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        assert_eq!(response.results.len(), PER_REQUEST);
        let step = response.undo_step.as_ref().expect("the group's step");
        assert_eq!(step.label, "Bulk import");
        for (slot, result) in response.results.iter().enumerate() {
            let index = batch * PER_REQUEST + slot;
            if index == 600 {
                assert!(
                    matches!(
                        &result.outcome,
                        OpItemOutcome::Rejected { code, .. } if code == "InvalidParams"
                    ),
                    "the invalid item is refused with its reason: {:?}",
                    result.outcome
                );
                refused_seen += 1;
            } else {
                assert!(
                    matches!(&result.outcome, OpItemOutcome::Applied { .. }),
                    "item {index} applies: {:?}",
                    result.outcome
                );
            }
        }
    }
    assert_eq!(refused_seen, 1, "exactly the one invalid item is refused");
    assert_eq!(
        host.undo_stack_len(),
        steps_open,
        "no step lands while the group is held"
    );
    host.end_undo_group();
    assert_eq!(
        host.undo_stack_len(),
        steps_open + 1,
        "the 1,000-change gesture lands exactly one undo step"
    );
    let points = document::classes::aec::civil::cogo_points(host.document());
    assert_eq!(
        points.iter().filter(|p| p.description.as_deref() == Some("bulk 0")).count(),
        1
    );
    assert_eq!(
        points.iter().filter(|p| p.description.is_some()).count(),
        POINTS as usize - 1,
        "999 items applied, the refused one did not"
    );
    // Undo removes the whole bulk gesture in its one step.
    drop(host);
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    let points = document::classes::aec::civil::cogo_points(host.document());
    assert!(
        points.iter().all(|p| p.description.is_none()),
        "undo removed the whole bulk gesture"
    );
    assert_eq!(points.len(), POINTS as usize, "the created points stay");
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 4,
        "the four create requests: four steps"
    );
}
