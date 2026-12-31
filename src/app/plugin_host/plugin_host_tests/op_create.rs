//! Objects made through `entity.create` requests.

use super::*;

/// API v47, S05a: `entity.create@1` rides the host dispatch with the
/// calling plugin's authenticated id — a COGO point and a point group are
/// created through the host's own creation functions, the request lands
/// exactly one labeled undo step, and the summaries name the created
/// handles with the drawing's revision.
#[test]
fn op_invoke_entity_create_makes_a_point_and_a_group_in_one_undo_step() {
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
    let answer = |host: &mut HostSession<'_>, request: &OpRequest| {
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request.clone()),
            },
            &mut |_| {},
            true,
        )
    };
    // The point first: a group's member number must exist when the group
    // item is validated, and the request is validated before anything is
    // created.
    let point_request = OpRequest {
        request_id: 81,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "Plugin points".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![OpItem {
            item_id: 1,
            args_json: concat!(
                r#"{"kind":"cogo_point","params":{"/civil/position":[10,20,30],"#,
                r#""/civil/description":"flag"}}"#,
            )
            .to_owned(),
        }],
    };
    let PluginResponse::OpResult(point_response) = answer(&mut host, &point_request) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &point_response.results[0].outcome,
        OpItemOutcome::Applied { .. }
    ));
    let request = OpRequest {
        request_id: 81,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "Plugin points".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![
            OpItem {
                item_id: 1,
                args_json: concat!(
                    r#"{"kind":"point_group","params":{"/civil/name":"Testers","#,
                    r#""/civil/description":"the created ones","/civil/point_numbers":[1]}}"#,
                )
                .to_owned(),
            },
            OpItem {
                item_id: 2,
                args_json: r#"{"kind":"tin_surface","params":{"/civil/name":"Design"}}"#
                    .to_owned(),
            },
        ],
    };
    let PluginResponse::OpResult(response) = answer(&mut host, &request) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert_eq!(response.results.len(), 2);
    for index in 0..2 {
        assert!(
            matches!(&response.results[index].outcome, OpItemOutcome::Applied { .. }),
            "item {} applies: {:?}",
            index,
            response.results[index].outcome
        );
    }
    let step = response.undo_step.as_ref().expect("the request's undo step");
    assert_eq!(step.label, "Plugin points");
    let summaries: Vec<serde_json::Value> = response
        .results
        .iter()
        .map(|result| match &result.outcome {
            OpItemOutcome::Applied { summary_json } => {
                serde_json::from_str(summary_json).expect("summary JSON")
            }
            other => panic!("expected an applied item, got {other:?}"),
        })
        .collect();
    assert_eq!(summaries[0]["kind"], "point_group");
    assert_eq!(summaries[1]["kind"], "tin_surface");
    let handle_of = |summary: &serde_json::Value| {
        document::Handle::new(
            u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
        )
    };
    // The point is in the database at its position, the group is an object
    // of the kind, and exactly one undo step covers the second request.
    let point_handle = handle_of(
        &match &point_response.results[0].outcome {
            OpItemOutcome::Applied { summary_json } => {
                serde_json::from_str::<serde_json::Value>(summary_json)
                    .expect("summary JSON")
            }
            other => panic!("expected an applied item, got {other:?}"),
        },
    );
    let points = document::classes::aec::civil::cogo_points(host.document());
    assert_eq!(points.len(), 1);
    assert_eq!(
        (points[0].position.x, points[0].position.y, points[0].position.z),
        (10.0, 20.0, 30.0)
    );
    match host.document().get_entity(point_handle) {
        Some(document::EntityType::Extended(extended)) => match &extended.data {
            document::entities::ExtendedEntityData::Civil(data) => {
                assert_eq!(data.dxf_name, "AECC_COGO_POINT");
                assert_eq!(data.cogo_point_number(), Some(points[0].number));
            }
            other => panic!("the point's arch record, got {other:?}"),
        },
        other => panic!("the created point's entity, got {other:?}"),
    }
    let group_handle = handle_of(&summaries[0]);
    match host.document().objects.get(&group_handle) {
        Some(document::objects::ObjectType::Civil(object)) => {
            assert_eq!(object.dxf_name, "AECC_POINT_PG");
        }
        other => panic!("the created group's object, got {other:?}"),
    }
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before + 2,
        "one undo step per request"
    );
    assert!(app.tabs[0].dirty, "the tab is dirty after a create");
    // Undo puts the drawing back one step: the group and the surface of
    // the second request are gone, the point of the first stays.
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert_eq!(
        document::classes::aec::civil::cogo_points(host.document()).len(),
        1,
        "the point of the first request stays"
    );
    assert!(!host.document().objects.contains_key(&group_handle));
    assert!(
        !crate::app::commands::surfaces::surfaces(host.document())
            .iter()
            .any(|(name, _)| name == "Design"),
        "the surface of the undone step is gone"
    );
}

