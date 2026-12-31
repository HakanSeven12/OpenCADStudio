//! Undo, redo and rollback of update and delete requests.

use super::*;

/// API v47, S05b: undo and redo of `entity.update@1` through the host
/// dispatch restore every changed field — the point's number, position,
/// description and name, the group's name, description and member list —
/// field by field against the state before the request and after it.
#[test]
fn op_invoke_entity_update_step_undo_and_redo_restore_every_field() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, op_id: &'static str, items: Vec<OpItem>| {
        let request = OpRequest {
            request_id: 97,
            op_id: op_id.to_owned(),
            undo: Some(OpUndo {
                label: "Plugin change".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            apply: OpApply::AllOrNothing,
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
    let set = |path: &str, value: &str| {
        format!(r#"{{"op":"set","path":"{path}","value":{value}}}"#)
    };
    let update_item = |host: &HostSession<'_>, handle: document::Handle, writes: &[String]| {
        format!(
            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{}]}}"#,
            handle.value(),
            host.revision(),
            writes.join(",")
        )
    };
    // The point and the group in their state before the change.
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(
                1,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/number":7,"#,
                    r#""/civil/position":[10,20,30],"/civil/description":"old"}}"#
                )
                .to_owned(),
            ),
            item(
                2,
                r#"{"kind":"cogo_point","params":{"/civil/number":8,"/civil/position":[4,5,6]}}"#
                    .to_owned(),
            ),
        ],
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
    let point = handle_of(&created.results[0].outcome);
    let _other = handle_of(&created.results[1].outcome);
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![item(
            1,
            concat!(
                r#"{"kind":"point_group","params":{"/civil/name":"G","#,
                r#""/civil/description":"old ones","/civil/point_numbers":[7,8]}}"#
            )
            .to_owned(),
        )],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let group = handle_of(&created.results[0].outcome);
    // What the fields carry before, after, and at each reading.
    let point_state = |host: &HostSession<'_>, handle: document::Handle| {
        let number = match host.document().get_entity(handle) {
            Some(document::EntityType::Extended(extended)) => match &extended.data {
                document::entities::ExtendedEntityData::Civil(data) => data.cogo_point_number(),
                other => panic!("the point's arch record, got {other:?}"),
            },
            other => panic!("the point's entity, got {other:?}"),
        };
        let record = document::classes::aec::civil::cogo_points(host.document())
            .into_iter()
            .find(|p| Some(p.number) == number)
            .expect("the point in the database");
        (
            record.number,
            record.position.x,
            record.position.y,
            record.position.z,
            record.description.clone(),
            record.name.clone(),
        )
    };
    let group_state = |host: &HostSession<'_>, handle: document::Handle| {
        match host.document().objects.get(&handle) {
            Some(document::objects::ObjectType::Civil(record)) => {
                let decoded = record.decode();
                (
                    decoded.strings.first().cloned().unwrap_or_default(),
                    decoded.strings.get(1).cloned().unwrap_or_default(),
                    record.point_group_numbers(),
                )
            }
            other => panic!("the group's object, got {other:?}"),
        }
    };
    let before_point = point_state(&host, point);
    let before_group = group_state(&host, group);
    assert_eq!(
        before_point,
        (7, 10.0, 20.0, 30.0, Some("old".to_owned()), None),
        "the state the test starts from"
    );
    assert_eq!(
        before_group,
        ("G".to_owned(), "old ones".to_owned(), vec![7, 8])
    );
    // One request changes every field of both objects; the renumber takes
    // the point out of the group, which keeps the other member.
    let items = vec![
        item(
            1,
            update_item(
                &host,
                point,
                &[
                    set("/civil/number", "9"),
                    set("/civil/position", "[1,2,5]"),
                    set("/civil/description", r#""new""#),
                    set("/civil/name", r#""Nine""#),
                ],
            ),
        ),
        item(
            2,
            update_item(
                &host,
                group,
                &[
                    set("/civil/name", r#""H""#),
                    set("/civil/description", r#""new ones""#),
                    set("/civil/point_numbers", "[8]"),
                ],
            ),
        ),
    ];
    let PluginResponse::OpResult(changed) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(changed.undo_step.is_some(), "both items apply");
    let after_point = point_state(&host, point);
    let after_group = group_state(&host, group);
    assert_eq!(
        after_point,
        (9, 1.0, 2.0, 5.0, Some("new".to_owned()), Some("Nine".to_owned()))
    );
    assert_eq!(after_group, ("H".to_owned(), "new ones".to_owned(), vec![8]));
    drop(host);
    // Undo restores every field of both objects.
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert_eq!(point_state(&host, point), before_point, "undo: the point");
    assert_eq!(group_state(&host, group), before_group, "undo: the group");
    drop(host);
    // Redo brings the change back, field by field.
    app.redo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert_eq!(point_state(&host, point), after_point, "redo: the point");
    assert_eq!(group_state(&host, group), after_group, "redo: the group");
}

/// API v47, S05b: undo and redo of `entity.delete@1` with the cascade: the
/// removed point and the groups' member lists come back field by field —
/// here after a renumber in the request before, so the member list the
/// cascade left is the one the overlay validated.
#[test]
fn op_invoke_entity_delete_cascade_step_undo_and_redo_restore_the_group() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, op_id: &'static str, items: Vec<OpItem>| {
        let request = OpRequest {
            request_id: 98,
            op_id: op_id.to_owned(),
            undo: Some(OpUndo {
                label: "Plugin delete".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            apply: OpApply::AllOrNothing,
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
    let set = |path: &str, value: &str| {
        format!(r#"{{"op":"set","path":"{path}","value":{value}}}"#)
    };
    let update_item = |host: &HostSession<'_>, handle: document::Handle, writes: &[String]| {
        format!(
            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{}]}}"#,
            handle.value(),
            host.revision(),
            writes.join(",")
        )
    };
    let delete_item = |host: &HostSession<'_>, handle: document::Handle| {
        format!(
            r#"{{"ref":"{:X}","expected_rev":{},"cascade":true}}"#,
            handle.value(),
            host.revision()
        )
    };
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(
                1,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/number":7,"#,
                    r#""/civil/position":[1,2,null]}}"#
                )
                .to_owned(),
            ),
            item(
                2,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/number":8,"#,
                    r#""/civil/position":[3,4,null]}}"#
                )
                .to_owned(),
            ),
            item(
                3,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/number":9,"#,
                    r#""/civil/position":[5,6,null]}}"#
                )
                .to_owned(),
            ),
        ],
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
    let seven = handle_of(&created.results[0].outcome);
    let eight = handle_of(&created.results[1].outcome);
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![item(
            1,
            concat!(
                r#"{"kind":"point_group","params":{"/civil/name":"G","#,
                r#""/civil/point_numbers":[7,8,9]}}"#
            )
            .to_owned(),
        )],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let group = handle_of(&created.results[0].outcome);
    let numbers = |host: &HostSession<'_>, handle: document::Handle| -> Vec<u32> {
        match host.document().objects.get(&handle) {
            Some(document::objects::ObjectType::Civil(record)) => record.point_group_numbers(),
            other => panic!("the group's object, got {other:?}"),
        }
    };
    let point_numbers = |host: &HostSession<'_>| -> Vec<u32> {
        let mut numbers: Vec<u32> = document::classes::aec::civil::cogo_points(host.document())
            .iter()
            .map(|p| p.number)
            .collect();
        numbers.sort_unstable();
        numbers
    };
    // The renumber first, in its own request: the point write re-resolves
    // every named group's member list against the database, so the group's
    // stored list loses the old number.
    let items = vec![item(
        1,
        update_item(&host, seven, &[set("/civil/number", "10")]),
    )];
    let PluginResponse::OpResult(renamed) = answer(&mut host, ocs_plugin_api::ops::OP_UPDATE, items)
    else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(renamed.undo_step.is_some());
    let before_numbers = numbers(&host, group);
    let before_points = point_numbers(&host);
    assert_eq!(before_numbers, vec![8, 9], "the renumber's resolution");
    // The delete with the cascade: the list is rewritten against the
    // renumbered drawing and the point is removed.
    let items = vec![item(1, delete_item(&host, eight))];
    let PluginResponse::OpResult(deleted) = answer(&mut host, ocs_plugin_api::ops::OP_DELETE, items)
    else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(deleted.undo_step.is_some());
    let after_numbers = numbers(&host, group);
    let after_points = point_numbers(&host);
    assert_eq!(after_numbers, vec![9], "the cascade keeps the live member");
    assert_eq!(after_points, vec![9, 10]);
    drop(host);
    // Undo restores the group's list and the point.
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert_eq!(numbers(&host, group), before_numbers, "undo: the group's list");
    assert_eq!(point_numbers(&host), before_points, "undo: the points");
    assert!(host.document().get_entity(eight).is_some(), "undo: the point back");
    drop(host);
    // Redo removes again, against the same state.
    app.redo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert_eq!(numbers(&host, group), after_numbers, "redo: the group's list");
    assert_eq!(point_numbers(&host), after_points, "redo: the points");
}

