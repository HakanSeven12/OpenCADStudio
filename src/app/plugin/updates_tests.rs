use super::*;
use crate::app::plugin_host::HostSession;
use crate::app::OpenCADStudio;
use ocs_plugin_api::ops::{OpApply, OpItem, OpUndo, OpUndoMode};

const CALLER: &str = "test.civil.plugin";
const CAPABLE_DECLARATIONS: &str = concat!(
    r#"{"capabilities":["entity.write.cogo_point@1""#,
    r#","entity.write.point_group@1","entity.write.tin_surface@1""#,
    r#","entity.write.alignment@1"]}"#,
);

/// A session over a fresh test document, handed to `f` with the calling
/// plugin authenticated as [`CALLER`], whose declarations hold every
/// write capability of this version.
fn with_capable_caller(f: impl FnOnce(&mut HostSession<'_>)) {
    let _guard = crate::plugin::writes::install_test_declarations(CALLER, CAPABLE_DECLARATIONS);
    let mut app = OpenCADStudio::new_for_test();
    let mut host = HostSession::new(&mut app, 0);
    f(&mut host);
}

fn context<'a, 'h>(session: &'a mut HostSession<'h>) -> OpContext<'a, 'h> {
    OpContext {
        plugin_id: CALLER,
        session,
    }
}

fn update_request(items: &[&str]) -> OpRequest {
    OpRequest {
        request_id: 91,
        op_id: ops::OP_UPDATE.to_owned(),
        undo: Some(OpUndo {
            label: "Plugin change".to_owned(),
            mode: OpUndoMode::Auto,
        }),
        apply: OpApply::AllOrNothing,
        items: items
            .iter()
            .enumerate()
            .map(|(item_id, args_json)| OpItem {
                item_id: item_id as u32,
                args_json: (*args_json).to_owned(),
            })
            .collect(),
    }
}

/// An update request that asks best-effort application.
fn best_effort_update(items: &[&str]) -> OpRequest {
    let mut request = update_request(items);
    request.apply = OpApply::BestEffort;
    request
}

/// An update request that joins the plugin's open undo group.
fn joined_update(items: &[&str]) -> OpRequest {
    let mut request = update_request(items);
    request.undo.as_mut().unwrap().mode = OpUndoMode::JoinExisting;
    request
}

fn delete_request(items: &[&str]) -> OpRequest {
    let mut request = update_request(items);
    request.op_id = ops::OP_DELETE.to_owned();
    request.undo.as_mut().unwrap().label = "Plugin delete".to_owned();
    request
}

fn run_update(host: &mut HostSession<'_>, request: &OpRequest) -> OpResponse {
    let mut context = context(host);
    entity_update(&mut context, request).expect("the op serves the request")
}

fn run_delete(host: &mut HostSession<'_>, request: &OpRequest) -> OpResponse {
    let mut context = context(host);
    entity_delete(&mut context, request).expect("the op serves the request")
}

/// Runs one create item through the create op.
fn create_response(host: &mut HostSession<'_>, args: &str) -> OpResponse {
    let mut context = context(host);
    crate::plugin::writes::entity_create(
        &mut context,
        &OpRequest {
            request_id: 93,
            op_id: ops::OP_CREATE.to_owned(),
            undo: Some(OpUndo {
                label: "test create".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: args.to_owned(),
            }],
        },
    )
    .expect("the create serves the request")
}

fn summary_of(response: &OpResponse, index: usize) -> Value {
    match &response.results[index].outcome {
        OpItemOutcome::Applied { summary_json } => {
            serde_json::from_str(summary_json).expect("summary JSON")
        }
        other => panic!("expected an applied item, got {other:?}"),
    }
}

fn rejection_of(response: &OpResponse, index: usize) -> (String, String, Vec<OpFieldError>) {
    match &response.results[index].outcome {
        OpItemOutcome::Rejected {
            code,
            message,
            field_errors,
        } => (code.clone(), message.clone(), field_errors.clone()),
        other => panic!("expected a refused item, got {other:?}"),
    }
}

/// Creates a COGO point through the create op and answers its handle.
fn create_point(host: &mut HostSession<'_>, number: Option<u32>) -> Handle {
    let number = number
        .map(|n| format!(r#","/civil/number":{n}"#))
        .unwrap_or_default();
    let args =
        format!(r#"{{"kind":"cogo_point","params":{{"/civil/position":[10,20,30]{number}}}}}"#);
    let mut context = context(host);
    let response = crate::plugin::writes::entity_create(
        &mut context,
        &OpRequest {
            request_id: 90,
            op_id: ops::OP_CREATE.to_owned(),
            undo: Some(OpUndo {
                label: "test point".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: args,
            }],
        },
    )
    .expect("the create serves the request");
    let summary = summary_of(&response, 0);
    document::Handle::new(u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap())
}

/// Creates a point group through the create op and answers its handle.
fn create_group(host: &mut HostSession<'_>, name: &str, numbers: &[u32]) -> Handle {
    let list = numbers
        .iter()
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let args = format!(
        concat!(
            r#"{{"kind":"point_group","params":{{"/civil/name":"{name}","#,
            r#""/civil/point_numbers":[{list}]}}}}"#
        ),
        name = name,
        list = list,
    );
    let mut context = context(host);
    let response = crate::plugin::writes::entity_create(
        &mut context,
        &OpRequest {
            request_id: 92,
            op_id: ops::OP_CREATE.to_owned(),
            undo: Some(OpUndo {
                label: "test group".to_owned(),
                mode: OpUndoMode::Auto,
            }),
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: args,
            }],
        },
    )
    .expect("the create serves the request");
    let summary = summary_of(&response, 0);
    document::Handle::new(u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap())
}

/// A `set` write naming `path` with `value`.
fn set(path: &str, value: &str) -> String {
    format!(r#"{{"op":"set","path":"{path}","value":{value}}}"#)
}

/// An update item for `handle` with `writes`.
fn update_item(host: &HostSession<'_>, handle: Handle, writes: &[String]) -> String {
    let list = writes.join(",");
    format!(
        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{list}]}}"#,
        handle.value(),
        host.revision()
    )
}

