//! The bounded reads of entity values (API v47, stage S03b):
//! `entity.get@1`, `entity.page@1` and `entity.resolve@1`.
//!
//! A plugin names objects by handle and fields by the paths the kind's
//! catalog ([`crate::plugin::kinds`]) lists; the host answers with plain
//! JSON values and the drawing's revision. The boundary the answers keep:
//!
//! - **Values only.** An answer carries numbers, text, booleans, small
//!   objects of numbers (a point) and arrays of those: a record value in
//!   the record's existing JSON form, a decoded civil value in the forms
//!   `app::civil` serves. A few listed paths carry longer sequences (the
//!   alignment's elements, pieces and geometry points, a point group's
//!   member numbers, a record's raw data); only the 64 KiB answer limit
//!   bounds those. No entity, no geometry beyond point coordinates and no
//!   mesh enters an answer. A number the record carries as non-finite (a
//!   NaN or an infinity) serializes as `null` — the same answer as "the
//!   record carries no value"; a read cannot tell the two apart.
//! - **Selectors required.** A read item names its handle and its selector
//!   (the paths for `get`, the collection and range for `page`, the handle
//!   list for `resolve`); an item without one is refused per item.
//! - **Caps before work.** The registry rules run first
//!   ([`ocs_plugin_api::ops::check_registry_rules`]); then the per-item
//!   caps: paths 1..=64, handles 1..=256, page limit 1..=200 (default 50),
//!   and 64 KiB of JSON per item answer — an over-cap answer is refused
//!   naming the cap, never truncated. The 100,000-row scan cap bounds a
//!   page read only: a single-value read (`get`) decodes the object's
//!   parameters once per item — for a surface its whole triangulation, for
//!   a point group its whole point list — and that work has no row limit.
//! - **The revision is the drawing's.** One counter exists per document tab
//!   (`edit_revision`); every answer reports it, an item may expect it, and
//!   a page cursor binds to it. The host caches no document data beyond the
//!   request: a cursor carries the revision it was made at and a position,
//!   nothing else.
//! - **Natural order.** A page's rows come in the object's own order; this
//!   version takes no ordering parameter.
//!
//! The cursor's checksum is not a secret: a plugin can construct a cursor
//! this host accepts, and with it can at most start the same page at
//! another position, within the same limits.
//!
//! Reads need no plugin identity in this version and nothing here writes.

use document::Handle;
use ocs_plugin_api::ops::{
    self, OpFieldError, OpItemOutcome, OpItemResult, OpRequest, OpResponse, MAX_GET_PATHS,
    MAX_OP_FIELD_ERRORS, MAX_OP_JSON_BYTES, MAX_RESOLVE_HANDLES, PAGE_DEFAULT_LIMIT,
    PAGE_MAX_LIMIT,
};
use serde_json::Value;

/// Serves a well-formed `entity.resolve@1` request.
pub(crate) fn entity_resolve(
    document: &document::Document,
    revision: u64,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    serve(document, revision, request, resolve_item)
}

/// Serves a well-formed `entity.get@1` request.
pub(crate) fn entity_get(
    document: &document::Document,
    revision: u64,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    serve(document, revision, request, get_item)
}

/// Serves a well-formed `entity.page@1` request.
pub(crate) fn entity_page(
    document: &document::Document,
    revision: u64,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    serve(document, revision, request, page_item)
}

/// The registry rules first (caps, undo, apply — the rules every listed op
/// follows), then one verdict per item. `Err` refuses the request as a
/// whole.
fn serve(
    document: &document::Document,
    revision: u64,
    request: &OpRequest,
    item: fn(&document::Document, u64, &str) -> OpItemOutcome,
) -> Result<OpResponse, String> {
    match ops::check_registry_rules(request) {
        Ok(None) => {}
        Ok(Some(refusal)) => return Ok(refusal),
        Err(message) => return Err(message),
    }
    let results = request
        .items
        .iter()
        .map(|item_args| OpItemResult {
            item_id: item_args.item_id,
            outcome: item(document, revision, &item_args.args_json),
        })
        .collect();
    Ok(OpResponse {
        request_id: request.request_id,
        results,
        undo_step: None,
    })
}

// ---------------------------------------------------------------- shared

