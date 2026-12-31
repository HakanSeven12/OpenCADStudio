//! Civil data read through op requests.

use super::*;

/// API v47, S03a: `entity.describe@1` rides the same host dispatch — each
/// item names one kind and is answered with that kind's catalog (the record
/// schema's field walk plus the decoded civil parameters) under the catalog
/// fingerprint; a kind the host does not know is refused per item.
#[test]
fn op_invoke_describe_answers_the_kind_catalog_and_refuses_an_unknown_kind() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OP_DESCRIBE};
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let request = |items: Vec<OpItem>| OpRequest {
        request_id: 22,
        op_id: OP_DESCRIBE.to_owned(),
        undo: None,
        apply: OpApply::AllOrNothing,
        items,
    };
    let answer = |host: &mut HostSession<'_>, request: &OpRequest| {
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(request.clone()),
            },
            &mut |_| {},
            true,
        )
    };
    let items = |args: &[&str]| {
        args.iter()
            .enumerate()
            .map(|(item_id, args_json)| OpItem {
                item_id: item_id as u32,
                args_json: (*args_json).to_owned(),
            })
            .collect()
    };
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        &request(items(&[
            r#"{"kind":"alignment"}"#,
            r#"{"kind":"point_group"}"#,
            r#"{"kind":"steerline"}"#,
        ])),
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert_eq!(response.results.len(), 3);
    assert_eq!(response.undo_step, None);
    let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
        panic!("a registered kind is applied");
    };
    assert!(summary_json.contains("\"kind\":\"alignment\""));
    assert!(summary_json.contains("AECC_ALIGNMENT"));
    assert!(summary_json.contains("\"catalog_fingerprint\""));
    assert!(summary_json.contains("/civil/station_equations"));
    // The generic record part is the record schema's field walk, with the
    // identity paths read-only.
    assert!(summary_json.contains("\"path\":\"/common/handle\""));
    let OpItemOutcome::Applied { summary_json: group_summary } = &response.results[1].outcome
    else {
        panic!("the point group kind is applied");
    };
    assert!(group_summary.contains("AECC_POINT_PG"));
    assert!(group_summary.contains("/civil/point_numbers"));
    assert!(matches!(
        &response.results[2].outcome,
        OpItemOutcome::Rejected { code, .. } if code == "UnknownKind"
    ));
    let PluginResponse::OpResult(response) = answer(
        &mut host,
        &request(items(&[r#"{"kind":"alignment"}"#])),
    ) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    // The fingerprint is stable across requests.
    let OpItemOutcome::Applied { summary_json: again } = &response.results[0].outcome else {
        panic!("a registered kind is applied");
    };
    assert_eq!(
        again[again.find("\"catalog_fingerprint\"").unwrap()..],
        summary_json[summary_json.find("\"catalog_fingerprint\"").unwrap()..]
    );
}

/// API v47, S03b: the bounded reads ride the host dispatch over real civil
/// data — `entity.resolve@1` answers handles with their kind, `entity.get@1`
/// serves the values at catalog-listed paths (record fields and decoded
/// `/civil` parameters) with the drawing's revision, and `entity.page@1`
/// pages a child-row collection in its natural order behind a cursor bound
/// to that revision. An unlisted path, a stale revision, an altered cursor
/// or a missing selector is refused per item.
#[test]
fn op_invoke_entity_reads_serve_real_civil_data_under_their_caps() {
    use document::classes::aec::civil as c3d;
    use document::types::Vector2;
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{
        OpApply, OpFieldError, OpItem, OpItemOutcome, OpRequest, OP_GET, OP_PAGE, OP_RESOLVE,
    };
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    // The alignment the reads serve, created the way the host's civil
    // commands create one: six line elements through seven points.
    let alignment = {
        let doc = &mut app.tabs[tab].scene.session.document;
        c3d::add_alignment(
            doc,
            "AL-READS",
            &[
                Vector2::new(0.0, 0.0),
                Vector2::new(100.0, 0.0),
                Vector2::new(200.0, 0.0),
                Vector2::new(200.0, 100.0),
                Vector2::new(100.0, 100.0),
                Vector2::new(0.0, 100.0),
                Vector2::new(0.0, 0.0),
            ],
            None,
        )
        .expect("the test alignment is created")
    };
    let handle = format!("{:X}", alignment.value());
    let revision = app.tabs[tab].edit_revision;
    // A plain entity the drawing also carries: no registered kind names it.
    let plain = {
        use document::entities::{EntityType, Line};
        use document::types::Vector3;
        let doc = &mut app.tabs[tab].scene.session.document;
        doc.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
        )))
        .expect("the plain line is created")
    };
    let plain_handle = format!("{:X}", plain.value());
    // The reads are budget reads: the caller acquires its grant first
    // (every read below answers from the ledger the acquire filled), and
    // each read item names it. The acquire rides the same dispatch.
    let grant_id = {
        let mut host = HostSession::new(&mut app, tab);
        let acquire = OpRequest {
            request_id: 231,
            op_id: ocs_plugin_api::ops::OP_READ_GRANT.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: r#"{"requested_rows":100000,"requested_bytes":1048576,"window_ms":3600000}"#.to_owned(),
            }],
        };
        let PluginResponse::OpResult(response) = ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(acquire),
            },
            &mut |_| {},
            true,
        ) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!("the acquire is applied");
        };
        let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
        summary["grant_id"].as_str().expect("a grant id").to_owned()
    };
    // The items' JSON, built small so each call stays on one line.
    let resolve_args = |handles: &str| format!(r#"{{"handles":[{handles}]}}"#);
    let get_args = |paths: &str| {
        format!(r#"{{"handle":"{handle}","grant_id":"{grant_id}","paths":[{paths}]}}"#)
    };
    let page_args = |collection: &str, range: &str| {
        format!(r#"{{"handle":"{handle}","grant_id":"{grant_id}","collection":"{collection}","range":{range}}}"#)
    };
    // The filters ride the item, not the range.
    let page_where = |collection: &str, field: &str, value: &str| {
        format!(
            "{{\"handle\":\"{handle}\",\"grant_id\":\"{grant_id}\",\"collection\":\"{collection}\",\
             \"range\":{{\"limit\":200}},\"where\":{{\"field\":\"{field}\",\"eq\":{value}}}}}"
        )
    };
    let answer = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        let mut host = HostSession::new(app, tab);
        let request = OpRequest {
            request_id: 23,
            op_id: op_id.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: args.to_owned(),
            }],
        };
        match ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        ) {
            PluginResponse::OpResult(response) => response,
            other => panic!("an OpInvoke is answered with OpResult, got {other:?}"),
        }
    };
    let applied = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        let response = answer(app, op_id, args);
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!(
                "{op_id} {args} is applied, got {:?}",
                response.results[0].outcome
            );
        };
        serde_json::from_str::<serde_json::Value>(summary_json).expect("summary JSON")
    };
    let rejected = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        let response = answer(app, op_id, args);
        match &response.results[0].outcome {
            OpItemOutcome::Rejected {
                code,
                message,
                field_errors,
            } => (code.clone(), message.clone(), field_errors.clone()),
            OpItemOutcome::Applied { .. } => panic!("{op_id} {args} is refused"),
        }
    };

    // resolve: the alignment by its kind, an unknown handle as unknown —
    // an unregistered handle text and a real entity of another family both.
    let resolved = applied(
        &mut app,
        OP_RESOLVE,
        &resolve_args(&format!(r#""{handle}","{plain_handle}","DEADBEEF""#)),
    );
    assert_eq!(resolved["rev"], revision);
    assert_eq!(resolved["resolved"][0]["handle"], handle);
    assert_eq!(resolved["resolved"][0]["kind"], "alignment");
    assert_eq!(resolved["resolved"][1]["kind"], "unknown");
    assert_eq!(resolved["resolved"][2]["kind"], "unknown");

    // get: record fields and decoded civil parameters, plus the revision.
    let values = applied(
        &mut app,
        OP_GET,
        &get_args(
            r#""/common/handle","/data/Civil/dxf_name","/civil/start_station","/civil/elements""#,
        ),
    );
    assert_eq!(values["rev"], revision);
    assert_eq!(values["values"]["/common/handle"], alignment.value());
    assert_eq!(values["values"]["/data/Civil/dxf_name"], "AECC_ALIGNMENT");
    assert_eq!(values["values"]["/civil/start_station"], 0.0);
    let elements = values["values"]["/civil/elements"]
        .as_array()
        .expect("the decoded elements list")
        .clone();
    assert_eq!(elements.len(), 6, "six line elements");
    // A path the catalog does not list refuses the item, naming the path.
    let (code, _, errors) = rejected(
        &mut app,
        OP_GET,
        &get_args(r#""/civil/design_speeds""#),
    );
    assert_eq!(code, "UnknownPath");
    let named: Option<&OpFieldError> = errors
        .iter()
        .find(|error| error.path == "/civil/design_speeds");
    assert_eq!(named.expect("a field error naming the path").code, "UnknownPath");
    // A stale expected revision is a Conflict naming both revisions.
    let (code, message, _) = rejected(
        &mut app,
        OP_GET,
        &format!(
            r#"{{"handle":"{handle}","grant_id":"{grant_id}","paths":["/common/handle"],"expected_rev":{}}}"#,
            revision.wrapping_add(999)
        ),
    );
    assert_eq!(code, "Conflict");
    assert!(message.contains("999"), "{message}");
    // A handle that names an entity of no registered kind is refused per
    // item, for a get and for a page alike.
    let args = |what: &str| format!(r#"{{"handle":"{plain_handle}","grant_id":"{grant_id}",{what}}}"#);
    let (code, message, _) = rejected(&mut app, OP_GET, &args(r#""paths":["/common/handle"]"#));
    assert_eq!(code, "UnknownHandle", "{message}");
    let (code, ..) = rejected(
        &mut app,
        OP_PAGE,
        &args(r#""collection":"/civil/elements","range":{"limit":2}"#),
    );
    assert_eq!(code, "UnknownHandle");
    // A collection of another registered kind is no collection of this
    // one: the alignment does not page the point group's member numbers.
    let (code, message, _) = rejected(
        &mut app,
        OP_PAGE,
        &page_args("/civil/point_numbers", r#"{"limit":2}"#),
    );
    assert_eq!(code, "UnknownPath");
    assert!(message.contains("point_numbers"), "{message}");

    // page: two rows at a time through the six elements, in natural order,
    // the cursor bound to the revision.
    let page = |app: &mut OpenCADStudio, args: &str| applied(app, OP_PAGE, args);
    let first = page(&mut app, &page_args("/civil/elements", r#"{"limit":2}"#));
    assert_eq!(first["rows"].as_array().unwrap().len(), 2);
    assert_eq!(first["rows"][0], elements[0]);
    let cursor = first["cursor"].as_str().expect("a cursor while rows remain").to_owned();
    let resume = |cursor: &str| {
        format!(r#"{{"cursor":"{cursor}","limit":2}}"#)
    };
    let second = page(&mut app, &page_args("/civil/elements", &resume(&cursor)));
    assert_eq!(second["rows"][0], elements[2]);
    let cursor = second["cursor"].as_str().unwrap().to_owned();
    let third = page(&mut app, &page_args("/civil/elements", &resume(&cursor)));
    assert_eq!(third["rows"][1], elements[5]);
    assert!(third["cursor"].is_null(), "the last page names no cursor");
    // The page limit at its bounds: 0 and 201 are refused per item with a
    // reason naming the bound, 1 and 200 are accepted.
    for (limit, refused_expected) in [("0", true), ("201", true), ("1", false), ("200", false)] {
        let args = page_args("/civil/elements", &format!(r#"{{"limit":{limit}}}"#));
        if refused_expected {
            let (code, message, errors) = rejected(&mut app, OP_PAGE, &args);
            assert_eq!(code, "InvalidRequest", "{message}");
            assert!(
                errors
                    .iter()
                    .any(|error| error.path == "/range/limit" && error.code == "LimitOutOfRange"),
                "the reason names the limit: {errors:?}"
            );
        } else {
            let served = page(&mut app, &args);
            let rows = served["rows"].as_array().expect("rows").len();
            let expected = if limit == "1" { 1 } else { elements.len() };
            assert_eq!(rows, expected, "limit {limit}");
        }
    }
    // An altered cursor is a Conflict, never a shorter scan.
    let mut altered = first["cursor"].as_str().unwrap().to_owned();
    let at = altered.rfind('-').unwrap() + 1;
    let flip = |c: char| if c == '0' { '1' } else { '0' };
    let flipped: String = altered[at..].chars().map(flip).collect();
    altered.replace_range(at.., &flipped);
    let (code, ..) = rejected(
        &mut app,
        OP_PAGE,
        &page_args("/civil/elements", &resume(&altered)),
    );
    assert_eq!(code, "Conflict");
    // Bound filters on one field: the first element (none before it).
    let filtered = page(&mut app, &page_where("/civil/elements", "/previous", "0"));
    assert_eq!(filtered["rows"].as_array().unwrap().len(), 1);
    assert_eq!(filtered["rows"][0], elements[0]);
    // A collection the kind lists only as a field, and one it does not
    // list at all, are refused per item.
    let (code, ..) = rejected(
        &mut app,
        OP_PAGE,
        &page_args("/civil/start_station", r#"{"limit":2}"#),
    );
    assert_eq!(code, "NotACollection");
    let (code, ..) = rejected(
        &mut app,
        OP_PAGE,
        &page_args("/civil/nope", r#"{"limit":2}"#),
    );
    assert_eq!(code, "UnknownPath");
    // A page without its range has no selector and is refused per item.
    let (code, ..) = rejected(
        &mut app,
        OP_PAGE,
        &format!(r#"{{"handle":"{handle}","grant_id":"{grant_id}","collection":"/civil/elements"}}"#),
    );
    assert_eq!(code, "InvalidRequest");
    // A page asked with another revision is refused: the cursor binds the
    // snapshot it was made at, and the revision is the drawing's counter.
    app.tabs[tab].edit_revision += 1;
    let (code, message, _) = rejected(
        &mut app,
        OP_PAGE,
        &page_args("/civil/elements", &resume(first["cursor"].as_str().unwrap())),
    );
    assert_eq!(code, "Conflict");
    assert!(message.contains("revision"), "{message}");
}

/// API v47, S03c: the aggregate and dependents reads ride the host
/// dispatch over real civil data. `entity.aggregate@1` answers count and
/// the minimum, maximum and sum of a numeric field over a child-row
/// collection, behind the page's bound filters, and refuses a stale
/// revision; `entity.dependents@1` answers the objects that depend on the
/// alignment the host's creation functions built — its profile and its
/// offset alignment — each with its kind and handle, under the true
/// total, the truncation flag and the drawing's revision.
#[test]
fn op_invoke_aggregate_and_dependents_serve_real_civil_data_under_their_caps() {
    use document::classes::aec::civil as c3d;
    use document::types::Vector2;
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{
        OpApply, OpItem, OpItemOutcome, OpRequest, OP_AGGREGATE, OP_DEPENDENTS,
    };
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    // The alignment the reads serve, a profile of it and an offset
    // alignment of it, created the way the host's civil commands create
    // them.
    let (alignment, profile, offset) = {
        let doc = &mut app.tabs[tab].scene.session.document;
        let alignment = c3d::add_alignment(
            doc,
            "AL-OPS",
            &[
                Vector2::new(0.0, 0.0),
                Vector2::new(300.0, 0.0),
                Vector2::new(300.0, 100.0),
                Vector2::new(0.0, 100.0),
                Vector2::new(0.0, 0.0),
            ],
            None,
        )
        .expect("the test alignment is created");
        let profile = c3d::add_profile_with_curves(
            doc,
            alignment,
            "PROF-OPS",
            &[
                Vector2::new(0.0, 100.0),
                Vector2::new(150.0, 110.0),
                Vector2::new(300.0, 100.0),
            ],
            &[c3d::VerticalCurve::ParabolaK(0.5)],
            None,
        )
        .expect("the test profile is created");
        let offset = c3d::add_offset_alignment(doc, alignment, "OFF-OPS", 10.0, None, None)
            .expect("the test offset alignment is created");
        (alignment, profile, offset)
    };
    let handle = format!("{:X}", alignment.value());
    let revision = app.tabs[tab].edit_revision;
    let answer = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        let mut host = HostSession::new(app, tab);
        let request = OpRequest {
            request_id: 24,
            op_id: op_id.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: args.to_owned(),
            }],
        };
        match ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        ) {
            PluginResponse::OpResult(response) => response,
            other => panic!("an OpInvoke is answered with OpResult, got {other:?}"),
        }
    };
    let applied = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        let response = answer(app, op_id, args);
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!(
                "{op_id} {args} is applied, got {:?}",
                response.results[0].outcome
            );
        };
        serde_json::from_str::<serde_json::Value>(summary_json).expect("summary JSON")
    };
    let rejected = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        let response = answer(app, op_id, args);
        match &response.results[0].outcome {
            OpItemOutcome::Rejected { code, message, .. } => (code.clone(), message.clone()),
            OpItemOutcome::Applied { .. } => panic!("{op_id} {args} is refused"),
        }
    };

    // aggregate: count and the numbers of the element ids over the whole
    // collection, then `count` alone, then the page's bound filters.
    // The reads are budget reads: the caller acquires its grant first.
    let grant_id = {
        let summary = applied(
            &mut app,
            ocs_plugin_api::ops::OP_READ_GRANT,
            r#"{"requested_rows":100000,"requested_bytes":1048576,"window_ms":3600000}"#,
        );
        summary["grant_id"].as_str().expect("a grant id").to_owned()
    };
    let aggregate = |extra: &str| {
        format!(
            r#"{{"handle":"{handle}","grant_id":"{grant_id}","collection":"/civil/elements","field":"/id"{extra}}}"#
        )
    };
    let stats = applied(&mut app, OP_AGGREGATE, &aggregate(""));
    assert_eq!(stats["rev"], revision);
    let count = stats["count"].as_u64().expect("the row count");
    assert!(count > 0, "the alignment carries elements");
    let (min, max, sum) = (
        stats["min"].as_f64().expect("a minimum"),
        stats["max"].as_f64().expect("a maximum"),
        stats["sum"].as_f64().expect("a sum"),
    );
    assert!(min <= max, "{min} <= {max}");
    assert!(sum >= max, "the sum of positive ids covers the maximum");
    let counted = applied(
        &mut app,
        OP_AGGREGATE,
        &format!(
            r#"{{"handle":"{handle}","grant_id":"{grant_id}","collection":"/civil/elements","field":"count"}}"#
        ),
    );
    assert_eq!(counted["count"], count);
    assert!(counted.get("min").is_none(), "a count carries no numbers");
    let filtered = applied(
        &mut app,
        OP_AGGREGATE,
        &aggregate(r#","where":{"field":"/previous","eq":0}"#),
    );
    assert_eq!(filtered["count"], 1, "only the first element has no previous");
    assert_eq!(filtered["min"], min, "the first element carries the lowest id");
    // A stale expected revision is a Conflict; so is an unlisted collection.
    let count_field = r#""collection":"/civil/elements","field":"count""#;
    let stale = format!(
        r#"{{"handle":"{handle}","grant_id":"{grant_id}",{count_field},"expected_rev":{}}}"#,
        revision.wrapping_add(5)
    );
    let (code, message) = rejected(&mut app, OP_AGGREGATE, &stale);
    assert_eq!(code, "Conflict", "{message}");
    let (code, ..) = rejected(
        &mut app,
        OP_AGGREGATE,
        &format!(
            r#"{{"handle":"{handle}","grant_id":"{grant_id}","collection":"/civil/nope","field":"count"}}"#
        ),
    );
    assert_eq!(code, "UnknownPath");

    // dependents: the alignment's two profiles and its offset alignment,
    // each with its kind and handle, under the true total and the revision.
    let dependents = applied(
        &mut app,
        OP_DEPENDENTS,
        &format!(r#"{{"handle":"{handle}","grant_id":"{grant_id}"}}"#),
    );
    assert_eq!(dependents["document_rev"], revision);
    assert_eq!(dependents["total_dependents"], 2);
    assert_eq!(dependents["truncated"], false);
    let entries = dependents["dependents"].as_array().expect("the list");
    assert_eq!(entries.len(), 2);
    assert!(
        entries.contains(&serde_json::json!({
            "ref": format!("{:X}", profile.value()), "kind": "profile"
        })),
        "the profile is a dependent: {entries:?}"
    );
    assert!(
        entries.contains(&serde_json::json!({
            "ref": format!("{:X}", offset.value()), "kind": "alignment"
        })),
        "the offset alignment is a dependent: {entries:?}"
    );
    // The profile kind's dependents are not known in this version: an
    // empty list with a true total of zero.
    let profile_dependents = applied(
        &mut app,
        OP_DEPENDENTS,
        &format!(r#"{{"handle":"{:X}","grant_id":"{grant_id}"}}"#, profile.value()),
    );
    assert_eq!(profile_dependents["total_dependents"], 0);
    // A stale expected revision is a Conflict here too.
    let (code, ..) = rejected(
        &mut app,
        OP_DEPENDENTS,
        &format!(
            r#"{{"handle":"{handle}","grant_id":"{grant_id}","expected_rev":{}}}"#,
            revision + 1
        ),
    );
    assert_eq!(code, "Conflict");
}

/// API v47, S03d: the kind listing rides the host dispatch over real civil
/// data. `entity.list@1` answers the objects of one kind — the alignments
/// the host's creation function built, not the profile or the plain line —
/// one bounded page at a time, the cursor alone continuing to the end,
/// exactly every object once, under the true total and the truncation
/// flag. A cursor of another revision is refused with `Conflict`, an
/// unknown kind is refused per item, multi-byte text in an unknown
/// argument key is refused safely, and the limits 1 and 200 are accepted
/// while 0 and 201 are refused.
#[test]
fn op_invoke_entity_list_serves_real_civil_data_under_its_caps() {
    use document::classes::aec::civil as c3d;
    use document::types::Vector2;
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpFieldError, OpItem, OpItemOutcome, OpRequest, OP_LIST};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    // The alignments the list serves, created the way the host's civil
    // commands create them, plus a profile of the first (another kind)
    // and a plain line (no registered kind at all).
    let (first, second, third) = {
        let doc = &mut app.tabs[tab].scene.session.document;
        let first = c3d::add_alignment(
            doc,
            "AL-LIST-A",
            &[
                Vector2::new(0.0, 0.0),
                Vector2::new(100.0, 0.0),
                Vector2::new(100.0, 100.0),
                Vector2::new(0.0, 0.0),
            ],
            None,
        )
        .expect("the first test alignment is created");
        let second = c3d::add_alignment(
            doc,
            "AL-LIST-B",
            &[
                Vector2::new(0.0, 0.0),
                Vector2::new(50.0, 0.0),
                Vector2::new(50.0, 50.0),
                Vector2::new(0.0, 0.0),
            ],
            None,
        )
        .expect("the second test alignment is created");
        c3d::add_profile_with_curves(
            doc,
            first,
            "PROF-LIST",
            &[
                Vector2::new(0.0, 10.0),
                Vector2::new(50.0, 20.0),
                Vector2::new(100.0, 15.0),
            ],
            &[c3d::VerticalCurve::ParabolaK(0.5)],
            None,
        )
        .expect("the test profile is created");
        let third = c3d::add_alignment(
            doc,
            "AL-LIST-C",
            &[
                Vector2::new(0.0, 0.0),
                Vector2::new(20.0, 0.0),
                Vector2::new(20.0, 20.0),
                Vector2::new(0.0, 0.0),
            ],
            None,
        )
        .expect("the third test alignment is created");
        (first, second, third)
    };
    {
        use document::entities::{EntityType, Line};
        use document::types::Vector3;
        let doc = &mut app.tabs[tab].scene.session.document;
        doc.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(10.0, 0.0, 0.0),
        )))
        .expect("the plain line is created");
    }
    let revision = app.tabs[tab].edit_revision;
    // The reads are budget reads: the caller acquires its grant first, and
    // the list test's answer closure names it on every item.
    let grant_id = {
        let mut host = HostSession::new(&mut app, tab);
        let acquire = OpRequest {
            request_id: 251,
            op_id: ocs_plugin_api::ops::OP_READ_GRANT.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: r#"{"requested_rows":100000,"requested_bytes":1048576,"window_ms":3600000}"#.to_owned(),
            }],
        };
        let PluginResponse::OpResult(response) = ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(acquire),
            },
            &mut |_| {},
            true,
        ) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!("the acquire is applied");
        };
        let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
        summary["grant_id"].as_str().expect("a grant id").to_owned()
    };
    let granted = |args: &str| format!(r#"{{"grant_id":"{grant_id}",{}"#, &args[1..]);
    let answer = |app: &mut OpenCADStudio, args: &str| {
        let mut host = HostSession::new(app, tab);
        let request = OpRequest {
            request_id: 25,
            op_id: OP_LIST.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: granted(args),
            }],
        };
        match ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        ) {
            PluginResponse::OpResult(response) => response,
            other => panic!("an OpInvoke is answered with OpResult, got {other:?}"),
        }
    };
    let applied = |app: &mut OpenCADStudio, args: &str| {
        let response = answer(app, args);
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!("the list {args} is applied, got {:?}", response.results[0].outcome);
        };
        serde_json::from_str::<serde_json::Value>(summary_json).expect("summary JSON")
    };
    let rejected = |app: &mut OpenCADStudio, args: &str| -> (String, String, Vec<OpFieldError>) {
        let response = answer(app, args);
        match &response.results[0].outcome {
            OpItemOutcome::Rejected {
                code,
                message,
                field_errors,
            } => (code.clone(), message.clone(), field_errors.clone()),
            OpItemOutcome::Applied { .. } => panic!("the list {args} is refused"),
        }
    };

    // The whole list: the three alignments in the document's order, the
    // profile and the plain line not among them.
    let all = applied(&mut app, r#"{"kind":"alignment"}"#);
    assert_eq!(all["rev"], revision);
    assert_eq!(all["total"], 3);
    assert_eq!(all["truncated"], false);
    assert!(all["cursor"].is_null(), "a whole list names no cursor");
    let expected = [
        serde_json::json!({ "ref": format!("{first:X}"), "kind": "alignment" }),
        serde_json::json!({ "ref": format!("{second:X}"), "kind": "alignment" }),
        serde_json::json!({ "ref": format!("{third:X}"), "kind": "alignment" }),
    ];
    assert_eq!(all["objects"].as_array().unwrap(), &expected);

    // Paging two at a time: the cursor alone continues, to the end, every
    // object exactly once.
    let first_page = applied(&mut app, r#"{"kind":"alignment","range":{"limit":2}}"#);
    assert_eq!(first_page["objects"].as_array().unwrap(), &expected[..2]);
    assert_eq!(first_page["total"], 3);
    assert_eq!(first_page["truncated"], true);
    let cursor = first_page["cursor"].as_str().expect("a cursor").to_owned();
    let last_page = applied(
        &mut app,
        &format!(r#"{{"kind":"alignment","range":{{"cursor":"{cursor}","limit":2}}}}"#),
    );
    assert_eq!(last_page["objects"].as_array().unwrap(), &expected[2..]);
    assert_eq!(last_page["total"], 3);
    assert_eq!(last_page["truncated"], false);
    assert!(last_page["cursor"].is_null(), "the last page names no cursor");

    // The limits at their bounds: 0 and 201 are refused per item with a
    // reason naming the bound, 1 and 200 are accepted.
    for (limit, refused_expected) in [("0", true), ("201", true), ("1", false), ("200", false)] {
        let args = format!(r#"{{"kind":"alignment","range":{{"limit":{limit}}}}}"#);
        if refused_expected {
            let (code, message, errors) = rejected(&mut app, &args);
            assert_eq!(code, "InvalidRequest", "{message}");
            assert!(
                errors
                    .iter()
                    .any(|error| error.path == "/range/limit" && error.code == "LimitOutOfRange"),
                "the reason names the limit: {errors:?}"
            );
        } else {
            let served = applied(&mut app, &args);
            let objects = served["objects"].as_array().expect("objects").len();
            let want = if limit == "1" { 1 } else { 3 };
            assert_eq!(objects, want, "limit {limit}");
        }
    }

    // A cursor of another revision is a Conflict: the cursor binds the
    // snapshot it was made at.
    app.tabs[tab].edit_revision += 1;
    let (code, message, _) = rejected(
        &mut app,
        &format!(r#"{{"kind":"alignment","range":{{"cursor":"{cursor}"}}}}"#),
    );
    assert_eq!(code, "Conflict", "{message}");
    assert!(message.contains("revision"), "{message}");

    // An unknown kind is refused per item; multi-byte text in an unknown
    // argument key is refused safely and stays within the frame caps.
    let (code, ..) = rejected(&mut app, r#"{"kind":"nope"}"#);
    assert_eq!(code, "UnknownKind");
    let (code, _, errors) = rejected(&mut app, "{\"kind\":\"alignment\",\"róuota\":1}");
    assert_eq!(code, "InvalidRequest");
    assert!(
        errors.iter().any(|error| error.path == "/róuota"),
        "{errors:?}"
    );
    let response = answer(&mut app, "{\"kind\":\"alignment\",\"róuota\":1}");
    assert_eq!(response.check_shape(), Ok(()));

    // A kind with no object in the drawing answers an empty list with a
    // true total of zero and no cursor.
    let empty = applied(&mut app, r#"{"kind":"tin_surface"}"#);
    assert_eq!(empty["total"], 0);
    assert!(empty["objects"].as_array().unwrap().is_empty());
    assert_eq!(empty["truncated"], false);
    assert!(empty["cursor"].is_null());
    assert_eq!(answer(&mut app, r#"{"kind":"tin_surface"}"#).undo_step, None);

    // The point-group kind: the named group the host created is listed,
    // and with it the automatic group `_All Points` the host's point
    // functions keep in the drawing.
    let group = {
        let doc = &mut app.tabs[tab].scene.session.document;
        c3d::add_cogo_point(
            doc,
            None,
            document::types::Vector3::new(1.0, 2.0, 3.0),
            None,
            None,
            None,
        )
        .expect("the test point is created");
        let number = c3d::cogo_points(doc)[0].number;
        c3d::add_point_group(doc, "GRP-HOST", None, &[number])
            .expect("the test group is created")
    };
    let groups = applied(&mut app, r#"{"kind":"point_group"}"#);
    let entries = groups["objects"].as_array().expect("the group list");
    let group_hex = format!("{group:X}");
    assert!(
        entries.contains(&serde_json::json!({
            "ref": group_hex, "kind": "point_group"
        })),
        "the named group is listed: {entries:?}"
    );
    assert!(
        entries
            .iter()
            .any(|entry| entry["ref"].as_str() != Some(group_hex.as_str())),
        "_All Points is listed with the named group: {entries:?}"
    );
}

/// API v47, S03d: the read grants ride the host dispatch over real civil
/// data. A plugin that holds no grant is refused with `NoReadGrant` before
/// anything is read; an acquire answers the grant the host holds from then
/// on; every page consumes the rows it examined and the answer bytes it
/// spent; a page past what is left is refused with `ReadBudgetExhausted`,
/// nothing partial answered; the ledger lives on the tab, so a reconnect
/// (a new session over the same host) keeps the consumption; a grant of
/// another caller, an unknown id, a replaced document and a multi-byte
/// "grant id" are all refused with a reason naming the item.
#[test]
fn op_invoke_read_grants_bound_the_object_data_reads_of_one_caller() {
    use document::classes::aec::civil as c3d;
    use document::types::Vector2;
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{
        OpApply, OpItem, OpItemOutcome, OpRequest, OP_LIST, OP_PAGE, OP_READ_GRANT,
    };
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    let alignment = {
        let doc = &mut app.tabs[tab].scene.session.document;
        c3d::add_alignment(
            doc,
            "AL-GRANT",
            &[
                Vector2::new(0.0, 0.0),
                Vector2::new(100.0, 0.0),
                Vector2::new(100.0, 100.0),
                Vector2::new(0.0, 100.0),
                Vector2::new(0.0, 0.0),
            ],
            None,
        )
        .expect("the test alignment is created")
    };
    let handle = format!("{:X}", alignment.value());
    // One dispatch per call: every call is its own session, so whatever
    // the ledger keeps across these calls is what a reconnect keeps.
    let answer = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        let mut host = HostSession::new(app, tab);
        let request = OpRequest {
            request_id: 26,
            op_id: op_id.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: args.to_owned(),
            }],
        };
        match ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        ) {
            PluginResponse::OpResult(response) => response,
            other => panic!("an OpInvoke is answered with OpResult, got {other:?}"),
        }
    };
    let outcome_of = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        answer(app, op_id, args).results[0].outcome.clone()
    };
    let summary_of = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        match &outcome_of(app, op_id, args) {
            OpItemOutcome::Applied { summary_json } => {
                serde_json::from_str::<serde_json::Value>(summary_json).expect("summary JSON")
            }
            other => panic!("{op_id} {args} is applied, got {other:?}"),
        }
    };
    let rejection_of = |app: &mut OpenCADStudio, op_id: &str, args: &str| {
        match &outcome_of(app, op_id, args) {
            OpItemOutcome::Rejected {
                code,
                message,
                field_errors,
            } => (code.clone(), message.clone(), field_errors.clone()),
            OpItemOutcome::Applied { .. } => panic!("{op_id} {args} is refused"),
        }
    };

    // A page read by a caller that holds no grant is refused with a
    // reason, before anything is read: the object lookup and the kind
    // lookup never run.
    let (code, message, errors) = rejection_of(
        &mut app,
        OP_PAGE,
        r#"{"handle":"DEADBEEF","collection":"/civil/elements","range":{"limit":2}}"#,
    );
    assert_eq!(code, "NoReadGrant", "{message}");
    assert!(
        errors
            .iter()
            .any(|error| error.path == "/grant_id" && error.code == "NoReadGrant"),
        "the refusal names the grant argument: {errors:?}"
    );

    // The acquire answers the grant the host holds from then on.
    let grant = summary_of(
        &mut app,
        OP_READ_GRANT,
        r#"{"requested_rows":4,"requested_bytes":1048576,"window_ms":3600000}"#,
    );
    let grant_id = grant["grant_id"].as_str().expect("a grant id").to_owned();
    assert_eq!(grant["row_cap"], 4);
    assert_eq!(grant["byte_cap"], 1048576);
    assert!(grant["expires_at_ms"].as_u64().expect("an expiry") > 0);
    // Renewing a live grant answers the same grant.
    let renewed = summary_of(
        &mut app,
        OP_READ_GRANT,
        r#"{"requested_rows":1000000,"requested_bytes":1048576,"window_ms":3600000}"#,
    );
    assert_eq!(renewed["grant_id"].as_str(), Some(grant_id.as_str()));

    // Every page consumes the rows it examined.
    let mut page = |grant: &str, cursor: &str| {
        let cursor_part = if cursor.is_empty() {
            String::new()
        } else {
            format!(r#","cursor":"{cursor}""#)
        };
        outcome_of(
            &mut app,
            OP_PAGE,
            &format!(
                r#"{{"handle":"{handle}","grant_id":"{grant}","collection":"/civil/elements","range":{{"limit":2{cursor_part}}}}}"#
            ),
        )
    };
    let first = page(&grant_id, "");
    let OpItemOutcome::Applied { summary_json } = &first else {
        panic!("the first page is within the grant, got {first:?}");
    };
    let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
    assert_eq!(summary["rows"].as_array().unwrap().len(), 2);
    let cursor = summary["cursor"].as_str().expect("a cursor").to_owned();
    // The second page spends the rest of the grant.
    let second = page(&grant_id, &cursor);
    assert!(
        matches!(second, OpItemOutcome::Applied { .. }),
        "the second page spends the last rows: {second:?}"
    );
    // A reconnect does not reset the grant: the same caller on a new
    // session is still bound by what it spent, and asking again within
    // the window cannot restore the budget.
    let renewed = summary_of(
        &mut app,
        OP_READ_GRANT,
        r#"{"requested_rows":1000000,"requested_bytes":1048576,"window_ms":3600000}"#,
    );
    assert_eq!(renewed["grant_id"].as_str(), Some(grant_id.as_str()));
    let (code, message, _) = rejection_of(&mut app, OP_PAGE, &format!(r#"{{"handle":"{handle}","grant_id":"{grant_id}","collection":"/civil/elements","range":{{"limit":1}}}}"#));
    assert_eq!(code, "ReadBudgetExhausted", "{message}");
    assert!(message.contains("rows"), "{message}");
    // The listing read is a budget read under the same grant: the whole
    // kind scan is past what the grant has left, so no list is answered.
    let (code, ..) = rejection_of(
        &mut app,
        OP_LIST,
        &format!(r#"{{"kind":"alignment","grant_id":"{grant_id}"}}"#),
    );
    assert_eq!(code, "ReadBudgetExhausted");
    // The list without a grant is refused before anything is read.
    let (code, ..) = rejection_of(&mut app, OP_LIST, r#"{"kind":"alignment"}"#);
    assert_eq!(code, "NoReadGrant");

    // A grant of another caller is unknown to this one; so is an unknown
    // id and a multi-byte "grant id" (refused whole, never sliced).
    let (code, message, _) = rejection_of(
        &mut app,
        OP_PAGE,
        &format!(
            r#"{{"handle":"{handle}","collection":"/civil/elements","range":{{"limit":2}},"grant_id":"{:X}"}}"#,
            alignment.value()
        ),
    );
    assert_eq!(code, "UnknownGrant", "{message}");
    let (code, ..) = rejection_of(
        &mut app,
        OP_PAGE,
        &format!(
            r#"{{"handle":"{handle}","collection":"/civil/elements","range":{{"limit":2}},"grant_id":"OCSGR1-é🚀"}}"#
        ),
    );
    assert_eq!(code, "UnknownGrant");
    assert_eq!(answer(&mut app, OP_LIST, r#"{"kind":"alignment"}"#).undo_step, None);
}

/// API v47, S03d: the dependents token rides the host dispatch over real
/// civil data. `entity.dependents@1` answers its objects with a token that
/// closes the result; carried back while nothing moved it is answered
/// again, and a stale revision, altered text and a changed closure are
/// refused with a `Conflict` naming the reason. Multi-byte text where the
/// token belongs is refused whole.
#[test]
fn op_invoke_dependents_token_binds_its_result_over_real_civil_data() {
    use document::classes::aec::civil as c3d;
    use document::types::Vector2;
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OP_DEPENDENTS};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    let (alignment, profile) = {
        let doc = &mut app.tabs[tab].scene.session.document;
        let alignment = c3d::add_alignment(
            doc,
            "AL-DEP-TOKEN",
            &[
                Vector2::new(0.0, 0.0),
                Vector2::new(100.0, 0.0),
                Vector2::new(100.0, 100.0),
                Vector2::new(0.0, 100.0),
                Vector2::new(0.0, 0.0),
            ],
            None,
        )
        .expect("the test alignment is created");
        let profile = c3d::add_profile_with_curves(
            doc,
            alignment,
            "PROF-DEP-TOKEN",
            &[
                Vector2::new(0.0, 10.0),
                Vector2::new(50.0, 20.0),
                Vector2::new(100.0, 15.0),
            ],
            &[c3d::VerticalCurve::ParabolaK(0.5)],
            None,
        )
        .expect("the test profile is created");
        (alignment, profile)
    };
    let answer = |app: &mut OpenCADStudio, args: &str| {
        let mut host = HostSession::new(app, tab);
        let request = OpRequest {
            request_id: 27,
            op_id: OP_DEPENDENTS.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: args.to_owned(),
            }],
        };
        match ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        ) {
            PluginResponse::OpResult(response) => response,
            other => panic!("an OpInvoke is answered with OpResult, got {other:?}"),
        }
    };
    // The caller's grant first: the dependents read is a budget read.
    let grant_id = {
        let mut host = HostSession::new(&mut app, tab);
        let acquire = OpRequest {
            request_id: 271,
            op_id: ocs_plugin_api::ops::OP_READ_GRANT.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: r#"{"requested_rows":100000,"requested_bytes":1048576,"window_ms":3600000}"#.to_owned(),
            }],
        };
        let PluginResponse::OpResult(response) = ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(acquire),
            },
            &mut |_| {},
            true,
        ) else {
            panic!("an OpInvoke is answered with OpResult");
        };
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!("the acquire is applied");
        };
        let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
        summary["grant_id"].as_str().expect("a grant id").to_owned()
    };
    let summary_of = |app: &mut OpenCADStudio, args: &str| {
        let response = answer(app, args);
        let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
            panic!("the dependents {args} is applied, got {:?}", response.results[0].outcome);
        };
        serde_json::from_str::<serde_json::Value>(summary_json).expect("summary JSON")
    };
    let rejection_of = |app: &mut OpenCADStudio, args: &str| {
        let response = answer(app, args);
        match &response.results[0].outcome {
            OpItemOutcome::Rejected { code, message, .. } => (code.clone(), message.clone()),
            OpItemOutcome::Applied { .. } => panic!("the dependents {args} is refused"),
        }
    };
    let handle = format!("{:X}", alignment.value());
    let dependents_args = |token: Option<&str>| {
        let token_part = match token {
            None => String::new(),
            Some(token) => format!(r#","dependents_token":"{token}""#),
        };
        format!(r#"{{"handle":"{handle}","grant_id":"{grant_id}"{token_part}}}"#)
    };
    // The answer carries the token over the real closure: the alignment's
    // profile. Carried back while nothing moved, it is answered again.
    let summary = summary_of(&mut app, &dependents_args(None));
    assert_eq!(summary["total_dependents"], 1);
    let entries = summary["dependents"].as_array().unwrap();
    assert_eq!(
        entries[0],
        serde_json::json!({ "ref": format!("{:X}", profile.value()), "kind": "profile" })
    );
    let token = summary["dependents_token"].as_str().expect("a token").to_owned();
    assert!(token.starts_with("OCST1-"), "{token}");
    let again = summary_of(&mut app, &dependents_args(Some(&token)));
    assert_eq!(again["total_dependents"], 1);
    assert_eq!(again["dependents_token"].as_str(), Some(token.as_str()));
    // A moved drawing is a stale token: the revision it binds is gone.
    app.tabs[tab].edit_revision += 1;
    let (code, message) = rejection_of(&mut app, &dependents_args(Some(&token)));
    assert_eq!(code, "Conflict", "{message}");
    assert!(message.contains("revision"), "{message}");
    app.tabs[tab].edit_revision -= 1;
    // Altered text is refused on the checksum.
    let mut altered = token.clone();
    let at = altered.rfind('-').unwrap() + 1;
    altered.replace_range(
        at..at + 1,
        if altered[at..].starts_with('0') { "1" } else { "0" },
    );
    let (code, ..) = rejection_of(&mut app, &dependents_args(Some(&altered)));
    assert_eq!(code, "Conflict");
    // A changed closure with the same revision number: the fingerprint is
    // compared after the lookup, and the second profile is a change.
    {
        let doc = &mut app.tabs[tab].scene.session.document;
        c3d::add_profile_with_curves(
            doc,
            alignment,
            "PROF-DEP-TOKEN-2",
            &[
                Vector2::new(0.0, 5.0),
                Vector2::new(60.0, 25.0),
                Vector2::new(100.0, 12.0),
            ],
            &[c3d::VerticalCurve::ParabolaK(0.5)],
            None,
        )
        .expect("the second test profile is created");
    }
    let (code, message) = rejection_of(&mut app, &dependents_args(Some(&token)));
    assert_eq!(code, "Conflict", "{message}");
    assert!(message.contains("changed"), "{message}");
    // Multi-byte text where the token belongs is refused whole.
    let (code, ..) = rejection_of(
        &mut app,
        &format!(r#"{{"handle":"{handle}","grant_id":"{grant_id}","dependents_token":"OCST1-0000000000000000-é🚀"}}"#),
    );
    assert_eq!(code, "Conflict");
}

/// API v47, S03b: the plan's page-size property on the real kind, at the
/// largest size a record can carry. An alignment's element chain stops at
/// 255 — the record stores element ids in one byte, and the codec reads at
/// most 64 station equations — so no alignment collection of a real record
/// reaches 10,000 rows; the 10,000-row scale is covered at the paging core
/// (`plugin::reads`' scan test). Here the 255 element rows of the alignment
/// the host's creation function writes page into two pages of at most 200,
/// each under the 64 KiB an item answer may carry, every row exactly once,
/// in natural order.
#[test]
fn op_invoke_page_pages_an_alignment_whole_in_bounded_pages() {
    use document::classes::aec::civil as c3d;
    use document::types::Vector2;
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{
        OpApply, OpItem, OpItemOutcome, OpRequest, MAX_OP_JSON_BYTES, OP_PAGE,
    };
    use serde_json::Value;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    let alignment = {
        let doc = &mut app.tabs[tab].scene.session.document;
        // 256 points, 255 line elements — the record's one-byte id cap.
        let points: Vec<Vector2> = (0..256u32)
            .map(|i| Vector2::new(f64::from(i) * 40.0, f64::from(i % 7)))
            .collect();
        c3d::add_alignment(doc, "AL-BIG", &points, None)
            .expect("the 255-element alignment is created")
    };
    let answer = |app: &mut OpenCADStudio, handle: u64, collection: &str, cursor: &str| {
        // The page is a budget read: the caller's grant rides every item,
        // acquired on the same tab before the page runs (each call is its
        // own session — the grant persists across them).
        let grant_id = {
            let mut grant_host = HostSession::new(app, tab);
            let acquire = OpRequest {
                request_id: 241,
                op_id: ocs_plugin_api::ops::OP_READ_GRANT.to_owned(),
                undo: None,
                apply: OpApply::AllOrNothing,
                items: vec![OpItem {
                    item_id: 1,
                    args_json: r#"{"requested_rows":100000,"requested_bytes":1048576,"window_ms":3600000}"#.to_owned(),
                }],
            };
            let PluginResponse::OpResult(granted) =
                ocs_plugin_api::ipc::server::handle_plugin_request(
                    &mut grant_host,
                    "cl.steerline",
                    PluginRequest::OpInvoke {
                        request: Box::new(acquire),
                    },
                    &mut |_| {},
                    true,
                )
            else {
                panic!("an OpInvoke is answered with OpResult");
            };
            let OpItemOutcome::Applied { summary_json } = &granted.results[0].outcome else {
                panic!("the acquire is applied");
            };
            let summary: serde_json::Value = serde_json::from_str(summary_json).unwrap();
            summary["grant_id"].as_str().expect("a grant id").to_owned()
        };
        let mut host = HostSession::new(app, tab);
        let range = if cursor.is_empty() {
            r#"{"limit":200}"#.to_owned()
        } else {
            format!(r#"{{"cursor":"{cursor}","limit":200}}"#)
        };
        let args = format!(
            r#"{{"handle":"{:X}","grant_id":"{grant_id}","collection":"{collection}","range":{range}}}"#,
            handle
        );
        let request = OpRequest {
            request_id: 24,
            op_id: OP_PAGE.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: args,
            }],
        };
        match ocs_plugin_api::ipc::server::handle_plugin_request(
            &mut host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(request),
            },
            &mut |_| {},
            true,
        ) {
            PluginResponse::OpResult(response) => response,
            other => panic!("an OpInvoke is answered with OpResult, got {other:?}"),
        }
    };
    // Pages a collection whole: at most 200 rows per page, each answer
    // under the byte cap, every row exactly once, in natural order. The
    // order reads at `field` (`None`: the row is the value itself).
    let page_whole = |app: &mut OpenCADStudio,
                          handle: u64,
                          collection: &str,
                          total: usize,
                          first: Value,
                          last: Value,
                          field: Option<&str>| {
        let at = |row: &Value| match field {
            Some(name) => row[name].clone(),
            None => row.clone(),
        };
        let mut cursor = String::new();
        let mut served = 0usize;
        let mut pages = 0usize;
        let mut seen_first = None;
        let mut seen_last = None;
        loop {
            let response = answer(app, handle, collection, &cursor);
            let OpItemOutcome::Applied { summary_json } = &response.results[0].outcome else {
                panic!("a page of {collection} is applied");
            };
            assert!(
                summary_json.len() <= MAX_OP_JSON_BYTES,
                "page {pages} of {collection} is {} bytes, over the {MAX_OP_JSON_BYTES} cap",
                summary_json.len()
            );
            let summary: serde_json::Value =
                serde_json::from_str(summary_json).expect("summary JSON");
            let rows = summary["rows"].as_array().expect("rows");
            assert!(rows.len() <= 200, "a page carries at most its limit");
            if let Some(row) = rows.first() {
                if seen_first.is_none() {
                    seen_first = Some(at(row));
                }
                seen_last = Some(at(rows.last().expect("a last row")));
            }
            served += rows.len();
            pages += 1;
            match summary["cursor"].as_str() {
                Some(next) => cursor = next.to_owned(),
                None => break,
            }
        }
        assert_eq!(served, total, "{collection} serves every row exactly once");
        assert_eq!(pages, total.div_ceil(200), "{collection} fills its pages");
        assert_eq!(seen_first, Some(first), "{collection} starts in order");
        assert_eq!(seen_last, Some(last), "{collection} ends in order");
    };
    page_whole(
        &mut app,
        alignment.value(),
        "/civil/elements",
        255,
        serde_json::json!(1),
        serde_json::json!(255),
        Some("id"),
    );
}

/// API v47: a plugin reaches the host's operation registry through
/// `OpInvoke`, and the answer names the verdict on every item.
#[test]
fn op_invoke_serves_the_catalog_and_refuses_an_unknown_op() {
    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
    use ocs_plugin_api::ops::{OpApply, OpItem, OpItemOutcome, OpRequest, OP_CATALOG};
    let mut app = OpenCADStudio::new_for_test();
    app.tabs[0].is_start = false;
    let mut host = HostSession::new(&mut app, 0);
    let request = |op_id: &str| OpRequest {
        request_id: 21,
        op_id: op_id.to_owned(),
        undo: None,
        apply: OpApply::AllOrNothing,
        items: vec![
            OpItem {
                item_id: 1,
                args_json: "{}".to_owned(),
            },
            OpItem {
                item_id: 2,
                args_json: "{}".to_owned(),
            },
        ],
    };
    let answer = |host: &mut HostSession<'_>, request: &OpRequest| {
        ocs_plugin_api::ipc::server::handle_plugin_request(
            host,
            "cl.steerline",
            PluginRequest::OpInvoke {
                request: Box::new(request.clone()),
            },
            &mut |_| {},
            true,
        )
    };
    let PluginResponse::OpResult(response) = answer(&mut host, &request(OP_CATALOG)) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    assert_eq!(response.results.len(), 2);
    assert!(matches!(
        &response.results[1].outcome,
        OpItemOutcome::Applied { summary_json } if summary_json.contains(OP_CATALOG)
    ));
    assert_eq!(response.undo_step, None);
    let PluginResponse::OpResult(response) = answer(&mut host, &request("civil.update@1")) else {
        panic!("an OpInvoke is answered with OpResult");
    };
    for result in &response.results {
        assert!(matches!(
            &result.outcome,
            OpItemOutcome::Rejected { code, .. } if code == "OpFailed"
        ));
    }
    assert_eq!(response.undo_step, None);
}