/// API v47, S05a: a caller without the capability is refused per item — an
/// id the host cannot identify, and one whose declarations list no such
/// right — and nothing is created and no undo step opens.
#[test]
fn op_invoke_entity_create_refuses_a_caller_without_the_capability() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        r#"{"capabilities":["entity.write.cogo_point@1"]}"#,
    );
    let _limited = crate::plugin::writes::install_test_declarations(
        "test.limited.plugin",
        r#"{"capabilities":["entity.write.tin_surface@1"]}"#,
    );    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, plugin_id: &str, request: &OpRequest| {
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            plugin_id,
            PluginRequest::OpInvoke {
                request: Box::new(request.clone()),
            },
            &mut |_| {},
            true,
        )
    };
    let point = || OpRequest {
        request_id: 82,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "Plugin point".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![OpItem {
            item_id: 1,
            args_json: r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#
                .to_owned(),
        }],
    };
    // An id no loaded plugin carries: refused, fail-closed.
    let PluginResponse::OpResult(response) = answer(&mut host, "test.unknown.plugin", &point())
    else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let (code, _) = match &response.results[0].outcome {
        OpItemOutcome::Rejected { code, field_errors, .. } => (code.clone(), field_errors.clone()),
        other => panic!("expected a refused item, got {other:?}"),
    };
    assert_eq!(code, "WriteNotAllowed");
    assert_eq!(response.undo_step, None);
    // A loaded id whose declarations lack the right for the kind.
    let PluginResponse::OpResult(response) = answer(&mut host, "test.limited.plugin", &point())
    else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "WriteNotAllowed"
    ));
    assert_eq!(response.undo_step, None);
    drop(host);
    assert!(
        document::classes::aec::civil::cogo_points(&app.tabs[0].scene.session.document).is_empty(),
        "a refused request creates nothing"
    );
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before,
        "a refused request opens no undo step"
    );
}