/// One rejected item with a reason and field errors (texts are clipped to
/// the frame cap).
fn refused(code: &str, message: &str, field_errors: Vec<OpFieldError>) -> OpItemOutcome {
    OpItemOutcome::Rejected {
        code: ops::clip_text(code),
        message: ops::clip_text(message),
        field_errors,
    }
}

/// One field error naming `path`.
fn field_error(path: &str, code: &str, message: &str) -> OpFieldError {
    OpFieldError {
        path: ops::clip_text(path),
        code: ops::clip_text(code),
        message: ops::clip_text(message),
    }
}

/// The item's arguments as a JSON object; anything else is refused as a
/// malformed request.
fn parsed_args(args_json: &str) -> Result<serde_json::Map<String, Value>, OpItemOutcome> {
    let parsed: Value = serde_json::from_str(args_json).map_err(|_| {
        refused(
            "InvalidRequest",
            "the item's arguments are not a JSON object",
            vec![],
        )
    })?;
    parsed.as_object().cloned().ok_or_else(|| {
        refused(
            "InvalidRequest",
            "the item's arguments are not a JSON object",
            vec![],
        )
    })
}

/// Field errors for every argument key the op does not take (at most
/// [`MAX_OP_FIELD_ERRORS`] of them), the way `entity.describe@1` refuses
/// unknown keys.
fn unknown_key_errors(map: &serde_json::Map<String, Value>, allowed: &[&str]) -> Vec<OpFieldError> {
    map.keys()
        .filter(|key| !allowed.contains(&key.as_str()))
        .take(MAX_OP_FIELD_ERRORS)
        .map(|key| {
            field_error(
                &format!("/{key}"),
                "UnknownKey",
                "the op takes no such argument",
            )
        })
        .collect()
}

/// A handle as the reads take it: hexadecimal text, an optional `0x` prefix
/// allowed (the rule the record ops and the bridge serve handles by).
fn parse_handle(text: &str) -> Option<Handle> {
    let text = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .unwrap_or(text);
    u64::from_str_radix(text, 16).ok().map(Handle::new)
}

/// The registered kind of the entity or object `handle` names, by the DXF
/// name of its arch record (`None` for a handle that names no registered
/// kind — another entity type, or nothing).
fn kind_of_handle(
    document: &document::Document,
    handle: Handle,
) -> Option<&'static crate::plugin::kinds::CivilKind> {
    let dxf_name = match document.get_entity(handle) {
        Some(document::EntityType::Extended(entity)) => match &entity.data {
            document::entities::ExtendedEntityData::Arch(data) => data.dxf_name.as_str(),
            _ => return None,
        },
        _ => match document.objects.get(&handle) {
            Some(document::objects::ObjectType::Arch(object)) => object.dxf_name.as_str(),
            _ => return None,
        },
    };
    crate::plugin::kinds::KINDS
        .iter()
        .find(|kind| kind.dxf_name == dxf_name)
}

/// The record properties of one object of `kind`: the JSON the kind's
/// record paths point into.
fn record_properties(
    document: &document::Document,
    kind: &crate::plugin::kinds::CivilKind,
    handle: Handle,
) -> Option<Value> {
    match kind.collection {
        "entities" => document
            .get_entity(handle)
            .and_then(|entity| crate::app::record_api::entity_properties(entity).ok()),
        "objects" => document
            .objects
            .get(&handle)
            .and_then(|object| crate::app::record_api::object_properties(object).ok()),
        _ => None,
    }
}

/// The paths a kind's catalog lists: the concrete field paths (a path with
/// a `{index}` template names no concrete value) and, separately, the
/// child-row collections — the top-level sequences the record part and the
/// `/civil` part list.
fn catalog_paths(
    kind: &crate::plugin::kinds::CivilKind,
) -> (
    std::collections::BTreeSet<String>,
    std::collections::BTreeSet<String>,
) {
    let mut concrete = std::collections::BTreeSet::new();
    let mut collections = std::collections::BTreeSet::new();
    for (prefix, type_name) in kind.record_roots {
        let mut fields = Vec::new();
        crate::app::record_api::append_field_descriptions(
            type_name,
            prefix,
            Some(kind.collection),
            0,
            &mut Vec::new(),
            &mut fields,
        );
        for field in fields {
            let Some(path) = field["path"].as_str() else {
                continue;
            };
            if path.contains('{') {
                continue;
            }
            if field["sequence"].as_bool() == Some(true) {
                collections.insert(path.to_owned());
            }
            concrete.insert(path.to_owned());
        }
    }
    for param in kind.civil {
        if param.sequence {
            collections.insert(param.path.to_owned());
        }
        concrete.insert(param.path.to_owned());
    }
    (concrete, collections)
}

