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
//!   page read and a kind listing only: a single-value read (`get`) decodes
//!   the object's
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
//! Stage S03c joins two reads. `entity.aggregate@1` answers count — plus
//! minimum, maximum and sum when the item names a numeric field — over one
//! child-row collection the kind's catalog lists; the whole collection is
//! examined within the scan cap, and a collection over the cap is refused
//! with a reason and no partial numbers. `entity.dependents@1` answers the
//! objects that depend on one object, at most 64 entries with the true
//! total and a truncation flag; the lookup itself lives in
//! `plugin::dependents`, structured for the delete stage (S05) to reuse.
//! Both follow the rules above: the registry rules run first, argument
//! keys the op does not take are refused per item, the drawing's revision
//! is reported and an expected one is a `Conflict`, and answers hold
//! primitives only under the 64 KiB cap.
//!
//! Stage S03d adds the kind listing. `entity.list@1` answers the objects
//! of one kind — each with its handle and kind — in the document's natural
//! order, one bounded page at a time, with the true total of the kind and
//! a flag that says whether rows remain past the page. There is no offset
//! argument: the next page comes from the answer's cursor alone, in the
//! form `entity.page@1` serves, bound to the kind and the drawing
//! revision. The point-group kind's list carries the drawing's automatic
//! `_All Points` group with the named groups: a list serves every object
//! the kind registry recognizes, the same recognition `entity.resolve@1`
//! and `entity.get@1` answer by. The scan that collects a kind's objects
//! counts every entity or object it visits against the scan cap, and a
//! drawing too full to scan whole refuses the item with no partial list.
//!
//! The cursor's checksum is not a secret: a plugin can construct a cursor
//! this host accepts, and with it can at most start the same page at
//! another position, within the same limits.
//!
//! Stage S03d also brings the read budget. Every object-data read here —
//! `get`, `page`, `list`, `aggregate` and `dependents` — names the grant
//! the caller holds (`grant_id`, acquired with `entity.read_grant@1`,
//! served in [`crate::plugin::grants`]) and spends the rows it examined
//! and the answer bytes it sent against it: an item the grant cannot cover
//! is refused with `ReadBudgetExhausted`, nothing partial answered, and an
//! item that names no grant of its own is refused with `NoReadGrant`
//! before any document data is touched. The checks run after the frame
//! and registry rules and before the object lookup, so a refused item
//! reads nothing. `resolve` names no grant: the plan's schema gives it
//! none.
//!
//! Reads need no plugin identity beyond the grant's owner in this version
//! and nothing here writes.

use document::Handle;
use ocs_plugin_api::ops::{
    self, OpFieldError, OpItemOutcome, OpItemResult, OpRequest, OpResponse, MAX_GET_PATHS,
    MAX_OP_FIELD_ERRORS, MAX_OP_JSON_BYTES, MAX_RESOLVE_HANDLES, MAX_SUMMARY_ENTRIES,
    PAGE_DEFAULT_LIMIT, PAGE_MAX_LIMIT,
};
use serde_json::Value;

use super::cursors::{decode_tagged, encode_tagged, fnv1a64, TOKEN_PREFIX};
use super::grants::ReadBudget;

/// Serves a well-formed `entity.resolve@1` request.
pub(crate) fn entity_resolve(
    document: &document::Document,
    revision: u64,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    serve(document, revision, request, resolve_item)
}

/// Serves a well-formed `entity.get@1` request. Every item names the
/// caller's read grant and spends the rows it examines and the answer
/// bytes it sends against it.
pub(crate) fn entity_get(
    document: &document::Document,
    revision: u64,
    budget: &mut ReadBudget<'_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    serve_budgeted(document, revision, budget, request, get_item)
}

/// Serves a well-formed `entity.page@1` request, under the caller's read
/// grant.
pub(crate) fn entity_page(
    document: &document::Document,
    revision: u64,
    budget: &mut ReadBudget<'_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    serve_budgeted(document, revision, budget, request, page_item)
}

/// Serves a well-formed `entity.aggregate@1` request, under the caller's
/// read grant.
pub(crate) fn entity_aggregate(
    document: &document::Document,
    revision: u64,
    budget: &mut ReadBudget<'_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    serve_budgeted(document, revision, budget, request, aggregate_item)
}

/// Serves a well-formed `entity.dependents@1` request, under the caller's
/// read grant.
pub(crate) fn entity_dependents(
    document: &document::Document,
    revision: u64,
    budget: &mut ReadBudget<'_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    serve_budgeted(document, revision, budget, request, dependents_item)
}