/// API v47, S05a: field keys the kind's catalog does not list as create
/// arguments are refused per item with a field error naming the key — an
/// unknown top-level key, a params key the catalog does not list, a
/// record-part field, a read-only `/civil` field and a host-assigned
/// handle — and an all-refused request creates nothing and opens no undo
/// step. The create also refuses `JoinExisting` without an open group and
/// a request without undo settings, and best effort is refused by the
/// registry (the plan names create atomic).
#[test]
fn op_invoke_entity_create_refuses_bad_field_keys_and_an_all_refused_request() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{
        OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode, MAX_OP_FIELD_ERRORS,
    };
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        r#"{"capabilities":["entity.write.cogo_point@1","entity.write.tin_surface@1"]}"#,
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, request: &OpRequest| {
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request.clone()),
            },
            &mut |_| {},
            true,
        )
    };
    let request = |items: Vec<OpItem>, undo: Option<OpUndo>, apply: OpApply| OpRequest {
        request_id: 83,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo,
        apply,
        items,
    };
    let item = |item_id: u32, args_json: &str| OpItem {
        item_id,
        args_json: args_json.to_owned(),
    };
    let auto = || OpUndo {
        label: "Plugin create".to_owned(),
        mode: OpUndoMode::Auto,
    };
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        &request(
            vec![
                item(0, r#"{"kind":"cogo_point","params":{},"from_entity":{"ref":"1F"}}"#),
                item(
                    1,
                    concat!(
                        r#"{"kind":"cogo_point","params":{"/civil/position":[0,0,null],"#,
                        r#""/civil/glyph":"x"}}"#,
                    ),
                ),
                item(2, r#"{"kind":"cogo_point","params":{"/civil/position":[0,0,null],"/common/layer":"Walls"}}"#),
                item(3, r#"{"kind":"cogo_point","params":{"/civil/position":[0,0,null],"/civil/name":"   "}}"#),
                item(4, r#"{"kind":"cogo_point","params":{"/common/handle":"1F"}}"#),
                item(5, r#"{"kind":"alignment","params":{}}"#),
                item(6, r#"{"kind":"tin_surface","params":{"/civil/name":""}}"#),
                item(7, r#"{"kind":"cogo_point","params":{"/civil/position":[1,2]}}"#),
            ],
            Some(auto()),
            OpApply::AllOrNothing,
        ),
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert_eq!(response.results.len(), 8);
    let codes: Vec<&str> = response
        .results
        .iter()
        .map(|result| match &result.outcome {
            OpItemOutcome::Rejected { code, .. } => code.as_str(),
            other => panic!("every item is refused, got {other:?}"),
        })
        .collect();
    assert_eq!(
        codes,
        vec![
            "InvalidRequest",
            "InvalidParams",
            "InvalidParams",
            "InvalidParams",
            "InvalidParams",
            "WriteNotAllowed",
            "InvalidParams",
            "InvalidParams"
        ],
        "one refusal class per bad key"
    );
    let errors = |index: usize| match &response.results[index].outcome {
        OpItemOutcome::Rejected { field_errors, .. } => field_errors.clone(),
        other => panic!("expected a refused item, got {other:?}"),
    };
    assert_eq!(errors(0)[0].code, "UnknownKey");
    assert_eq!(errors(0)[0].path, "/from_entity");
    assert_eq!(errors(1)[0].code, "UnknownField");
    assert_eq!(errors(1)[0].path, "/civil/glyph");
    assert_eq!(errors(2)[0].code, "UnknownLayer");
    assert_eq!(errors(2)[0].path, "/common/layer");
    assert_eq!(errors(3)[0].code, "InvalidValue");
    assert_eq!(errors(3)[0].path, "/civil/name");
    // A given handle carries the boundary's own code.
    assert_eq!(errors(4)[0].code, "HostAssignedField");
    assert_eq!(errors(4)[0].path, "/common/handle");
    assert!(errors(4)[0].message.contains("assigns"));
    assert_eq!(errors(6)[0].path, "/civil/name");
    assert_eq!(errors(7)[0].path, "/civil/position");
    assert!(errors(7)[0].message.contains("three"));
    assert_eq!(response.undo_step, None);
    // JoinExisting without an open group is refused with a reason, a
    // request without undo settings never applies, and best effort is
    // refused for create by the registry rule (the plan names create
    // atomic).
    for (undo, apply, expected) in [
        (
            Some(OpUndo {
                label: "join".to_owned(),
                mode: OpUndoMode::JoinExisting,
            }),
            OpApply::AllOrNothing,
            "NoOpenGroup",
        ),
        (None, OpApply::AllOrNothing, "UndoRequired"),
        (Some(auto()), OpApply::BestEffort, "BestEffortNotAllowed"),
    ] {
        let PluginResponse::OpResult(response) = answer(
            &mut host,
            &request(
                vec![item(
                    1,
                    r#"{"kind":"tin_surface","params":{"/civil/name":"S"}}"#,
                )],
                undo,
                apply,
            ),
        ) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Rejected { code, .. } if code == expected
        ));
        assert_eq!(response.undo_step, None);
    }
    // The per-item error list stays under the frame cap whatever arrives.
    let long_key = |item_id: u32| {
        let head = r#"{"kind":"cogo_point","params":{"/civil/position":[0,0,null]"#;
        format!("{},\"/civil/key{item_id}\":1}}}}", head)
    };
    let many_errors: Vec<OpItem> = (0..MAX_OP_FIELD_ERRORS + 8)
        .map(|item_id| OpItem {
            item_id: item_id as u32,
            args_json: long_key(item_id as u32),
        })
        .collect();
    let PluginResponse::OpResult(response) =
        answer(&mut host, &request(many_errors, Some(auto()), OpApply::AllOrNothing))
    else {
        panic!("an OpInvoke is answered with OpResult");
    };
    for result in &response.results {
        match &result.outcome {
            OpItemOutcome::Rejected { field_errors, .. } => {
                assert!(field_errors.len() <= MAX_OP_FIELD_ERRORS);
            }
            other => panic!("expected a refused item, got {other:?}"),
        }
    }
    drop(host);
    assert!(
        document::classes::aec::civil::cogo_points(&app.tabs[0].scene.session.document).is_empty(),
        "nothing of the refused requests was created"
    );
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before,
        "an all-refused request opens no undo step"
    );
}

/// API v47, S05a: every new text field — the point's description, the
/// group's name and the surface's name — survives multi-byte text (`é`,
/// `€`, an emoji): the records keep the values and the reads answer them,
/// never a sliced character.
#[test]
fn op_invoke_entity_create_text_fields_survive_multi_byte_text() {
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
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, request: &OpRequest| {
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request.clone()),
            },
            &mut |_| {},
            true,
        )
    };
    let create = OpRequest {
        request_id: 84,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "Namen é € 🚀".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![OpItem {
            item_id: 1,
            args_json: concat!(
                r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null],"#,
                r#""/civil/description":"é€𝄞 — déjà vu"}}"#,
            )
            .to_owned(),
        }],
    };
    let PluginResponse::OpResult(point_answer) = answer(&mut host, &create) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &point_answer.results[0].outcome,
        OpItemOutcome::Applied { .. }
    ));
    // The group next: its member number is the point the first request
    // created, which must exist when the group item is validated.
    let create = OpRequest {
        request_id: 84,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "Namen é € 🚀".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![
            OpItem {
                item_id: 1,
                args_json: concat!(
                    r#"{"kind":"point_group","params":{"/civil/name":"Gruppé € 🚧","#,
                    r#""/civil/point_numbers":[1]}}"#,
                )
                .to_owned(),
            },
            OpItem {
                item_id: 2,
                args_json: r#"{"kind":"tin_surface","params":{"/civil/name":"Café € Straße 🚀"}}"#
                    .to_owned(),
            },
        ],
    };
    let PluginResponse::OpResult(created) = answer(&mut host, &create) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    for index in 0..2 {
        assert!(
            matches!(&created.results[index].outcome, OpItemOutcome::Applied { .. }),
            "item {index} applies: {:?}",
            created.results[index].outcome
        );
    }
    assert_eq!(
        created.undo_step.as_ref().map(|step| step.label.as_str()),
        Some("Namen é € 🚀"),
        "the multi-byte undo label rides the answer whole"
    );
    let summaries: Vec<serde_json::Value> = created
        .results
        .iter()
        .map(|result| match &result.outcome {
            OpItemOutcome::Applied { summary_json } => {
                serde_json::from_str(summary_json).expect("summary JSON")
            }
            other => panic!("expected an applied item, got {other:?}"),
        })
        .collect();
    let point_summary = match &point_answer.results[0].outcome {
        OpItemOutcome::Applied { summary_json } => {
            serde_json::from_str::<serde_json::Value>(summary_json).expect("summary JSON")
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    let handle_of = |summary: &serde_json::Value| {
        document::Handle::new(
            u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
        )
    };
    // The reads answer the values back, whole. A read is a budget read:
    // the caller acquires its grant first and names it on the item.
    let grant_id = {
        let acquire = OpRequest {
            request_id: 841,
            op_id: ocs_plugin_api::ops::OP_READ_GRANT.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: r#"{"requested_rows":100000,"requested_bytes":1048576,"window_ms":3600000}"#.to_owned(),
            }],
        };
        let PluginResponse::OpResult(granted) = answer(&mut host, &acquire) else {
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
    let mut read_value = |_kind: &str, handle: document::Handle, path: &str| {
        let get = OpRequest {
            request_id: 85,
            op_id: ocs_plugin_api::ops::OP_GET.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: serde_json::json!({
                    "handle": format!("{:X}", handle.value()),
                    "paths": [path],
                    "grant_id": grant_id,
                })
                .to_string(),
            }],
        };
        let PluginResponse::OpResult(response) = answer(&mut host, &get) else {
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
        read_value("cogo_point", handle_of(&point_summary), "/civil/description"),
        serde_json::json!("é€𝄞 — déjà vu")
    );
    assert_eq!(
        read_value("point_group", handle_of(&summaries[0]), "/civil/name"),
        serde_json::json!("Gruppé € 🚧")
    );
    assert_eq!(
        read_value("tin_surface", handle_of(&summaries[1]), "/civil/name"),
        serde_json::json!("Café € Straße 🚀")
    );
}