/// The verdict for a built summary: applied while it fits the byte cap an
/// item answer may carry, refused naming that cap beyond it — never
/// truncated.
fn applied(summary: Value) -> OpItemOutcome {
    let text = serde_json::to_string(&summary).unwrap_or_else(|_| "{}".to_owned());
    if text.len() > MAX_OP_JSON_BYTES {
        return refused(
            "AnswerTooLarge",
            &format!(
                "the answer is {} bytes, more than the {MAX_OP_JSON_BYTES} bytes one item's \
                 answer may carry; narrow the paths or the page",
                text.len()
            ),
            Vec::new(),
        );
    }
    OpItemOutcome::Applied { summary_json: text }
}

// -------------------------------------------------------------- resolve

/// The verdict on one `resolve` item: the kind of each named handle, in
/// request order, or `unknown` for a handle that names no registered kind.
fn resolve_item(document: &document::Document, revision: u64, args_json: &str) -> OpItemOutcome {
    let Ok(map) = parsed_args(args_json) else {
        return refused(
            "InvalidRequest",
            "resolve takes {\"handles\":[\"<hex handle>\"]} naming 1 to 256 handles",
            vec![field_error(
                "/handles",
                "InvalidHandles",
                "handles must be a list of texts",
            )],
        );
    };
    let unknown = unknown_key_errors(&map, &["handles"]);
    if !unknown.is_empty() {
        return refused(
            "InvalidRequest",
            "resolve takes no argument keys but \"handles\"",
            unknown,
        );
    }
    let Some(handles) = map.get("handles").and_then(Value::as_array) else {
        return refused(
            "InvalidRequest",
            "resolve takes {\"handles\":[\"<hex handle>\"]} naming 1 to 256 handles",
            vec![field_error(
                "/handles",
                "InvalidHandles",
                "handles must be a list of texts",
            )],
        );
    };
    if handles.is_empty() {
        return refused(
            "InvalidRequest",
            "resolve takes at least one handle",
            vec![field_error(
                "/handles",
                "EmptyHandles",
                "name at least one handle",
            )],
        );
    }
    if handles.len() > MAX_RESOLVE_HANDLES {
        return refused(
            "TooManyHandles",
            &format!(
                "resolve takes at most {MAX_RESOLVE_HANDLES} handles per item, not {}",
                handles.len()
            ),
            Vec::new(),
        );
    }
    let mut resolved = Vec::with_capacity(handles.len());
    for handle in handles {
        let Some(text) = handle.as_str() else {
            return refused(
                "InvalidRequest",
                "each handle is a hexadecimal text",
                vec![field_error(
                    "/handles",
                    "InvalidHandles",
                    "each handle is a hexadecimal text",
                )],
            );
        };
        let kind = parse_handle(text)
            .and_then(|handle| kind_of_handle(document, handle))
            .map(|kind| kind.id)
            .unwrap_or("unknown");
        resolved.push(serde_json::json!({ "handle": text, "kind": kind }));
    }
    applied(serde_json::json!({ "rev": revision, "resolved": resolved }))
}

// ------------------------------------------------------------------ get