/// A delete item for `handle`, expecting the drawing's current revision.
fn delete_item(host: &HostSession<'_>, handle: Handle, cascade: bool) -> String {
    let cascade = if cascade { r#","cascade":true"# } else { "" };
    format!(
        r#"{{"ref":"{:X}","expected_rev":{}{cascade}}}"#,
        handle.value(),
        host.revision()
    )
}

/// The names of the drawing's named point groups, in scan order.
fn named_group_names(host: &HostSession<'_>) -> Vec<String> {
    named_groups(host.document())
        .into_iter()
        .map(|(_, name)| name)
        .collect()
}

/// The numbers the group record at `handle` carries.
fn group_numbers(host: &HostSession<'_>, handle: Handle) -> Vec<u32> {
    group_record(host.document(), handle)
        .expect("the group record")
        .point_group_numbers()
}

// ------------------------------------------------------- the changes

#[test]
fn a_point_is_changed_and_answered() {
    with_capable_caller(|host| {
        let handle = create_point(host, Some(7));
        let revision = host.revision();
        let response = run_update(
            host,
            &update_request(&[&update_item(
                host,
                handle,
                &[
                    set("/civil/position", "[1,2,5]"),
                    set("/civil/description", r#""flag""#),
                    set("/civil/number", "8"),
                    set("/civil/name", r#""P eight""#),
                ],
            )]),
        );
        let summary = summary_of(&response, 0);
        assert_eq!(summary["ref"], format!("{:X}", handle.value()));
        assert_eq!(summary["kind"], "cogo_point");
        assert_eq!(summary["rev"], host.revision());
        assert!(host.revision() > revision, "the drawing moved");
        let step = response.undo_step.as_ref().expect("one undo step");
        assert_eq!(step.label, "Plugin change");
        // The point is in the database under its new number with the
        // new values; its record carries the number.
        let points = document::classes::aec::civil::cogo_points(host.document());
        let point = points.iter().find(|p| p.number == 8).expect("point 8");
        assert_eq!(
            (point.position.x, point.position.y, point.position.z),
            (1.0, 2.0, 5.0)
        );
        assert_eq!(point.description.as_deref(), Some("flag"));
        assert_eq!(point.name.as_deref(), Some("P eight"));
        assert!(
            points.iter().all(|p| p.number != 7),
            "the old number is free"
        );
    });
}

#[test]
fn a_group_is_changed_and_answered() {
    with_capable_caller(|host| {
        let point = create_point(host, Some(1));
        let point_number = point_number_of(host.document(), point).unwrap();
        let group = create_group(host, "Testers", &[point_number]);
        // A member number the drawing does not have is refused, so a
        // group item cannot empty the group.
        let response = run_update(
            host,
            &update_request(&[&update_item(
                host,
                group,
                &[set("/civil/point_numbers", "[99]")],
            )]),
        );
        let (code, _, errors) = rejection_of(&response, 0);
        assert_eq!(code, "InvalidParams");
        assert_eq!(errors[0].code, "UnknownPoint");
        // A real change: the name, the description and the members.
        let other = create_point(host, Some(2));
        let second = point_number_of(host.document(), other).unwrap();
        let _ = other;
        let response = run_update(
            host,
            &update_request(&[&update_item(
                host,
                group,
                &[
                    set("/civil/name", r#""Renamed""#),
                    set("/civil/description", r#""the changed ones""#),
                    set("/civil/point_numbers", &format!("[{second}]")),
                ],
            )]),
        );
        let summary = summary_of(&response, 0);
        assert_eq!(summary["kind"], "point_group");
        assert_eq!(summary["ref"], format!("{:X}", group.value()));
        assert!(response.undo_step.is_some());
        assert_eq!(named_group_names(host), vec!["Renamed"]);
        assert_eq!(group_numbers(host, group), vec![second]);
    });
}

/// The automatic group is refused per item: it is not a named group,
/// and the host's setter rewrites named groups only.
#[test]
fn the_automatic_group_is_refused() {
    with_capable_caller(|host| {
        create_point(host, Some(1));
        let all_points = host
            .document()
            .objects
            .values()
            .find_map(|object| match object {
                document::objects::ObjectType::Civil(record)
                    if record.dxf_name == "AECC_POINT_PG"
                        && record
                            .decode()
                            .strings
                            .iter()
                            .any(|s| s == "AeccImpAllPointsPG") =>
                {
                    Some(record.handle)
                }
                _ => None,
            })
            .expect("the automatic group exists");
        let response = run_update(
            host,
            &update_request(&[&update_item(
                host,
                all_points,
                &[set("/civil/name", r#""All""#)],
            )]),
        );
        let (code, _, errors) = rejection_of(&response, 0);
        assert_eq!(code, "InvalidParams");
        assert_eq!(errors[0].code, "AutomaticGroup");
        assert!(
            errors[0].message.contains("_All Points"),
            "{}",
            errors[0].message
        );
    });
}

// -------------------------------------------------- the write rules

#[test]
fn writes_that_do_not_fit_are_refused_per_item() {
    with_capable_caller(|host| {
        let point = create_point(host, Some(1));
        let group = create_group(host, "Testers", &[1]);
        let other_point = create_point(host, Some(2));
        let other_group = create_group(host, "Other", &[1]);
        let item = |args: &str| args.to_owned();
        let response = run_update(
            host,
            &update_request(&[
                // An unknown top-level key.
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                        r#""path":"/civil/description","value":"x"}}],"#,
                        r#""from_entity":{{"ref":"1F"}}}}"#
                    ),
                    point.value(),
                    host.revision()
                )),
                // The op `remove` and an unknown op are refused.
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"remove","#,
                        r#""path":"/civil/description"}}]}}"#
                    ),
                    point.value(),
                    host.revision()
                )),
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"insert","#,
                        r#""path":"/civil/description","value":"x"}}]}}"#
                    ),
                    point.value(),
                    host.revision()
                )),
                // A path the catalog does not list.
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                        r#""path":"/civil/glyph","value":"x"}}]}}"#
                    ),
                    point.value(),
                    host.revision()
                )),
                // A record-part field, writable in the catalog.
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                        r#""path":"/common/layer","value":"Walls"}}]}}"#
                    ),
                    point.value(),
                    host.revision()
                )),
                // A host-assigned handle path.
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                        r#""path":"/common/handle","value":"1F"}}]}}"#
                    ),
                    point.value(),
                    host.revision()
                )),
                // A write without its op, and one with an unknown key.
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"path":"/civil/#,"#,
                        r#"description","value":"x"}}]}}"#
                    ),
                    point.value(),
                    host.revision()
                )),
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                        r#""path":"/civil/description","value":"x","where":{{}}}}]}}"#
                    ),
                    point.value(),
                    host.revision()
                )),
                // No writes at all.
                &item(&format!(
                    r#"{{"ref":"{:X}","expected_rev":{},"writes":[]}}"#,
                    point.value(),
                    host.revision()
                )),
                &item(&format!(
                    r#"{{"ref":"{:X}","expected_rev":{}}}"#,
                    point.value(),
                    host.revision()
                )),
                // The group's style handles stay read-only.
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                        r#""path":"/civil/point_style","value":"1F"}}]}}"#
                    ),
                    group.value(),
                    host.revision(),
                )),
                // A bad point value: the number 0, a number in use, a
                // short position, a number as description, a blank name.
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                        r#""path":"/civil/number","value":0}}]}}"#
                    ),
                    point.value(),
                    host.revision(),
                )),
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                        r#""path":"/civil/number","value":1}}]}}"#
                    ),
                    other_point.value(),
                    host.revision(),
                )),
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                        r#""path":"/civil/position","value":[1,2]}}]}}"#
                    ),
                    point.value(),
                    host.revision(),
                )),
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                        r#""path":"/civil/description","value":5}}]}}"#
                    ),
                    point.value(),
                    host.revision(),
                )),
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                        r#""path":"/civil/name","value":"   "}}]}}"#
                    ),
                    point.value(),
                    host.revision(),
                )),
                // A bad group value: an empty name, a taken name, the
                // automatic group's name, a member number of 0 and one
                // the drawing does not have.
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                        r#""path":"/civil/name","value":""}}]}}"#
                    ),
                    group.value(),
                    host.revision(),
                )),
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                        r#""path":"/civil/name","value":"testers"}}]}}"#
                    ),
                    other_group.value(),
                    host.revision(),
                )),
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                        r#""path":"/civil/name","value":"_all points"}}]}}"#
                    ),
                    group.value(),
                    host.revision(),
                )),
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                        r#""path":"/civil/point_numbers","value":[0]}}]}}"#
                    ),
                    group.value(),
                    host.revision(),
                )),
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                        r#""path":"/civil/point_numbers","value":[1,99]}}]}}"#
                    ),
                    group.value(),
                    host.revision(),
                )),
                &item(&format!(
                    concat!(
                        r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                        r#""path":"/civil/point_numbers","value":[]}}]}}"#
                    ),
                    group.value(),
                    host.revision(),
                )),
            ]),
        );
        let codes: Vec<String> = (0..21)
            .map(|index| rejection_of(&response, index).0)
            .collect();
        assert_eq!(codes[0], "InvalidRequest", "the unknown top-level key");
        // A write's own reasons ride InvalidParams with the field
        // error; the missing and empty writes lists ride InvalidRequest.
        for index in [
            1, 2, 3, 4, 5, 6, 7, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
        ] {
            assert_eq!(
                codes[index],
                "InvalidParams",
                "item {index}: {:?}",
                rejection_of(&response, index)
            );
        }
        for index in [8, 9] {
            assert_eq!(codes[index], "InvalidRequest", "item {index}");
        }
        let (_, _, errors) = rejection_of(&response, 0);
        assert_eq!(errors[0].path, "/from_entity");
        let (_, _, errors) = rejection_of(&response, 1);
        assert_eq!(errors[0].code, "UnsupportedOp");
        let (_, _, errors) = rejection_of(&response, 2);
        assert_eq!(errors[0].code, "UnsupportedOp");
        let (_, _, errors) = rejection_of(&response, 3);
        assert_eq!(errors[0].code, "UnknownField");
        let (_, _, errors) = rejection_of(&response, 4);
        assert_eq!(errors[0].code, "NotServedByUpdate");
        let (_, _, errors) = rejection_of(&response, 5);
        assert_eq!(errors[0].code, "HostAssignedField");
        let (_, _, errors) = rejection_of(&response, 6);
        assert_eq!(errors[0].code, "MissingField");
        let (_, _, errors) = rejection_of(&response, 7);
        assert_eq!(errors[0].code, "UnknownKey");
        // The path names the write inside the item, not the item.
        assert_eq!(errors[0].path, "/writes/0/where");
        let (_, _, errors) = rejection_of(&response, 8);
        assert_eq!(errors[0].code, "MissingField");
        let (_, _, errors) = rejection_of(&response, 9);
        assert_eq!(errors[0].code, "MissingField");
        let (_, _, errors) = rejection_of(&response, 10);
        assert_eq!(errors[0].code, "ReadOnlyField");
        let (_, _, errors) = rejection_of(&response, 12);
        assert_eq!(errors[0].code, "NumberInUse");
        assert!(errors[0].message.contains("1"), "{}", errors[0].message);
        let (_, _, errors) = rejection_of(&response, 17);
        assert_eq!(errors[0].code, "NameInUse");
        let (_, _, errors) = rejection_of(&response, 19);
        assert_eq!(errors[0].code, "InvalidValue");
        let (_, _, errors) = rejection_of(&response, 20);
        assert_eq!(errors[0].code, "UnknownPoint");
        assert_eq!(response.undo_step, None);
        // Nothing changed: the point still carries its values.
        let points = document::classes::aec::civil::cogo_points(host.document());
        let point = points.iter().find(|p| p.number == 1).expect("point 1");
        assert_eq!((point.position.x, point.position.y), (10.0, 20.0));
    });
}

