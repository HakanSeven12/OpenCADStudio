//! Objects changed and erased through op requests.

use super::*;

/// API v47, S05b: `entity.update@1` through the host dispatch changes a
/// COGO point (position, description, name — and the number, which the
/// group's member list then names) and a point group (name, description,
/// member numbers), answers each item with a summary naming the object,
/// its kind and the drawing's revision, and covers each request with
/// exactly one labeled undo step — the tab's undo stack grows by exactly
/// one per request, and the reads answer the changed values back.
#[test]
fn op_invoke_entity_update_changes_a_point_and_a_group_in_one_undo_step() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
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
    let answer = |host: &mut HostSession<'_>, op_id: &'static str, items: Vec<OpItem>| {
        let request = OpRequest {
            request_id: 91,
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
    // The points and the group to change: the group's member number must
    // exist when its item is validated, so the points come first.
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(
                1,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/position":[10,20,30],"#,
                    r#""/civil/number":7}}"#
                )
                .to_owned(),
            ),
            item(
                2,
                concat!(
                    r#"{"kind":"cogo_point","params":{"/civil/position":[40,50,60],"#,
                    r#""/civil/number":8}}"#
                )
                .to_owned(),
            ),
        ],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let point = handle_of(&created.results[0].outcome);
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![item(
            1,
            concat!(
                r#"{"kind":"point_group","params":{"/civil/name":"Testers","#,
                r#""/civil/description":"the first ones","/civil/point_numbers":[7,8]}}"#
            )
            .to_owned(),
        )],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let group = handle_of(&created.results[0].outcome);
    // One request changes the point and the group together, under one
    // labeled undo step; the group's member list stays as it is (the point
    // keeps its number here).
    let revision_before = host.revision();
    let change_items = vec![
        item(
            1,
            update_item(
                &host,
                point,
                &[
                    set("/civil/position", "[1,2,5]"),
                    set("/civil/description", r#""flag""#),
                    set("/civil/name", r#""P eight""#),
                ],
            ),
        ),
        item(
            2,
            update_item(
                &host,
                group,
                &[
                    set("/civil/name", r#""Renamed""#),
                    set("/civil/description", r#""the changed ones""#),
                ],
            ),
        ),
    ];
    let PluginResponse::OpResult(changed) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        change_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &changed.results[0].outcome,
        OpItemOutcome::Applied { .. }
    ));
    assert!(matches!(
        &changed.results[1].outcome,
        OpItemOutcome::Applied { .. }
    ));
    let step = changed.undo_step.as_ref().expect("one undo step");
    assert_eq!(step.label, "Plugin change");
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 3,
        "one undo step for the request (the two creates came before)"
    );
    let mut host = HostSession::new(&mut app, 0);
    let summary = |outcome: &OpItemOutcome| -> serde_json::Value {
        match outcome {
            OpItemOutcome::Applied { summary_json } => {
                serde_json::from_str(summary_json).expect("summary JSON")
            }
            other => panic!("expected an applied item, got {other:?}"),
        }
    };
    let point_summary = summary(&changed.results[0].outcome);
    let group_summary = summary(&changed.results[1].outcome);
    assert_eq!(point_summary["kind"], "cogo_point");
    assert_eq!(point_summary["ref"], format!("{:X}", point.value()));
    assert_eq!(group_summary["kind"], "point_group");
    assert_eq!(group_summary["ref"], format!("{:X}", group.value()));
    assert_eq!(
        point_summary["rev"],
        host.revision(),
        "the summary names the revision a following read answers with"
    );
    assert!(host.revision() > revision_before, "the drawing moved");
    // The values are in the drawing, and the reads answer them back.
    let points = document::classes::aec::civil::cogo_points(host.document());
    let changed_point = points.iter().find(|p| p.number == 7).expect("point 7");
    assert_eq!(
        (changed_point.position.x, changed_point.position.y, changed_point.position.z),
        (1.0, 2.0, 5.0)
    );
    assert_eq!(changed_point.description.as_deref(), Some("flag"));
    assert_eq!(changed_point.name.as_deref(), Some("P eight"));
    // The number next: a change in its own request, so the group's member
    // list is not written beside a renumber it cannot see. The renumber
    // takes the point out of the group, which keeps the other member.
    let rename_items = vec![item(
        1,
        update_item(&host, point, &[set("/civil/number", "9")]),
    )];
    let PluginResponse::OpResult(renamed) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        rename_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &renamed.results[0].outcome,
        OpItemOutcome::Applied { .. }
    ));
    assert!(renamed.undo_step.is_some());
    drop(host);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 4);
    let mut host = HostSession::new(&mut app, 0);
    let points = document::classes::aec::civil::cogo_points(host.document());
    assert!(
        points.iter().any(|p| p.number == 9) && points.iter().all(|p| p.number != 7),
        "the point sits under its new number"
    );
    match host.document().get_entity(point) {
        Some(document::EntityType::Extended(extended)) => match &extended.data {
            document::entities::ExtendedEntityData::Civil(data) => {
                assert_eq!(data.cogo_point_number(), Some(9), "the record follows");
            }
            other => panic!("the point's arch record, got {other:?}"),
        },
        other => panic!("the changed point's entity, got {other:?}"),
    }
    // The group's member list last, naming the point's new number.
    let relist_items = vec![item(
        1,
        update_item(&host, group, &[set("/civil/point_numbers", "[9]")]),
    )];
    let PluginResponse::OpResult(relisted) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        relist_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &relisted.results[0].outcome,
        OpItemOutcome::Applied { .. }
    ));
    assert!(relisted.undo_step.is_some());
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 5,
        "one undo step per request"
    );
    let host = HostSession::new(&mut app, 0);
    let group_record = match host.document().objects.get(&group) {
        Some(document::objects::ObjectType::Civil(record)) => record,
        other => panic!("the changed group's object, got {other:?}"),
    };
    assert_eq!(group_record.dxf_name, "AECC_POINT_PG");
    assert_eq!(group_record.point_group_numbers(), vec![9]);
}