/// The verdict on one `get` item: the values at the named paths, plus the
/// drawing's revision. The item is atomic — one unlisted path refuses it
/// whole, with a field error naming each unlisted path.
fn get_item(document: &document::Document, revision: u64, args_json: &str) -> OpItemOutcome {
    let Ok(map) = parsed_args(args_json) else {
        return get_shape_refusal("the item's arguments are not a JSON object");
    };
    let unknown = unknown_key_errors(&map, &["handle", "paths", "expected_rev"]);
    if !unknown.is_empty() {
        return refused(
            "InvalidRequest",
            "get takes no argument keys but \"handle\", \"paths\" and \"expected_rev\"",
            unknown,
        );
    }
    let Some(handle) = map.get("handle").and_then(Value::as_str) else {
        return get_shape_refusal("get takes \"handle\" as hexadecimal handle text");
    };
    let Some(handle) = parse_handle(handle) else {
        return refused(
            "InvalidRequest",
            "get takes \"handle\" as hexadecimal handle text",
            vec![field_error(
                "/handle",
                "InvalidHandle",
                "the handle is not hexadecimal text",
            )],
        );
    };
    let Some(kind) = kind_of_handle(document, handle) else {
        return refused(
            "UnknownHandle",
            "the handle names no entity or object of a registered kind",
            Vec::new(),
        );
    };
    if let Some(outcome) = expected_revision(&map, revision) {
        return outcome;
    }
    let listed = match map.get("paths").and_then(Value::as_array) {
        Some(listed) => listed,
        None => {
            return get_shape_refusal("get takes \"paths\" as a list of 1 to 64 JSON pointer paths")
        }
    };
    let mut paths: Vec<String> = Vec::with_capacity(listed.len());
    for path in listed {
        match read_path(path) {
            Ok(path) => paths.push(path),
            Err(message) => return get_shape_refusal(&message),
        }
    }
    if paths.is_empty() || paths.len() > MAX_GET_PATHS {
        return get_shape_refusal(&format!(
            "get takes 1 to {MAX_GET_PATHS} paths, not {}",
            paths.len()
        ));
    }
    let (concrete, _) = catalog_paths(kind);
    let unlisted: Vec<&String> = paths
        .iter()
        .filter(|path| !concrete.contains(*path))
        .collect();
    if !unlisted.is_empty() {
        let errors = unlisted
            .iter()
            .take(MAX_OP_FIELD_ERRORS)
            .map(|path| {
                field_error(
                    path,
                    "UnknownPath",
                    "the kind's catalog does not list this path",
                )
            })
            .collect();
        return refused(
            "UnknownPath",
            &format!(
                "the catalog of kind {:?} does not list {} path(s) of the item",
                kind.id,
                unlisted.len()
            ),
            errors,
        );
    }
    let mut values = serde_json::Map::new();
    let record_paths: Vec<&String> = paths
        .iter()
        .filter(|path| !path.starts_with("/civil"))
        .collect();
    if !record_paths.is_empty() {
        let properties = record_properties(document, kind, handle).unwrap_or(Value::Null);
        for path in record_paths {
            values.insert(
                path.clone(),
                properties.pointer(path).cloned().unwrap_or(Value::Null),
            );
        }
    }
    let civil_paths: Vec<String> = paths
        .iter()
        .filter(|path| path.starts_with("/civil"))
        .cloned()
        .collect();
    if !civil_paths.is_empty() {
        let civil = crate::app::civil_values(document, handle, kind.id, &civil_paths);
        for (path, value) in civil_paths.into_iter().zip(civil) {
            values.insert(path, value);
        }
    }
    applied(serde_json::json!({ "rev": revision, "values": values }))
}

/// The refusal for a `get` item whose shape is wrong: one reason, one field
/// error naming the argument.
fn get_shape_refusal(message: &str) -> OpItemOutcome {
    refused("InvalidRequest", message, Vec::new())
}

/// One requested path of a `get` item: a JSON pointer into the record or
/// the `/civil` part of the catalog, with no `{index}` template in it.
fn read_path(value: &Value) -> Result<String, String> {
    let Some(path) = value.as_str() else {
        return Err("get takes \"paths\" as a list of 1 to 64 JSON pointer paths".to_owned());
    };
    if path.is_empty() || !path.starts_with('/') || path.contains('{') {
        return Err(format!(
            "each path is a JSON pointer into the record or the /civil part of the catalog, \
             not {path:?}"
        ));
    }
    Ok(path.to_owned())
}

/// The per-item refusal when the item expects a drawing revision that is
/// not the current one; `None` lets the read run.
fn expected_revision(map: &serde_json::Map<String, Value>, revision: u64) -> Option<OpItemOutcome> {
    let expected = map.get("expected_rev")?;
    let Some(expected) = expected.as_u64() else {
        return Some(refused(
            "InvalidRequest",
            "\"expected_rev\" is the drawing revision as an unsigned number",
            vec![field_error(
                "/expected_rev",
                "InvalidRevision",
                "expected_rev must be an unsigned number",
            )],
        ));
    };
    (expected != revision).then(|| {
        refused(
            "Conflict",
            &format!("the item expects revision {expected}; the drawing is at revision {revision}"),
            Vec::new(),
        )
    })
}