/// API v47, S05b: the guarded rollback the update and delete ops share
/// with the create op undoes the request's own group whole while it is
/// open: the write inside the group is gone, no undo entry and no redo
/// entry stay behind, and a step below (here the step an applied update
/// opened) is untouched.
#[test]
fn op_invoke_entity_update_and_delete_rollback_leaves_no_step_behind() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, op_id: &'static str, items: Vec<OpItem>| {
        let request = OpRequest {
            request_id: 99,
            op_id: op_id.to_owned(),
            undo: Some(OpUndo {
                label: "Plugin write".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            apply: OpApply::AllOrNothing,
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
    // A step below the rollback: an applied update, the way the host's own
    // commands would have left the drawing.
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![item(
            1,
            r#"{"kind":"cogo_point","params":{"/civil/number":7,"/civil/position":[1,2,null]}}"#
                .to_owned(),
        )],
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
    let point = handle_of(&created.results[0].outcome);
    let update_items = vec![item(
        1,
        format!(
            concat!(
                r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                r#""path":"/civil/description","value":"kept"}}]}}"#
            ),
            point.value(),
            host.revision()
        ),
    )];
    let PluginResponse::OpResult(changed) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        update_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(changed.undo_step.is_some(), "the step below is the update's");
    drop(host);
    let after_update = app.tabs[0].history.undo_stack.len();
    let points_before = document::classes::aec::civil::cogo_points(&app.tabs[0].scene.session.document)
        .into_iter()
        .find(|p| p.number == 7)
        .expect("the point stays");
    assert_eq!(points_before.description.as_deref(), Some("kept"));
    // A write inside a request's group — the way an update's or delete's
    // records sit in the group when a later item fails — and the rollback:
    // the group is undone whole, no entry stays, the step below stays.
    let mut host = HostSession::new(&mut app, 0);
    host.begin_undo_group("Plugin change");
    let line = host.add_entity(document::EntityType::Line(document::entities::Line::new()));
    assert_ne!(line, document::Handle::NULL, "the group's entity is added");
    host.op_write_rollback();
    assert!(
        host.document().get_entity(line).is_none(),
        "the rollback restores the drawing"
    );
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        after_update,
        "no undo entry stays behind"
    );
    assert!(
        app.tabs[0].history.take_redo().is_empty(),
        "no redo entry stays behind"
    );
    let host = HostSession::new(&mut app, 0);
    let points = document::classes::aec::civil::cogo_points(host.document());
    let kept = points.iter().find(|p| p.number == 7).expect("the point stays");
    assert_eq!(
        kept.description.as_deref(),
        Some("kept"),
        "the step below is untouched"
    );
}

/// API v47, S05b (review): a request whose items all apply but change
/// nothing — every write equal to the stored value — is answered with
/// `undo_step: None` (the history drops the group that closed empty), the
/// undo stack keeps its depth and the drawing its revision; a request that
/// changes at least one value opens the step and reports it.
#[test]
fn op_invoke_entity_update_no_op_writes_open_no_undo_step() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, op_id: &'static str, items: Vec<OpItem>| {
        let request = OpRequest {
            request_id: 102,
            op_id: op_id.to_owned(),
            undo: Some(OpUndo {
                label: "Plugin change".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            apply: OpApply::AllOrNothing,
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
    let set = |path: &str, value: &str| {
        format!(r#"{{"op":"set","path":"{path}","value":{value}}}"#)
    };
    let update_item = |host: &HostSession<'_>, handle: document::Handle, writes: &[String]| {
        format!(
            r#"{{"ref":"{:X}","expected_rev":{},"writes":[{}]}}"#,
            handle.value(),
            host.revision(),
            writes.join(",")
        )
    };
    // The point and the group in the state the no-op request will repeat.
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(
                1,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/number":7,"#,
                    r#""/civil/position":[1,2,5],"/civil/description":"same"}}"#
                )
                .to_owned(),
            ),
        ],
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
    let point = handle_of(&created.results[0].outcome);
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![item(
            1,
            concat!(
                r#"{"kind":"point_group","params":{"/civil/name":"G","#,
                r#""/civil/description":"same","/civil/point_numbers":[7]}}"#
            )
            .to_owned(),
        )],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let group = handle_of(&created.results[0].outcome);
    // The no-op request: every write equals the stored value — the point's
    // own number (a no-op write the apply skips) and the group's member
    // list and description. Both items are served, but the request changes
    // nothing: no step opens and none is reported.
    let revision_before = host.revision();
    let items = vec![
        item(1, update_item(&host, point, &[set("/civil/number", "7")])),
        item(
            2,
            update_item(
                &host,
                group,
                &[
                    set("/civil/point_numbers", "[7]"),
                    set("/civil/description", r#""same""#),
                ],
            ),
        ),
    ];
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    for result in &response.results {
        assert!(
            matches!(&result.outcome, OpItemOutcome::Applied { .. }),
            "the item is served: {:?}",
            result.outcome
        );
    }
    assert_eq!(
        response.undo_step, None,
        "the request that changed nothing reports no step"
    );
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 2,
        "the empty group is not on the stack"
    );
    let mut host = HostSession::new(&mut app, 0);
    assert_eq!(host.revision(), revision_before, "nothing changed");
    // A request that changes one value opens the step and reports it.
    let items = vec![item(
        1,
        update_item(&host, point, &[set("/civil/description", r#""changed""#)]),
    )];
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Applied { .. }
    ));
    assert!(response.undo_step.is_some(), "the change opens the step");
    drop(host);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 3);
}