/// API v47, S05b: `entity.update@1` refuses every rule through the host
/// dispatch — an unknown item key, a write op that is not `set`, a path the
/// catalog does not list, a record-part field, a host-assigned handle, a
/// write without its op or with an unknown key, an empty or missing writes
/// list, a missing, mistyped or wrong `expected_rev` (a `Conflict` naming
/// both revisions), a kind no change is served for, the read-only
/// alignment kind, an unknown handle, a ref that is no handle text, and
/// the catalog's value rules — and the request-shape rules: no undo
/// settings, a blank label, `JoinExisting` without an open group, the total
/// write cap, and a caller without the capability. An all-refused request,
/// and a request with one refused item beside a valid one, change nothing
/// and open no undo step.
#[test]
fn op_invoke_entity_update_refuses_every_rule_before_anything_applies() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{
        OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode, MAX_UPDATE_WRITES,
    };
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.point_group@1","entity.write.tin_surface@1""#,
            r#","entity.write.alignment@1"]}"#,
        ),
    );
    let _limited = crate::plugin::writes::install_test_declarations(
        "test.limited.plugin",
        r#"{"capabilities":["entity.write.tin_surface@1"]}"#,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>,
                  plugin_id: &str,
                  op_id: &'static str,
                  items: Vec<OpItem>,
                  undo: Option<OpUndo>,
                  apply: OpApply| {
        let request = OpRequest {
            request_id: 92,
            op_id: op_id.to_owned(),
            undo,
            apply,
            items,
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
    let item = |item_id: u32, args_json: String| OpItem { item_id, args_json };
    let auto = || OpUndo {
        label: "Plugin change".to_owned(),
        mode: OpUndoMode::Auto,
    };
    // The objects: two points (the drawing numbers them 1 and 2), a group
    // over the first, a surface, and an alignment the host's own test
    // helper makes.
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        "test.civil.plugin",
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(1, r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#.to_owned()),
            item(2, r#"{"kind":"cogo_point","params":{"/civil/position":[3,4,null]}}"#.to_owned()),
        ],
        Some(auto()),
        OpApply::AllOrNothing,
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
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        "test.civil.plugin",
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(
                1,
                concat!(
                    r#"{"kind":"point_group","params":{"/civil/name":"Testers","#,
                    r#""/civil/point_numbers":[1]}}"#
                )
                .to_owned(),
            ),
            item(
                2,
                r#"{"kind":"tin_surface","params":{"/civil/name":"Design"}}"#.to_owned(),
            ),
        ],
        Some(auto()),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let group = handle_of(&created.results[0].outcome);
    let surface = handle_of(&created.results[1].outcome);
    let alignment =
        crate::plugin::reads::test_support::alignment(host.document_mut(), "AL");
    // The per-item refusals, one rule each, all in one all-refused request.
    let rev = host.revision();
    let write = |path: &str, value: &str| {
        format!(r#"{{"op":"set","path":"{path}","value":{value}}}"#)
    };
    let item_json = |handle: document::Handle, tail: String| {
        format!(r#"{{"ref":"{:X}","expected_rev":{rev}{tail}}}"#, handle.value())
    };
    let writes = |list: String| format!(r#","writes":[{list}]"#);
    let refusal = OpRequest {
        request_id: 92,
        op_id: ocs_plugin_api::ops::OP_UPDATE.to_owned(),
        undo: Some(auto()),
        apply: OpApply::AllOrNothing,
        items: vec![
            // 0: an unknown top-level item key.
            item(
                0,
                item_json(
                    first,
                    format!(
                        ",\"writes\":[{}],\"from_entity\":{{\"ref\":\"1F\"}}",
                        write("/civil/description", r#""x""#)
                    ),
                ),
            ),
            // 1: an op that is not served.
            item(
                1,
                item_json(
                    first,
                    writes(r#"{"op":"remove","path":"/civil/description"}"#.to_owned()),
                ),
            ),
            // 2: a path the catalog does not list.
            item(
                2,
                item_json(first, writes(write("/civil/glyph", r#""x""#))),
            ),
            // 3: a record-part field, writable in the catalog.
            item(
                3,
                item_json(first, writes(write("/common/layer", r#""Walls""#))),
            ),
            // 4: a host-assigned handle path.
            item(
                4,
                item_json(first, writes(write("/common/handle", r#""1F""#))),
            ),
            // 5: a write without its op.
            item(
                5,
                item_json(
                    first,
                    writes(r#"{"path":"/civil/description","value":"x"}"#.to_owned()),
                ),
            ),
            // 6: a write with an unknown key.
            item(
                6,
                item_json(
                    first,
                    writes(
                        r#"{"op":"set","path":"/civil/description","value":"x","where":{}}"#
                            .to_owned(),
                    ),
                ),
            ),
            // 7: an empty writes list.
            item(7, item_json(first, r#","writes":[]"#.to_owned())),
            // 8: no expected revision.
            item(
                8,
                format!(
                    r#"{{"ref":"{:X}","writes":[{}]}}"#,
                    first.value(),
                    write("/civil/description", r#""x""#)
                ),
            ),
            // 9: a mistyped expected revision.
            item(9, item_json(first, r#","expected_rev":"0""#.to_owned())),
            // 10: a revision the drawing is not at.
            item(10, item_json(first, format!(",\"expected_rev\":{}", rev + 1))),
            // 11: a kind no change is served for.
            item(
                11,
                item_json(surface, writes(write("/civil/name", r#""T""#))),
            ),
            // 12: the read-only alignment kind.
            item(
                12,
                item_json(alignment, writes(write("/civil/name", r#""A""#))),
            ),
            // 13: a handle that names nothing of a registered kind.
            item(
                13,
                item_json(
                    document::Handle::new(0x1F),
                    writes(write("/civil/name", r#""x""#)),
                ),
            ),
            // 14: a ref that is no handle text.
            item(
                14,
                format!(
                    r#"{{"ref":"zz","expected_rev":{rev},"writes":[{}]}}"#,
                    write("/civil/name", r#""x""#)
                ),
            ),
            // 15: a style reference the catalog marks read-only.
            item(
                15,
                item_json(group, writes(write("/civil/point_style", r#""1F""#))),
            ),
            // 16: a point number of 0.
            item(16, item_json(first, writes(write("/civil/number", "0")))),
            // 17: a number another point already has.
            item(17, item_json(second, writes(write("/civil/number", "1")))),
            // 18: a blank point name.
            item(
                18,
                item_json(first, writes(write("/civil/name", r#""   ""#))),
            ),
            // 19: the automatic group's name.
            item(
                19,
                item_json(group, writes(write("/civil/name", r#""_all points""#))),
            ),
            // 20: a member number of 0.
            item(
                20,
                item_json(group, writes(write("/civil/point_numbers", "[0]"))),
            ),
        ],
    };
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        "test.civil.plugin",
        ocs_plugin_api::ops::OP_UPDATE,
        refusal.items,
        Some(auto()),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert_eq!(response.results.len(), 21);
    let codes: Vec<String> = response
        .results
        .iter()
        .map(|result| match &result.outcome {
            OpItemOutcome::Rejected { code, .. } => code.clone(),
            other => panic!("every item is refused, got {other:?}"),
        })
        .collect();
    assert_eq!(codes[0], "InvalidRequest", "the unknown item key");
    for index in [1, 2, 3, 4, 5, 6, 15, 16, 17, 18, 19, 20] {
        assert_eq!(codes[index], "InvalidParams", "item {index}");
    }
    for index in [7, 8, 9, 14] {
        assert_eq!(codes[index], "InvalidRequest", "item {index}");
    }
    assert_eq!(codes[10], "Conflict", "the wrong revision");
    assert_eq!(codes[11], "NotServedByUpdate", "the surface");
    assert_eq!(codes[12], "NotWritable", "the alignment");
    assert_eq!(codes[13], "UnknownHandle", "the bare handle");
    let errors = |index: usize| match &response.results[index].outcome {
        OpItemOutcome::Rejected { field_errors, .. } => field_errors.clone(),
        other => panic!("expected a refused item, got {other:?}"),
    };
    assert_eq!(errors(0)[0].path, "/from_entity");
    assert_eq!(errors(1)[0].code, "UnsupportedOp");
    assert_eq!(errors(2)[0].code, "UnknownField");
    assert_eq!(errors(2)[0].path, "/civil/glyph");
    assert_eq!(errors(3)[0].code, "NotServedByUpdate");
    assert_eq!(errors(3)[0].path, "/common/layer");
    assert_eq!(errors(4)[0].code, "HostAssignedField");
    assert_eq!(errors(5)[0].code, "MissingField");
    assert_eq!(errors(6)[0].code, "UnknownKey");
    assert_eq!(errors(6)[0].path, "/writes/0/where");
    assert_eq!(errors(7)[0].path, "/writes");
    assert_eq!(errors(8)[0].path, "/expected_rev");
    assert_eq!(errors(8)[0].code, "MissingField");
    assert_eq!(errors(9)[0].code, "InvalidRevision");
    assert!(errors(10).is_empty(), "the conflict names both revisions in its reason");
    match &response.results[10].outcome {
        OpItemOutcome::Rejected { message, .. } => {
            assert!(
                message.contains(&format!("expects revision {}", rev + 1))
                    && message.contains(&format!("at revision {rev}")),
                "{message}"
            );
        }
        other => panic!("expected a refused item, got {other:?}"),
    }
    assert_eq!(errors(15)[0].code, "ReadOnlyField");
    assert_eq!(errors(17)[0].code, "NumberInUse");
    assert_eq!(errors(19)[0].code, "InvalidValue");
    assert_eq!(response.undo_step, None);
    // One refused item beside a valid one: nothing is applied, and the
    // valid item is answered with the all-or-nothing note.
    let mixed = vec![
        item(
            1,
            item_json(first, writes(write("/civil/description", r#""changed""#))),
        ),
        item(2, item_json(first, writes(write("/civil/glyph", r#""x""#)))),
    ];
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        "test.civil.plugin",
        ocs_plugin_api::ops::OP_UPDATE,
        mixed,
        Some(auto()),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "RequestNotApplied"
    ));
    assert!(matches!(
        &response.results[1].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "InvalidParams"
    ));
    assert_eq!(response.undo_step, None);
    // The request-shape rules: undo settings with a label, `Auto`, no
    // plugin group open, and the total write cap. Best effort is allowed
    // for the update op (its own flow judges it, below); a join without an
    // open group is refused with a reason.
    let valid = vec![item(
        1,
        item_json(first, writes(write("/civil/description", r#""x""#))),
    )];
    for (undo, apply, expected) in [
        (None, OpApply::AllOrNothing, "UndoRequired"),
        (
            Some(OpUndo {
                label: "   ".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            OpApply::AllOrNothing,
            "UndoLabelRequired",
        ),
        (
            Some(OpUndo {
                label: "join".to_owned(),
                mode: OpUndoMode::JoinExisting,
            }),
            OpApply::AllOrNothing,
            "NoOpenGroup",
        ),
    ] {
        let PluginResponse::OpResult(response) = answer(
            &mut host,
            "test.civil.plugin",
            ocs_plugin_api::ops::OP_UPDATE,
            valid.clone(),
            undo,
            apply,
        ) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Rejected { code, .. } if code == expected
        ));
        assert_eq!(response.undo_step, None);
    }
    let many = std::iter::repeat_n(
        write("/civil/description", r#""x""#),
        MAX_UPDATE_WRITES + 1,
    )
    .collect::<Vec<_>>()
    .join(",");
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        "test.civil.plugin",
        ocs_plugin_api::ops::OP_UPDATE,
        vec![item(1, item_json(first, format!(",\"writes\":[{many}]")))],
        Some(auto()),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "TooManyWrites"
    ));
    // A caller whose declarations lack the kind's capability.
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        "test.limited.plugin",
        ocs_plugin_api::ops::OP_UPDATE,
        valid,
        Some(auto()),
        OpApply::AllOrNothing,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "WriteNotAllowed"
    ));
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 2,
        "only the two create requests opened steps"
    );
    let points = document::classes::aec::civil::cogo_points(&app.tabs[0].scene.session.document);
    assert_eq!(points.len(), 2);
    assert!(points.iter().all(|p| p.description.is_none()), "nothing changed");
}

/// API v47, S05b: the cross-item rules of `entity.update@1` and
/// `entity.delete@1` through the host dispatch: two items naming the same
/// `ref` (a point updated and deleted in one request cannot arise — one
/// request drives one op), two renames that differ only in case, a point
/// number two items claim, and a number another item frees (which the
/// drawing still lists while the request is validated). The later claim
/// carries the refusal, the earlier items are answered with the
/// all-or-nothing note, and nothing changes and no step opens.
#[test]
fn op_invoke_entity_update_and_delete_cross_item_claims_are_refused_per_item() {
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
            request_id: 93,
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
    // Points 1-4, and the groups Alpha over 1 and 3 and Beta over 2 and 3.
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(1, r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#.to_owned()),
            item(2, r#"{"kind":"cogo_point","params":{"/civil/position":[3,4,null]}}"#.to_owned()),
            item(3, r#"{"kind":"cogo_point","params":{"/civil/position":[5,6,null]}}"#.to_owned()),
            item(4, r#"{"kind":"cogo_point","params":{"/civil/position":[7,8,null]}}"#.to_owned()),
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
    let first = handle_of(&created.results[0].outcome);
    let second = handle_of(&created.results[1].outcome);
    let spare = handle_of(&created.results[3].outcome);
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![
            item(
                1,
                concat!(
                    r#"{"kind":"point_group","params":{"/civil/name":"Alpha","#,
                    r#""/civil/point_numbers":[1,3]}}"#
                )
                .to_owned(),
            ),
            item(
                2,
                concat!(
                    r#"{"kind":"point_group","params":{"/civil/name":"Beta","#,
                    r#""/civil/point_numbers":[2,3]}}"#
                )
                .to_owned(),
            ),
        ],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let group_a = handle_of(&created.results[0].outcome);
    let group_b = handle_of(&created.results[1].outcome);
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
            r#"{{"ref":"{:X}","expected_rev":{}}}"#,
            handle.value(),
            host.revision()
        )
    };
    // The cases: the same ref twice (update and delete), two renames that
    // differ only in case for groups and for points, a number two items
    // claim, and a number another item frees. Each carries the op whose
    // two items are refused.
    let cases: Vec<(&'static str, &'static str, String, String, &'static str)> = vec![
        (
            "the same ref in two update items",
            ocs_plugin_api::ops::OP_UPDATE,
            update_item(&host, first, &[set("/civil/description", r#""a""#)]),
            update_item(&host, first, &[set("/civil/description", r#""b""#)]),
            "DuplicateInRequest",
        ),
        (
            "the same ref in two delete items",
            ocs_plugin_api::ops::OP_DELETE,
            delete_item(&host, spare),
            delete_item(&host, spare),
            "DuplicateInRequest",
        ),
        (
            "two group renames that differ only in case",
            ocs_plugin_api::ops::OP_UPDATE,
            update_item(&host, group_a, &[set("/civil/name", r#""Gamma""#)]),
            update_item(&host, group_b, &[set("/civil/name", r#""GAMMA""#)]),
            "DuplicateInRequest",
        ),
        (
            "two point names that differ only in case",
            ocs_plugin_api::ops::OP_UPDATE,
            update_item(&host, first, &[set("/civil/name", r#""bravo""#)]),
            update_item(&host, second, &[set("/civil/name", r#""BRAVO""#)]),
            "DuplicateInRequest",
        ),
        (
            "a number two items claim",
            ocs_plugin_api::ops::OP_UPDATE,
            update_item(&host, first, &[set("/civil/number", "9")]),
            update_item(&host, second, &[set("/civil/number", "9")]),
            "DuplicateInRequest",
        ),
        (
            "a number another item frees",
            ocs_plugin_api::ops::OP_UPDATE,
            update_item(&host, first, &[set("/civil/number", "9")]),
            update_item(&host, second, &[set("/civil/number", "1")]),
            "NumberInUse",
        ),
    ];
    for (what, op_id, first_item, second_item, expected) in cases {
        let PluginResponse::OpResult(response) =
            answer(&mut host, op_id, vec![item(1, first_item), item(2, second_item)])
        else {
            panic!("an OpInvoke is answered with OpResult");
        };
        assert!(
            matches!(
                &response.results[0].outcome,
                OpItemOutcome::Rejected { code, .. } if code == "RequestNotApplied"
            ),
            "{what}: the valid item is answered with the note, got {:?}",
            response.results[0].outcome
        );
        let (code, _, errors) = match &response.results[1].outcome {
            OpItemOutcome::Rejected { code, message, field_errors } => {
                (code.clone(), message.clone(), field_errors.clone())
            }
            other => panic!("{what}: expected a refused item, got {other:?}"),
        };
        assert_eq!(code, "InvalidParams", "{what}");
        assert_eq!(errors[0].code, expected, "{what}");
        assert_eq!(response.undo_step, None, "{what}");
    }
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 2,
        "only the two create requests opened steps"
    );
    let host = HostSession::new(&mut app, 0);
    let names = |handle: document::Handle| {
        match host.document().objects.get(&handle) {
            Some(document::objects::ObjectType::Civil(record)) => record.decode().strings,
            other => panic!("the group's object, got {other:?}"),
        }
    };
    assert_eq!(names(group_a)[0], "Alpha", "the refused renames changed nothing");
    assert_eq!(names(group_b)[0], "Beta");
    let points = document::classes::aec::civil::cogo_points(host.document());
    assert_eq!(points.len(), 4, "every point stays");
    assert!(points.iter().all(|p| p.name.is_none()), "no name landed");
}

/// API v47, S05b: `entity.delete@1` through the host dispatch removes a
/// COGO point no named group lists; refuses the point that named groups
/// list with `HasDependents` naming the groups and the true count; and
/// with `cascade: true` removes the point from those groups with the
/// host's own setter in the same undo step — while a cascade that would
/// leave a group without members is refused, the setter refusing an empty
/// list. Each applying request covers exactly one undo step.
#[test]
fn op_invoke_entity_delete_serves_a_point_with_its_group_check_and_cascade() {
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
            request_id: 94,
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
    // Two points and three groups: two list both points, one holds only
    // the first, so it never lists the point the cascade removes.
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
        vec![
            item(
                1,
                concat!(
                    r#"{"kind":"point_group","params":{"/civil/name":"Listed","#,
                    r#""/civil/point_numbers":[7,8]}}"#
                )
                .to_owned(),
            ),
            item(
                2,
                concat!(
                    r#"{"kind":"point_group","params":{"/civil/name":"Second","#,
                    r#""/civil/point_numbers":[7,8]}}"#
                )
                .to_owned(),
            ),
            item(
                3,
                concat!(
                    r#"{"kind":"point_group","params":{"/civil/name":"Keeper","#,
                    r#""/civil/point_numbers":[7]}}"#
                )
                .to_owned(),
            ),
        ],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let listed = handle_of(&created.results[0].outcome);
    let second = handle_of(&created.results[1].outcome);
    let keeper = handle_of(&created.results[2].outcome);
    let delete_item = |host: &HostSession<'_>, handle: document::Handle, cascade: bool| {
        let cascade = if cascade { r#","cascade":true"# } else { "" };
        format!(
            r#"{{"ref":"{:X}","expected_rev":{}{cascade}}}"#,
            handle.value(),
            host.revision()
        )
    };
    // A point two groups list is refused without the cascade: the reason
    // names the groups and the true count.
    let revision_before = host.revision();
    let blocked_items = vec![item(1, delete_item(&host, eight, false))];
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_DELETE,
        blocked_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let (code, message, errors) = match &response.results[0].outcome {
        OpItemOutcome::Rejected { code, message, field_errors } => {
            (code.clone(), message.clone(), field_errors.clone())
        }
        other => panic!("expected a refused item, got {other:?}"),
    };
    assert_eq!(code, "HasDependents", "{message}");
    assert!(message.contains("2 point group(s)"), "{message}");
    assert!(message.contains("\"Listed\"") && message.contains("\"Second\""), "{message}");
    assert!(message.contains("cascade:true"), "{message}");
    assert_eq!(errors.len(), 2, "one field error per listing group");
    assert!(errors.iter().all(|error| error.code == "ListGroup"));
    assert_eq!(response.undo_step, None);
    drop(host);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 2);
    let mut host = HostSession::new(&mut app, 0);
    assert_eq!(host.revision(), revision_before, "nothing was removed");
    // With the cascade the point leaves both groups and is removed, all in
    // one undo step.
    let cascade_items = vec![item(1, delete_item(&host, eight, true))];
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_DELETE,
        cascade_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let summary = match &response.results[0].outcome {
        OpItemOutcome::Applied { summary_json } => {
            serde_json::from_str::<serde_json::Value>(summary_json).expect("summary JSON")
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    assert_eq!(summary["kind"], "cogo_point");
    assert_eq!(summary["ref"], format!("{:X}", eight.value()));
    assert_eq!(summary["number"], 8);
    assert_eq!(summary["groups"], 2, "the true count");
    assert_eq!(summary["groups_truncated"], false);
    let removed: Vec<String> = summary["removed_from_groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|handle| handle.as_str().unwrap().to_owned())
        .collect();
    assert!(removed.contains(&format!("{:X}", listed.value())));
    assert!(removed.contains(&format!("{:X}", second.value())));
    assert!(response.undo_step.is_some(), "one undo step");
    drop(host);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 3);
    let mut host = HostSession::new(&mut app, 0);
    assert!(host.revision() > revision_before, "the drawing moved");
    assert!(host.document().get_entity(eight).is_none(), "the point is gone");
    let numbers = |handle: document::Handle| -> Vec<u32> {
        match host.document().objects.get(&handle) {
            Some(document::objects::ObjectType::Civil(record)) => record.point_group_numbers(),
            other => panic!("the group's object, got {other:?}"),
        }
    };
    assert_eq!(numbers(listed), vec![7], "the group keeps its other member");
    assert_eq!(numbers(second), vec![7]);
    assert_eq!(numbers(keeper), vec![7], "the keeper never listed point 8");
    // A cascade that would leave a group without members is refused: the
    // host's setter refuses an empty member list.
    let revision_before = host.revision();
    let emptying_items = vec![item(1, delete_item(&host, seven, true))];
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_DELETE,
        emptying_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let (code, message, errors) = match &response.results[0].outcome {
        OpItemOutcome::Rejected { code, message, field_errors } => {
            (code.clone(), message.clone(), field_errors.clone())
        }
        other => panic!("expected a refused item, got {other:?}"),
    };
    assert_eq!(code, "CascadeFailed", "{message}");
    assert!(message.contains("empty"), "{message}");
    assert_eq!(errors[0].code, "GroupWouldEmpty");
    assert_eq!(response.undo_step, None);
    drop(host);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 3);
    let mut host = HostSession::new(&mut app, 0);
    assert_eq!(host.revision(), revision_before, "nothing was removed");
    // A point no named group lists is deleted plainly, and its summary
    // names its number and no groups.
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![item(
            1,
            concat!(
                r#"{"kind":"cogo_point","params":{"/civil/number":9,"#,
                r#""/civil/position":[7,8,null]}}"#
            )
            .to_owned(),
        )],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let nine = handle_of(&created.results[0].outcome);
    let revision_before = host.revision();
    let plain_items = vec![item(1, delete_item(&host, nine, false))];
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_DELETE,
        plain_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let summary = match &response.results[0].outcome {
        OpItemOutcome::Applied { summary_json } => {
            serde_json::from_str::<serde_json::Value>(summary_json).expect("summary JSON")
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    assert_eq!(summary["number"], 9);
    assert_eq!(summary["groups"], 0);
    assert_eq!(summary["removed_from_groups"], serde_json::json!([]));
    assert_eq!(summary["rev"], host.revision());
    assert!(response.undo_step.is_some());
    drop(host);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 5);
    let host = HostSession::new(&mut app, 0);
    assert!(host.revision() > revision_before);
    assert!(
        document::classes::aec::civil::cogo_points(host.document())
            .iter()
            .all(|p| p.number != 9),
        "the point is gone from the database"
    );
}

/// API v47, S05b: every text field of the change and delete ops survives
/// multi-byte text through the host dispatch — the point's description and
/// name, the group's name and description, the undo label of both ops, and
/// an unknown key answered back as a field error naming the key whole,
/// never a sliced character.
#[test]
fn op_invoke_entity_update_and_delete_text_fields_survive_multi_byte_text() {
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
    let answer_with =
        |host: &mut HostSession<'_>, op_id: &'static str, label: &str, items: Vec<OpItem>| {
            let request = OpRequest {
                request_id: 95,
                op_id: op_id.to_owned(),
                undo: Some(OpUndo {
                    label: label.to_owned(),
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
    // Two points and a group over both: the group keeps the second point
    // when the first is deleted with the cascade at the end.
    let PluginResponse::OpResult(created) = answer_with(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        "Anlegen é € 🚀",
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
    let PluginResponse::OpResult(created) = answer_with(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        "Anlegen é € 🚀",
        vec![item(
            1,
            concat!(
                r#"{"kind":"point_group","params":{"/civil/name":"Gruppé","#,
                r#""/civil/point_numbers":[7,8]}}"#
            )
            .to_owned(),
        )],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let group = handle_of(&created.results[0].outcome);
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
    // An unknown key with multi-byte characters is answered back whole.
    let unknown_items = vec![item(
        1,
        format!(
            r#"{{"ref":"{:X}","expected_rev":{},"schlüssel €":"x","writes":[{}]}}"#,
            point.value(),
            host.revision(),
            set("/civil/description", r#""déjà vu 🚀""#)
        ),
    )];
    let PluginResponse::OpResult(response) = answer_with(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        "Ändern é € 🚀",
        unknown_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let (code, message, errors) = match &response.results[0].outcome {
        OpItemOutcome::Rejected { code, message, field_errors } => {
            (code.clone(), message.clone(), field_errors.clone())
        }
        other => panic!("expected a refused item, got {other:?}"),
    };
    assert_eq!(code, "InvalidRequest", "{message}");
    assert_eq!(errors[0].path, "/schlüssel €", "the key rides the answer whole");
    assert_eq!(response.undo_step, None);
    // The change with multi-byte values in every text field.
    let change_items = vec![
        item(
            1,
            update_item(
                &host,
                point,
                &[
                    set("/civil/description", r#""déjà vu 🚀""#),
                    set("/civil/name", r#""Punkt é €""#),
                ],
            ),
        ),
        item(
            2,
            update_item(
                &host,
                group,
                &[
                    set("/civil/name", r#""Umbené € 🚧""#),
                    set("/civil/description", r#""Noté € 𝄞""#),
                ],
            ),
        ),
    ];
    let PluginResponse::OpResult(changed) = answer_with(
        &mut host,
        ocs_plugin_api::ops::OP_UPDATE,
        "Ändern é € 🚀",
        change_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    for (index, result) in changed.results.iter().enumerate() {
        assert!(
            matches!(&result.outcome, OpItemOutcome::Applied { .. }),
            "item {index} applies: {:?}",
            result.outcome
        );
    }
    assert_eq!(
        changed.undo_step.as_ref().map(|step| step.label.as_str()),
        Some("Ändern é € 🚀"),
        "the multi-byte undo label rides the answer whole"
    );
    // The reads answer the values back, whole. A read refuses undo
    // settings, so the GET goes out without them — and it is a budget
    // read: the caller acquires its grant first and names it on the item.
    let grant_id = {
        let acquire = OpRequest {
            request_id: 961,
            op_id: ocs_plugin_api::ops::OP_READ_GRANT.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![item(
                1,
                r#"{"requested_rows":100000,"requested_bytes":1048576,"window_ms":3600000}"#
                    .to_owned(),
            )],
        };
        let PluginResponse::OpResult(granted) = ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(acquire),
            },
            &mut |_| {},
            true,
        ) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        match &granted.results[0].outcome {
            OpItemOutcome::Applied { summary_json } => {
                let summary: serde_json::Value =
                    serde_json::from_str(summary_json).expect("summary JSON");
                summary["grant_id"].as_str().expect("a grant id").to_owned()
            }
            other => panic!("expected an applied acquire, got {other:?}"),
        }
    };
    let mut read_value = |handle: document::Handle, path: &str| {
        let get = OpRequest {
            request_id: 96,
            op_id: ocs_plugin_api::ops::OP_GET.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![item(
                1,
                serde_json::json!({
                    "handle": format!("{:X}", handle.value()),
                    "paths": [path],
                    "grant_id": grant_id,
                })
                .to_string(),
            )],
        };
        let PluginResponse::OpResult(response) = ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(get),
            },
            &mut |_| {},
            true,
        ) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        match &response.results[0].outcome {
            OpItemOutcome::Applied { summary_json } => {
                let summary: serde_json::Value =
                    serde_json::from_str(summary_json).expect("summary JSON");
                summary["values"][path].clone()
            }
            other => panic!("expected an applied read, got {other:?}"),
        }
    };
    assert_eq!(
        read_value(point, "/civil/description"),
        serde_json::json!("déjà vu 🚀")
    );
    assert_eq!(read_value(point, "/civil/name"), serde_json::json!("Punkt é €"));
    assert_eq!(
        read_value(group, "/civil/name"),
        serde_json::json!("Umbené € 🚧")
    );
    assert_eq!(
        read_value(group, "/civil/description"),
        serde_json::json!("Noté € 𝄞")
    );
    // The delete op carries the label whole too. The group lists the
    // point, so the removal rides the cascade.
    let delete_item =
        |host: &HostSession<'_>, handle: document::Handle| {
            format!(
                r#"{{"ref":"{:X}","expected_rev":{},"cascade":true}}"#,
                handle.value(),
                host.revision()
            )
        };
    let delete_items = vec![item(1, delete_item(&host, point))];
    let PluginResponse::OpResult(deleted) = answer_with(
        &mut host,
        ocs_plugin_api::ops::OP_DELETE,
        "Löschen é € 🚀",
        delete_items,
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &deleted.results[0].outcome,
        OpItemOutcome::Applied { .. }
    ));
    assert_eq!(
        deleted.undo_step.as_ref().map(|step| step.label.as_str()),
        Some("Löschen é € 🚀")
    );
    drop(host);
    assert!(
        document::classes::aec::civil::cogo_points(&app.tabs[0].scene.session.document)
            .iter()
            .all(|p| p.number != 7),
        "the point is gone"
    );
}

/// API v47, S05b (hostile-input review): a renumber that would leave a
/// point group without members is refused — the host's point write
/// re-resolves the groups' member lists, so the old number would leave the
/// group empty. Both the single item and the item beside a member-list
/// write of the same request are refused per item, nothing is changed and
/// no undo step opens.
#[test]
fn op_invoke_entity_update_refuses_a_renumber_that_would_empty_a_group() {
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
            request_id: 100,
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
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![item(
            1,
            concat!(
                r#"{"kind":"cogo_point","params":{"/civil/number":7,"#,
                r#""/civil/position":[1,2,null]}}"#
            )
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
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![item(
            1,
            concat!(
                r#"{"kind":"point_group","params":{"/civil/name":"Alone","#,
                r#""/civil/point_numbers":[7]}}"#
            )
            .to_owned(),
        )],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let group = handle_of(&created.results[0].outcome);
    let revision_before = host.revision();
    // The single renumber: refused, the group would be left without
    // members.
    let items = vec![item(
        1,
        update_item(&host, point, &[set("/civil/number", "9")]),
    )];
    let PluginResponse::OpResult(response) = answer(
            &mut host,
            ocs_plugin_api::ops::OP_UPDATE,
            items,
        )
        else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let (code, message, errors) = match &response.results[0].outcome {
        OpItemOutcome::Rejected { code, message, field_errors } => {
            (code.clone(), message.clone(), field_errors.clone())
        }
        other => panic!("expected a refused item, got {other:?}"),
    };
    assert_eq!(code, "InvalidParams", "{message}");
    assert_eq!(errors[0].code, "GroupWouldEmpty");
    assert_eq!(errors[0].path, "/civil/number");
    assert!(errors[0].message.contains("Alone"), "{}", errors[0].message);
    assert_eq!(response.undo_step, None);
    // The two-item combination, the member-list write first: the renumber
    // is checked against the list the earlier item set and refused.
    let items = vec![
        item(1, update_item(&host, group, &[set("/civil/point_numbers", "[7]")])),
        item(2, update_item(&host, point, &[set("/civil/number", "9")])),
    ];
    let PluginResponse::OpResult(response) = answer(
            &mut host,
            ocs_plugin_api::ops::OP_UPDATE,
            items,
        )
        else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "RequestNotApplied"
    ));
    let (code, message, errors) = match &response.results[1].outcome {
        OpItemOutcome::Rejected { code, message, field_errors } => {
            (code.clone(), message.clone(), field_errors.clone())
        }
        other => panic!("expected a refused item, got {other:?}"),
    };
    assert_eq!(code, "InvalidParams", "{message}");
    assert_eq!(errors[0].code, "GroupWouldEmpty");
    assert_eq!(response.undo_step, None);
    drop(host);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 2);
    let host = HostSession::new(&mut app, 0);
    assert_eq!(host.revision(), revision_before, "nothing was changed");
    assert_eq!(group_numbers_of(&host, group), vec![7]);
    assert!(number_exists(&host, 7), "the point keeps its number");
}

/// API v47, S05b (hostile-input review): the renumber and the member-list
/// write of one request are judged against the overlay in both orders —
/// each combination that would empty the group is refused per item and
/// nothing is applied — and a renumber that only takes the point out of a
/// group that keeps other members applies, with the group's list losing
/// the old number; undo restores the state before.
#[test]
fn op_invoke_entity_update_renumber_and_group_list_refused_or_applied_by_the_rule() {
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
            request_id: 101,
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
    let PluginResponse::OpResult(created) = answer(
        &mut host,
        ocs_plugin_api::ops::OP_CREATE,
        vec![item(
            1,
            concat!(
                r#"{"kind":"point_group","params":{"/civil/name":"G","#,
                r#""/civil/point_numbers":[7,8]}}"#
            )
            .to_owned(),
        )],
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let group = handle_of(&created.results[0].outcome);
    let revision_before = host.revision();
    // Order one: the member-list write first, the renumber second — the
    // renumber is refused against the list the earlier item set.
    let items = vec![
        item(1, update_item(&host, group, &[set("/civil/point_numbers", "[7]")])),
        item(2, update_item(&host, seven, &[set("/civil/number", "9")])),
    ];
    let PluginResponse::OpResult(response) = answer(
            &mut host,
            ocs_plugin_api::ops::OP_UPDATE,
            items,
        )
        else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "RequestNotApplied"
    ));
    assert!(matches!(
        &response.results[1].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "InvalidParams"
    ));
    assert_eq!(response.undo_step, None);
    // Order two: the renumber first — the group keeps the other member, so
    // the renumber alone would apply, but the member-list write that names
    // the old number is refused, and the request applies nothing.
    let items = vec![
        item(1, update_item(&host, seven, &[set("/civil/number", "9")])),
        item(2, update_item(&host, group, &[set("/civil/point_numbers", "[7,8]")])),
    ];
    let PluginResponse::OpResult(response) = answer(
            &mut host,
            ocs_plugin_api::ops::OP_UPDATE,
            items,
        )
        else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "RequestNotApplied"
    ));
    let (code, message, errors) = match &response.results[1].outcome {
        OpItemOutcome::Rejected { code, message, field_errors } => {
            (code.clone(), message.clone(), field_errors.clone())
        }
        other => panic!("expected a refused item, got {other:?}"),
    };
    assert_eq!(code, "InvalidParams", "{message}");
    assert_eq!(errors[0].code, "UnknownPoint");
    assert!(
        errors[0].message.contains("earlier items"),
        "{}",
        errors[0].message
    );
    assert_eq!(response.undo_step, None);
    drop(host);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 2);
    let mut host = HostSession::new(&mut app, 0);
    assert_eq!(host.revision(), revision_before, "nothing was changed");
    assert_eq!(group_numbers_of(&host, group), vec![7, 8]);
    // Applied: the renumber takes the point out of the group that keeps
    // the other member, and undo restores the state before, list and all.
    let items = vec![item(
        1,
        update_item(&host, seven, &[set("/civil/number", "9")]),
    )];
    let PluginResponse::OpResult(response) = answer(
            &mut host,
            ocs_plugin_api::ops::OP_UPDATE,
            items,
        )
        else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(response.undo_step.is_some(), "the renumber applies");
    assert_eq!(group_numbers_of(&host, group), vec![8], "the old number left");
    assert!(number_exists(&host, 9) && !number_exists(&host, 7));
    drop(host);
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert_eq!(
        group_numbers_of(&host, group),
        vec![7, 8],
        "undo: the list before"
    );
    assert!(number_exists(&host, 7) && !number_exists(&host, 9), "undo: the point");
}

/// The member numbers the point group `handle` keeps, for the renumber
/// tests.
fn group_numbers_of(host: &HostSession<'_>, handle: document::Handle) -> Vec<u32> {
    match host.document().objects.get(&handle) {
        Some(document::objects::ObjectType::Civil(record)) => record.point_group_numbers(),
        other => panic!("the group's object, got {other:?}"),
    }
}

/// Whether the drawing's point database carries `number`, for the
/// renumber tests.
fn number_exists(host: &HostSession<'_>, number: u32) -> bool {
    document::classes::aec::civil::cogo_points(host.document())
        .iter()
        .any(|point| point.number == number)
}