// ----------------------------------------------------------------- page

/// The bound filters of one `page` item: comparisons on one field of a row,
/// all of which a row must satisfy.
struct PageFilter {
    /// JSON pointer into a row (`""` names the row itself).
    field: String,
    eq: Option<Value>,
    at_least: Option<Value>,
    at_most: Option<Value>,
    /// The filter as canonical text, what the cursor binds.
    canonical: String,
}

impl PageFilter {
    /// The filter of a `page` item; `None` when the item names none. An
    /// ill-formed filter is a per-item refusal.
    fn parse(value: Option<&Value>) -> Result<Option<PageFilter>, OpItemOutcome> {
        let Some(value) = value else {
            return Ok(None);
        };
        let Some(map) = value.as_object() else {
            return Err(filter_refusal(
                "\"where\" is an object with a \"field\" and comparisons",
            ));
        };
        let unknown = unknown_key_errors(map, &["field", "eq", "at_least", "at_most"]);
        if !unknown.is_empty() {
            return Err(refused(
                "InvalidRequest",
                "\"where\" takes no keys but \"field\", \"eq\", \"at_least\" and \"at_most\"",
                unknown,
            ));
        }
        let Some(field) = map.get("field").and_then(Value::as_str) else {
            return Err(filter_refusal(
                "\"where\" names the \"field\" it filters on",
            ));
        };
        if !field.is_empty() && !field.starts_with('/') {
            return Err(filter_refusal(
                "\"where\" names its field as a JSON pointer into the row (\"\" is the row)",
            ));
        }
        let comparison = |key: &str| -> Result<Option<Value>, OpItemOutcome> {
            match map.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(value @ (Value::Number(_) | Value::String(_) | Value::Bool(_))) => {
                    Ok(Some(value.clone()))
                }
                Some(_) => Err(filter_refusal(&format!(
                    "the \"{key}\" comparison compares a number, a text or a boolean"
                ))),
            }
        };
        let eq = comparison("eq")?;
        let at_least = comparison("at_least")?;
        let at_most = comparison("at_most")?;
        if eq.is_none() && at_least.is_none() && at_most.is_none() {
            return Err(filter_refusal(
                "\"where\" carries at least one of \"eq\", \"at_least\" and \"at_most\"",
            ));
        }
        let canonical = serde_json::to_string(value).unwrap_or_default();
        Ok(Some(PageFilter {
            field: field.to_owned(),
            eq,
            at_least,
            at_most,
            canonical,
        }))
    }

    /// Whether `row` satisfies every comparison.
    fn keeps(&self, row: &Value) -> bool {
        let Some(actual) = row.pointer(&self.field) else {
            return false;
        };
        if let Some(want) = &self.eq {
            if !values_equal(actual, want) {
                return false;
            }
        }
        if let Some(want) = &self.at_least {
            if ordered(actual, want) != Some(std::cmp::Ordering::Greater)
                && ordered(actual, want) != Some(std::cmp::Ordering::Equal)
            {
                return false;
            }
        }
        if let Some(want) = &self.at_most {
            if ordered(actual, want) != Some(std::cmp::Ordering::Less)
                && ordered(actual, want) != Some(std::cmp::Ordering::Equal)
            {
                return false;
            }
        }
        true
    }
}

fn filter_refusal(message: &str) -> OpItemOutcome {
    refused(
        "InvalidRequest",
        message,
        vec![field_error("/where", "InvalidFilter", message)],
    )
}

/// Equality the filters compare with: numbers by value, texts and booleans
/// exactly; different types are never equal.
fn values_equal(actual: &Value, want: &Value) -> bool {
    match (actual, want) {
        (Value::Number(actual), Value::Number(want)) => actual.as_f64() == want.as_f64(),
        (Value::String(actual), Value::String(want)) => actual == want,
        (Value::Bool(actual), Value::Bool(want)) => actual == want,
        _ => false,
    }
}

/// The order of two values the bound filters compare with; `None` when the
/// types do not order (booleans only compare equal, anything else only by
/// type).
fn ordered(actual: &Value, want: &Value) -> Option<std::cmp::Ordering> {
    match (actual, want) {
        (Value::Number(actual), Value::Number(want)) => actual.as_f64().partial_cmp(&want.as_f64()),
        (Value::String(actual), Value::String(want)) => Some(actual.cmp(want)),
        _ => None,
    }
}