/// API v47, S05a (review): the create op applies a request as a whole — a
/// valid item beside a refused one applies nothing (the valid item is
/// answered with a note naming the refused neighbour), nothing is created
/// and no undo step opens; and the rollback the op runs when a creation
/// fails while applying undoes the request's own step whole: no document
/// change, no undo entry, no redo entry.
#[test]
fn op_invoke_entity_create_refuses_a_mixed_request_and_rolls_a_failed_apply_back() {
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
    let answer = |host: &mut HostSession<'_>, request: &OpRequest| {
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request.clone()),
            },
            &mut |_| {},
            true,
        )
    };
    // One valid item beside a refused one: the request is refused as a
    // whole and nothing is created.
    let mixed = OpRequest {
        request_id: 86,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "Plugin mixed".to_owned(),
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
                args_json: r#"{"kind":"tin_surface","params":{"/civil/name":""}}"#.to_owned(),
            },
        ],
    };
    let PluginResponse::OpResult(response) = answer(&mut host, &mixed) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    let (code, message, _) = match &response.results[0].outcome {
        OpItemOutcome::Rejected {
            code,
            message,
            field_errors,
        } => (code.clone(), message.clone(), field_errors.clone()),
        other => panic!("the valid item is not applied, got {other:?}"),
    };
    assert_eq!(code, "RequestNotApplied");
    assert!(message.contains("another item was refused"), "{message}");
    assert!(matches!(
        &response.results[1].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "InvalidParams"
    ));
    assert_eq!(response.undo_step, None);
    assert!(
        document::classes::aec::civil::cogo_points(host.document()).is_empty(),
        "nothing of the mixed request was created"
    );
    // The same with the invalid item first: the valid second item is
    // answered with the note, nothing is created.
    let mixed = OpRequest {
        request_id: 88,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "Plugin mixed".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![
            OpItem {
                item_id: 1,
                args_json: r#"{"kind":"tin_surface","params":{"/civil/name":""}}"#.to_owned(),
            },
            OpItem {
                item_id: 2,
                args_json: r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#
                    .to_owned(),
            },
        ],
    };
    let PluginResponse::OpResult(response) = answer(&mut host, &mixed) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(matches!(
        &response.results[0].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "InvalidParams"
    ));
    let (code, message, _) = match &response.results[1].outcome {
        OpItemOutcome::Rejected {
            code,
            message,
            field_errors,
        } => (code.clone(), message.clone(), field_errors.clone()),
        other => panic!("the valid item is not applied, got {other:?}"),
    };
    assert_eq!(code, "RequestNotApplied");
    assert!(message.contains("another item was refused"), "{message}");
    assert_eq!(response.undo_step, None);
    assert!(
        document::classes::aec::civil::cogo_points(host.document()).is_empty(),
        "nothing of the mixed request was created"
    );
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before,
        "a refused request opens no undo step"
    );
    // The rollback the op runs on an applying failure: the group the
    // request opened is undone whole while it is open — the created
    // objects are gone, and no undo or redo entry stays behind. The
    // group's content here is a plugin entity write, the way a create's
    // records would sit in the group when a later item fails.
    let mut host = HostSession::new(&mut app, 0);
    host.begin_undo_group("Plugin pair");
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
        undo_before,
        "no undo entry stays behind"
    );
    assert!(
        app.tabs[0].history.take_redo().is_empty(),
        "no redo entry stays behind"
    );
}

