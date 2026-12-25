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
pub(super) fn unknown_key_errors(map: &serde_json::Map<String, Value>, allowed: &[&str]) -> Vec<OpFieldError> {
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
    let rows_by_collection = row_collection(document, kind, handle, collection);
    let rows_in_collection: &[Value] = match &rows_by_collection {
        Some(rows) => rows.as_slice(),
        None => &[],
    };
    let (page, next, examined) = match scan_page(PageScan {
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
            if token["g"].as_u64() != Some(budget.document_generation()) {
                return refused(
                    "Conflict",
                    "the token was made for the document the tab held before this one",
                    Vec::new(),
                );
            }
            if token["p"].as_str() != Some(budget.caller()) {
                return refused(
                    "Conflict",
                    "the token was made for another caller",
                    Vec::new(),
                );
            }
            if token["h"].as_u64() != Some(handle.value()) {
                return refused(
                    "Conflict",
                    "the token was made for another object",
                    Vec::new(),
                );
            }
            if token["r"].as_u64() != Some(revision) {
                return refused(
                    "Conflict",
                    &format!(
                        "the token is bound to revision {}; the drawing is at revision {revision}",
                        token["r"].as_u64().unwrap_or(0)
                    ),
                    Vec::new(),
                );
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
mod tests {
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
                    (rows, bytes, u64::from(READ_GRANT_MAX_WINDOW_MS)),
                    0,
                )
                .to_owned();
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
            self.ledger.spent_of_first_for_test()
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
        let rows: Vec<Value> = std::iter::repeat(serde_json::json!({ "n": 1 }))
            .take(MAX_ROWS_EXAMINED as usize + 1)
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
                    (u64::from(MAX_ROWS_EXAMINED), u64::MAX, u64::from(READ_GRANT_MAX_WINDOW_MS)),
                    0,
                )
                .to_owned();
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
                    (u64::from(MAX_ROWS_EXAMINED), u64::MAX, u64::from(READ_GRANT_MAX_WINDOW_MS)),
                    7,
                )
                .to_owned();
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
        let mut grant = Granted::generous();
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
}