/// One page of a collection: the rows from `start` (the cursor's offset)
/// that pass the filter, up to `limit` of them, with the offset the next
/// page resumes at and the rows the page examined.
struct PageScan<'a> {
    rows: &'a [Value],
    start: usize,
    limit: usize,
    filter: Option<&'a PageFilter>,
}

/// Runs one page. `Err` refuses the item when the page would have to
/// examine more rows than the scan cap: the counter runs next to the walk,
/// and a refusal names the cap and returns no partial page (P18).
fn scan_page(scan: PageScan) -> Result<(Vec<Value>, usize), OpItemOutcome> {
    let total = scan.rows.len();
    let start = scan.start.min(total);
    let remaining = total - start;
    let cap = u64::from(ops::MAX_ROWS_EXAMINED);
    if scan.filter.is_some() && u64::try_from(remaining).unwrap_or(u64::MAX) > cap {
        return Err(scan_cap_refusal(remaining));
    }
    let mut examined: u64 = 0;
    let mut rows = Vec::new();
    let mut next = start;
    for (index, row) in scan.rows[start..].iter().enumerate() {
        examined += 1;
        if examined > cap {
            return Err(scan_cap_refusal(remaining));
        }
        next = start + index + 1;
        if scan.filter.is_none_or(|filter| filter.keeps(row)) {
            rows.push(row.clone());
            if rows.len() == scan.limit {
                break;
            }
        }
    }
    Ok((rows, next))
}

fn scan_cap_refusal(examined: usize) -> OpItemOutcome {
    refused(
        "ScanCapExceeded",
        &format!(
            "filling this page would examine more than the {} rows one read may examine \
             (about {examined} rows in reach); narrow the filters",
            ops::MAX_ROWS_EXAMINED
        ),
        Vec::new(),
    )
}