/// S05a (hostile-input review): the op's rollback must never undo a step
/// the plugin did not open. A plugin undo group that closes empty — an
/// applying failure before the first creation — produces no step, so the
/// rollback leaves the user's own last step on the undo stack, the drawing
/// unchanged and the redo stack untouched.
#[test]
fn op_invoke_entity_create_rollback_leaves_a_foreign_step_alone() {
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    // The user's own last step: a line, one finished undo entry.
    app.push_undo_snapshot(0, "User line");
    let line = app.tabs[0]
        .scene
        .session
        .document
        .add_entity(document::EntityType::Line(document::entities::Line::new()))
        .expect("the user's line is added");
    app.finish_pending_history(0);
    let undo_before = app.tabs[0].history.undo_stack.len();
    assert_eq!(undo_before, 1, "the user's step is on the stack");
    // The plugin's empty group above it: an apply that fails before the
    // first creation opens a group and closes it with nothing in it.
    let mut host = HostSession::new(&mut app, 0);
    host.begin_undo_group("Plugin empty group");
    host.op_write_rollback();
    drop(host);
    assert_eq!(
        app.tabs[0].history.undo_stack.len(),
        undo_before,
        "the user's step is still on the undo stack"
    );
    assert!(
        app.tabs[0].history.take_redo().is_empty(),
        "the redo stack is untouched"
    );
    let host = HostSession::new(&mut app, 0);
    assert!(
        host.document().get_entity(line).is_some(),
        "the drawing is unchanged"
    );
}