/// Serves a well-formed `entity.list@1` request, under the caller's read
/// grant.
pub(crate) fn entity_list(
    document: &document::Document,
    revision: u64,
    budget: &mut ReadBudget<'_>,
    request: &OpRequest,
) -> Result<OpResponse, String> {
    serve_budgeted(document, revision, budget, request, list_item)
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

/// [`serve`] for the object-data reads: the closure also carries the
/// caller's read budget, which each item checks before it runs and
/// charges after it answered.
pub(super) fn serve_budgeted(
    document: &document::Document,
    revision: u64,
    budget: &mut ReadBudget<'_>,
    request: &OpRequest,
    item: impl Fn(&document::Document, u64, &mut ReadBudget<'_>, &str) -> OpItemOutcome,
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
            outcome: item(document, revision, budget, &item_args.args_json),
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
pub(super) fn refused(code: &str, message: &str, field_errors: Vec<OpFieldError>) -> OpItemOutcome {
    OpItemOutcome::Rejected {
        code: ops::clip_text(code),
        message: ops::clip_text(message),
        field_errors,
    }
}

/// One field error naming `path`.
pub(super) fn field_error(path: &str, code: &str, message: &str) -> OpFieldError {
    OpFieldError {
        path: ops::clip_text(path),
        code: ops::clip_text(code),
        message: ops::clip_text(message),
    }
}

/// The item's arguments as a JSON object; anything else is refused as a
/// malformed request.
pub(super) fn parsed_args(args_json: &str) -> Result<serde_json::Map<String, Value>, OpItemOutcome> {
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
pub(crate) fn unknown_key_errors(map: &serde_json::Map<String, Value>, allowed: &[&str]) -> Vec<OpFieldError> {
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
/// Shared with the write ops.
pub(crate) fn parse_handle(text: &str) -> Option<Handle> {
    let text = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .unwrap_or(text);
    u64::from_str_radix(text, 16).ok().map(Handle::new)
}

/// The registered kind of the entity or object `handle` names, by the DXF
/// name of its arch record (`None` for a handle that names no registered
/// kind — another entity type, or nothing). Shared with the write ops.
pub(crate) fn kind_of_handle(
    document: &document::Document,
    handle: Handle,
) -> Option<&'static crate::plugin::kinds::CivilKind> {
    let dxf_name = match document.get_entity(handle) {
        Some(document::EntityType::Extended(entity)) => match &entity.data {
            document::entities::ExtendedEntityData::Civil(data) => data.dxf_name.as_str(),
            _ => return None,
        },
        _ => match document.objects.get(&handle) {
            Some(document::objects::ObjectType::Civil(object)) => object.dxf_name.as_str(),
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

/// [`applied`], with the caller's read budget: an answer within the byte
/// cap is charged — the rows the read examined and the answer bytes it
/// sends — and refused whole when the grant cannot cover it, nothing
/// partial answered (P18). A refused answer spends nothing.
pub(super) fn applied_charged(
    budget: &mut ReadBudget<'_>,
    grant_id: &str,
    rows_examined: u64,
    summary: Value,
) -> OpItemOutcome {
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
    match budget.charge(grant_id, rows_examined, text.len() as u64) {
        Ok(()) => OpItemOutcome::Applied { summary_json: text },
        Err(outcome) => outcome,
    }
}

/// The grant check every object-data read item runs before it touches
/// document data: the item names the caller's grant, the host holds it for
/// this caller on this document. `Err` refuses the item, nothing read.
pub(super) fn named_grant(
    budget: &mut ReadBudget<'_>,
    map: &serde_json::Map<String, Value>,
) -> Result<String, OpItemOutcome> {
    budget.check(map.get("grant_id"))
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
/// whole, with a field error naming each unlisted path. The item names its
/// caller's read grant and is charged one row (the object it decodes) and
/// its answer bytes.
fn get_item(
    document: &document::Document,
    revision: u64,
    budget: &mut ReadBudget<'_>,
    args_json: &str,
) -> OpItemOutcome {
    let Ok(map) = parsed_args(args_json) else {
        return get_shape_refusal("the item's arguments are not a JSON object");
    };
    let unknown = unknown_key_errors(&map, &["handle", "paths", "expected_rev", "grant_id"]);
    if !unknown.is_empty() {
        return refused(
            "InvalidRequest",
            "get takes no argument keys but \"handle\", \"paths\", \"expected_rev\" and \
             \"grant_id\"",
            unknown,
        );
    }
    let grant_id = match named_grant(budget, &map) {
        Ok(grant_id) => grant_id,
        Err(outcome) => return outcome,
    };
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
    // One item decodes one object's parameters: one row examined.
    applied_charged(budget, &grant_id, 1, serde_json::json!({ "rev": revision, "values": values }))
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
pub(super) fn expected_revision(map: &serde_json::Map<String, Value>, revision: u64) -> Option<OpItemOutcome> {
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
pub(crate) struct PageFilter {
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
    pub(crate) fn parse(value: Option<&Value>) -> Result<Option<PageFilter>, OpItemOutcome> {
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
    pub(crate) fn keeps(&self, row: &Value) -> bool {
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
/// and a refusal names the cap and returns no partial page (P18). `Ok`
/// carries the page, the offset the next page resumes at and the rows the
/// walk examined (what the read grant is charged).
fn scan_page(scan: PageScan) -> Result<(Vec<Value>, usize, u64), OpItemOutcome> {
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
    Ok((rows, next, examined))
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
/// when rows remain. The item names its caller's read grant and is charged
/// the rows the page examined and its answer bytes.
fn page_item(
    document: &document::Document,
    revision: u64,
    budget: &mut ReadBudget<'_>,
    args_json: &str,
) -> OpItemOutcome {
    let Ok(map) = parsed_args(args_json) else {
        return page_shape_refusal("the item's arguments are not a JSON object");
    };
    let unknown = unknown_key_errors(
        &map,
        &["handle", "collection", "range", "where", "expected_rev", "grant_id"],
    );
    if !unknown.is_empty() {
        return refused(
            "InvalidRequest",
            "page takes no argument keys but \"handle\", \"collection\", \"range\", \"where\", \
             \"expected_rev\" and \"grant_id\"",
            unknown,
        );
    }
    let grant_id = match named_grant(budget, &map) {
        Ok(grant_id) => grant_id,
        Err(outcome) => return outcome,
    };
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
    let limit = match page_limit(range) {
        Ok(limit) => limit,
        Err(outcome) => return outcome,
    };
    let filter = match PageFilter::parse(map.get("where")) {
        Ok(filter) => filter,
        Err(outcome) => return outcome,
    };
    let canonical_filter = filter.as_ref().map(|filter| filter.canonical.clone());
    let start = match page_start(range, handle, collection, revision, &canonical_filter) {
        Ok(start) => start,
        Err(outcome) => return outcome,
    };
    let rows_by_collection = row_collection(document, kind, handle, collection);
    let rows_in_collection: &[Value] = match &rows_by_collection {
        Some(rows) => rows.as_slice(),
        None => &[],
    };
    let (page, next, examined) = match scan_page(PageScan {
        rows: rows_in_collection,
        start,
        limit,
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
    applied_charged(
        budget,
        &grant_id,
        examined,
        serde_json::json!({
            "rev": revision,
            "rows": page,
            "cursor": cursor,
        }),
    )
}

/// The row a page starts at: 0, or where its cursor says.
fn page_start(
    range: &serde_json::Map<String, Value>,
    handle: Handle,
    collection: &str,
    revision: u64,
    canonical_filter: &Option<String>,
) -> Result<usize, OpItemOutcome> {
    let cursor = match range.get("cursor") {
        None | Some(Value::Null) => return Ok(0),
        Some(cursor) => cursor,
    };
    let Some(cursor) = cursor.as_str() else {
        return Err(page_shape_refusal("a range's \"cursor\" is the text the last page served"));
    };
    let Ok(cursor) = decode_cursor(cursor) else {
        return Err(refused(
            "Conflict",
            "the cursor's checksum does not match; the text is altered or no cursor",
            Vec::new(),
        ));
    };
    resume_from(&cursor, handle, collection, revision, canonical_filter)
}

/// The rows a page's `range` asks for.
fn page_limit(range: &serde_json::Map<String, Value>) -> Result<usize, OpItemOutcome> {
    let limit = match range.get("limit") {
        None | Some(Value::Null) => return Ok(PAGE_DEFAULT_LIMIT as usize),
        Some(limit) => limit,
    };
    let Some(limit) = limit.as_u64() else {
        return Err(page_shape_refusal("a range's \"limit\" is an unsigned row count"));
    };
    if limit == 0 || limit > u64::from(PAGE_MAX_LIMIT) {
        return Err(refused(
            "InvalidRequest",
            &format!("a page serves 1 to {PAGE_MAX_LIMIT} rows, not {limit}"),
            vec![field_error(
                "/range/limit",
                "LimitOutOfRange",
                &format!("the limit is 1 to {PAGE_MAX_LIMIT}"),
            )],
        ));
    }
    Ok(limit as usize)
}

/// The rows of one child-row collection of one object: the `/civil` part's
/// collections decode through the civil values, the record part's through
/// the record walk; a collection the object does not carry answers none.
/// Shared with the recipe executor's selector resolution, so a recipe's rows
/// are the rows the reads serve (S04).
pub(crate) fn row_collection(
    document: &document::Document,
    kind: &crate::plugin::kinds::CivilKind,
    handle: Handle,
    collection: &str,
) -> Option<Vec<Value>> {
    if collection.starts_with("/civil/") {
        let one_collection = vec![collection.to_owned()];
        Some(
            crate::app::civil_values(document, handle, kind.id, &one_collection)
                .into_iter()
                .next()
                .unwrap_or(Value::Null)
                .as_array()
                .cloned()
                .unwrap_or_default(),
        )
    } else {
        record_properties(document, kind, handle)
            .and_then(|record| record.pointer(collection).and_then(Value::as_array).cloned())
    }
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

// The cursor text itself travels on the shared codec of
// [`super::cursors`]: page cursors and dependents tokens share one shape
// (JSON fields, hexadecimal, checksum prefix), one prefix per kind. The
// checksum is not a secret — a plugin can construct a cursor this host
// accepts, and with it can at most start the same page at another
// position, within the same limits (the revision binding and the scan and
// byte caps still hold). Altered text refuses on the checksum.

use super::cursors::{decode_cursor, encode_cursor};

// ------------------------------------------------------------- aggregate

/// The verdict on one `aggregate` item: count — plus minimum, maximum and
/// sum when the item names a numeric field of the rows — over one
/// child-row collection the kind's catalog lists, with the drawing's
/// revision. The whole collection is examined within the scan cap; a
/// collection over the cap refuses the item with a reason and no partial
/// numbers (P18). A row the filter keeps but that carries no number at the
/// field is counted and contributes nothing to the numbers. The item names
/// its caller's read grant and is charged every row of the collection and
/// its answer bytes.
fn aggregate_item(
    document: &document::Document,
    revision: u64,
    budget: &mut ReadBudget<'_>,
    args_json: &str,
) -> OpItemOutcome {
    let Ok(map) = parsed_args(args_json) else {
        return refused(
            "InvalidRequest",
            "the item's arguments are not a JSON object",
            Vec::new(),
        );
    };
    let unknown = unknown_key_errors(
        &map,
        &["handle", "collection", "field", "where", "expected_rev", "grant_id"],
    );
    if !unknown.is_empty() {
        return refused(
            "InvalidRequest",
            "aggregate takes no argument keys but \"handle\", \"collection\", \"field\", \
             \"where\", \"expected_rev\" and \"grant_id\"",
            unknown,
        );
    }
    let grant_id = match named_grant(budget, &map) {
        Ok(grant_id) => grant_id,
        Err(outcome) => return outcome,
    };
    let Some(handle_text) = map.get("handle").and_then(Value::as_str) else {
        return aggregate_shape_refusal("aggregate takes \"handle\" as hexadecimal handle text");
    };
    let Some(handle) = parse_handle(handle_text) else {
        return refused(
            "InvalidRequest",
            "aggregate takes \"handle\" as hexadecimal handle text",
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
    let collection = match listed_collection(kind, map.get("collection")) {
        Ok(collection) => collection,
        Err(outcome) => return outcome,
    };
    let Some(field) = map.get("field").and_then(Value::as_str) else {
        return aggregate_shape_refusal(
            "aggregate takes \"field\" as a JSON pointer to a numeric field of the rows, \
             or \"count\"",
        );
    };
    if field != "count" && (!field.starts_with('/') || field.ends_with('/')) {
        return refused(
            "InvalidRequest",
            "\"field\" is a JSON pointer to a numeric field of the rows, or \"count\"",
            vec![field_error(
                "/field",
                "InvalidField",
                "name a numeric field of the rows as a JSON pointer, or \"count\"",
            )],
        );
    }
    let filter = match PageFilter::parse(map.get("where")) {
        Ok(filter) => filter,
        Err(outcome) => return outcome,
    };
    let civil_row;
    let record_row;
    let rows: &[Value] = if collection.starts_with("/civil/") {
        let one_collection = vec![collection];
        civil_row = crate::app::civil_values(document, handle, kind.id, &one_collection)
            .into_iter()
            .next()
            .unwrap_or(Value::Null);
        civil_row.as_array().map(Vec::as_slice).unwrap_or(&[])
    } else {
        record_row = record_properties(document, kind, handle).unwrap_or(Value::Null);
        record_row
            .pointer(&collection)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    };
    let (count, numbers) = match aggregate_rows(rows, field, filter.as_ref()) {
        Ok(aggregate) => aggregate,
        Err(rows) => return aggregate_cap_refusal(rows),
    };
    let mut summary = serde_json::json!({ "rev": revision, "count": count });
    if field != "count" {
        let (min, max, sum) = numbers
            .map(|(min, max, sum)| (json_number(min), json_number(max), json_number(sum)))
            .unwrap_or((Value::Null, Value::Null, Value::Null));
        summary["min"] = min;
        summary["max"] = max;
        summary["sum"] = sum;
    }
    // An aggregate examines every row of the collection.
    applied_charged(budget, &grant_id, rows.len() as u64, summary)
}

fn aggregate_shape_refusal(message: &str) -> OpItemOutcome {
    refused("InvalidRequest", message, Vec::new())
}

/// The refusal for an aggregate whose collection holds more rows than the
/// scan cap: the whole collection must be examined for true numbers, so
/// no partial numbers are answered (P18).
fn aggregate_cap_refusal(rows: usize) -> OpItemOutcome {
    refused(
        "ScanCapExceeded",
        &format!(
            "aggregating this collection would examine more than the {} rows one read may \
             examine (it holds about {rows} rows); no partial numbers are answered",
            ops::MAX_ROWS_EXAMINED
        ),
        Vec::new(),
    )
}

/// The refusal for a dependents scan that passed the row cap: the lookup
/// scans every entity for a true total, so there is no partial list (P18).
fn dependents_cap_refusal(examined: usize) -> OpItemOutcome {
    refused(
        "ScanCapExceeded",
        &format!(
            "finding the dependents would examine more than the {} rows one read may examine \
             (about {examined} rows were in reach); the drawing holds too many entities",
            ops::MAX_ROWS_EXAMINED
        ),
        Vec::new(),
    )
}

/// A finite number as the answers carry it (a JSON number; a sum that
/// overflowed carries as `null`, the same answer as "no value").
fn json_number(value: f64) -> Value {
    serde_json::Value::from(value)
}

/// The numbers one aggregate item answers for a numeric field: minimum,
/// maximum and sum.
type Numbers = (f64, f64, f64);

/// The numbers one aggregate item answers over `rows`: the count of rows
/// the filter keeps, and — when `field` names a numeric field — the
/// minimum, maximum and sum of the numbers at that field (`None` when no
/// kept row carries one). The sum is a plain double-by-double addition in
/// row order; a value that is not finite makes the result `null` — the
/// same answer as "no value", since a JSON answer carries no non-finite
/// number. `Err(rows)` refuses the item when the whole
/// collection is more rows than the scan cap examines: an aggregate always
/// examines every row, so there are no partial numbers (P18). Pure.
fn aggregate_rows(
    rows: &[Value],
    field: &str,
    filter: Option<&PageFilter>,
) -> Result<(u64, Option<Numbers>), usize> {
    let cap = u64::from(ops::MAX_ROWS_EXAMINED);
    let total = u64::try_from(rows.len()).unwrap_or(u64::MAX);
    if total > cap {
        return Err(rows.len());
    }
    let mut count: u64 = 0;
    let mut numbers: Option<Numbers> = None;
    for row in rows {
        if !filter.is_none_or(|filter| filter.keeps(row)) {
            continue;
        }
        count += 1;
        if field == "count" {
            continue;
        }
        let Some(value) = row.pointer(field).and_then(Value::as_f64) else {
            continue;
        };
        numbers = Some(match numbers {
            None => (value, value, value),
            Some((min, max, sum)) => (min.min(value), max.max(value), sum + value),
        });
    }
    Ok((count, numbers))
}

/// The child-row collection path an aggregate item names, checked against
/// the kind's catalog the way `page` checks it: a collection the catalog
/// lists as a sequence, `Err` with the per-item refusal otherwise (no
/// collection at all, a field named as a collection, an unlisted path).
fn listed_collection(
    kind: &crate::plugin::kinds::CivilKind,
    value: Option<&Value>,
) -> Result<String, OpItemOutcome> {
    let Some(collection) = value.and_then(Value::as_str) else {
        return Err(aggregate_shape_refusal(
            "aggregate takes \"collection\" as the path of a child-row collection",
        ));
    };
    let (concrete, collections) = catalog_paths(kind);
    if collections.is_empty() {
        return Err(refused(
            "NoCollection",
            &format!(
                "kind {:?} lists no child-row collection in this version",
                kind.id
            ),
            Vec::new(),
        ));
    }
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
        return Err(refused(
            if concrete.contains(collection) {
                "NotACollection"
            } else {
                "UnknownPath"
            },
            &message,
            vec![field_error("/collection", "UnknownCollection", &message)],
        ));
    }
    Ok(collection.to_owned())
}

// ------------------------------------------------------------ dependents

/// The verdict on one `dependents` item: the objects that depend on the
/// named one — at most [`MAX_SUMMARY_ENTRIES`] of them, each with its kind
/// and handle — with the true total, the truncation flag and the drawing's
/// revision (the revision a later delete binds its confirmation to), and a
/// dependents token that closes the result: a cursor of the token prefix,
/// binding the caller, the document generation, the root, a fingerprint of
/// the full closure and the revision. The host keeps no state for it: at
/// use — an item that carries its `dependents_token` — the closure is
/// recomputed and the fingerprint and revision are compared; any mismatch,
/// and altered or foreign text, is a `Conflict`. The lookup itself lives
/// in [`crate::plugin::dependents`], for the delete stage to reuse; in
/// this version it knows the profiles and the offset alignments of an
/// alignment, and no dependency of the other kinds. The item names its
/// caller's read grant and is charged the entities the lookup visited and
/// its answer bytes.
fn dependents_item(
    document: &document::Document,
    revision: u64,
    budget: &mut ReadBudget<'_>,
    args_json: &str,
) -> OpItemOutcome {
    let Ok(map) = parsed_args(args_json) else {
        return refused(
            "InvalidRequest",
            "the item's arguments are not a JSON object",
            Vec::new(),
        );
    };
    let unknown = unknown_key_errors(
        &map,
        &["handle", "expected_rev", "grant_id", "dependents_token"],
    );
    if !unknown.is_empty() {
        return refused(
            "InvalidRequest",
            "dependents takes no argument keys but \"handle\", \"expected_rev\", \
             \"grant_id\" and \"dependents_token\"",
            unknown,
        );
    }
    let grant_id = match named_grant(budget, &map) {
        Ok(grant_id) => grant_id,
        Err(outcome) => return outcome,
    };
    let Some(handle_text) = map.get("handle").and_then(Value::as_str) else {
        return refused(
            "InvalidRequest",
            "dependents takes \"handle\" as hexadecimal handle text",
            Vec::new(),
        );
    };
    let Some(handle) = parse_handle(handle_text) else {
        return refused(
            "InvalidRequest",
            "dependents takes \"handle\" as hexadecimal handle text",
            vec![field_error(
                "/handle",
                "InvalidHandle",
                "the handle is not hexadecimal text",
            )],
        );
    };
    if kind_of_handle(document, handle).is_none() {
        return refused(
            "UnknownHandle",
            "the handle names no entity or object of a registered kind",
            Vec::new(),
        );
    }
    if let Some(outcome) = expected_revision(&map, revision) {
        return outcome;
    }
    // A carried token is revalidated against this request before anything
    // is scanned: same kind of text, same caller, same document, same
    // root, same revision — the closure fingerprint is compared after the
    // scan below. Any mismatch is a Conflict.
    let carried = match map.get("dependents_token") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.as_str()),
        Some(_) => {
            return refused(
                "Conflict",
                "\"dependents_token\" is the text the last answer carried",
                vec![field_error(
                    "/dependents_token",
                    "InvalidToken",
                    "the token is text",
                )],
            )
        }
    };
    let decoded = carried.map(|text| decode_tagged(TOKEN_PREFIX, text));
    match &decoded {
        Some(Err(())) => {
            return refused(
                "Conflict",
                "the token's checksum does not match; the text is altered or no token",
                Vec::new(),
            )
        }
        Some(Ok(token)) => {
            if let Err(outcome) = check_dependents_token(token, budget, handle, revision) {
                return outcome;
            }
        }
        None => {}
    }
    let found = match crate::plugin::dependents::dependents_of(
        document,
        handle,
        u64::from(ops::MAX_ROWS_EXAMINED),
    ) {
        Ok(found) => found,
        Err(examined) => return dependents_cap_refusal(examined),
    };
    if let Some(Ok(token)) = &decoded {
        if token["c"].as_u64() != Some(closure_fingerprint(&found)) {
            return refused(
                "Conflict",
                &format!(
                    "the dependents of the object changed since the token was made; \
                     the drawing is at revision {revision}"
                ),
                Vec::new(),
            );
        }
    }
    let (entries, total, truncated) = bounded_list(&found);
    // The lookup visits every entity of the drawing once; that is what the
    // read grant is charged.
    let examined = document.entities().count() as u64;
    let answer_token = encode_dependents_token(
        budget.caller(),
        budget.document_generation(),
        handle,
        revision,
        &found,
    );
    applied_charged(
        budget,
        &grant_id,
        examined,
        serde_json::json!({
            "document_rev": revision,
            "dependents": entries,
            "total_dependents": total,
            "truncated": truncated,
            "dependents_token": answer_token,
        }),
    )
}

/// Whether a dependents token was made for this caller, document, object and
/// revision.
fn check_dependents_token(
    token: &Value,
    budget: &ReadBudget<'_>,
    handle: Handle,
    revision: u64,
) -> Result<(), OpItemOutcome> {
    let conflict = |message: &str| Err(refused("Conflict", message, Vec::new()));
    if token["g"].as_u64() != Some(budget.document_generation()) {
        return conflict("the token was made for the document the tab held before this one");
    }
    if token["p"].as_str() != Some(budget.caller()) {
        return conflict("the token was made for another caller");
    }
    if token["h"].as_u64() != Some(handle.value()) {
        return conflict("the token was made for another object");
    }
    if token["r"].as_u64() != Some(revision) {
        return conflict(&format!(
            "the token is bound to revision {}; the drawing is at revision {revision}",
            token["r"].as_u64().unwrap_or(0)
        ));
    }
    Ok(())
}

/// The token an answer carries: the cursor codec of the token prefix,
/// binding the caller, the document generation, the root handle, a
/// fingerprint of the full closure (not only the entries the capped list
/// shows) and the revision. The host keeps no state for it — at use the
/// closure is recomputed and compared.
fn encode_dependents_token(
    caller: &str,
    generation: u64,
    root: Handle,
    revision: u64,
    closure: &[crate::plugin::dependents::Dependent],
) -> String {
    encode_tagged(
        TOKEN_PREFIX,
        &serde_json::json!({
            "p": caller,
            "g": generation,
            "h": root.value(),
            "r": revision,
            "c": closure_fingerprint(closure),
        }),
    )
}

/// The fingerprint of a dependency closure: FNV-1a over the entries in
/// scan order, each as its kind id and handle value. A change to the
/// closure — a dependent added, removed or reordered — changes the
/// fingerprint, which is what a carried token is refused on.
fn closure_fingerprint(closure: &[crate::plugin::dependents::Dependent]) -> u64 {
    let mut input = Vec::new();
    for dependent in closure {
        input.extend_from_slice(dependent.kind.as_bytes());
        input.push(0);
        input.extend_from_slice(&dependent.handle.value().to_le_bytes());
    }
    fnv1a64(&input)
}

/// A summary list bounded to [`MAX_SUMMARY_ENTRIES`]: the entries as the
/// answer carries them — each a `ref` (hexadecimal handle text) with its
/// `kind` — with the true total and whether the list had to omit. A capped
/// list always reports what it left out.
fn bounded_list(found: &[crate::plugin::dependents::Dependent]) -> (Vec<Value>, usize, bool) {
    let total = found.len();
    let entries: Vec<Value> = found
        .iter()
        .take(MAX_SUMMARY_ENTRIES)
        .map(|dependent| {
            serde_json::json!({
                "ref": format!("{:X}", dependent.handle.value()),
                "kind": dependent.kind,
            })
        })
        .collect();
    let truncated = total > entries.len();
    (entries, total, truncated)
}

// ----------------------------------------------------------------- list

/// The verdict on one `list` item: the objects of the named kind, in the
/// document's natural order — at most the range's limit of them, each with
/// its handle and kind — with the true total of the kind, a flag that says
/// whether rows remain past the page, and the drawing's revision. There is
/// no offset argument: the next page comes from the answer's cursor alone,
/// in the form `entity.page@1` serves, bound to the kind and the revision.
/// The item names its caller's read grant and is charged every entity or
/// object the kind scan visited and its answer bytes.
fn list_item(
    document: &document::Document,
    revision: u64,
    budget: &mut ReadBudget<'_>,
    args_json: &str,
) -> OpItemOutcome {
    let Ok(map) = parsed_args(args_json) else {
        return list_shape_refusal("the item's arguments are not a JSON object");
    };
    let unknown = unknown_key_errors(&map, &["kind", "range", "expected_rev", "grant_id"]);
    if !unknown.is_empty() {
        return refused(
            "InvalidRequest",
            "list takes no argument keys but \"kind\", \"range\", \"expected_rev\" and \
             \"grant_id\"",
            unknown,
        );
    }
    let grant_id = match named_grant(budget, &map) {
        Ok(grant_id) => grant_id,
        Err(outcome) => return outcome,
    };
    let Some(kind_id) = map.get("kind").and_then(Value::as_str) else {
        return list_shape_refusal("list takes \"kind\" as the id of a registered kind");
    };
    let Some(kind) = crate::plugin::kinds::find_kind(kind_id) else {
        return refused(
            "UnknownKind",
            &format!("no registered kind carries the id {kind_id:?}"),
            Vec::new(),
        );
    };
    if let Some(outcome) = expected_revision(&map, revision) {
        return outcome;
    }
    let range = match map.get("range") {
        None | Some(Value::Null) => None,
        Some(range) => {
            let Some(range) = range.as_object() else {
                return list_shape_refusal(
                    "list takes \"range\" as an object with a cursor and a limit",
                );
            };
            if range.len() > 2 || range.keys().any(|key| key != "cursor" && key != "limit") {
                return list_shape_refusal("a range takes no keys but \"cursor\" and \"limit\"");
            }
            Some(range)
        }
    };
    let limit = match range.and_then(|range| range.get("limit")) {
        None | Some(Value::Null) => u64::from(PAGE_DEFAULT_LIMIT),
        Some(limit) => {
            let Some(limit) = limit.as_u64() else {
                return list_shape_refusal("a range's \"limit\" is an unsigned row count");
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
    let start: usize = match range.and_then(|range| range.get("cursor")) {
        None | Some(Value::Null) => 0usize,
        Some(cursor) => {
            let Some(cursor) = cursor.as_str() else {
                return list_shape_refusal("a range's \"cursor\" is the text the last page served");
            };
            let Ok(cursor) = decode_cursor(cursor) else {
                return refused(
                    "Conflict",
                    "the cursor's checksum does not match; the text is altered or no cursor",
                    Vec::new(),
                );
            };
            match list_resume_from(&cursor, kind.id, revision) {
                Ok(start) => start,
                Err(outcome) => return outcome,
            }
        }
    };
    let (found, _) = match scan_kind(document, kind, u64::from(ops::MAX_ROWS_EXAMINED)) {
        Ok(found) => found,
        Err(examined) => return list_cap_refusal(examined),
    };
    let total = found.len();
    let start = start.min(total);
    let end = (start + limit as usize).min(total);
    let objects: Vec<Value> = found[start..end]
        .iter()
        .map(|handle| {
            serde_json::json!({
                "ref": format!("{handle:X}"),
                "kind": kind.id,
            })
        })
        .collect();
    let truncated = end < total;
    let cursor = truncated.then(|| {
        encode_cursor(&serde_json::json!({
            "k": kind.id,
            "r": revision,
            "o": end,
        }))
    });
    // The page is charged the rows it serves, not the rows the walk that
    // counts the list visited. The walk finds the true total of the kind: it
    // is one pass over the drawing's entities or objects, bounded by the
    // scan cap above, and costs the same whether the page serves one row or
    // two hundred. Charging it made every page of a list cost the size of the
    // drawing, so a grant was spent after some tens of pages in a drawing of
    // a few thousand objects, and a table served again after each change of
    // the drawing ran dry within minutes.
    applied_charged(
        budget,
        &grant_id,
        objects.len() as u64,
        serde_json::json!({
            "rev": revision,
            "objects": objects,
            "total": total,
            "truncated": truncated,
            "cursor": cursor,
        }),
    )
}

fn list_shape_refusal(message: &str) -> OpItemOutcome {
    refused("InvalidRequest", message, Vec::new())
}

/// The offset a resumed list page starts at, after the cursor has matched
/// the request: the same kind and a snapshot at the drawing's current
/// revision. Any mismatch is a `Conflict` — a cursor never silently
/// continues on another snapshot or another kind's list.
fn list_resume_from(cursor: &Value, kind_id: &str, revision: u64) -> Result<usize, OpItemOutcome> {
    if cursor["r"].as_u64() != Some(revision) {
        return Err(refused(
            "Conflict",
            &format!(
                "the cursor is bound to revision {}; the drawing is at revision {revision}",
                cursor["r"].as_u64().unwrap_or(0)
            ),
            Vec::new(),
        ));
    }
    if cursor["k"].as_str() != Some(kind_id) {
        return Err(refused(
            "Conflict",
            "the cursor was made for another kind's list",
            Vec::new(),
        ));
    }
    Ok(cursor["o"].as_u64().unwrap_or(0) as usize)
}

/// Every handle of one kind, in the document's natural order — the
/// entities in their order, the objects in their map's order, the order
/// the host's own scans answer — with the rows the walk examined, which
/// bound the work of one list. The walk counts every entity or object it
/// visits against `cap` and stops with `Err(rows)` and no partial list past
/// it (P18). Pure read.
fn scan_kind(
    document: &document::Document,
    kind: &crate::plugin::kinds::CivilKind,
    cap: u64,
) -> Result<(Vec<Handle>, u64), usize> {
    let mut found: Vec<Handle> = Vec::new();
    let mut examined = 0usize;
    match kind.collection {
        "entities" => {
            for entity in document.entities() {
                examined += 1;
                if u64::try_from(examined).unwrap_or(u64::MAX) > cap {
                    return Err(examined);
                }
                let document::EntityType::Extended(extended) = entity else {
                    continue;
                };
                let document::entities::ExtendedEntityData::Civil(data) = &extended.data else {
                    continue;
                };
                if data.dxf_name == kind.dxf_name {
                    found.push(extended.common.handle);
                }
            }
        }
        "objects" => {
            for object in document.objects.values() {
                examined += 1;
                if u64::try_from(examined).unwrap_or(u64::MAX) > cap {
                    return Err(examined);
                }
                let document::objects::ObjectType::Civil(record) = object else {
                    continue;
                };
                if record.dxf_name == kind.dxf_name {
                    found.push(record.handle);
                }
            }
        }
        _ => {}
    }
    let examined = u64::try_from(examined).unwrap_or(u64::MAX);
    Ok((found, examined))
}

/// The refusal for a kind scan that passed the row cap: the scan visits
/// every entity or object of the drawing for the true total, so there is
/// no partial list (P18).
fn list_cap_refusal(examined: usize) -> OpItemOutcome {
    refused(
        "ScanCapExceeded",
        &format!(
            "listing this kind would examine more than the {} rows one read may examine \
             (about {examined} rows were in reach); the drawing holds too many objects",
            ops::MAX_ROWS_EXAMINED
        ),
        Vec::new(),
    )
}

/// Test helpers shared by the reads' and the dependents lookup's tests
/// (this crate's tests only — never part of the production build): a
/// drawing the civil writers accept, and the alignment and profile
/// records the host's own tests create, the way the host's civil commands
/// create them.
#[cfg(test)]
pub(crate) mod test_support {
    use document::Handle;

    /// A drawing the civil writers accept: the standard linetypes a
    /// profile's style tree needs, then the civil records.
    pub(crate) fn drawing() -> document::Document {
        let mut document = document::Document::default();
        crate::io::linetypes::populate_document(&mut document);
        document
    }

    /// An alignment with a closed five-point contour, the way the host's
    /// tests create one.
    pub(crate) fn alignment(document: &mut document::Document, name: &str) -> Handle {
        document::classes::aec::civil::add_alignment(
            document,
            name,
            &[
                document::types::Vector2::new(0.0, 0.0),
                document::types::Vector2::new(100.0, 0.0),
                document::types::Vector2::new(100.0, 100.0),
                document::types::Vector2::new(0.0, 100.0),
                document::types::Vector2::new(0.0, 0.0),
            ],
            None,
        )
        .expect("the test alignment is created")
    }

    /// A layout profile of `alignment`: three PVIs with a parabola between.
    pub(crate) fn profile(
        document: &mut document::Document,
        alignment: Handle,
        name: &str,
    ) -> Handle {
        document::classes::aec::civil::add_profile_with_curves(
            document,
            alignment,
            name,
            &[
                document::types::Vector2::new(0.0, 10.0),
                document::types::Vector2::new(50.0, 20.0),
                document::types::Vector2::new(100.0, 15.0),
            ],
            &[document::classes::aec::civil::VerticalCurve::ParabolaK(0.5)],
            None,
        )
        .expect("the test profile is created")
    }
}

#[cfg(test)]
#[path = "reads_tests.rs"]
mod tests;