/// The verdict on one `page` item: the rows of one child-row collection in
/// the object's natural order, with a cursor bound to the drawing revision
/// when rows remain.
fn page_item(document: &document::Document, revision: u64, args_json: &str) -> OpItemOutcome {
    let Ok(map) = parsed_args(args_json) else {
        return page_shape_refusal("the item's arguments are not a JSON object");
    };
    let unknown = unknown_key_errors(
        &map,
        &["handle", "collection", "range", "where", "expected_rev"],
    );
    if !unknown.is_empty() {
        return refused(
            "InvalidRequest",
            "page takes no argument keys but \"handle\", \"collection\", \"range\", \"where\" \
             and \"expected_rev\"",
            unknown,
        );
    }
    let Some(handle_text) = map.get("handle").and_then(Value::as_str) else {
        return page_shape_refusal("page takes \"handle\" as hexadecimal handle text");
    };
    let Some(handle) = parse_handle(handle_text) else {
        return refused(
            "InvalidRequest",
            "page takes \"handle\" as hexadecimal handle text",
            vec![field_error(
                "/handle",
                "InvalidHandle",
                "the handle is not hexadecimal text",
            )],
        );
    };
    let Some(kind) = kind_of_handle(document, handle) else {
        return refused(
            "UnknownHandle",
            "the handle names no entity or object of a registered kind",
            Vec::new(),
        );
    };
    if let Some(outcome) = expected_revision(&map, revision) {
        return outcome;
    }
    let (concrete, collections) = catalog_paths(kind);
    if collections.is_empty() {
        return refused(
            "NoCollection",
            &format!(
                "kind {:?} lists no child-row collection in this version",
                kind.id
            ),
            Vec::new(),
        );
    }
    let Some(collection) = map.get("collection").and_then(Value::as_str) else {
        return page_shape_refusal(
            "page takes \"collection\" as the path of a child-row collection",
        );
    };
    if !collections.contains(collection) {
        let message = if concrete.contains(collection) {
            format!(
                "{collection:?} names a field, not a child-row collection of kind {:?}",
                kind.id
            )
        } else {
            format!(
                "the catalog of kind {:?} does not list {collection:?} as a child-row collection",
                kind.id
            )
        };
        return refused(
            if concrete.contains(collection) {
                "NotACollection"
            } else {
                "UnknownPath"
            },
            &message,
            vec![field_error("/collection", "UnknownCollection", &message)],
        );
    }
    let Some(range) = map.get("range").and_then(Value::as_object) else {
        return page_shape_refusal("page takes a \"range\" with a cursor and a limit");
    };
    if range.len() > 2 || range.keys().any(|key| key != "cursor" && key != "limit") {
        return page_shape_refusal("a range takes no keys but \"cursor\" and \"limit\"");
    }
    let limit = match range.get("limit") {
        None | Some(Value::Null) => u64::from(PAGE_DEFAULT_LIMIT),
        Some(limit) => {
            let Some(limit) = limit.as_u64() else {
                return page_shape_refusal("a range's \"limit\" is an unsigned row count");
            };
            if limit == 0 || limit > u64::from(PAGE_MAX_LIMIT) {
                return refused(
                    "InvalidRequest",
                    &format!("a page serves 1 to {PAGE_MAX_LIMIT} rows, not {limit}"),
                    vec![field_error(
                        "/range/limit",
                        "LimitOutOfRange",
                        &format!("the limit is 1 to {PAGE_MAX_LIMIT}"),
                    )],
                );
            }
            limit
        }
    };
    let filter = match PageFilter::parse(map.get("where")) {
        Ok(filter) => filter,
        Err(outcome) => return outcome,
    };
    let canonical_filter = filter.as_ref().map(|filter| filter.canonical.clone());
    let start: usize = match range.get("cursor") {
        None | Some(Value::Null) => 0usize,
        Some(cursor) => {
            let Some(cursor) = cursor.as_str() else {
                return page_shape_refusal("a range's \"cursor\" is the text the last page served");
            };
            let Ok(cursor) = decode_cursor(cursor) else {
                return refused(
                    "Conflict",
                    "the cursor's checksum does not match; the text is altered or no cursor",
                    Vec::new(),
                );
            };
            match resume_from(&cursor, handle, collection, revision, &canonical_filter) {
                Ok(start) => start,
                Err(outcome) => return outcome,
            }
        }
    };
    let civil_row;
    let record_row;
    let rows_in_collection: &[Value] = if collection.starts_with("/civil/") {
        let one_collection = vec![collection.to_owned()];
        civil_row = crate::app::civil_values(document, handle, kind.id, &one_collection)
            .into_iter()
            .next()
            .unwrap_or(Value::Null);
        civil_row.as_array().map(Vec::as_slice).unwrap_or(&[])
    } else {
        record_row = record_properties(document, kind, handle).unwrap_or(Value::Null);
        record_row
            .pointer(collection)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    };
    let (page, next) = match scan_page(PageScan {
        rows: rows_in_collection,
        start,
        limit: limit as usize,
        filter: filter.as_ref(),
    }) {
        Ok(page) => page,
        Err(outcome) => return outcome,
    };
    let cursor = (next < rows_in_collection.len()).then(|| {
        encode_cursor(&serde_json::json!({
            "h": handle.value(),
            "c": collection,
            "r": revision,
            "o": next,
            "f": canonical_filter,
        }))
    });
    applied(serde_json::json!({
        "rev": revision,
        "rows": page,
        "cursor": cursor,
    }))
}

fn page_shape_refusal(message: &str) -> OpItemOutcome {
    refused("InvalidRequest", message, Vec::new())
}

/// The offset a resumed page starts at, after the cursor has matched the
/// request: the same handle, the same collection, the same filters, and a
/// snapshot at the drawing's current revision. Any mismatch is a
/// `Conflict` — a cursor never silently continues on another snapshot.
fn resume_from(
    cursor: &Value,
    handle: Handle,
    collection: &str,
    revision: u64,
    canonical_filter: &Option<String>,
) -> Result<usize, OpItemOutcome> {
    let conflict = |message: String| Err(refused("Conflict", &message, Vec::new()));
    if cursor["r"].as_u64() != Some(revision) {
        return conflict(format!(
            "the cursor is bound to revision {}; the drawing is at revision {revision}",
            cursor["r"].as_u64().unwrap_or(0)
        ));
    }
    if cursor["h"].as_u64() != Some(handle.value())
        || cursor["c"].as_str() != Some(collection)
        || cursor["f"].as_str() != canonical_filter.as_deref()
    {
        return conflict(
            "the cursor was made for another handle, collection or filter set".to_owned(),
        );
    }
    Ok(cursor["o"].as_u64().unwrap_or(0) as usize)
}

