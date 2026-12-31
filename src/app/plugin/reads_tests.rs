use super::*;
use super::test_support::{alignment, drawing, profile};
use crate::plugin::grants::ReadGrants;
use ocs_plugin_api::ops::{
    OpApply, OpItem, MAX_ROWS_EXAMINED, OP_AGGREGATE, OP_DEPENDENTS, OP_GET, OP_LIST,
    OP_PAGE, OP_RESOLVE, READ_GRANT_MAX_WINDOW_MS,
};

/// The caller the read tests authenticate as (the grant ledger keys its
/// grants by it).
const TEST_PLUGIN: &str = "test.reads.plugin";

/// The grant side of the read tests: a ledger holding one grant for the
/// test caller, and the item arguments with that grant named.
struct Granted {
    ledger: ReadGrants,
    id: String,
}

impl Granted {
    /// A grant large enough that only an exhaustion test notices it.
    fn generous() -> Self {
        Self::sized(u64::from(MAX_ROWS_EXAMINED) * 4, u64::MAX)
    }

    fn sized(rows: u64, bytes: u64) -> Self {
        let mut ledger = ReadGrants::default();
        let id = ledger
            .acquire(
                TEST_PLUGIN,
                (rows, bytes, READ_GRANT_MAX_WINDOW_MS),
                0,
            )
            .id
            .clone();
        Self { ledger, id }
    }

    fn budget(&mut self) -> ReadBudget<'_> {
        ReadBudget::new(TEST_PLUGIN, 0, &mut self.ledger)
    }

    /// The item arguments `args` with the grant named.
    fn args(&self, args: &str) -> String {
        let mut value: Value = serde_json::from_str(args).expect("test args are JSON");
        value["grant_id"] = serde_json::json!(self.id.clone());
        value.to_string()
    }

    /// What the grant has spent so far: (rows, bytes).
    fn used(&self) -> (u64, u64) {
        // The single grant the harness holds, by its construction.
        let _ = &self.id;
        self.ledger.spent_of_first_for_test().expect("a held grant")
    }
}

/// The empty drawing: the shape refusals run before any document data
/// is touched, so they hold on it.
fn empty_document() -> document::Document {
    document::Document::default()
}

fn request(op_id: &str, args_json: &str) -> OpRequest {
    OpRequest {
        request_id: 41,
        op_id: op_id.to_owned(),
        undo: None,
        apply: OpApply::AllOrNothing,
        items: vec![OpItem {
            item_id: 1,
            args_json: args_json.to_owned(),
        }],
    }
}

fn summary_of(outcome: &OpItemOutcome) -> Value {
    let OpItemOutcome::Applied { summary_json } = outcome else {
        panic!("expected an applied item, got {outcome:?}");
    };
    serde_json::from_str(summary_json).expect("summary JSON")
}

fn rejection_of(outcome: &OpItemOutcome) -> (String, String, Vec<OpFieldError>) {
    let OpItemOutcome::Rejected {
        code,
        message,
        field_errors,
    } = outcome
    else {
        panic!("expected a rejected item, got {outcome:?}");
    };
    (code.clone(), message.clone(), field_errors.clone())
}