/// S05a (hostile-input review): redo of a step a plugin request created
/// brings both created objects back — the request's step is a step of the
/// drawing's history, undoable and redoable like the host's own.
#[test]
fn op_invoke_entity_create_step_redo_brings_the_objects_back() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OpUndo, OpUndoMode};
    let _capable = crate::plugin::writes::install_test_declarations(
        "test.civil.plugin",
        concat!(
            r#"{"capabilities":["entity.write.cogo_point@1""#,
            r#","entity.write.tin_surface@1"]}"#,
        ),
    );
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let undo_before = app.tabs[0].history.undo_stack.len();
    let mut host = HostSession::new(&mut app, 0);
    let answer = |host: &mut HostSession<'_>, request: &OpRequest| {
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "test.civil.plugin",
            PluginRequest::OpInvoke {
                request: Box::new(request.clone()),
            },
            &mut |_| {},
            true,
        )
    };
    let pair = OpRequest {
        request_id: 89,
        op_id: ocs_plugin_api::ops::OP_CREATE.to_owned(),
        undo: Some(OpUndo {
            label: "Plugin pair".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: vec![
            OpItem {
                item_id: 1,
                args_json: r#"{"kind":"cogo_point","params":{"/civil/position":[3,4,null]}}"#
                    .to_owned(),
            },
            OpItem {
                item_id: 2,
                args_json: r#"{"kind":"tin_surface","params":{"/civil/name":"Returned"}}"#
                    .to_owned(),
            },
        ],
    };
    let PluginResponse::OpResult(created) = answer(&mut host, &pair) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert!(created.undo_step.is_some(), "both items apply");
    let surface_handle = match &created.results[1].outcome {
        OpItemOutcome::Applied { summary_json } => {
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            document::Handle::new(
                u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
            )
        }
        other => panic!("expected an applied item, got {other:?}"),
    };
    drop(host);
    assert_eq!(app.tabs[0].history.undo_stack.len(), undo_before + 1);
    // Undo takes the request's step back; redo brings both objects back.
    app.undo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert!(document::classes::aec::civil::cogo_points(host.document()).is_empty());
    assert!(host.document().get_entity(surface_handle).is_none());
    drop(host);
    app.redo_steps(1);
    let host = HostSession::new(&mut app, 0);
    assert_eq!(
        document::classes::aec::civil::cogo_points(host.document()).len(),
        1,
        "redo brings the point back"
    );
    assert!(
        host.document().get_entity(surface_handle).is_some(),
        "redo brings the surface back"
    );
}