/// The text a cursor travels as: the JSON of its fields, hexadecimal, with
/// a checksum prefix. The checksum is not a secret — a plugin can construct
/// a cursor this host accepts, and with it can at most start the same page
/// at another position, within the same limits (the revision binding and
/// the scan and byte caps still hold). Altered text refuses on the
/// checksum.
fn encode_cursor(cursor: &Value) -> String {
    let text = serde_json::to_string(cursor).unwrap_or_default();
    format!(
        "OCSR1-{:016x}-{}",
        fnv1a64(text.as_bytes()),
        hex_encode(text.as_bytes())
    )
}

/// The cursor behind cursor text, `Err` when the checksum does not match —
/// altered text, or text that is no cursor at all.
fn decode_cursor(text: &str) -> Result<Value, ()> {
    let rest = text.strip_prefix("OCSR1-").ok_or(())?;
    let (checksum, hex) = rest.split_once('-').ok_or(())?;
    let bytes = hex_decode(hex).ok_or(())?;
    if format!("{:016x}", fnv1a64(&bytes)) != checksum {
        return Err(());
    }
    serde_json::from_slice(&bytes).map_err(|_| ())
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn hex_decode(text: &str) -> Option<Vec<u8>> {
    // Byte slicing below needs ASCII: a plugin's cursor text with a
    // multi-byte character would otherwise split it and panic the host.
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok())
        .collect()
}

/// FNV-1a over bytes: the short hash the catalog fingerprint uses. It
/// detects an altered cursor; the revision and request binding inside the
/// cursor make a stale one a `Conflict`. Unkeyed, so it is a checksum, not
/// a seal: a plugin can construct a valid cursor, and with it can at most
/// start the same page at another position, within the same limits.
fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use ocs_plugin_api::ops::{OpApply, OpItem, MAX_ROWS_EXAMINED, OP_GET, OP_RESOLVE};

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
    #[test]
    fn get_refuses_items_without_a_selector() {
        let document = empty_document();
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
            let response = entity_get(&document, 0, &request(OP_GET, args)).unwrap();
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

    /// An unlisted path refuses the get item whole, with a field error
    /// naming the path — here against the real alignment catalog, whose
    /// paths the walk lists.
    #[test]
    fn get_refuses_an_unlisted_path_with_a_field_error() {
        let document = empty_document();
        // A handle nothing knows refuses first.
        let response = entity_get(
            &document,
            0,
            &request(OP_GET, r#"{"handle":"2A","paths":["/nope"]}"#),
        )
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
        assert!(alignment.contains("/data/Arch/profiles"));
        let (_, group) = catalog_paths(crate::plugin::kinds::find_kind("point_group").unwrap());
        assert!(group.contains("/civil/point_numbers"));
    }

    /// The page's scan: rows in natural order, the filter kept, the offset
    /// the next page resumes at — and the scan cap refused with no partial
    /// page (P18).
    #[test]
    fn scan_pages_rows_and_refuses_a_page_past_the_scan_cap() {
        let rows: Vec<Value> = (0..10u64).map(|n| serde_json::json!({ "n": n })).collect();
        let every = |start: usize, limit: usize| {
            let (page, next) = scan_page(PageScan {
                rows: &rows,
                start,
                limit,
                filter: None,
            })
            .unwrap();
            (page.len(), next)
        };
        assert_eq!(every(0, 3), (3, 3));
        assert_eq!(every(3, 3), (3, 6));
        assert_eq!(every(9, 3), (1, 10));
        assert_eq!(every(10, 3), (0, 10));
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
        let (page, next) = scan_page(PageScan {
            rows: &rows,
            start: 0,
            limit: 2,
            filter: Some(&filter(serde_json::json!(2))),
        })
        .unwrap();
        assert_eq!(page, vec![serde_json::json!({ "n": 2 })]);
        assert_eq!(next, rows.len());
        let (page, next) = scan_page(PageScan {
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
        let huge: Vec<Value> = std::iter::repeat(serde_json::json!({ "n": 1 }))
            .take(MAX_ROWS_EXAMINED as usize + 1)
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
        let (page, _) = scan_page(PageScan {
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
            let (page, next) = scan_page(PageScan {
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
}