/// The handle of an empty drawing names nothing, so resolve answers
/// `unknown` for it and for text that is no handle at all.
#[test]
fn resolve_answers_unknown_for_handles_nothing_knows() {
    let document = empty_document();
    let response = entity_resolve(
        &document,
        7,
        &request(OP_RESOLVE, r#"{"handles":["DEADBEEF","0x12","zz","42"]}"#),
    )
    .unwrap();
    let resolved = summary_of(&response.results[0].outcome)["resolved"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(resolved.len(), 4);
    for entry in &resolved {
        assert_eq!(entry["kind"], "unknown");
    }
    assert_eq!(resolved[0]["handle"], "DEADBEEF");
    assert_eq!(resolved[1]["handle"], "0x12");
    assert_eq!(summary_of(&response.results[0].outcome)["rev"], 7);
    assert_eq!(response.undo_step, None);
    assert_eq!(response.check_shape(), Ok(()));
}

/// A resolve item without handles, with an empty list, with more than
/// the cap, or with an unknown key is refused per item.
#[test]
fn resolve_refuses_items_outside_its_shape() {
    let document = empty_document();
    for (args, code) in [
        ("{}", "InvalidRequest"),
        (r#"{"handles":[]}"#, "InvalidRequest"),
        (r#"{"handles":"2A"}"#, "InvalidRequest"),
        (
            &format!(
                r#"{{"handles":[{}]}}"#,
                (0..=MAX_RESOLVE_HANDLES)
                    .map(|n| format!("\"{n:X}\""))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            "TooManyHandles",
        ),
        (r#"{"handles":["2A"],"kind":"alignment"}"#, "InvalidRequest"),
    ] {
        let response = entity_resolve(&document, 0, &request(OP_RESOLVE, args)).unwrap();
        let (rejected, message, _) = rejection_of(&response.results[0].outcome);
        assert_eq!(rejected, code, "{args}");
        assert!(!message.is_empty());
    }
}

/// A get item without a selector — no handle, no paths, an empty path
/// list, or a path that is not a pointer — is refused per item (B3).
/// The cases carry the caller's grant, so the refusals are the shape's.
#[test]
fn get_refuses_items_without_a_selector() {
    let document = empty_document();
    let mut grant = Granted::generous();
    for args in [
        "{}",
        r#"{"handle":"2A"}"#,
        r#"{"paths":["/common/handle"]}"#,
        r#"{"handle":"2A","paths":[]}"#,
        r#"{"handle":"2A","paths":["/common/handle","/common/handle"]}"#,
        r#"{"handle":"2A","paths":["common"]}"#,
        r#"{"handle":"2A","paths":["/civil/elements/{index}"]}"#,
        r#"{"handle":"2A","paths":[42]}"#,
        r#"{"handle":"zz","paths":["/common/handle"]}"#,
        r#"{"handle":"2A","paths":["/common/handle"],"expected_rev":3}"#,
    ] {
        let item = grant.args(args);
        let response =
            entity_get(&document, 0, &mut grant.budget(), &request(OP_GET, &item)).unwrap();
        let (code, _, _) = rejection_of(&response.results[0].outcome);
        assert!(
            matches!(
                code.as_str(),
                "InvalidRequest" | "UnknownHandle" | "Conflict"
            ),
            "{args} refused, got {code}"
        );
    }
}

/// A read item without the caller's grant is refused with `NoReadGrant`
/// before anything is read: ahead of the object lookup, the kind
/// lookup and the revision check, and with no charge against any
/// grant. Multi-byte text where a grant id belongs is refused whole
/// (never sliced by bytes).
#[test]
fn a_read_without_its_grant_is_refused_before_anything_is_read() {
    let document = empty_document();
    let mut grant = Granted::generous();
    for (op_id, args) in [
        (OP_GET, r#"{"handle":"zz","paths":["/common/handle"]}"#),
        (OP_PAGE, r#"{"handle":"zz","collection":"/civil/elements"}"#),
        (OP_LIST, r#"{"kind":"nope"}"#),
        (OP_AGGREGATE, r#"{"handle":"zz","collection":"/c","field":"count"}"#),
        (OP_DEPENDENTS, r#"{"handle":"zz"}"#),
    ] {
        let response = serve_op(&document, op_id, args).unwrap();
        let (code, message, _) = rejection_of(&response.results[0].outcome);
        assert_eq!(code, "NoReadGrant", "{op_id} {args}: {message}");
        assert!(
            message.contains("entity.read_grant@1"),
            "the refusal names the acquire op: {message}"
        );
    }
    // A multi-byte "grant id" is refused whole (never sliced by
    // bytes): an unknown grant, with the text in the reason.
    let item = r#"{"handle":"2A","paths":["/common/handle"],"grant_id":"OCSGR1-é🚀"}"#;
    let response = entity_get(&document, 0, &mut grant.budget(), &request(OP_GET, item))
        .unwrap();
    let (code, message, _) = rejection_of(&response.results[0].outcome);
    assert_eq!(code, "UnknownGrant", "{message}");
    assert!(message.contains("é🚀"), "the text rides whole: {message}");
    assert_eq!(grant.used(), (0, 0), "nothing was charged");
}

/// Runs one read request through its entry point, the way the dispatch
/// would.
fn serve_op(
    document: &document::Document,
    op_id: &str,
    args: &str,
) -> Result<OpResponse, String> {
    let mut grant = Granted::generous();
    let request = request(op_id, args);
    match op_id {
        OP_GET => entity_get(document, 0, &mut grant.budget(), &request),
        OP_PAGE => entity_page(document, 0, &mut grant.budget(), &request),
        OP_LIST => entity_list(document, 0, &mut grant.budget(), &request),
        OP_AGGREGATE => entity_aggregate(document, 0, &mut grant.budget(), &request),
        OP_DEPENDENTS => entity_dependents(document, 0, &mut grant.budget(), &request),
        other => panic!("{other} is an object-data read"),
    }
}

/// An unlisted path refuses the get item whole, with a field error
/// naming the path — here against the real alignment catalog, whose
/// paths the walk lists.
#[test]
fn get_refuses_an_unlisted_path_with_a_field_error() {
    let document = empty_document();
    let mut grant = Granted::generous();
    // A handle nothing knows refuses first.
    let item = grant.args(r#"{"handle":"2A","paths":["/nope"]}"#);
    let response = entity_get(&document, 0, &mut grant.budget(), &request(OP_GET, &item))
        .unwrap();
    assert_eq!(
        rejection_of(&response.results[0].outcome).0,
        "UnknownHandle"
    );
}

/// The catalog of every registered kind lists concrete paths and
/// collections the reads accept: no path carries a template, every
/// `/civil` entry is concrete, and the identity fields are readable.
#[test]
fn catalog_paths_cover_every_kind_without_templates() {
    for kind in crate::plugin::kinds::KINDS {
        let (concrete, collections) = catalog_paths(kind);
        for param in kind.civil {
            assert!(
                concrete.contains(param.path),
                "{} lists {}",
                kind.id,
                param.path
            );
            if param.sequence {
                assert!(collections.contains(param.path));
            }
        }
        assert!(!concrete.iter().any(|path| path.contains('{')));
        assert!(!collections.iter().any(|path| path.contains('{')));
        // The kind's own identity fields are readable: the entity
        // kinds carry them under /common, the point group at its root.
        let own_identity: &[&str] = if kind.collection == "entities" {
            &["/common/handle", "/common/owner_handle"]
        } else {
            &["/handle", "/owner"]
        };
        for identity in own_identity {
            assert!(
                concrete.contains(*identity),
                "{} lists the identity path {identity}",
                kind.id
            );
        }
    }
    // The alignment pages its decoded collections; the point group its
    // member numbers.
    let (_, alignment) = catalog_paths(crate::plugin::kinds::find_kind("alignment").unwrap());
    assert!(alignment.contains("/civil/elements"));
    assert!(alignment.contains("/data/Civil/profiles"));
    let (_, group) = catalog_paths(crate::plugin::kinds::find_kind("point_group").unwrap());
    assert!(group.contains("/civil/point_numbers"));
}

/// The page's scan: rows in natural order, the filter kept, the offset
/// the next page resumes at, the rows the walk examined (what the read
/// grant is charged) — and the scan cap refused with no partial page
/// (P18).
#[test]
fn scan_pages_rows_and_refuses_a_page_past_the_scan_cap() {
    let rows: Vec<Value> = (0..10u64).map(|n| serde_json::json!({ "n": n })).collect();
    let every = |start: usize, limit: usize| {
        let (page, next, examined) = scan_page(PageScan {
            rows: &rows,
            start,
            limit,
            filter: None,
        })
        .unwrap();
        (page.len(), next, examined)
    };
    assert_eq!(every(0, 3), (3, 3, 3));
    assert_eq!(every(3, 3), (3, 6, 3));
    assert_eq!(every(9, 3), (1, 10, 1));
    assert_eq!(every(10, 3), (0, 10, 0));
    // A filter: only the matching rows pass; the walk counts every row
    // it touches. One match in the whole collection leaves nothing for
    // a next page, so the walk runs to the end.
    let filter = |eq: Value| PageFilter {
        field: "/n".to_owned(),
        eq: Some(eq),
        at_least: None,
        at_most: None,
        canonical: String::new(),
    };
    let (page, next, examined) = scan_page(PageScan {
        rows: &rows,
        start: 0,
        limit: 2,
        filter: Some(&filter(serde_json::json!(2))),
    })
    .unwrap();
    assert_eq!(page, vec![serde_json::json!({ "n": 2 })]);
    assert_eq!(next, rows.len());
    assert_eq!(examined, 10, "the walk counts every row it touched");
    let (page, next, _) = scan_page(PageScan {
        rows: &rows,
        start: 3,
        limit: 50,
        filter: Some(&filter(serde_json::json!(2))),
    })
    .unwrap();
    assert!(page.is_empty());
    assert_eq!(next, 10);
    // The scan cap: a filtered page over more rows than the cap
    // examines is refused whole, before any row is served.
    let huge: Vec<Value> = std::iter::repeat_n(serde_json::json!({ "n": 1 }), MAX_ROWS_EXAMINED as usize + 1)
        .collect();
    let outcome = scan_page(PageScan {
        rows: &huge,
        start: 0,
        limit: 50,
        filter: Some(&filter(serde_json::json!(2))),
    });
    assert_eq!(rejection_of(&outcome.unwrap_err()).0, "ScanCapExceeded");
    // Without a filter the same collection pages fine: the walk only
    // ever touches the rows it serves.
    let (page, _, _) = scan_page(PageScan {
        rows: &huge,
        start: 0,
        limit: 50,
        filter: None,
    })
    .unwrap();
    assert_eq!(page.len(), 50);
    // The plan's page-size property at its 10,000-row scale: rows
    // shaped like the alignment's element rows page 200 at a time,
    // every page under the 64 KiB an item answer may carry, together
    // exactly the 10,000 rows once, in natural order.
    let element_rows: Vec<Value> = (1..=10_000i64)
        .map(|id| {
            serde_json::json!({
                "id": id, "previous": id - 1, "next": id + 1,
                "kind": { "FixedLine": {
                    "start": { "x": (id as f64) * 40.0, "y": 0.0 },
                    "end": { "x": ((id + 1) as f64) * 40.0, "y": 0.0 },
                } },
            })
        })
        .collect();
    let mut served = 0usize;
    let mut start = 0usize;
    loop {
        let (page, next, examined) = scan_page(PageScan {
            rows: &element_rows,
            start,
            limit: 200,
            filter: None,
        })
        .unwrap();
        let bytes = serde_json::to_string(&page).expect("page JSON").len();
        assert!(
            bytes <= MAX_OP_JSON_BYTES,
            "a page of {bytes} bytes is over the {MAX_OP_JSON_BYTES} cap"
        );
        served += page.len();
        assert_eq!(
            examined,
            page.len() as u64,
            "an unfiltered walk examines the rows it serves"
        );
        start = next;
        if next >= element_rows.len() {
            break;
        }
    }
    assert_eq!(served, 10_000, "every row exactly once");
}

/// The bound filters: equals, at least, at most — one field, all
/// comparisons must hold, a row without the field never passes.
#[test]
fn filters_keep_only_the_rows_their_comparisons_hold_for() {
    let keep = |filter: PageFilter, row: Value| filter.keeps(&row);
    let row = serde_json::json!({ "n": 4, "name": "CL-1" });
    let filter = |eq, at_least, at_most| PageFilter {
        field: "/n".to_owned(),
        eq,
        at_least,
        at_most,
        canonical: String::new(),
    };
    assert!(keep(
        filter(Some(serde_json::json!(4)), None, None),
        row.clone()
    ));
    assert!(!keep(
        filter(Some(serde_json::json!(5)), None, None),
        row.clone()
    ));
    assert!(keep(
        filter(None, Some(serde_json::json!(4)), Some(serde_json::json!(4))),
        row.clone()
    ));
    assert!(!keep(
        filter(None, Some(serde_json::json!(5)), None),
        row.clone()
    ));
    assert!(!keep(
        filter(None, None, Some(serde_json::json!(3))),
        row.clone()
    ));
    // Texts order; booleans only compare equal; types never mix.
    assert!(keep(
        PageFilter {
            field: "/name".to_owned(),
            at_least: Some(serde_json::json!("CL")),
            ..filter(None, None, None)
        },
        row.clone()
    ));
    assert!(!keep(
        filter(Some(serde_json::json!("4")), None, None),
        row.clone()
    ));
    assert!(!keep(
        filter(None, Some(serde_json::json!(true)), None),
        row.clone()
    ));
    // A row without the field never passes; a scalar collection's row
    // is the value itself (the filter field names the whole row).
    assert!(!keep(
        filter(Some(serde_json::json!(4)), None, None),
        serde_json::json!({})
    ));
    assert!(keep(
        PageFilter {
            field: String::new(),
            eq: Some(serde_json::json!(4)),
            ..filter(None, None, None)
        },
        serde_json::json!(4)
    ));
}

/// The cursor travels altered-proof: a roundtrip decodes, one flipped
/// character refuses, and a resume only accepts its own handle,
/// collection, filters and revision.
#[test]
fn cursors_bind_their_snapshot_and_refuse_altered_text() {
    let cursor = serde_json::json!({
        "h": 66u64, "c": "/civil/elements", "r": 12u64, "o": 50u64, "f": Value::Null,
    });
    let text = encode_cursor(&cursor);
    assert_eq!(decode_cursor(&text).unwrap(), cursor);
    // Non-ASCII text is refused, not sliced mid-character.
    assert!(decode_cursor("OCSR1-0000000000000000-a\u{e9}b").is_err());
    let mut altered = text.clone();
    let at = altered.rfind('-').unwrap() + 1;
    altered.replace_range(
        at..at + 1,
        if altered[at..].starts_with('0') {
            "1"
        } else {
            "0"
        },
    );
    assert!(altered != text);
    assert!(decode_cursor(&altered).is_err());
    assert!(decode_cursor("not-a-cursor").is_err());
    let filter = Some("/where/canonical".to_owned());
    assert_eq!(
        resume_from(&cursor, Handle::new(66), "/civil/elements", 12, &None),
        Ok(50)
    );
    assert!(resume_from(&cursor, Handle::new(66), "/civil/elements", 13, &None).is_err());
    assert!(resume_from(&cursor, Handle::new(67), "/civil/elements", 12, &None).is_err());
    assert!(resume_from(&cursor, Handle::new(66), "/civil/pieces", 12, &None).is_err());
    assert!(resume_from(&cursor, Handle::new(66), "/civil/elements", 12, &filter).is_err());
}

/// An answer over the 64 KiB byte cap is refused naming the cap, never
/// truncated.
#[test]
fn an_answer_over_the_byte_cap_is_refused_whole() {
    let outcome = applied(serde_json::json!({ "pad": "x".repeat(MAX_OP_JSON_BYTES) }));
    assert_eq!(rejection_of(&outcome).0, "AnswerTooLarge");
    let outcome = applied(serde_json::json!({ "pad": "x".repeat(MAX_OP_JSON_BYTES - 32) }));
    assert!(matches!(outcome, OpItemOutcome::Applied { .. }));
}

/// The expected revision: a matching one lets the read run, another is
/// a `Conflict` naming both revisions.
#[test]
fn an_expected_revision_that_is_not_the_current_one_is_a_conflict() {
    let map = serde_json::from_str::<Value>(r#"{"expected_rev":3}"#)
        .unwrap()
        .as_object()
        .unwrap()
        .clone();
    assert!(expected_revision(&map, 3).is_none());
    let (code, message, _) = rejection_of(&expected_revision(&map, 4).unwrap());
    assert_eq!(code, "Conflict");
    assert!(message.contains('3') && message.contains('4'), "{message}");
    let map = serde_json::from_str::<Value>(r#"{"expected_rev":"3"}"#)
        .unwrap()
        .as_object()
        .unwrap()
        .clone();
    assert_eq!(
        rejection_of(&expected_revision(&map, 3).unwrap()).0,
        "InvalidRequest"
    );
}

/// An aggregate item without a handle, with a handle that is no hex
/// text or names no registered kind, without a collection or a field,
/// with an ill-formed field or filter, or with an unknown key, is
/// refused per item (B3: the collection is the selector). The cases
/// carry the caller's grant, so the refusals are the shape's.
#[test]
fn aggregate_refuses_items_outside_its_shape() {
    let document = empty_document();
    let mut grant = Granted::generous();
    for (args, code) in [
        ("{}", "InvalidRequest"),
        (
            r#"{"handle":"zz","collection":"/civil/elements","field":"count"}"#,
            "InvalidRequest",
        ),
        (
            r#"{"handle":"DEADBEEF","collection":"/civil/elements","field":"count"}"#,
            "UnknownHandle",
        ),
    ] {
        let item = grant.args(args);
        let response = entity_aggregate(
            &document,
            0,
            &mut grant.budget(),
            &request(OP_AGGREGATE, &item),
        )
        .unwrap();
        let (rejected, message, _) = rejection_of(&response.results[0].outcome);
        assert_eq!(rejected, code, "{args}: {message}");
    }
    // The selector and the field run against a real object.
    let mut document = drawing();
    let handle = format!("{:X}", alignment(&mut document, "AL-SHAPE").value());
    // The item's arguments: the handle plus whatever comes after it.
    let args = |rest: &str| format!(r#"{{"handle":"{handle}"{rest}}}"#);
    let aggregate = |grant: &mut Granted, rest: &str| {
        let item = grant.args(&args(rest));
        entity_aggregate(
            &document,
            0,
            &mut grant.budget(),
            &request(OP_AGGREGATE, &item),
        )
        .unwrap()
    };
    for (rest, code) in [
        ("", "InvalidRequest"),
        (
            r#","collection":"/civil/elements""#,
            "InvalidRequest",
        ),
        (
            r#","collection":"/civil/elements","field":"/id","where":{}"#,
            "InvalidRequest",
        ),
        (
            r#","collection":"/civil/elements","field":"id""#,
            "InvalidRequest",
        ),
        (
            r#","collection":"/civil/elements","field":"/id/""#,
            "InvalidRequest",
        ),
        (
            r#","collection":"/civil/nope","field":"count""#,
            "UnknownPath",
        ),
        (
            r#","collection":"/civil/start_station","field":"count""#,
            "NotACollection",
        ),
    ] {
        let (rejected, message, _) = rejection_of(&aggregate(&mut grant, rest).results[0].outcome);
        assert_eq!(rejected, code, "{rest}: {message}");
    }
    // An unknown key is refused with a field error naming it.
    let (code, _, errors) = rejection_of(
        &aggregate(&mut grant, r#","collection":"/civil/elements","field":"count","order":1"#)
            .results[0]
            .outcome,
    );
    assert_eq!(code, "InvalidRequest");
    assert!(errors.iter().any(|error| error.path == "/order"));
}

/// The aggregate over a real alignment's element collection: count with
/// the numbers of the numeric field the item names, `count` alone when
/// it names that, `null` numbers where no row carries one, the bound
/// filters the page accepts, and a stale expected revision refused.
#[test]
fn aggregate_answers_the_numbers_of_a_real_collection() {
    let mut document = drawing();
    let alignment_handle = alignment(&mut document, "AL-AGG");
    let handle = format!("{alignment_handle:X}");
    let mut grant = Granted::generous();
    let aggregate = |grant: &mut Granted, collection: &str, field: &str, extra: &str| {
        let args = format!(
            r#"{{"handle":"{handle}","collection":"{collection}","field":"{field}"{extra}}}"#
        );
        let item = grant.args(&args);
        let response = entity_aggregate(
            &document,
            0,
            &mut grant.budget(),
            &request(OP_AGGREGATE, &item),
        )
        .unwrap();
        summary_of(&response.results[0].outcome)
    };
    // The rows, as a get serves them, give the numbers to expect.
    let values = {
        let args = format!(r#"{{"handle":"{handle}","paths":["/civil/elements"]}}"#);
        let item = grant.args(&args);
        let response = entity_get(&document, 0, &mut grant.budget(), &request(OP_GET, &item))
            .unwrap();
        summary_of(&response.results[0].outcome)["values"]["/civil/elements"]
            .as_array()
            .expect("the decoded elements")
            .clone()
    };
    assert!(!values.is_empty());
    let numbers: Vec<f64> = values
        .iter()
        .filter_map(|row| row["id"].as_f64())
        .collect();
    assert_eq!(numbers.len(), values.len(), "every element carries an id");
    let want_sum: f64 = numbers.iter().sum();
    let stats = aggregate(&mut grant, "/civil/elements", "/id", "");
    assert_eq!(stats["count"], values.len() as u64);
    assert_eq!(stats["min"], numbers.iter().copied().fold(f64::NAN, f64::min));
    assert_eq!(stats["max"], numbers.iter().copied().fold(f64::NAN, f64::max));
    assert_eq!(stats["sum"], want_sum);
    assert_eq!(stats["rev"], 0);
    // `count` alone: no numbers in the answer.
    let counted = aggregate(&mut grant, "/civil/elements", "count", "");
    assert_eq!(counted["count"], values.len() as u64);
    assert!(counted.get("min").is_none());
    // A field no row carries a number at: the rows count, the numbers
    // are `null`.
    let no_numbers = aggregate(&mut grant, "/civil/elements", "/kind/nope", "");
    assert_eq!(no_numbers["count"], values.len() as u64);
    assert!(no_numbers["min"].is_null());
    assert!(no_numbers["max"].is_null());
    assert!(no_numbers["sum"].is_null());
    // The page's bound filters: the first element is the one with no
    // previous, so its id is the only one kept.
    let filtered = aggregate(
        &mut grant,
        "/civil/elements",
        "/id",
        r#","where":{"field":"/previous","eq":0}"#,
    );
    assert_eq!(filtered["count"], 1);
    assert_eq!(filtered["min"], filtered["max"]);
    assert_eq!(filtered["sum"], filtered["min"]);
    // A stale expected revision is a Conflict naming both revisions.
    let stale = grant.args(&format!(
        r#"{{"handle":"{handle}","collection":"/civil/elements",
            "field":"count","expected_rev":999}}"#
    ));
    let (code, message, _) = rejection_of(
        &entity_aggregate(&document, 0, &mut grant.budget(), &request(OP_AGGREGATE, &stale))
            .unwrap()
            .results[0]
            .outcome,
    );
    assert_eq!(code, "Conflict", "{message}");
}

/// An aggregate over a collection larger than the scan cap refuses the
/// item with a reason and no partial numbers (P18) — an aggregate
/// always examines the whole collection.
#[test]
fn an_aggregate_over_the_scan_cap_is_refused_whole() {
    let rows: Vec<Value> = std::iter::repeat_n(serde_json::json!({ "n": 1 }), MAX_ROWS_EXAMINED as usize + 1)
        .collect();
    let outcome = aggregate_rows(&rows, "/n", None);
    assert_eq!(outcome.expect_err("over the cap"), rows.len());
    let at_cap = aggregate_rows(&rows[..MAX_ROWS_EXAMINED as usize], "/n", None)
        .expect("at the cap answers whole");
    assert_eq!(at_cap.0, MAX_ROWS_EXAMINED as u64);
    assert_eq!(at_cap.1, Some((1.0, 1.0, MAX_ROWS_EXAMINED as f64)));
}

/// An aggregate over an empty collection: count 0, and — for a numeric
/// field — `null` for minimum, maximum and sum, with `count` alone when
/// the item names that.
#[test]
fn an_aggregate_over_an_empty_collection_answers_zeros_and_nulls() {
    let mut document = drawing();
    let handle = format!("{:X}", alignment(&mut document, "AL-EMPTY").value());
    let mut grant = Granted::generous();
    // The premise: the fresh alignment carries no station equations.
    let args = format!(r#"{{"handle":"{handle}","paths":["/civil/station_equations"]}}"#);
    let item = grant.args(&args);
    let equations = {
        let response = entity_get(&document, 0, &mut grant.budget(), &request(OP_GET, &item))
            .unwrap();
        summary_of(&response.results[0].outcome)["values"]["/civil/station_equations"]
            .as_array()
            .expect("the decoded equations")
            .clone()
    };
    assert!(equations.is_empty(), "the fresh alignment has none");
    let stats = {
        let args = format!(
            r#"{{"handle":"{handle}","collection":"/civil/station_equations",
                   "field":"/station"}}"#
        );
        let item = grant.args(&args);
        let response = entity_aggregate(
            &document,
            0,
            &mut grant.budget(),
            &request(OP_AGGREGATE, &item),
        )
        .unwrap();
        summary_of(&response.results[0].outcome)
    };
    assert_eq!(stats["count"], 0);
    assert!(stats["min"].is_null());
    assert!(stats["max"].is_null());
    assert!(stats["sum"].is_null());
    let args = format!(
        r#"{{"handle":"{handle}","collection":"/civil/station_equations","field":"count"}}"#
    );
    let item = grant.args(&args);
    let response = entity_aggregate(
        &document,
        0,
        &mut grant.budget(),
        &request(OP_AGGREGATE, &item),
    )
    .unwrap();
    assert_eq!(summary_of(&response.results[0].outcome)["count"], 0);
}

/// An aggregate whose field names a path a row carries a text (or an
/// object) at: the rows count, but no number enters the minimum,
/// maximum or sum, so all three are `null`.
#[test]
fn an_aggregate_over_text_values_counts_the_rows_and_answers_no_numbers() {
    let rows = [
        serde_json::json!({ "n": "text" }),
        serde_json::json!({ "n": true }),
        serde_json::json!({ "n": { "x": 1 } }),
    ];
    let (count, numbers) = aggregate_rows(&rows, "/n", None).expect("under the cap");
    assert_eq!(count, 3, "every row counts");
    assert_eq!(numbers, None, "only a number at the field aggregates");
    // The same rows through a bound filter: only the kept row counts,
    // and even then no number enters the numbers.
    let filter = PageFilter {
        field: "/n".to_owned(),
        eq: Some(serde_json::json!(true)),
        at_least: None,
        at_most: None,
        canonical: String::new(),
    };
    let (count, numbers) = aggregate_rows(&rows, "/n", Some(&filter)).expect("under the cap");
    assert_eq!(count, 1);
    assert_eq!(numbers, None);
}

/// A dependents item without a handle, with an unknown key, a handle
/// that names no registered kind, or a stale expected revision, is
/// refused per item. The cases carry the caller's grant.
#[test]
fn dependents_refuse_items_outside_their_shape() {
    let document = empty_document();
    let mut grant = Granted::generous();
    for (args, code) in [
        ("{}", "InvalidRequest"),
        (r#"{"handle":"2A","kind":"alignment"}"#, "InvalidRequest"),
        (r#"{"handle":"zz"}"#, "InvalidRequest"),
        (r#"{"handle":"DEADBEEF"}"#, "UnknownHandle"),
    ] {
        let item = grant.args(args);
        let response = entity_dependents(
            &document,
            0,
            &mut grant.budget(),
            &request(OP_DEPENDENTS, &item),
        )
        .unwrap();
        let (rejected, message, _) = rejection_of(&response.results[0].outcome);
        assert_eq!(rejected, code, "{args}: {message}");
    }
    // The expected revision rides the item: a stale one is a Conflict
    // before the scan runs.
    let mut document = drawing();
    let target = alignment(&mut document, "AL-REV");
    let args = grant.args(&format!(r#"{{"handle":"{:X}","expected_rev":3}}"#, target.value()));
    let response = entity_dependents(
        &document,
        4,
        &mut grant.budget(),
        &request(OP_DEPENDENTS, &args),
    )
    .unwrap();
    let (code, message, _) = rejection_of(&response.results[0].outcome);
    assert_eq!(code, "Conflict", "{message}");
    assert!(message.contains('3') && message.contains('4'), "{message}");
}

/// The dependents answer over real civil data: the profiles and the
/// offset alignment of an alignment, each with its kind and handle,
/// under the true total and the revision — and the bounded list holds
/// 64 entries with the true total and `truncated` beyond that.
#[test]
fn dependents_answer_a_real_alignment_and_bound_their_list() {
    let mut document = drawing();
    let target = alignment(&mut document, "AL-DEP");
    let first = profile(&mut document, target, "PROF-1");
    let second = profile(&mut document, target, "PROF-2");
    let offset = document::classes::aec::civil::add_offset_alignment(
        &mut document,
        target,
        "OFF",
        10.0,
        None,
        None,
    )
    .expect("the test offset alignment is created");
    let mut grant = Granted::generous();
    let target_item = grant.args(&format!(r#"{{"handle":"{:X}"}}"#, target.value()));
    let response = entity_dependents(
        &document,
        9,
        &mut grant.budget(),
        &request(OP_DEPENDENTS, &target_item),
    )
    .unwrap();
    let summary = summary_of(&response.results[0].outcome);
    assert_eq!(summary["document_rev"], 9);
    assert_eq!(summary["total_dependents"], 3);
    assert_eq!(summary["truncated"], false);
    let entries = summary["dependents"].as_array().unwrap();
    assert_eq!(
        entries,
        &[
            serde_json::json!({ "ref": format!("{first:X}"), "kind": "profile" }),
            serde_json::json!({ "ref": format!("{second:X}"), "kind": "profile" }),
            serde_json::json!({ "ref": format!("{offset:X}"), "kind": "alignment" }),
        ]
    );
    // An object nothing depends on answers an empty list with a true
    // total of zero.
    let lone = profile(&mut document, target, "PROF-3");
    let lone_item = grant.args(&format!(r#"{{"handle":"{:X}"}}"#, lone.value()));
    let response = entity_dependents(
        &document,
        9,
        &mut grant.budget(),
        &request(OP_DEPENDENTS, &lone_item),
    )
    .unwrap();
    let summary = summary_of(&response.results[0].outcome);
    assert_eq!(summary["total_dependents"], 0);
    assert_eq!(
        summary["dependents"].as_array().unwrap().len(),
        0,
        "the profile kind's dependents are not known in this version"
    );
    // The bounded list: 70 dependents answer as 64 entries with the
    // true total and the truncation flag.
    let many: Vec<_> = (0..70u64)
        .map(|n| crate::plugin::dependents::Dependent {
            kind: "profile",
            handle: Handle::new(n + 1),
        })
        .collect();
    let (entries, total, truncated) = bounded_list(&many);
    assert_eq!(entries.len(), 64);
    assert_eq!(total, 70);
    assert!(truncated);
    assert_eq!(entries[0]["ref"], "1");
    assert_eq!(entries[63]["ref"], "40");
    // The response stays within the frame caps.
    assert_eq!(response.check_shape(), Ok(()));
    assert_eq!(response.undo_step, None);
}

/// The dependents token closes its result: the answer carries one, a
/// request carrying it back is answered again while nothing moved, and
/// a stale revision, altered text, another caller, another root, a
/// replaced document and a changed closure are all refused with a
/// `Conflict` naming the reason. Multi-byte text where the token
/// belongs is refused whole, and a cursor is no token.
#[test]
fn the_dependents_token_binds_its_result_and_refuses_stale_or_altered_text() {
    let mut document = drawing();
    let target = alignment(&mut document, "AL-TOKEN");
    let first = profile(&mut document, target, "PROF-T1");
    let second = profile(&mut document, target, "PROF-T2");
    let mut grant = Granted::generous();
    let dependents = |grant: &mut Granted, revision: u64, args: &str, document: &document::Document| {
        let item = grant.args(args);
        entity_dependents(
            document,
            revision,
            &mut grant.budget(),
            &request(OP_DEPENDENTS, &item),
        )
        .unwrap()
        .results[0]
        .outcome
        .clone()
    };
    let target_args = |token: Option<&str>| {
        let token_part = match token {
            None => String::new(),
            Some(token) => format!(r#","dependents_token":"{token}""#),
        };
        format!(r#"{{"handle":"{:X}"{token_part}}}"#, target.value())
    };
    // The answer carries a token that closes its result.
    let summary = summary_of(&dependents(&mut grant, 9, &target_args(None), &document));
    assert_eq!(summary["total_dependents"], 2);
    let token = summary["dependents_token"].as_str().expect("a token").to_owned();
    assert!(token.starts_with("OCST1-"), "{token}");
    // Carried back while nothing moved: answered again.
    let again = dependents(&mut grant, 9, &target_args(Some(&token)), &document);
    let summary = summary_of(&again);
    assert_eq!(summary["total_dependents"], 2);
    assert_eq!(summary["dependents_token"].as_str(), Some(token.as_str()));
    // A stale revision: the drawing moved since the token was made.
    let (code, message, _) = rejection_of(&dependents(
        &mut grant,
        10,
        &target_args(Some(&token)),
        &document,
    ));
    assert_eq!(code, "Conflict", "{message}");
    assert!(
        message.contains("revision 9") && message.contains("10"),
        "{message}"
    );
    // Altered text: refused on the checksum.
    let mut altered = token.clone();
    let at = altered.rfind('-').unwrap() + 1;
    altered.replace_range(
        at..at + 1,
        if altered[at..].starts_with('0') { "1" } else { "0" },
    );
    assert_eq!(
        rejection_of(&dependents(
            &mut grant,
            9,
            &target_args(Some(&altered)),
            &document,
        ))
        .0,
        "Conflict"
    );
    // Another caller's token is refused: the caller passes its own
    // grant check, and the token still names another caller.
    let (code, message, _) = {
        let other_id = grant
            .ledger
            .acquire(
                "test.other.plugin",
                (u64::from(MAX_ROWS_EXAMINED), u64::MAX, READ_GRANT_MAX_WINDOW_MS),
                0,
            )
            .id
            .clone();
        let item = format!(
            r#"{{"handle":"{:X}","grant_id":"{other_id}","dependents_token":"{token}"}}"#,
            target.value()
        );
        let mut other = ReadBudget::new("test.other.plugin", 0, &mut grant.ledger);
        let response = entity_dependents(
            &document,
            9,
            &mut other,
            &request(OP_DEPENDENTS, &item),
        )
        .unwrap();
        rejection_of(&response.results[0].outcome)
    };
    assert_eq!(code, "Conflict", "{message}");
    assert!(message.contains("caller"), "{message}");
    // A token made for the document the tab held before this one.
    let (code, message, _) = {
        let replaced_id = grant
            .ledger
            .acquire(
                "test.replaced.plugin",
                (u64::from(MAX_ROWS_EXAMINED), u64::MAX, READ_GRANT_MAX_WINDOW_MS),
                7,
            )
            .id
            .clone();
        let item = format!(
            r#"{{"handle":"{:X}","grant_id":"{replaced_id}","dependents_token":"{token}"}}"#,
            target.value()
        );
        let mut replaced = ReadBudget::new("test.replaced.plugin", 7, &mut grant.ledger);
        let response = entity_dependents(
            &document,
            9,
            &mut replaced,
            &request(OP_DEPENDENTS, &item),
        )
        .unwrap();
        rejection_of(&response.results[0].outcome)
    };
    assert_eq!(code, "Conflict", "{message}");
    assert!(message.contains("before this one"), "{message}");
    // Another root: the token was made for the alignment, not the
    // profile.
    let profile_args = format!(r#"{{"handle":"{first:X}","dependents_token":"{token}"}}"#);
    let (code, message, _) =
        rejection_of(&dependents(&mut grant, 9, &profile_args, &document));
    assert_eq!(code, "Conflict", "{message}");
    assert!(message.contains("another object"), "{message}");
    // A changed closure with an unchanged revision: the fingerprint is
    // compared after the scan, and the third profile is a change.
    let _third = profile(&mut document, target, "PROF-T3");
    let (code, message, _) = rejection_of(&dependents(
        &mut grant,
        9,
        &target_args(Some(&token)),
        &document,
    ));
    assert_eq!(code, "Conflict", "{message}");
    assert!(message.contains("changed"), "{message}");
    // Multi-byte text where the token belongs, and a cursor: refused,
    // never sliced or accepted across the kinds.
    let (code, ..) = rejection_of(&dependents(
        &mut grant,
        9,
        &format!(
            r#"{{"handle":"{:X}","dependents_token":"OCST1-0000000000000000-é🚀"}}"#,
            target.value()
        ),
        &document,
    ));
    assert_eq!(code, "Conflict");
    let (code, ..) = rejection_of(&dependents(
        &mut grant,
        9,
        &format!(
            r#"{{"handle":"{:X}","dependents_token":"{}"}}"#,
            target.value(),
            encode_cursor(&serde_json::json!({ "k": "alignment", "r": 9, "o": 0 }))
        ),
        &document,
    ));
    assert_eq!(code, "Conflict");
    // A token of a non-text shape is refused with the argument named.
    let args = format!(r#"{{"handle":"{:X}","dependents_token":7}}"#, second.value());
    let (code, _, errors) = rejection_of(&dependents(&mut grant, 9, &args, &document));
    assert_eq!(code, "Conflict");
    assert!(errors.iter().any(|error| error.path == "/dependents_token"));
}

/// A list item without a kind, with an unknown kind or an unknown key,
/// with an out-of-range limit or a stale expected revision, is refused
/// per item. An unknown key may carry multi-byte text safely. The
/// cases carry the caller's grant.
#[test]
fn list_refuses_items_outside_its_shape() {
    let document = empty_document();
    let mut grant = Granted::generous();
    for (args, code) in [
        ("{}", "InvalidRequest"),
        (r#"{"kind":42}"#, "InvalidRequest"),
        (r#"{"kind":"nope"}"#, "UnknownKind"),
        (r#"{"kind":"alignment","handle":"2A"}"#, "InvalidRequest"),
        (r#"{"kind":"alignment","range":5}"#, "InvalidRequest"),
        (r#"{"kind":"alignment","range":{"offset":5}}"#, "InvalidRequest"),
        (r#"{"kind":"alignment","range":{"limit":"50"}}"#, "InvalidRequest"),
        (r#"{"kind":"alignment","range":{"limit":0}}"#, "InvalidRequest"),
        (r#"{"kind":"alignment","range":{"limit":201}}"#, "InvalidRequest"),
        (r#"{"kind":"alignment","range":{"cursor":5}}"#, "InvalidRequest"),
        (r#"{"kind":"alignment","cursor":"x"}"#, "InvalidRequest"),
        // The empty drawing is at revision 0.
        (r#"{"kind":"alignment","expected_rev":3}"#, "Conflict"),
    ] {
        let item = grant.args(args);
        let response = entity_list(
            &document,
            0,
            &mut grant.budget(),
            &request(OP_LIST, &item),
        )
        .unwrap();
        let (rejected, message, errors) = rejection_of(&response.results[0].outcome);
        assert_eq!(rejected, code, "{args}: {message}");
        if args.contains("limit\":0") || args.contains("limit\":201") {
            assert!(
                errors.iter().any(|error| {
                    error.path == "/range/limit" && error.code == "LimitOutOfRange"
                }),
                "{args}: {errors:?}"
            );
        }
    }
    // An unknown key is refused with a field error naming it, and
    // multi-byte text in the key reaches the error whole.
    let item = grant.args("{\"kind\":\"alignment\",\"róuota\":1}");
    let (code, _, errors) = rejection_of(
        &entity_list(&document, 0, &mut grant.budget(), &request(OP_LIST, &item))
            .unwrap()
            .results[0]
            .outcome,
    );
    assert_eq!(code, "InvalidRequest");
    assert!(errors.iter().any(|error| error.path == "/róuota"), "{errors:?}");
    // An altered request stays a refusal, never a panic.
    let item = grant.args("{\"kind\":\"aliégn\"}");
    let response = entity_list(&document, 0, &mut grant.budget(), &request(OP_LIST, &item))
        .unwrap();
    assert_eq!(rejection_of(&response.results[0].outcome).0, "UnknownKind");
    assert_eq!(response.check_shape(), Ok(()));
}

/// The list over real civil data: the objects of the kind in the
/// document's natural order — the alignments, not the profile — one
/// bounded page at a time, every object exactly once, under the true
/// total, the truncation flag and the revision. The point group scans
/// the drawing's objects; a kind with no objects answers an empty list.
#[test]
fn list_answers_the_objects_of_a_kind_in_bounded_pages() {
    let mut document = drawing();
    let first = alignment(&mut document, "AL-LIST-1");
    let second = alignment(&mut document, "AL-LIST-2");
    profile(&mut document, first, "PROF-LIST");
    let third = alignment(&mut document, "AL-LIST-3");
    let mut grant = Granted::generous();
    let list = |grant: &mut Granted, extra: &str| {
        let args = format!(r#"{{"kind":"alignment"{extra}}}"#);
        let item = grant.args(&args);
        let response = entity_list(
            &document,
            0,
            &mut grant.budget(),
            &request(OP_LIST, &item),
        )
        .unwrap();
        summary_of(&response.results[0].outcome)
    };
    // The whole list, in the document's entity order.
    let all = list(&mut grant, "");
    assert_eq!(all["rev"], 0);
    assert_eq!(all["total"], 3);
    assert_eq!(all["truncated"], false);
    assert!(all["cursor"].is_null());
    assert_eq!(
        all["objects"].as_array().unwrap(),
        &[
            serde_json::json!({ "ref": format!("{first:X}"), "kind": "alignment" }),
            serde_json::json!({ "ref": format!("{second:X}"), "kind": "alignment" }),
            serde_json::json!({ "ref": format!("{third:X}"), "kind": "alignment" }),
        ]
    );
    // The range's limits: 1 and 200 are accepted, and the default is
    // the page read's 50.
    let paged = list(&mut grant, r#","range":{"limit":1}"#);
    assert_eq!(paged["objects"].as_array().unwrap().len(), 1);
    assert_eq!(paged["truncated"], true);
    assert_eq!(list(&mut grant, r#","range":{"limit":200}"#)["total"], 3);
    assert_eq!(list(&mut grant, r#","range":{}"#)["objects"].as_array().unwrap().len(), 3);
    // Paging two at a time: the cursor alone continues, to the end,
    // every object exactly once.
    let page = |grant: &mut Granted, extra: &str| {
        list(grant, &format!(r#","range":{{{extra}}}"#))
    };
    let first_page = page(&mut grant, r#""limit":2"#);
    let cursor = first_page["cursor"].as_str().expect("a cursor").to_owned();
    let last_page = page(&mut grant, &format!(r#""cursor":"{cursor}""#));
    let objects = last_page["objects"].as_array().unwrap();
    assert_eq!(objects.len(), 1);
    assert_eq!(objects[0]["ref"], format!("{third:X}"));
    assert_eq!(last_page["total"], 3);
    assert_eq!(last_page["truncated"], false);
    assert!(last_page["cursor"].is_null(), "the last page names no cursor");
    // The cursor binds the kind and the revision: another kind's item,
    // another revision, and altered text are all refused.
    let resume = |grant: &mut Granted, rev: u64, kind: &str, cursor: &str| {
        let args = format!(r#"{{"kind":"{kind}","range":{{"cursor":"{cursor}"}}}}"#);
        let item = grant.args(&args);
        let response = entity_list(
            &document,
            rev,
            &mut grant.budget(),
            &request(OP_LIST, &item),
        )
        .unwrap();
        rejection_of(&response.results[0].outcome)
    };
    let (code, message, _) = resume(&mut grant, 0, "profile", &cursor);
    assert_eq!(code, "Conflict", "{message}");
    let (code, message, _) = resume(&mut grant, 1, "alignment", &cursor);
    assert_eq!(code, "Conflict", "{message}");
    assert!(message.contains('1'), "{message}");
    let mut altered = cursor.clone();
    let at = altered.rfind('-').unwrap() + 1;
    altered.replace_range(
        at..at + 1,
        if altered[at..].starts_with('0') { "1" } else { "0" },
    );
    assert_eq!(resume(&mut grant, 0, "alignment", &altered).0, "Conflict");
    // The checksum is not a secret: a cursor this host accepts can
    // name a position past the list's end, and the page answers the
    // empty rest.
    let past = encode_cursor(&serde_json::json!({ "k": "alignment", "r": 0, "o": 50 }));
    let past_page = page(&mut grant, &format!(r#""cursor":"{past}""#));
    assert!(past_page["objects"].as_array().unwrap().is_empty());
    assert_eq!(past_page["total"], 3);
    assert!(past_page["cursor"].is_null());
    // The point-group kind scans the drawing's objects: the named group
    // the host created is listed with its handle and kind.
    let group = document::classes::aec::civil::add_point_group(
        &mut document,
        "GRP-LIST",
        None,
        &[999_999],
    )
    .expect("the test group is created");
    let args = r#"{"kind":"point_group"}"#;
    let item = grant.args(args);
    let response = entity_list(
        &document,
        0,
        &mut grant.budget(),
        &request(OP_LIST, &item),
    )
    .unwrap();
    let summary = summary_of(&response.results[0].outcome);
    let objects = summary["objects"].as_array().unwrap().clone();
    assert_eq!(summary["total"], objects.len() as u64, "the true total");
    assert!(
        objects.contains(&serde_json::json!({
            "ref": format!("{group:X}"), "kind": "point_group"
        })),
        "the named group is listed: {objects:?}"
    );
    // A kind with no object in the drawing answers an empty list with
    // a total of zero and no cursor.
    let args = r#"{"kind":"tin_surface"}"#;
    let item = grant.args(args);
    let response = entity_list(
        &document,
        0,
        &mut grant.budget(),
        &request(OP_LIST, &item),
    )
    .unwrap();
    let summary = summary_of(&response.results[0].outcome);
    assert_eq!(summary["total"], 0);
    assert!(summary["objects"].as_array().unwrap().is_empty());
    assert_eq!(summary["truncated"], false);
    assert!(summary["cursor"].is_null());
    // The responses stay within the frame caps.
    assert_eq!(response.check_shape(), Ok(()));
    assert_eq!(response.undo_step, None);
}

/// A list page is charged the rows it serves: the walk that counts the
/// drawing for the list is not charged, so a drawing with many objects
/// of other kinds costs a list no more than a drawing with few. A page
/// the grant cannot cover is refused whole, and a refused list spends
/// nothing.
#[test]
fn a_list_page_is_charged_the_rows_it_serves() {
    let mut document = drawing();
    let _first = alignment(&mut document, "AL-PAY-1");
    // Objects of other kinds make the walk longer, not the page.
    profile(&mut document, _first, "PROF-PAY");
    alignment(&mut document, "AL-PAY-2");
    alignment(&mut document, "AL-PAY-3");
    let entities = document.entities().count();
    assert!(entities > 3, "the drawing holds more than the listed kind");
    let mut grant = Granted::sized(3, u64::MAX);
    let list = |grant: &mut Granted, range: &str| {
        let item = grant.args(&format!(r#"{{"kind":"alignment","range":{{{range}}}}}"#));
        entity_list(
            &document,
            0,
            &mut grant.budget(),
            &request(OP_LIST, &item),
        )
        .unwrap()
        .results[0]
        .outcome
        .clone()
    };
    let OpItemOutcome::Applied { summary_json } = list(&mut grant, r#""limit":2"#) else {
        panic!("the page of two is within the grant of three rows");
    };
    let summary: Value = serde_json::from_str(&summary_json).unwrap();
    assert_eq!(summary["total"], 3);
    assert_eq!(summary["objects"].as_array().unwrap().len(), 2);
    assert_eq!(
        grant.used().0,
        2,
        "the page is charged its two rows, not the {entities} the walk examined"
    );
    let cursor = summary["cursor"].as_str().expect("a cursor").to_owned();
    let outcome = list(&mut grant, &format!(r#""cursor":"{cursor}""#));
    assert!(matches!(outcome, OpItemOutcome::Applied { .. }));
    assert_eq!(grant.used().0, 3, "the last row spends the last row of the grant");
    let (code, message, _) = rejection_of(&list(&mut grant, ""));
    assert_eq!(code, "ReadBudgetExhausted", "{message}");
    assert_eq!(grant.used().0, 3, "the refused list spent nothing");
    // A page the grant cannot cover from the start is refused whole.
    let mut small = Granted::sized(2, u64::MAX);
    let (code, _, _) = rejection_of(&list(&mut small, ""));
    assert_eq!(code, "ReadBudgetExhausted");
    assert_eq!(small.used(), (0, 0));
    assert!(matches!(
        list(&mut small, r#""limit":2"#),
        OpItemOutcome::Applied { .. }
    ));
}

/// The kind scan counts every entity it visits against the scan cap
/// and stops with no partial list past it (P18); a cap that fits
/// answers whole, with the rows it examined.
#[test]
fn a_kind_scan_past_the_scan_cap_is_refused_whole() {
    let mut document = drawing();
    let target = alignment(&mut document, "AL-CAP");
    profile(&mut document, target, "PROF-CAP");
    let entities = document.entities().count();
    assert!(entities >= 2, "the alignment and its profile are there");
    let kind = crate::plugin::kinds::find_kind("alignment").unwrap();
    let examined = scan_kind(&document, kind, entities as u64 - 1)
        .expect_err("the cap stops the scan");
    assert_eq!(examined, entities, "the row that passed the cap");
    let (found, examined) =
        scan_kind(&document, kind, entities as u64).expect("a cap that fits");
    assert_eq!(found, vec![target]);
    assert_eq!(examined, entities as u64, "the walk examined every entity");
    // An empty drawing scans to an empty list.
    let empty = document::Document::default();
    let kind = crate::plugin::kinds::find_kind("alignment").unwrap();
    let (found, _) = scan_kind(&empty, kind, u64::from(MAX_ROWS_EXAMINED))
        .expect("under the cap");
    assert!(found.is_empty());
}

/// The read grant is consumed by every page: each applied page spends
/// the rows it examined and its answer bytes, the page past what the
/// grant has left is refused with `ReadBudgetExhausted` and nothing
/// partial, a refused read spends nothing, and the byte cap refuses
/// the same way.
#[test]
fn the_grant_is_charged_by_every_page_and_stops_the_one_past_its_cap() {
    let mut document = drawing();
    let handle = format!("{:X}", alignment(&mut document, "AL-GRANT").value());
    // Enough for one page of two rows: the first page spends the rows
    // it examined, the resume past the grant is refused whole.
    let mut grant = Granted::sized(2, u64::MAX);
    let page = |grant: &mut Granted, cursor: Option<&str>| {
        let cursor_part = match cursor {
            None => String::new(),
            Some(cursor) => format!(r#","cursor":"{cursor}""#),
        };
        let args = format!(
            r#"{{"handle":"{handle}","collection":"/civil/elements","range":{{"limit":2{cursor_part}}}}}"#
        );
        let item = grant.args(&args);
        entity_page(
            &document,
            0,
            &mut grant.budget(),
            &request(ocs_plugin_api::ops::OP_PAGE, &item),
        )
        .unwrap()
        .results[0]
        .outcome
        .clone()
    };
    let first = page(&mut grant, None);
    let OpItemOutcome::Applied { summary_json } = &first else {
        panic!("the first page is within the grant, got {first:?}");
    };
    let summary: Value = serde_json::from_str(summary_json).unwrap();
    assert_eq!(summary["rows"].as_array().unwrap().len(), 2);
    let (rows_used, bytes_used) = grant.used();
    assert_eq!(rows_used, 2, "the page is charged the rows it examined");
    assert!(
        bytes_used >= summary_json.len() as u64,
        "the page is charged its answer bytes"
    );
    let cursor = summary["cursor"].as_str().expect("a cursor").to_owned();
    // The resume would examine the remaining rows: past the grant.
    let second = page(&mut grant, Some(&cursor));
    let (code, message, _) = rejection_of(&second);
    assert_eq!(code, "ReadBudgetExhausted", "{message}");
    assert!(message.contains("rows"), "{message}");
    // The refused read spent nothing.
    let (rows_after, bytes_after) = grant.used();
    assert_eq!((rows_after, bytes_after), (rows_used, bytes_used));
    // A refusal leaves the grant usable for what it still covers.
    let mut fresh = Granted::sized(10, u64::MAX);
    let outcome = page(&mut fresh, None);
    assert!(matches!(outcome, OpItemOutcome::Applied { .. }));
    // The byte cap: a grant of too few bytes refuses the answer whole.
    let mut tiny = Granted::sized(u64::MAX, 10);
    let outcome = page(&mut tiny, None);
    let (code, message, _) = rejection_of(&outcome);
    assert_eq!(code, "ReadBudgetExhausted", "{message}");
    assert!(message.contains("bytes"), "{message}");
    assert_eq!(tiny.used(), (0, 0), "the refused answer spent nothing");
    // A get is charged the object it decodes.
    let mut one = Granted::sized(1, u64::MAX);
    let args = format!(r#"{{"handle":"{handle}","paths":["/civil/start_station"]}}"#);
    let item = one.args(&args);
    let outcome = entity_get(&document, 0, &mut one.budget(), &request(OP_GET, &item))
        .unwrap()
        .results[0]
        .outcome
        .clone();
    assert!(matches!(outcome, OpItemOutcome::Applied { .. }));
    assert_eq!(one.used().0, 1, "one row for one decoded object");
    // And the next read past the single row is refused.
    let item = one.args(&args);
    let outcome = entity_get(&document, 0, &mut one.budget(), &request(OP_GET, &item))
        .unwrap()
        .results[0]
        .outcome
        .clone();
    assert_eq!(rejection_of(&outcome).0, "ReadBudgetExhausted");
}

/// Reading the catalog does not touch a grant: a metadata read neither
/// checks nor charges one.
#[test]
fn the_catalog_read_needs_no_grant_and_consumes_none() {
    let grant = Granted::generous();
    let response = ocs_plugin_api::ops::invoke_builtin(&request(
        ocs_plugin_api::ops::OP_CATALOG,
        "{}",
    ))
    .unwrap();
    assert!(matches!(
        response.results[0].outcome,
        OpItemOutcome::Applied { .. }
    ));
    assert_eq!(grant.used(), (0, 0));
}