#[test]
fn the_revision_rules_are_served_per_item() {
    with_capable_caller(|host| {
        let point = create_point(host, Some(1));
        let revision = host.revision();
        let no_rev = |handle: &Handle| {
            format!(
                concat!(
                    r#"{{"ref":"{:X}","writes":[{{"op":"set","#,
                    r#""path":"/civil/description","value":"x"}}]}}"#
                ),
                handle.value()
            )
        };
        let bad_rev = |handle: &Handle, rev: &str| {
            format!(
                concat!(
                    r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set","#,
                    r#""path":"/civil/description","value":"x"}}]}}"#
                ),
                handle.value(),
                rev
            )
        };
        let response = run_update(host, &update_request(&[&no_rev(&point)]));
        let (code, message, errors) = rejection_of(&response, 0);
        assert_eq!(code, "InvalidRequest", "{message}");
        assert_eq!(errors[0].path, "/expected_rev", "{message}");
        assert_eq!(errors[0].code, "MissingField");
        let response = run_update(host, &update_request(&[&bad_rev(&point, "\"0\"")]));
        let (code, message, errors) = rejection_of(&response, 0);
        assert_eq!(code, "InvalidRequest", "{message}");
        assert_eq!(errors[0].code, "InvalidRevision", "{message}");
        let response = run_update(
            host,
            &update_request(&[&bad_rev(&point, &(revision + 1).to_string())]),
        );
        let (code, message, _) = rejection_of(&response, 0);
        assert_eq!(code, "Conflict");
        assert!(
            message.contains(&format!("expects revision {}", revision + 1))
                && message.contains(&format!("at revision {revision}")),
            "{message}"
        );
        // The same rules on the delete op.
        let response = run_delete(
            host,
            &delete_request(&[&format!(r#"{{"ref":"{:X}"}}"#, point.value())]),
        );
        let (code, _, errors) = rejection_of(&response, 0);
        assert_eq!(code, "InvalidRequest");
        assert_eq!(errors[0].path, "/expected_rev");
        let response = run_delete(
            host,
            &delete_request(&[&format!(
                r#"{{"ref":"{:X}","expected_rev":99}}"#,
                point.value()
            )]),
        );
        assert_eq!(rejection_of(&response, 0).0, "Conflict");
        assert_eq!(response.undo_step, None);
    });
}

#[test]
fn kinds_without_a_change_or_delete_form_are_refused_per_item() {
    with_capable_caller(|host| {
        // The alignment kind is writable:false: refused even though the
        // caller's declarations hold its capability.
        let alignment =
            crate::plugin::reads::test_support::alignment(host.document_mut(), "AL");
        let response = run_update(
            host,
            &update_request(&[&update_item(
                host,
                alignment,
                &[set("/civil/start_station", "5")],
            )]),
        );
        let (code, message, _) = rejection_of(&response, 0);
        assert_eq!(code, "NotWritable", "{message}");
        // The surface kind is writable, but no change is served for it.
        let mut context = context(host);
        let surface = crate::plugin::writes::entity_create(
            &mut context,
            &OpRequest {
                request_id: 93,
                op_id: ops::OP_CREATE.to_owned(),
                undo: Some(OpUndo {
                    label: "test surface".to_owned(),
                    mode: OpUndoMode::Auto,
                }),
                apply: OpApply::AllOrNothing,
                items: vec![OpItem {
                    item_id: 1,
                    args_json: r#"{"kind":"tin_surface","params":{"/civil/name":"S"}}"#
                        .to_owned(),
                }],
            },
        )
        .unwrap();
        let surface = summary_of(&surface, 0);
        let surface = document::Handle::new(
            u64::from_str_radix(surface["ref"].as_str().unwrap(), 16).unwrap(),
        );
        let response = run_update(
            host,
            &update_request(&[&update_item(host, surface, &[set("/civil/name", r#""T""#)])]),
        );
        let (code, message, _) = rejection_of(&response, 0);
        assert_eq!(code, "NotServedByUpdate");
        assert!(message.contains("no change is served"), "{message}");
        let response = run_delete(host, &delete_request(&[&delete_item(host, surface, false)]));
        let (code, message, _) = rejection_of(&response, 0);
        assert_eq!(code, "NotServedByDelete");
        assert!(message.contains("no delete is served"), "{message}");
        // A ref that names nothing of a registered kind.
        let response = run_update(
            host,
            &update_request(&[&update_item(
                host,
                document::Handle::new(0x1F),
                &[set("/civil/name", r#""x""#)],
            )]),
        );
        assert_eq!(rejection_of(&response, 0).0, "UnknownHandle");
        let response = run_update(
            host,
            &update_request(&[concat!(
                r#"{"ref":"zz","expected_rev":0,"writes":[{"op":"set","path":"/civil/name","v"#,
                r#"lue":"x"}]}"#
            )]),
        );
        let (code, _, errors) = rejection_of(&response, 0);
        assert_eq!(code, "InvalidRequest");
        assert_eq!(errors[0].code, "InvalidRef");
        assert_eq!(response.undo_step, None);
    });
}

// -------------------------------------------------------- undo rules

#[test]
fn the_undo_rules_are_refused_per_request() {
    with_capable_caller(|host| {
        let point = create_point(host, Some(1));
        let item = update_item(host, point, &[set("/civil/description", r#""x""#)]);
        // No undo settings: a change that applies needs them.
        let mut request = update_request(&[&item]);
        request.undo = None;
        let response = run_update(host, &request);
        assert_eq!(rejection_of(&response, 0).0, "UndoRequired");
        // A blank label opens a step with no name: refused.
        let mut request = update_request(&[&item]);
        request.undo.as_mut().unwrap().label = "   ".to_owned();
        let response = run_update(host, &request);
        assert_eq!(rejection_of(&response, 0).0, "UndoLabelRequired");
        // Joining without an open group is refused with a reason.
        let mut request = update_request(&[&item]);
        request.undo.as_mut().unwrap().mode = OpUndoMode::JoinExisting;
        let response = run_update(host, &request);
        let (code, message, _) = rejection_of(&response, 0);
        assert_eq!(code, "NoOpenGroup", "{message}");
        assert_eq!(response.undo_step, None);
    });
}

/// A best-effort request applies the items that pass and refuses the
/// rest with their own reasons, in one undo step for the applied items;
/// a request where no item applies opens no step.
#[test]
fn a_best_effort_request_applies_the_items_that_pass() {
    with_capable_caller(|host| {
        let first = create_point(host, Some(1));
        let second = create_point(host, Some(2));
        let revision = host.revision();
        let response = run_update(
            host,
            &best_effort_update(&[
                &update_item(host, first, &[set("/civil/description", r#""kept""#)]),
                // A member number the drawing does not have: refused.
                &update_item(host, second, &[set("/civil/number", "0")]),
                // Another valid item after the refused one applies.
                &update_item(host, second, &[set("/civil/description", r#""too""#)]),
            ]),
        );
        assert_eq!(response.results.len(), 3);
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Applied { .. }
        ));
        assert_eq!(rejection_of(&response, 1).0, "InvalidParams");
        assert!(matches!(
            &response.results[2].outcome,
            OpItemOutcome::Applied { .. }
        ));
        let step = response.undo_step.as_ref().expect("one undo step");
        assert_eq!(step.label, "Plugin change");
        assert!(host.revision() > revision, "the applied items moved");
        let points = document::classes::aec::civil::cogo_points(host.document());
        assert_eq!(
            points.iter().find(|p| p.number == 1).unwrap().description.as_deref(),
            Some("kept")
        );
        assert_eq!(
            points.iter().find(|p| p.number == 2).unwrap().description.as_deref(),
            Some("too")
        );
        // A request where no item applies opens no step.
        let steps = host.undo_stack_len();
        let response = run_update(
            host,
            &best_effort_update(&[&update_item(
                host,
                first,
                &[set("/civil/number", "0")],
            )]),
        );
        assert_eq!(rejection_of(&response, 0).0, "InvalidParams");
        assert_eq!(response.undo_step, None);
        assert_eq!(host.undo_stack_len(), steps, "no step for the request");
    });
}

// ----------------------------------------------------- all-or-nothing

#[test]
fn a_request_with_one_refused_item_applies_nothing() {
    with_capable_caller(|host| {
        let point = create_point(host, Some(1));
        let revision = host.revision();
        let response = run_update(
            host,
            &update_request(&[
                &update_item(host, point, &[set("/civil/description", r#""changed""#)]),
                // The second item names a kind no change is served for.
                &update_item(
                    host,
                    document::Handle::new(0x1F),
                    &[set("/civil/name", r#""x""#)],
                ),
            ]),
        );
        assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
        assert_eq!(rejection_of(&response, 1).0, "UnknownHandle");
        assert_eq!(response.undo_step, None);
        assert_eq!(host.revision(), revision, "nothing changed");
        let points = document::classes::aec::civil::cogo_points(host.document());
        let point = points.iter().find(|p| p.number == 1).expect("point 1");
        assert_eq!(point.description, None, "the valid item was not applied");
    });
}

#[test]
fn two_valid_items_land_one_undo_step() {
    with_capable_caller(|host| {
        let first = create_point(host, Some(1));
        let second = create_point(host, Some(2));
        let response = run_update(
            host,
            &update_request(&[
                &update_item(host, first, &[set("/civil/description", r#""a""#)]),
                &update_item(host, second, &[set("/civil/description", r#""b""#)]),
            ]),
        );
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Applied { .. }
        ));
        assert!(matches!(
            &response.results[1].outcome,
            OpItemOutcome::Applied { .. }
        ));
        let step = response.undo_step.as_ref().expect("one undo step");
        assert_eq!(step.label, "Plugin change");
        let points = document::classes::aec::civil::cogo_points(host.document());
        assert_eq!(
            points
                .iter()
                .find(|p| p.number == 1)
                .unwrap()
                .description
                .as_deref(),
            Some("a")
        );
        assert_eq!(
            points
                .iter()
                .find(|p| p.number == 2)
                .unwrap()
                .description
                .as_deref(),
            Some("b")
        );
    });
}

// ------------------------------------------------- the cross-item rules

/// The addendum's rules: two items touching the same object, or
/// claiming names or numbers that clash, are refused per item at
/// validation — a validated request never fails while it is applied.
#[test]
fn the_cross_item_rules_are_refused_per_item() {
    with_capable_caller(|host| {
        let first = create_point(host, Some(1));
        let second = create_point(host, Some(2));
        let _third = create_point(host, Some(3));
        let spare = create_point(host, Some(4));
        let group_a = create_group(host, "Alpha", &[1, 3]);
        let group_b = create_group(host, "Beta", &[2, 3]);
        // The same ref named twice in one update request.
        let response = run_update(
            host,
            &update_request(&[
                &update_item(host, first, &[set("/civil/description", r#""a""#)]),
                &update_item(host, first, &[set("/civil/description", r#""b""#)]),
            ]),
        );
        assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
        let (code, _, errors) = rejection_of(&response, 1);
        assert_eq!(code, "InvalidParams");
        assert_eq!(errors[0].code, "DuplicateInRequest");
        assert_eq!(errors[0].path, "/ref");
        // The same ref named twice in one delete request (the spare
        // point no group lists, so the delete's own rules pass).
        let response = run_delete(
            host,
            &delete_request(&[
                &delete_item(host, spare, false),
                &delete_item(host, spare, false),
            ]),
        );
        assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
        let (code, _, errors) = rejection_of(&response, 1);
        assert_eq!(code, "InvalidParams");
        assert_eq!(errors[0].code, "DuplicateInRequest");
        // Two groups renamed to names that differ only in case: the
        // later item is refused, as the codec compares names in any
        // case.
        let response = run_update(
            host,
            &update_request(&[
                &update_item(host, group_a, &[set("/civil/name", r#""Gamma""#)]),
                &update_item(host, group_b, &[set("/civil/name", r#""GAMMA""#)]),
            ]),
        );
        assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
        let (code, _, errors) = rejection_of(&response, 1);
        assert_eq!(code, "InvalidParams");
        assert_eq!(errors[0].code, "DuplicateInRequest");
        // Two points named with names that differ only in case.
        let response = run_update(
            host,
            &update_request(&[
                &update_item(host, first, &[set("/civil/name", r#""bravo""#)]),
                &update_item(host, second, &[set("/civil/name", r#""BRAVO""#)]),
            ]),
        );
        assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
        let (code, _, errors) = rejection_of(&response, 1);
        assert_eq!(code, "InvalidParams");
        assert_eq!(errors[0].code, "DuplicateInRequest");
        // A point number two items claim at once.
        let response = run_update(
            host,
            &update_request(&[
                &update_item(host, first, &[set("/civil/number", "9")]),
                &update_item(host, second, &[set("/civil/number", "9")]),
            ]),
        );
        assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
        let (code, _, errors) = rejection_of(&response, 1);
        assert_eq!(code, "InvalidParams");
        assert_eq!(errors[0].code, "DuplicateInRequest");
        // A number another item frees: refused at validation against
        // the drawing, so the request never rolls back mid-apply.
        let response = run_update(
            host,
            &update_request(&[
                &update_item(host, first, &[set("/civil/number", "9")]),
                &update_item(host, second, &[set("/civil/number", "1")]),
            ]),
        );
        assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
        let (code, _, errors) = rejection_of(&response, 1);
        assert_eq!(code, "InvalidParams");
        assert_eq!(errors[0].code, "NumberInUse");
        assert_eq!(response.undo_step, None);
        // Nothing was changed by any refused request.
        let mut names = named_group_names(host);
        names.sort();
        assert_eq!(names, vec!["Alpha", "Beta"]);
        assert_eq!(group_numbers(host, group_a), vec![1, 3]);
        let points = document::classes::aec::civil::cogo_points(host.document());
        assert!(
            points.iter().any(|p| p.number == 3),
            "the third point stays"
        );
    });
}

// --------------------------------------------- the items' overlay rules

/// The rule that keeps one request from damaging itself: every item is
/// checked against the drawing as the earlier items of the same request
/// leave it. A member list may name no number an earlier item renumbers
/// away — the host's setter would silently drop it and leave the group
/// poorer than the item asked.
#[test]
fn a_group_list_may_not_name_what_an_item_renumbers_away() {
    with_capable_caller(|host| {
        let point = create_point(host, Some(1));
        let _other = create_point(host, Some(2));
        let group = create_group(host, "G", &[1, 2]);
        let response = run_update(
            host,
            &update_request(&[
                &update_item(host, point, &[set("/civil/number", "3")]),
                &update_item(host, group, &[set("/civil/point_numbers", "[1,2]")]),
            ]),
        );
        assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
        let (code, _, errors) = rejection_of(&response, 1);
        assert_eq!(code, "InvalidParams");
        assert_eq!(errors[0].code, "UnknownPoint");
        assert!(
            errors[0].message.contains("earlier items"),
            "{}",
            errors[0].message
        );
        assert_eq!(response.undo_step, None);
        // Nothing was applied: the group keeps its members and the
        // point keeps its number.
        assert_eq!(group_numbers(host, group), vec![1, 2]);
        let points = document::classes::aec::civil::cogo_points(host.document());
        assert!(points.iter().any(|p| p.number == 1), "the point stays");
    });
}

/// Two cascades that both empty the same group: the second is checked
/// against the member list the first rewrite leaves and refuses, so
/// the group cannot end up empty or with the first removal put back.
#[test]
fn a_second_cascade_cannot_empty_a_group_the_first_empties() {
    with_capable_caller(|host| {
        let first = create_point(host, Some(1));
        let second = create_point(host, Some(2));
        create_group(host, "Only", &[1, 2]);
        let response = run_delete(
            host,
            &delete_request(&[
                &delete_item(host, first, true),
                &delete_item(host, second, true),
            ]),
        );
        assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
        let (code, message, errors) = rejection_of(&response, 1);
        assert_eq!(code, "CascadeFailed", "{message}");
        assert_eq!(errors[0].code, "GroupWouldEmpty");
        assert_eq!(response.undo_step, None);
        // Nothing was removed and the group keeps both points.
        assert!(point_number_of(host.document(), first).is_some());
        let group = named_groups(host.document())
            .into_iter()
            .find(|(_, name)| name == "Only")
            .map(|(handle, _)| handle)
            .expect("the group stays");
        assert_eq!(group_numbers(host, group), vec![1, 2]);
    });
}

/// Two cascades on one group with a member to spare: each rewrite is
/// computed against the member list the earlier cascade leaves, so the
/// second write does not put the first removal back.
#[test]
fn two_cascades_are_rewritten_against_the_overlay() {
    with_capable_caller(|host| {
        let first = create_point(host, Some(1));
        let second = create_point(host, Some(2));
        let _third = create_point(host, Some(3));
        let group = create_group(host, "G", &[1, 2, 3]);
        let response = run_delete(
            host,
            &delete_request(&[
                &delete_item(host, first, true),
                &delete_item(host, second, true),
            ]),
        );
        let summary = summary_of(&response, 1);
        assert_eq!(summary["groups"], 1, "the true count for the second");
        assert_eq!(group_numbers(host, group), vec![3], "both removals hold");
        assert!(point_number_of(host.document(), first).is_none());
        assert!(point_number_of(host.document(), second).is_none());
    });
}

/// A renumber that would leave a group without members is refused: the
/// host's point write re-resolves the groups' member lists, so the old
/// number leaves a group that holds only the point — the same rule the
/// member-list writes and the cascade follow.
#[test]
fn a_renumber_that_would_empty_a_group_is_refused() {
    with_capable_caller(|host| {
        let point = create_point(host, Some(1));
        let _other = create_point(host, Some(2));
        let alone = create_group(host, "Alone", &[1]);
        let response = run_update(
            host,
            &update_request(&[
                &update_item(host, point, &[set("/civil/number", "9")]),
                &update_item(host, alone, &[set("/civil/description", r#""x""#)]),
            ]),
        );
        let (code, _, errors) = rejection_of(&response, 0);
        assert_eq!(code, "InvalidParams");
        assert_eq!(errors[0].code, "GroupWouldEmpty");
        assert_eq!(errors[0].path, "/civil/number");
        assert!(
            errors[0].message.contains("Alone") && errors[0].message.contains("re-resolves"),
            "{}",
            errors[0].message
        );
        assert_eq!(rejection_of(&response, 1).0, "RequestNotApplied");
        assert_eq!(response.undo_step, None);
        assert_eq!(group_numbers(host, alone), vec![1], "nothing applied");
        let points = document::classes::aec::civil::cogo_points(host.document());
        assert!(points.iter().any(|p| p.number == 1), "the point stays");
    });
}

/// A group item that writes no member list inherits the one the
/// earlier items leave: the number the renumber took away is dropped,
/// the way the setter's own resolution drops it, so the write
/// validated is the write applied.
#[test]
fn a_group_item_inherits_the_list_the_earlier_items_leave() {
    with_capable_caller(|host| {
        let point = create_point(host, Some(1));
        let _other = create_point(host, Some(2));
        let group = create_group(host, "G", &[1, 2]);
        let response = run_update(
            host,
            &update_request(&[
                &update_item(host, point, &[set("/civil/number", "9")]),
                &update_item(host, group, &[set("/civil/description", r#""left""#)]),
            ]),
        );
        assert!(
            response.undo_step.is_some(),
            "both items apply: {:?}",
            rejection_of(&response, 1)
        );
        assert_eq!(
            group_numbers(host, group),
            vec![2],
            "the dead number is gone"
        );
        let points = document::classes::aec::civil::cogo_points(host.document());
        assert!(points.iter().any(|p| p.number == 9), "the renumber holds");
    });
}

/// Two items cannot set the same group: the later item is refused with
/// the duplicate reason, the earlier one with the all-or-nothing note.
#[test]
fn two_items_cannot_set_the_same_group() {
    with_capable_caller(|host| {
        create_point(host, Some(1));
        let group = create_group(host, "G", &[1]);
        let response = run_update(
            host,
            &update_request(&[
                &update_item(host, group, &[set("/civil/description", r#""a""#)]),
                &update_item(host, group, &[set("/civil/description", r#""b""#)]),
            ]),
        );
        assert_eq!(rejection_of(&response, 0).0, "RequestNotApplied");
        let (code, _, errors) = rejection_of(&response, 1);
        assert_eq!(code, "InvalidParams");
        assert_eq!(errors[0].code, "DuplicateInRequest");
        assert_eq!(errors[0].path, "/ref");
        assert_eq!(response.undo_step, None);
    });
}

// ------------------------------------------------------- the deletes

#[test]
fn a_point_no_group_lists_is_deleted_and_answered() {
    with_capable_caller(|host| {
        let point = create_point(host, Some(7));
        let revision_before = host.revision();
        let response = run_delete(host, &delete_request(&[&delete_item(host, point, false)]));
        let summary = summary_of(&response, 0);
        assert_eq!(summary["ref"], format!("{:X}", point.value()));
        assert_eq!(summary["kind"], "cogo_point");
        assert_eq!(summary["number"], 7);
        assert_eq!(summary["groups"], 0);
        assert_eq!(summary["removed_from_groups"], serde_json::json!([]));
        assert_eq!(summary["rev"], host.revision());
        assert!(host.revision() > revision_before, "the drawing moved");
        let step = response.undo_step.as_ref().expect("one undo step");
        assert_eq!(step.label, "Plugin delete");
        assert!(
            point_number_of(host.document(), point).is_none(),
            "the point is gone"
        );
        assert!(
            document::classes::aec::civil::cogo_points(host.document())
                .iter()
                .all(|p| p.number != 7),
            "the database row is gone"
        );
    });
}

#[test]
fn a_delete_is_refused_while_a_group_lists_the_point() {
    with_capable_caller(|host| {
        let point = create_point(host, Some(1));
        let number = point_number_of(host.document(), point).unwrap();
        create_group(host, "Listed", &[number]);
        create_group(host, "Second", &[number]);
        let revision = host.revision();
        let response = run_delete(host, &delete_request(&[&delete_item(host, point, false)]));
        let (code, message, errors) = rejection_of(&response, 0);
        assert_eq!(code, "HasDependents");
        assert!(message.contains("2 point group(s)"), "{message}");
        assert!(message.contains("\"Listed\""), "{message}");
        assert!(message.contains("\"Second\""), "{message}");
        assert!(message.contains("cascade:true"), "{message}");
        assert_eq!(errors.len(), 2, "one field error per listing group");
        assert!(errors.iter().all(|error| error.code == "ListGroup"));
        let named = errors
            .iter()
            .map(|error| error.message.clone())
            .collect::<Vec<_>>()
            .join("; ");
        assert!(named.contains("Listed"), "{named}");
        assert!(named.contains("Second"), "{named}");
        assert_eq!(response.undo_step, None);
        assert_eq!(host.revision(), revision, "nothing was removed");
        assert!(point_number_of(host.document(), point).is_some());
    });
}

#[test]
fn the_cascade_removes_the_point_from_the_listing_groups() {
    with_capable_caller(|host| {
        let point = create_point(host, Some(1));
        let number = point_number_of(host.document(), point).unwrap();
        let other_point = create_point(host, Some(2));
        let other = point_number_of(host.document(), other_point).unwrap();
        let listed = create_group(host, "Listed", &[number, other]);
        let second = create_group(host, "Second", &[number, other]);
        let keeper = create_group(host, "Keeper", &[other]);
        let response = run_delete(host, &delete_request(&[&delete_item(host, point, true)]));
        let summary = summary_of(&response, 0);
        assert_eq!(summary["groups"], 2, "the true count");
        let removed: Vec<String> = summary["removed_from_groups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|h| h.as_str().unwrap().to_owned())
            .collect();
        assert!(removed.contains(&format!("{:X}", listed.value())));
        assert!(removed.contains(&format!("{:X}", second.value())));
        assert_eq!(summary["groups_truncated"], false);
        assert!(response.undo_step.is_some());
        assert!(
            point_number_of(host.document(), point).is_none(),
            "the point is gone"
        );
        // The listing groups hold their members without the point; the
        // group that never listed it keeps its member.
        assert_eq!(group_numbers(host, listed), vec![other]);
        assert_eq!(group_numbers(host, second), vec![other]);
        assert_eq!(group_numbers(host, keeper), vec![other]);
    });
}

#[test]
fn a_cascade_that_would_empty_a_group_is_refused_per_item() {
    with_capable_caller(|host| {
        let point = create_point(host, Some(1));
        let number = point_number_of(host.document(), point).unwrap();
        create_group(host, "Only", &[number]);
        let revision = host.revision();
        let response = run_delete(host, &delete_request(&[&delete_item(host, point, true)]));
        let (code, message, errors) = rejection_of(&response, 0);
        assert_eq!(code, "CascadeFailed");
        assert!(message.contains("Only"), "{message}");
        assert!(message.contains("empty"), "{message}");
        assert_eq!(errors[0].code, "GroupWouldEmpty");
        assert_eq!(response.undo_step, None);
        assert_eq!(host.revision(), revision);
        assert!(point_number_of(host.document(), point).is_some());
    });
}

/// A group carrying a lock rides the cascade: the host's setter
/// rewrites its member list (the settings its rewrite form keeps are
/// the group's own affair), and the point is removed in the same undo
/// step.
#[test]
fn the_cascade_rewrites_a_group_that_carries_a_lock() {
    with_capable_caller(|host| {
        let point = create_point(host, Some(1));
        let number = point_number_of(host.document(), point).unwrap();
        let keeper_point = create_point(host, Some(2));
        let keeper = point_number_of(host.document(), keeper_point).unwrap();
        let group = create_group(host, "Locked", &[number, keeper]);
        document::classes::aec::civil::set_point_group_overrides(
            host.document_mut(),
            group,
            &document::classes::aec::civil::PointGroupOverrides {
                point_style: None,
                label_style: None,
                elevation: None,
                raw_description: None,
                locked: true,
                classification: document::classes::aec::civil::PointGroupClassification::None,
            },
        )
        .expect("the lock is written");
        let response = run_delete(host, &delete_request(&[&delete_item(host, point, true)]));
        let summary = summary_of(&response, 0);
        assert_eq!(summary["groups"], 1);
        assert!(
            response.undo_step.is_some(),
            "one undo step for the whole request"
        );
        assert!(
            point_number_of(host.document(), point).is_none(),
            "the point is gone"
        );
        assert_eq!(
            group_numbers(host, group),
            vec![keeper],
            "the list lost the point"
        );
    });
}

// ------------------------------------------------ the request shapes

/// Moving and naming many points writes the point database once per
/// request, not once per point: 2,000 points in requests of 128 (two
/// writes each, under the write cap) stay quick, and every point gets
/// its own position and name.
#[test]
fn two_thousand_points_are_moved_and_named_in_one_pass_per_request() {
    with_capable_caller(|host| {
        let mut handles = Vec::new();
        for batch in 0..8u32 {
            let items: Vec<String> = (0..250u32)
                .map(|i| {
                    let n = batch * 250 + i;
                    format!(r#"{{"kind":"cogo_point","params":{{"/civil/position":[{},6900000,10]}}}}"#, 500000 + n)
                })
                .collect();
            let mut context = context(host);
            let response = crate::plugin::writes::entity_create(
                &mut context,
                &OpRequest {
                    request_id: 93,
                    op_id: ops::OP_CREATE.to_owned(),
                    undo: Some(OpUndo { label: "test points".to_owned(), mode: OpUndoMode::Auto }),
                    apply: OpApply::AllOrNothing,
                    items: items
                        .iter()
                        .enumerate()
                        .map(|(at, args)| OpItem { item_id: at as u32, args_json: args.clone() })
                        .collect(),
                },
            )
            .expect("the create serves the request");
            for at in 0..items.len() {
                let summary = summary_of(&response, at);
                handles.push(document::Handle::new(
                    u64::from_str_radix(summary["ref"].as_str().unwrap(), 16).unwrap(),
                ));
            }
        }
        for chunk in handles.chunks(128) {
            let items: Vec<String> = chunk
                .iter()
                .map(|handle| {
                    let n = handle.value();
                    update_item(
                        host,
                        *handle,
                        &[
                            set("/civil/position", &format!("[{},6900100,{}]", 500000 + n, 20 + n % 7)),
                            set("/civil/name", &format!(r#""M{n}""#)),
                        ],
                    )
                })
                .collect();
            let refs: Vec<&str> = items.iter().map(String::as_str).collect();
            let response = run_update(host, &update_request(&refs));
            assert!(response.undo_step.is_some(), "one undo step per request");
            for at in 0..refs.len() {
                summary_of(&response, at);
            }
        }
        let points = document::classes::aec::civil::cogo_points(host.document());
        assert_eq!(points.len(), 2000);
        for (at, handle) in handles.iter().enumerate() {
            let n = handle.value();
            let point = &points[at];
            assert_eq!(point.number, at as u32 + 1);
            assert_eq!(point.position.x, (500000 + n) as f64);
            assert_eq!(point.position.y, 6900100.0);
            assert_eq!(point.position.z, (20 + n % 7) as f64);
            assert_eq!(point.name.as_deref(), Some(format!("M{n}").as_str()));
        }
    });
}

#[test]
fn the_total_write_cap_is_refused_per_request() {
    with_capable_caller(|host| {
        let point = create_point(host, Some(1));
        let write = r#"{"op":"set","path":"/civil/description","value":"x"}"#;
        let writes = std::iter::repeat_n(write, MAX_UPDATE_WRITES + 1)
            .collect::<Vec<_>>()
            .join(",");
        let response = run_update(
            host,
            &update_request(&[&format!(
                r#"{{"ref":"{:X}","expected_rev":{},"writes":[{writes}]}}"#,
                point.value(),
                host.revision(),
            )]),
        );
        let (code, message, _) = rejection_of(&response, 0);
        assert_eq!(code, "TooManyWrites");
        assert!(
            message.contains(&MAX_UPDATE_WRITES.to_string()),
            "{message}"
        );
        assert_eq!(response.undo_step, None);
    });
}

#[test]
fn a_malformed_item_names_the_parse_problem() {
    with_capable_caller(|host| {
        let point = create_point(host, Some(1));
        let response = run_update(
            host,
            &update_request(&[
                // Unexpected end: the object never closes.
                &format!(
                    r#"{{"ref":"{:X}","expected_rev":{},"writes":[{{"op":"set""#,
                    point.value(),
                    host.revision()
                ),
                // Valid JSON, but an array, not an object.
                r#"["ref"]"#,
            ]),
        );
        let (code, first, _) = rejection_of(&response, 0);
        assert_eq!(code, "InvalidRequest");
        assert!(first.contains("not valid JSON"), "{first}");
        let (code, second, _) = rejection_of(&response, 1);
        assert_eq!(code, "InvalidRequest");
        assert!(second.contains("not an object"), "{second}");
        assert_eq!(response.undo_step, None);
    });
}

/// Multi-byte text is safe where the op answers it back: an undo label
/// with `é`, `€` and an emoji rides the answer whole, and an unknown
/// key with the same characters comes back as a field error naming the
/// key — never a sliced character.
#[test]
fn a_multi_byte_label_and_an_unknown_key_are_answered_whole() {
    with_capable_caller(|host| {
        let point = create_point(host, Some(1));
        let mut request = update_request(&[&format!(
            concat!(
                r#"{{"ref":"{:X}","expected_rev":{},"schlüssel €":"x","writes":[{{"op":"set","#,
                r#""pat"#,
                r#"":"/civil/description","value":"déjà vu 🚀"}}]}}"#
            ),
            point.value(),
            host.revision()
        )]);
        request.undo.as_mut().unwrap().label = "Ändern é € 🚀".to_owned();
        let response = run_update(host, &request);
        let (code, _, errors) = rejection_of(&response, 0);
        assert_eq!(code, "InvalidRequest");
        assert_eq!(errors[0].path, "/schlüssel €");
        assert_eq!(response.undo_step, None);
        // The label rides a successful request whole.
        let mut made = update_request(&[&update_item(
            host,
            point,
            &[set("/civil/description", r#""déjà vu 🚀""#)],
        )]);
        made.undo.as_mut().unwrap().label = "Ändern é € 🚀".to_owned();
        let response = run_update(host, &made);
        assert_eq!(
            response.undo_step.as_ref().map(|step| step.label.as_str()),
            Some("Ändern é € 🚀")
        );
        let points = document::classes::aec::civil::cogo_points(host.document());
        assert_eq!(
            points
                .iter()
                .find(|p| p.number == 1)
                .unwrap()
                .description
                .as_deref(),
            Some("déjà vu 🚀")
        );
    });
}

// ------------------------------------------------------------ joining

/// Several requests that join the plugin's open group land exactly one
/// step when the plugin ends the group; the answers name the group's
/// step; a refusal in one of them leaves the others applied; a request
/// whose writes carry only the values the objects already hold reports
/// no step.
#[test]
fn joined_requests_land_one_step_when_the_group_closes() {
    with_capable_caller(|host| {
        let first = create_point(host, Some(1));
        let second = create_point(host, Some(2));
        let steps_open = host.undo_stack_len();
        host.begin_undo_group("Grouped change");
        let batches: [Vec<String>; 4] = [
            vec![update_item(host, first, &[set("/civil/description", r#""één""#)])],
            // A refusal inside the gesture: the request is
            // all-or-nothing, so nothing of it applies, and the
            // gesture's other requests stay applied.
            vec![update_item(host, second, &[set("/civil/number", "0")])],
            // Another applied request after the refused one.
            vec![update_item(host, second, &[set("/civil/description", r#""twee""#)])],
            // A request whose write carries the stored value reports
            // no step, for nothing of it changed the drawing.
            vec![update_item(host, first, &[set("/civil/description", r#""één""#)])],
        ];
        let responses: Vec<OpResponse> = batches
            .iter()
            .map(|items| {
                let items: Vec<&str> = items.iter().map(|s| s.as_str()).collect();
                run_update(host, &joined_update(&items))
            })
            .collect();
        // Every applied request names the group's step; the voided one
        // names none. The last request's write carries the value the
        // point already holds, but the host's writer replaces the
        // point's image all the same — the history's criterion — so it
        // names the step too, and the step lands.
        let ids: Vec<Option<(u64, String)>> = responses
            .iter()
            .map(|response| {
                response
                    .undo_step
                    .as_ref()
                    .map(|step| (step.step_id, step.label.clone()))
            })
            .collect();
        let first_id = ids[0].clone().unwrap_or((0, String::new())).0;
        assert_eq!(
            ids[0].as_ref().map(|(_, label)| label.as_str()),
            Some("Grouped change")
        );
        assert_eq!(ids[1], None, "the voided request reports no step");
        assert_eq!(ids[2], ids[0], "the third request names the group's step");
        assert_eq!(ids[3], ids[0], "the equal-value write still lands");
        assert_ne!(first_id, 0, "the group's step carries a counter id");
        // The refused item of the second request.
        assert_eq!(rejection_of(&responses[1], 0).0, "InvalidParams");
        assert_eq!(
            host.undo_stack_len(),
            steps_open,
            "no step lands while the group is held"
        );
        host.end_undo_group();
        assert_eq!(
            host.undo_stack_len(),
            steps_open + 1,
            "the gesture lands exactly one step"
        );
        let points = document::classes::aec::civil::cogo_points(host.document());
        assert_eq!(
            points.iter().find(|p| p.number == 1).unwrap().description.as_deref(),
            Some("één")
        );
        assert_eq!(
            points.iter().find(|p| p.number == 2).unwrap().description.as_deref(),
            Some("twee")
        );
    });
}

/// The step report of a joined request follows the history's own
/// comparison: a write the host re-resolves to the values the group
/// already carries (a list with a repeated member for the stored one)
/// reports no step and the group lands none; a request whose values
/// equal what the objects carry after an earlier item of the gesture
/// rewrote them names the gesture's step, which lands.
#[test]
fn the_joined_step_report_agrees_with_the_landed_step() {
    with_capable_caller(|host| {
        create_point(host, Some(5));
        let group = create_group(host, "Members", &[5]);
        host.begin_undo_group("Reorder gesture");
        let steps_open = host.undo_stack_len();
        // The repeated member is resolved away: no step either way.
        let mut request = joined_update(&[&update_item(
            host,
            group,
            &[set("/civil/point_numbers", "[5,5]")],
        )]);
        request.apply = OpApply::BestEffort;
        let response = run_update(host, &request);
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Applied { .. }
        ));
        assert_eq!(
            response.undo_step, None,
            "the write the host resolves away reports no step"
        );
        host.end_undo_group();
        assert_eq!(
            host.undo_stack_len(),
            steps_open,
            "the group landed no step for it"
        );
    });
    with_capable_caller(|host| {
        let gone = create_point(host, Some(8));
        create_point(host, Some(7));
        let group = create_group(host, "Members", &[7, 8]);
        host.begin_undo_group("Rewrite gesture");
        // The first request removes point 8 and rewrites the group to
        // [7] (the cascade); the second writes [7] — equal to what the
        // group carries now.
        let mut first_request = delete_request(&[&delete_item(host, gone, true)]);
        first_request.undo.as_mut().unwrap().mode = OpUndoMode::JoinExisting;
        let mut context = context(host);
        let first = entity_delete(&mut context, &first_request)
            .expect("the delete serves the request");
        assert!(
            matches!(
                &first.results[0].outcome,
                OpItemOutcome::Applied { .. }
            ),
            "the removal applies: {:?}",
            first.results[0].outcome
        );
        assert!(first.undo_step.is_some(), "the gesture's step is named");
        let second = run_update(
            host,
            &joined_update(&[&update_item(
                host,
                group,
                &[set("/civil/point_numbers", "[7]")],
            )]),
        );
        assert!(matches!(
            &second.results[0].outcome,
            OpItemOutcome::Applied { .. }
        ));
        assert_eq!(
            second.undo_step, first.undo_step,
            "the equal-value write names the gesture's step"
        );
        let steps_open = host.undo_stack_len();
        host.end_undo_group();
        assert_eq!(
            host.undo_stack_len(),
            steps_open + 1,
            "exactly one step lands for the gesture"
        );
    });
}

/// A member list that only reorders (or repeats) the set the group
/// already carries is a no-op write, like the point's own number: the
/// item applies and reports no step of its own, best-effort or joined —
/// and a joined request gives the open group no step it would not land
/// otherwise.
#[test]
fn a_reordered_member_list_changes_nothing_and_lands_no_step() {
    with_capable_caller(|host| {
        let _first = create_point(host, Some(1));
        let _second = create_point(host, Some(2));
        let group = create_group(host, "Set", &[1, 2]);
        // An own request: applied, no step reported, none landed.
        let steps = host.undo_stack_len();
        let response = run_update(
            host,
            &update_request(&[&update_item(
                host,
                group,
                &[set("/civil/point_numbers", "[2,1]")],
            )]),
        );
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Applied { .. }
        ));
        assert_eq!(
            response.undo_step, None,
            "the reorder lands no step of its own"
        );
        assert_eq!(host.undo_stack_len(), steps, "and none landed");
        assert_eq!(group_numbers(host, group), vec![1, 2]);
        // Best-effort: the same.
        let response = run_update(
            host,
            &best_effort_update(&[&update_item(
                host,
                group,
                &[set("/civil/point_numbers", "[2,1]")],
            )]),
        );
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Applied { .. }
        ));
        assert_eq!(response.undo_step, None, "no step best-effort either");
        assert_eq!(host.undo_stack_len(), steps);
        // Joined: the open group is given no step it would not land.
        host.begin_undo_group("Reorder gesture");
        let steps_open = host.undo_stack_len();
        let mut request = joined_update(&[&update_item(
            host,
            group,
            &[set("/civil/point_numbers", "[2,1]")],
        )]);
        request.apply = OpApply::BestEffort;
        let response = run_update(host, &request);
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Applied { .. }
        ));
        assert_eq!(response.undo_step, None, "the joined reorder names no step");
        host.end_undo_group();
        assert_eq!(
            host.undo_stack_len(),
            steps_open,
            "the group landed no step for it"
        );
    });
}

/// A drawing whose point-group node object is gone — the roots name
/// it, the object is not there — refuses every point and group item at
/// validation (create, change and delete alike), with the missing
/// support named, nothing applied, no step, and nothing of a joined
/// request in the open group. A surface item needs no point support
/// and still applies.
#[test]
fn a_drawing_without_the_point_group_node_is_refused_at_validation() {
    with_capable_caller(|host| {
        let point = create_point(host, Some(1));
        let group = create_group(host, "Kept", &[1]);
        let node = host
            .document()
            .objects
            .values()
            .find_map(|object| match object {
                document::objects::ObjectType::Civil(record)
                    if record.dxf_name == "AECC_POINT_GROUP_NODE" =>
                {
                    Some(record.handle)
                }
                _ => None,
            })
            .expect("the drawing's point-group node");
        host.document_mut().objects.remove(&node);
        let revision = host.revision();
        // The change.
        let response = run_update(
            host,
            &update_request(&[&update_item(
                host,
                point,
                &[set("/civil/description", r#""x""#)],
            )]),
        );
        let (code, message, _) = rejection_of(&response, 0);
        assert_eq!(code, "PointSupportMissing", "{message}");
        assert!(message.contains("_All Points"), "{message}");
        assert_eq!(response.undo_step, None, "no step for the refused request");
        // The removal.
        let response = run_delete(host, &delete_request(&[&delete_item(host, point, false)]));
        assert_eq!(rejection_of(&response, 0).0, "PointSupportMissing");
        // The creation.
        let response = create_response(
            host,
            r#"{"kind":"cogo_point","params":{"/civil/position":[1,2,null]}}"#,
        );
        assert_eq!(rejection_of(&response, 0).0, "PointSupportMissing");
        // The group item the same way.
        let response = run_update(
            host,
            &update_request(&[&update_item(
                host,
                group,
                &[set("/civil/description", r#""y""#)],
            )]),
        );
        assert_eq!(rejection_of(&response, 0).0, "PointSupportMissing");
        assert_eq!(host.revision(), revision, "nothing was applied");
        // A surface item does not need the point support.
        let response = create_response(
            host,
            r#"{"kind":"tin_surface","params":{"/civil/name":"Unsupported"}}"#,
        );
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Applied { .. }
        ));
        // A joined request leaves nothing of itself in the open group.
        host.begin_undo_group("Broken gesture");
        let steps_open = host.undo_stack_len();
        let mut request = joined_update(&[&update_item(
            host,
            point,
            &[set("/civil/description", r#""x""#)],
        )]);
        request.apply = OpApply::BestEffort;
        let response = run_update(host, &request);
        assert_eq!(rejection_of(&response, 0).0, "PointSupportMissing");
        assert_eq!(response.undo_step, None, "the group is given no step");
        host.end_undo_group();
        assert_eq!(
            host.undo_stack_len(),
            steps_open,
            "no step lands for the joined request"
        );
        // The drawing still carries the point and the group.
        assert_eq!(point_number_of(host.document(), point), Some(1));
        assert_eq!(group_numbers(host, group), vec![1]);
    });
}

/// A point group the host's setter refuses is refused per item at
/// validation: one that carries overrides, and one whose record the
/// drawing's point-group node does not list.
#[test]
fn groups_the_setter_refuses_are_refused_at_validation() {
    with_capable_caller(|host| {
        create_point(host, Some(1));
        let group = create_group(host, "Plain", &[1]);
        // The group a node does not list: the same record under a fresh
        // handle — record-level visible, not a member of the node.
        let record = group_record(host.document(), group)
            .expect("the group's record")
            .clone();
        let twin_handle = document::Handle::new(0x7F01);
        host.document_mut()
            .objects
            .insert(twin_handle, document::objects::ObjectType::Civil(record));
        let response = run_update(
            host,
            &update_request(&[&update_item(
                host,
                twin_handle,
                &[set("/civil/description", r#""x""#)],
            )]),
        );
        let (code, message, errors) = rejection_of(&response, 0);
        assert_eq!(code, "InvalidParams", "{message}");
        assert_eq!(errors[0].code, "GroupUnregistered", "{message}");
        // The group that carries overrides.
        let overrides = document::classes::aec::civil::PointGroupOverrides {
            locked: true,
            point_style: None,
            label_style: None,
            elevation: None,
            raw_description: None,
            classification: document::classes::aec::civil::PointGroupClassification::None,
        };
        document::classes::aec::civil::set_point_group_overrides(
            host.document_mut(),
            group,
            &overrides,
        )
        .expect("the overrides are set");
        let response = run_update(
            host,
            &update_request(&[&update_item(
                host,
                group,
                &[set("/civil/description", r#""x""#)],
            )]),
        );
        let (code, message, errors) = rejection_of(&response, 0);
        assert_eq!(code, "InvalidParams", "{message}");
        assert_eq!(errors[0].code, "GroupOverrides", "{message}");
        // The reason says what would happen: the host's setter would
        // drop the overrides, so the group cannot be changed through
        // this API in this version.
        assert!(errors[0].message.contains("drop"), "{}", errors[0].message);
        assert!(
            errors[0].message.contains("cannot be changed"),
            "{}",
            errors[0].message
        );
        assert!(
            errors[0].message.contains("in this version"),
            "{}",
            errors[0].message
        );
        assert_eq!(response.undo_step, None);
    });
}

/// A best-effort request may join the open group: applied items land in
/// the group's step, refused items carry their reasons, and the group's
/// step lands once when the plugin ends the group.
#[test]
fn a_best_effort_request_joins_the_open_group() {
    with_capable_caller(|host| {
        let first = create_point(host, Some(1));
        let second = create_point(host, Some(2));
        host.begin_undo_group("Bulk edit");
        let steps_open = host.undo_stack_len();
        let mut request = best_effort_update(&[
            &update_item(host, first, &[set("/civil/description", r#""held""#)]),
            &update_item(host, second, &[set("/civil/position", "[1,2,3]")]),
            &update_item(host, first, &[set("/civil/number", "0")]),
        ]);
        request.undo.as_mut().unwrap().mode = OpUndoMode::JoinExisting;
        let response = run_update(host, &request);
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Applied { .. }
        ));
        assert!(matches!(
            &response.results[1].outcome,
            OpItemOutcome::Applied { .. }
        ));
        assert_eq!(rejection_of(&response, 2).0, "InvalidParams");
        let step = response.undo_step.as_ref().expect("the group's step");
        assert_eq!(step.label, "Bulk edit");
        assert_eq!(host.undo_stack_len(), steps_open);
        host.end_undo_group();
        assert_eq!(
            host.undo_stack_len(),
            steps_open + 1,
            "exactly one step for the joined best-effort request"
        );
        let points = document::classes::aec::civil::cogo_points(host.document());
        let moved = points.iter().find(|p| p.number == 2).unwrap();
        assert_eq!(
            (moved.position.x, moved.position.y, moved.position.z),
            (1.0, 2.0, 3.0)
        );
    });
}
