// Host-paged tables (API v51, stage S08): the panel binding, the pages the
// host serves, and the direct cell commit.
//
// A plugin declares a [`ocs_plugin_api::dialog::DialogControl::HostPagedTable`]
// in its panel: the binding names a read op of the host's operation registry
// (`entity.list@1` or `entity.page@1` in this version) and the item arguments
// each page fetch carries. The host fetches the pages ITSELF, through the
// same op dispatch a plugin request rides (`crate::plugin::ops::invoke`), and
// keeps the rows: no row of the bound data ever crosses IPC to the plugin —
// the panel receives only the display projection this module writes. The
// rules the reads already keep (the page caps, the cursor bound to the
// drawing revision, the scan cap) are kept by the op the fetch runs, not
// re-invented here.
//
// A column with a direct cell binding (`write`) is written by the host: the
// commit becomes one `entity.update@1` request under the panel owner's
// authenticated identity and rights, with the served snapshot revision as
// the expected revision — so a stale key is refused by the op's own
// `Conflict` check, a host-assigned or read-only path by the op's own
// catalog checks, and one commit lands exactly one undo step. A column
// without one delivers its committed edit to the owner plugin as a
// `table_edit` panel action (the existing v7 panel-action notification);
// the plugin sends its own `entity.update@1`. Either way the op's field
// errors and summary key figures reach the panel through the api v51
// `cell_errors` and `kpis` fields.
//
// A column with a read path shows the stored value at it — the host reads
// it with the one bounded `entity.get@1` invocation per page that already
// serves the write columns' stored values, and the read spends the panel
// owner's read grant exactly as before. An edit of a read-only cell writes
// nothing and reaches no plugin.
//
// The key of a row is a provider-stable row identity: the object's handle
// text for `entity.list@1`, and `handle|collection|index` for a child row of
// a collection — bound to the revision the page was served at, so a row key
// never silently names another row after the drawing moved.

use super::HostSession;
use crate::app::OpenCADStudio;
use crate::plugin::ops::OpContext;
use ocs_plugin_api::dialog::{DialogControl, DialogValue, HostTableChild, HostTableColumn};
use ocs_plugin_api::ops::{
    self, OpApply, OpItem, OpItemOutcome, OpRequest, OpResponse, OpUndo, OpUndoMode, PAGE_MAX_LIMIT,
};
use std::collections::HashMap;

/// Most rows one host-paged table keeps: the plan's host-internal table
/// page cap. A fetch past it evicts the oldest served rows (a sliding
/// window), so a plugin cannot grow the host's memory by scrolling.
pub(crate) const MAX_HOST_TABLE_ROWS: usize = 512;

/// The read ops this version serves as a page source, and the argument keys
/// each takes (the same keys the ops themselves accept).
const PAGE_SOURCES: &[(&str, &[&str])] = &[
    (ops::OP_LIST, &["kind", "range"]),
    (ops::OP_PAGE, &["handle", "collection", "range"]),
];

/// The cell formats a column may name. `station` uses the host's own station
/// format (`ocs_commands`); `unit` prints the plain value with the drawing's
/// unit mark; `number` and `text` print the plain value.
const FORMATS: &[&str] = &["text", "number", "station", "unit"];

/// The request ids the host's own page fetches and cell commits carry. Not
/// a wire contract: the ids only tell the host's answers apart.
fn next_request_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// One row the host serves, with the stable key its writes address.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HostTableRow {
    /// The provider-stable row identity.
    pub key: String,
    /// The cell text per column, in the binding's column order.
    pub cells: Vec<String>,
    /// The key of the row this row is a child of (tree rows).
    pub parent_key: Option<String>,
    /// Indentation depth: 0 for a top-level row, 1 for a child row.
    pub depth: u8,
    /// Whether the row can expand to child rows (tree rows).
    pub expandable: bool,
}

/// The host-side state of one host-paged table: the served window, the
/// op cursor that serves the next page, and the snapshot revision every
/// served row is bound to.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct HostTableState {
    pub rows: Vec<HostTableRow>,
    /// The op cursor of the next page, when rows remain.
    pub cursor: Option<String>,
    /// The drawing revision the served rows were read at.
    pub revision: u64,
    /// The true total of rows the op reports, when it does.
    pub total: Option<u64>,
    /// Whether every row has been served.
    pub complete: bool,
    /// The last fetch's refusal reason, shown with the table.
    pub status: Option<String>,
    /// The keys of the rows whose child rows are shown (tree rows).
    pub expanded: Vec<String>,
    /// The offset the next child page's row keys continue at, so two
    /// expanded rows never share a row key.
    pub child_offset: usize,
}

/// The binding of one [`DialogControl::HostPagedTable`], parsed once per
/// fetch or commit instead of re-read from the panel definition.
pub(crate) struct HostTableBinding {
    pub op: String,
    pub args_json: String,
    pub columns: Vec<HostTableColumn>,
    pub key_column: String,
    pub tree: bool,
    /// The owner's read grant the binding names: every page, child-row
    /// and cell read the host serves for the table carries it and spends
    /// the owner's budget like the owner's own read.
    pub grant_id: Option<String>,
    /// The page source of a row's child rows (tree rows).
    pub child: Option<HostTableChild>,
}

impl HostTableBinding {
    pub(crate) fn of(controls: &[DialogControl], control_id: &str) -> Option<Self> {
        controls.iter().find_map(|control| match control {
            DialogControl::HostPagedTable {
                id,
                op,
                args_json,
                columns,
                key_column,
                tree,
                grant_id,
                child,
                ..
            } if id == control_id => Some(Self {
                op: op.clone(),
                args_json: args_json.clone(),
                columns: columns.clone(),
                key_column: key_column.clone(),
                tree: *tree,
                grant_id: grant_id.clone(),
                child: child.clone(),
            }),
            _ => None,
        })
    }

    /// The item arguments one read of this binding carries: the binding's
    /// template plus the owner's grant id, so the read spends the owner's
    /// budget exactly like a read the plugin ran itself.
    fn args(&self) -> serde_json::Map<String, serde_json::Value> {
        let mut args = serde_json::from_str::<serde_json::Value>(&self.args_json)
            .ok()
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();
        if let Some(grant_id) = &self.grant_id {
            args.insert("grant_id".to_owned(), serde_json::json!(grant_id));
        }
        args
    }
}

/// Validates every host-paged table binding of a panel definition, before
/// the panel is registered. The reasons name the table and the rule.
pub(crate) fn validate_host_table_bindings(controls: &[DialogControl]) -> Result<(), String> {
    for control in controls {
        let DialogControl::HostPagedTable {
            id,
            op,
            args_json,
            columns,
            key_column,
            tree,
            grant_id,
            child,
            ..
        } = control
        else {
            continue;
        };
        binding_reason(
            id,
            op,
            args_json,
            columns,
            key_column,
            grant_id.as_ref(),
            *tree,
        )?;
        if let Some(child) = child {
            child_reason(id, child)?;
        }
    }
    Ok(())
}

/// The registration check of a panel's table bindings against the owner's
/// read grant: every binding must name the grant the host holds for this
/// owner on this drawing, unexpired — the page, child-row and cell reads
/// the host serves for the table spend that grant's budget exactly like
/// the owner's own reads, so there is no host-made grant and no
/// exemption. The reason names the table and the grant rule's own code.
pub(crate) fn table_bindings_name_the_owners_grant(
    session: &mut HostSession<'_>,
    plugin_id: &str,
    controls: &[DialogControl],
) -> Result<(), String> {
    for control in controls {
        let DialogControl::HostPagedTable { id, grant_id, .. } = control else {
            continue;
        };
        let (ledger, generation) = session.read_grant_ledger();
        let mut budget = crate::plugin::grants::ReadBudget::new(plugin_id, generation, ledger);
        let named = grant_id
            .as_deref()
            .map(|text| serde_json::Value::String(text.to_owned()));
        if let Err(outcome) = budget.check(named.as_ref()) {
            let (code, message) = match outcome {
                OpItemOutcome::Rejected { code, message, .. } => (code, message),
                OpItemOutcome::Applied { .. } => (
                    "UnexpectedOutcome".to_owned(),
                    "the grant check applied something".to_owned(),
                ),
            };
            return Err(format!(
                "host-paged table {id:?} does not name the owner's read grant: \
                 {code}: {message}"
            ));
        }
    }
    Ok(())
}

/// The registration checks of one binding's child source (tree rows): the
/// same read-op rules as the table's own binding, and the `handle`
/// substitution the host applies.
fn child_reason(id: &str, child: &HostTableChild) -> Result<(), String> {
    let fail = |message: String| Err(format!("host-paged table {id:?} child rows: {message}"));
    let Some((_, allowed_keys)) = PAGE_SOURCES.iter().find(|(served, _)| *served == child.op)
    else {
        return fail(format!(
            "the host pages {} in this version, not {:?}",
            PAGE_SOURCES
                .iter()
                .map(|(served, _)| *served)
                .collect::<Vec<_>>()
                .join(" and "),
            child.op
        ));
    };
    if child.args_json.len() > ocs_plugin_api::ops::MAX_OP_JSON_BYTES {
        return fail("the argument template is beyond the JSON cap".to_owned());
    }
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&child.args_json) else {
        return fail("the argument template is not JSON text".to_owned());
    };
    let Some(map) = parsed.as_object() else {
        return fail("the argument template is not a JSON object".to_owned());
    };
    for key in map.keys() {
        if !allowed_keys.contains(&key.as_str()) {
            return fail(format!("the bound op takes no argument {key:?}"));
        }
    }
    if child.op == ocs_plugin_api::ops::OP_PAGE {
        match map.get("handle").and_then(serde_json::Value::as_str) {
            Some("$row_key") => {}
            Some(text) if crate::plugin::reads::parse_handle(text).is_some() => {}
            _ => {
                return fail(
                    "the template's \"handle\" is \"$row_key\" or hexadecimal handle text"
                        .to_owned(),
                )
            }
        }
    } else if map
        .get("kind")
        .and_then(serde_json::Value::as_str)
        .and_then(crate::plugin::kinds::find_kind)
        .is_none()
    {
        return fail("the template names no registered kind as \"kind\"".to_owned());
    }
    Ok(())
}

/// The registration checks of one binding, as their own step so the panel
/// check and the tests answer with the same reasons.
#[allow(clippy::too_many_arguments)]
fn binding_reason(
    id: &str,
    op: &str,
    args_json: &str,
    columns: &[HostTableColumn],
    key_column: &str,
    grant_id: Option<&String>,
    _tree: bool,
) -> Result<(), String> {
    let fail = |message: String| Err(format!("host-paged table {id:?}: {message}"));
    if let Err(message) = ocs_plugin_api::dialog::check_host_paged_table(
        id, None, op, args_json, columns, key_column, grant_id,
    ) {
        return fail(message);
    }
    let Some((_, allowed_keys)) = PAGE_SOURCES.iter().find(|(served, _)| *served == op) else {
        return fail(format!(
            "the host pages {} in this version, not {op:?}",
            PAGE_SOURCES
                .iter()
                .map(|(served, _)| *served)
                .collect::<Vec<_>>()
                .join(" and ")
        ));
    };
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(args_json) else {
        return fail("the argument template is not JSON text".to_owned());
    };
    let Some(map) = parsed.as_object() else {
        return fail("the argument template is not a JSON object".to_owned());
    };
    for key in map.keys() {
        if !allowed_keys.contains(&key.as_str()) {
            return fail(format!("the bound op takes no argument {key:?}"));
        }
    }
    if let Some(range) = map.get("range") {
        let Some(range) = range.as_object() else {
            return fail("the argument template's \"range\" is an object".to_owned());
        };
        if range.keys().any(|key| key != "cursor" && key != "limit") {
            return fail("a range takes no keys but \"cursor\" and \"limit\"".to_owned());
        }
        if let Some(limit) = range.get("limit") {
            let Some(limit) = limit.as_u64() else {
                return fail("a range's \"limit\" is an unsigned row count".to_owned());
            };
            if limit == 0 || limit > u64::from(PAGE_MAX_LIMIT) {
                return fail(format!(
                    "a page serves 1 to {PAGE_MAX_LIMIT} rows, not {limit}"
                ));
            }
        }
    }
    match op {
        ops::OP_LIST => {
            let Some(kind) = map
                .get("kind")
                .and_then(serde_json::Value::as_str)
                .and_then(crate::plugin::kinds::find_kind)
            else {
                return fail("the template names no registered kind as \"kind\"".to_owned());
            };
            for column in columns {
                validate_list_column(id, kind.id, column)?;
            }
            // Every write and read column is served by the one bounded
            // `entity.get@1` item per row, which takes at most
            // `MAX_GET_PATHS` paths — a binding past that refuses here,
            // never while a page is served.
            let read_columns = columns
                .iter()
                .filter(|column| column.read.is_some())
                .count();
            if read_columns > ops::MAX_GET_PATHS {
                return fail(format!(
                    "its {read_columns} read columns need more than the {} paths \
                     one {} item takes",
                    ops::MAX_GET_PATHS,
                    ops::OP_GET
                ));
            }
            if table_get_paths(columns).len() > ops::MAX_GET_PATHS {
                return fail(format!(
                    "its columns name more than the {} paths one {} item takes",
                    ops::MAX_GET_PATHS,
                    ops::OP_GET
                ));
            }
        }
        ops::OP_PAGE => {
            let Some(handle_text) = map.get("handle").and_then(serde_json::Value::as_str) else {
                return fail(
                    "the template names no \"handle\" as hexadecimal handle text".to_owned(),
                );
            };
            if crate::plugin::reads::parse_handle(handle_text).is_none() {
                return fail("the template's \"handle\" is not hexadecimal handle text".to_owned());
            }
            for column in columns {
                if let Some(read_path) = column.read.as_deref() {
                    return fail(format!(
                        "column {:?} reads {:?}; no read path is served for a page \
                         source in this version — the source names no kind, so the \
                         path is checked against no catalog",
                        column.id, read_path
                    ));
                }
                if column.write.is_some() {
                    return fail(format!(
                        "column {:?} declares a direct cell binding; no direct write is \
                         served for a child-row column in this version — its commit is \
                         delivered to the owning plugin instead",
                        column.id
                    ));
                }
            }
        }
        _ => unreachable!("the op is a page source"),
    }
    for column in columns {
        if !FORMATS.contains(&column.format.as_str()) {
            return fail(format!(
                "column {:?} names the format {:?}; the host formats {}",
                column.id,
                column.format,
                FORMATS
                    .iter()
                    .map(|format| format!("{format:?}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    Ok(())
}

/// The column checks of an `entity.list@1` binding: the object list shows
/// the row identity the op serves, and a direct cell binding must name a
/// `/civil` field of the kind's catalog that the catalog marks writable —
/// the same rule `entity.update@1` applies, checked once at registration. A
/// read column must name a `/civil` field the kind's catalog lists (any
/// listed field, writable or not): the refusal names the kind and the path.
fn validate_list_column(id: &str, kind_id: &str, column: &HostTableColumn) -> Result<(), String> {
    let fail = |message: String| Err(format!("host-paged table {id:?}: {message}"));
    if let Some(read_path) = column.read.as_deref() {
        let Some(kind) = crate::plugin::kinds::find_kind(kind_id) else {
            return fail(format!("no registered kind carries the id {kind_id:?}"));
        };
        if !kind.civil.iter().any(|param| param.path == read_path) {
            return fail(format!(
                "column {:?} reads {:?}; the kind {kind_id:?}'s catalog does not list \
                 it as a /civil field",
                column.id, read_path
            ));
        }
    }
    let Some(write_path) = column.write.as_deref() else {
        // The identity columns, or an empty path (the row's own value,
        // which the object list's rows have none of and show as empty). A
        // read column's cell is served from its read path instead, so its
        // `path` field is the column's alone to name.
        if column.read.is_none()
            && column.path != "ref"
            && column.path != "kind"
            && !column.path.is_empty()
        {
            return fail(format!(
                "column {:?} names {:?}; an object list serves the row identity \
                 (\"ref\", \"kind\") in this version",
                column.id, column.path
            ));
        }
        return Ok(());
    };
    let Some(kind) = crate::plugin::kinds::find_kind(kind_id) else {
        return fail(format!("no registered kind carries the id {kind_id:?}"));
    };
    if !kind.writable {
        return fail(format!(
            "column {:?} writes {:?}; the kind {kind_id:?} is read-only in this version",
            column.id, write_path
        ));
    }
    let Some(param) = kind.civil.iter().find(|param| param.path == write_path) else {
        return fail(format!(
            "column {:?} writes {:?}; the kind's catalog does not list it as a \
             /civil field",
            column.id, write_path
        ));
    };
    if !param.writable {
        return fail(format!(
            "column {:?} writes {:?}; the catalog marks the field read-only — \
             the host assigns or derives it",
            column.id, write_path
        ));
    }
    if param.sequence || (param.kind != "String" && param.kind != "u32") {
        // The one other field a cell writes: one element of a list field.
        // The column names the element it edits — the field as its read
        // path and the element's index — and the catalog lists the field
        // as a `Vector3`.
        let element = !param.sequence
            && param.kind == VECTOR3_KIND
            && column.read.as_deref() == Some(write_path)
            && column.index.is_some_and(|index| index < VECTOR3_ELEMENTS);
        if !element {
            return fail(format!(
                "column {:?} writes {:?}; a cell commits one text or whole-number \
                 value, or one element of a {}{} field it reads by its index",
                column.id,
                write_path,
                param.kind,
                if param.sequence { " list" } else { "" }
            ));
        }
    }
    Ok(())
}

/// The catalog's kind of a list of three numbers (a point's position): the
/// one field a cell writes one element of.
const VECTOR3_KIND: &str = "Vector3";

/// The elements a `{VECTOR3_KIND}` field holds.
const VECTOR3_ELEMENTS: u32 = 3;

/// The value a commit sets a list field to from one of its elements: the
/// stored list with the element at `index` replaced by `value`; a shorter or
/// missing list grows with empty elements up to it.
fn with_element(list: serde_json::Value, index: usize, value: serde_json::Value) -> serde_json::Value {
    let mut elements = match list {
        serde_json::Value::Array(elements) => elements,
        _ => vec![serde_json::Value::Null; VECTOR3_ELEMENTS as usize],
    };
    while elements.len() <= index {
        elements.push(serde_json::Value::Null);
    }
    elements[index] = value;
    serde_json::Value::Array(elements)
}

/// What a commit writes for an element column (`read`, `index` and `write`
/// of one list field): the number of the cell at the index of the stored
/// list; an empty cell empties the element. The update op judges the whole
/// list, so setting one element never makes an invalid field as it judges
/// a list with one changed element.
fn element_set_value(
    document: &document::Document,
    handle: document::Handle,
    kind_id: &str,
    path: &str,
    index: u32,
    text: &str,
) -> Result<serde_json::Value, String> {
    let value = if text.trim().is_empty() {
        serde_json::Value::Null
    } else {
        match text.trim().parse::<f64>() {
            Ok(number) if number.is_finite() => serde_json::json!(number),
            _ => return Err("the cell is no number the element takes".to_owned()),
        }
    };
    let stored = crate::app::civil_values(
        document,
        handle,
        kind_id,
        &[path.to_owned()],
    )
    .into_iter()
    .next()
    .unwrap_or(serde_json::Value::Null);
    Ok(with_element(stored, index as usize, value))
}

/// The outcome of one fetch, for the caller and the tests.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FetchOutcome {
    pub served: usize,
    pub refused: Option<String>,
}

/// What one commit of a host-paged table cell did.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum CommitOutcome {
    /// The host wrote the cell itself; the op opened its undo step.
    Written { undo_step_id: Option<u64> },
    /// The edit was delivered to the owner plugin as a `table_edit` action.
    Delivered,
    /// The commit was refused; the drawing is unchanged and the reason
    /// shows in the panel.
    Refused { reason: String },
}

/// A table row as the plugin served it: its stable key and the drawing's
/// revision then.
struct ServedRow<'a> {
    key: &'a str,
    revision: u64,
}

impl<'a> HostSession<'a> {
    /// Fetches the first page of one host-paged table and writes the
    /// display projection into the panel. The fetch runs the bound read op
    /// through the host's own op dispatch — the plugin sees no frame of it.
    pub(crate) fn host_table_fetch_first(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        control_id: &str,
    ) -> FetchOutcome {
        if let Some(state) = self.app.host_table_state_mut(panel_id, control_id) {
            state.rows.clear();
            state.cursor = None;
            state.complete = false;
            state.expanded.clear();
        }
        self.host_table_fetch_next(plugin_id, panel_id, control_id)
    }

    /// Fetches the next page of one host-paged table, from the stored
    /// cursor. A cursor the op refuses (the drawing moved, the text was
    /// altered) refuses the fetch with the op's reason and serves nothing —
    /// the panel keeps the rows it holds and shows the reason.
    pub(crate) fn host_table_fetch_next(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        control_id: &str,
    ) -> FetchOutcome {
        let Some(binding) = self
            .app
            .plugin_panels
            .get(panel_id)
            .and_then(|panel| HostTableBinding::of(&panel.def.controls, control_id))
        else {
            return self.host_table_refuse(
                panel_id,
                control_id,
                "the panel carries no such host-paged table",
            );
        };
        let cursor = self
            .app
            .host_table_state(panel_id, control_id)
            .and_then(|state| state.cursor.clone());
        let mut args = binding.args();
        if args.is_empty() && !binding.args_json.trim_start().starts_with('{') {
            return self.host_table_refuse(
                panel_id,
                control_id,
                "the argument template is not a JSON object",
            );
        }
        let limit = args
            .get("range")
            .and_then(|range| range.get("limit"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(u64::from(ops::PAGE_DEFAULT_LIMIT));
        let mut range = serde_json::Map::new();
        if let Some(cursor) = &cursor {
            range.insert("cursor".to_owned(), serde_json::json!(cursor));
        }
        range.insert("limit".to_owned(), serde_json::json!(limit));
        args.insert("range".to_owned(), serde_json::Value::Object(range));
        let request = OpRequest {
            request_id: next_request_id(),
            op_id: binding.op.clone(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: serde_json::Value::Object(args).to_string(),
            }],
        };
        let mut context = OpContext {
            plugin_id,
            session: self,
        };
        let answer = crate::plugin::ops::invoke(&mut context, &request);
        let response = match answer {
            Ok(response) => response,
            Err(message) => return self.host_table_refuse(panel_id, control_id, &message),
        };
        self.host_table_serve(plugin_id, panel_id, control_id, &binding, &response)
    }

    /// Reads one applied page answer into the host-side state and the
    /// panel's display projection. A refused item keeps the rows the table
    /// holds and shows the reason.
    fn host_table_serve(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        control_id: &str,
        binding: &HostTableBinding,
        response: &OpResponse,
    ) -> FetchOutcome {
        let Some(item) = response.results.first() else {
            return self.host_table_refuse(panel_id, control_id, "the op answered no item");
        };
        let OpItemOutcome::Applied { summary_json } = &item.outcome else {
            let OpItemOutcome::Rejected { code, message, .. } = &item.outcome else {
                return self.host_table_refuse(panel_id, control_id, "the op answered no verdict");
            };
            return self.host_table_refuse(panel_id, control_id, &format!("{code}: {message}"));
        };
        let Ok(summary) = serde_json::from_str::<serde_json::Value>(summary_json) else {
            return self.host_table_refuse(panel_id, control_id, "the page answer is not JSON");
        };
        let page = PageAnswer::read(&summary, &binding.op);
        let Some(revision) = summary.get("rev").and_then(serde_json::Value::as_u64) else {
            return self.host_table_refuse(
                panel_id,
                control_id,
                "the page answer names no revision",
            );
        };
        let rows_value = page.rows.unwrap_or_default();
        let insertion_units = self.document().header.insertion_units;
        let args = binding.args();
        let offset = self
            .app
            .host_table_state(panel_id, control_id)
            .map_or(0, |state| state.rows.len());
        // A direct cell binding needs the row's current value to display.
        // The list serves the row identity only, so the host reads the
        // bound fields of the served window with one bounded `entity.get@1`
        // invocation per page — one item per row, within that op's own
        // caps — and formats the values into the cells. A read column rides
        // the same invocation: its path is among the ones the items name.
        let get_paths = table_get_paths(&binding.columns);
        let reads_fields =
            binding.op == ops::OP_LIST && !get_paths.is_empty() && !rows_value.is_empty();
        let field_values = if reads_fields {
            self.host_table_field_values(plugin_id, binding, &rows_value, &get_paths)
        } else {
            Vec::new()
        };
        let mut served: Vec<HostTableRow> = rows_value
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let key = if binding.op == ops::OP_LIST {
                    row.get("ref")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_owned()
                } else {
                    let handle = args
                        .get("handle")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    let collection = args
                        .get("collection")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("");
                    format!("{handle}|{collection}|{}", offset + index)
                };
                let cells = binding
                    .columns
                    .iter()
                    .map(|column| {
                        // A read column shows the value at its read path —
                        // the element its index names — from the bounded
                        // get's answer for this row; only an object list
                        // serves read columns, a page source refuses them.
                        // A write column shows the field's stored value,
                        // which the bounded get answered for this row; the
                        // list page itself carries only the identity.
                        if let Some(read_path) = column.read.as_deref() {
                            return field_values
                                .get(index)
                                .and_then(|values| values.as_ref())
                                .and_then(|values| values.get(read_path))
                                .and_then(|value| read_cell_element(value, column.index))
                                .map(|value| format_cell_value(column, value, insertion_units))
                                .unwrap_or_default();
                        }
                        if let Some(write_path) = column.write.as_deref() {
                            return field_values
                                .get(index)
                                .and_then(|values| values.as_ref())
                                .and_then(|values| values.get(write_path))
                                .map(|value| format_cell_value(column, value, insertion_units))
                                .unwrap_or_default();
                        }
                        host_table_cell_text(column, row, insertion_units)
                    })
                    .collect();
                HostTableRow {
                    key,
                    cells,
                    parent_key: None,
                    depth: 0,
                    expandable: false,
                }
            })
            .collect();
        let served_count = served.len();
        // A row can expand (tree rows) when the binding says tree and the
        // row's key is the handle of a registered kind.
        // A row can expand (tree rows) when the binding carries a child
        // source and the row's key is the handle of a registered kind.
        if binding.tree && binding.child.is_some() {
            let document = self.document();
            for row in &mut served {
                row.expandable = crate::plugin::reads::parse_handle(&row.key)
                    .and_then(|handle| crate::plugin::reads::kind_of_handle(document, handle))
                    .is_some();
            }
        }
        let Some(state) = self.app.host_table_state_mut(panel_id, control_id) else {
            return FetchOutcome {
                served: 0,
                refused: Some("the table carries no served state".to_owned()),
            };
        };
        state.revision = revision;
        state.total = page.total.or(state.total);
        state.cursor = page.cursor;
        state.complete = !page.more;
        state.status = None;
        state.rows.extend(served);
        // The served window is bounded: rows past the cap evict from the
        // front, so scrolling cannot grow the host's memory.
        if state.rows.len() > MAX_HOST_TABLE_ROWS {
            let excess = state.rows.len() - MAX_HOST_TABLE_ROWS;
            state.rows.drain(0..excess);
        }
        self.host_table_publish(panel_id, control_id);
        FetchOutcome {
            served: served_count,
            refused: None,
        }
    }

    /// The stored fields of the served rows, one bounded `entity.get@1` item per
    /// row. Empty when the op refuses the request.
    fn host_table_field_values(
        &mut self,
        plugin_id: &str,
        binding: &HostTableBinding,
        rows: &[serde_json::Value],
        paths: &[&str],
    ) -> Vec<Option<serde_json::Value>> {
        let items: Vec<OpItem> = rows
            .iter()
            .enumerate()
            .map(|(item_id, row)| {
                let mut item = serde_json::json!({
                    "handle": row.get("ref").and_then(serde_json::Value::as_str).unwrap_or(""),
                    "paths": paths,
                });
                // The cell read is the owner's budget read too: the
                // binding's grant covers every read the table needs.
                if let Some(grant_id) = &binding.grant_id {
                    item["grant_id"] = serde_json::json!(grant_id);
                }
                OpItem {
                    item_id: item_id as u32,
                    args_json: item.to_string(),
                }
            })
            .collect();
        let get_request = OpRequest {
            request_id: next_request_id(),
            op_id: ops::OP_GET.to_owned(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items,
        };
        let mut context = OpContext {
            plugin_id,
            session: self,
        };
        let Ok(response) = crate::plugin::ops::invoke(&mut context, &get_request) else {
            return Vec::new();
        };
        response
            .results
            .iter()
            .map(|result| match &result.outcome {
                OpItemOutcome::Applied { summary_json } => {
                    serde_json::from_str::<serde_json::Value>(summary_json)
                        .ok()
                        .and_then(|summary| {
                            summary.get("values").cloned().filter(|v| !v.is_null())
                        })
                }
                _ => None,
            })
            .collect()
    }

    /// Records a fetch refusal: the rows the table holds stay, the reason
    /// shows with the table.
    fn host_table_refuse(
        &mut self,
        panel_id: &str,
        control_id: &str,
        reason: &str,
    ) -> FetchOutcome {
        if let Some(state) = self.app.host_table_state_mut(panel_id, control_id) {
            state.status = Some(reason.to_owned());
        }
        self.host_table_publish(panel_id, control_id);
        FetchOutcome {
            served: 0,
            refused: Some(reason.to_owned()),
        }
    }

    /// Writes the display projection of one host-paged table into the
    /// panel state the view reads. Cell drafts in flight are kept.
    pub(crate) fn host_table_publish(&mut self, panel_id: &str, control_id: &str) {
        let Some(state) = self.app.host_table_state(panel_id, control_id) else {
            return;
        };
        let rows = state
            .rows
            .iter()
            .map(|row| crate::ui::window::plugin_panel::HostTableRowView {
                key: row.key.clone(),
                cells: row.cells.clone(),
                depth: row.depth,
                expandable: row.expandable,
            })
            .collect();
        let drafts = self
            .app
            .plugin_panels
            .get(panel_id)
            .and_then(|panel| panel.host_tables.get(control_id))
            .map(|view| view.drafts.clone())
            .unwrap_or_default();
        let view = crate::ui::window::plugin_panel::HostTableViewState {
            rows,
            drafts,
            status: state.status.clone(),
            total: state.total,
            complete: state.complete,
            expanded: state.expanded.iter().cloned().collect(),
        };
        if let Some(panel) = self.app.plugin_panels.get_mut(panel_id) {
            panel.host_tables.insert(control_id.to_owned(), view);
        }
    }

    /// Commits one host-paged table cell (Enter in the cell's field). A
    /// directly bound column is written by the host as one
    /// `entity.update@1` request under the panel owner's rights — the same
    /// validation, capability check, all-or-nothing and undo rules the op
    /// applies to a plugin's own request, and no round trip to the plugin.
    /// A column without a binding is delivered to the owner plugin as a
    /// `table_edit` panel action instead.
    pub(crate) fn host_table_commit_cell(
        &mut self,
        panel_id: &str,
        control_id: &str,
        row_index: usize,
        column_index: usize,
        text: &str,
    ) -> CommitOutcome {
        let Some(owner) = self
            .app
            .plugin_panels
            .get(panel_id)
            .and_then(|panel| panel.owner_plugin_id.clone())
        else {
            return CommitOutcome::Refused {
                reason: "the panel carries no authenticated owner, so the host writes \
                 nothing for it"
                    .to_owned(),
            };
        };
        let Some(binding) = self
            .app
            .plugin_panels
            .get(panel_id)
            .and_then(|panel| HostTableBinding::of(&panel.def.controls, control_id))
        else {
            return CommitOutcome::Refused {
                reason: "the panel carries no such host-paged table".to_owned(),
            };
        };
        let Some(column) = binding.columns.get(column_index) else {
            return CommitOutcome::Refused {
                reason: "the table carries no such column".to_owned(),
            };
        };
        if column.id == binding.key_column {
            return CommitOutcome::Refused {
                reason: "the key column carries the row's identity; it is no edit target"
                    .to_owned(),
            };
        }
        let Some((key, revision)) =
            self.app
                .host_table_state(panel_id, control_id)
                .and_then(|state| {
                    state
                        .rows
                        .get(row_index)
                        .map(|row| (row.key.clone(), state.revision))
                })
        else {
            return CommitOutcome::Refused {
                reason: "the table serves no such row".to_owned(),
            };
        };
        let Some(write_path) = column.write.as_deref() else {
            if column.read.is_some() {
                // A read column shows a stored value only: an edit of it
                // writes nothing and delivers nothing — no op runs, and no
                // `table_edit` action reaches the owner.
                return self.host_table_commit_refused(
                    panel_id,
                    control_id,
                    column,
                    "the column reads its stored value; it takes no edit",
                );
            }
            let row = ServedRow { key: &key, revision };
            self.host_table_deliver_edit(&owner, panel_id, control_id, row, column, text);
            return CommitOutcome::Delivered;
        };
        let value = match self.host_table_cell_value(&binding, column, write_path, &key, text) {
            Ok(value) => value,
            Err(reason) => {
                return self.host_table_commit_refused(panel_id, control_id, column, &reason);
            }
        };
        let request = OpRequest {
            request_id: next_request_id(),
            op_id: ops::OP_UPDATE.to_owned(),
            undo: Some(OpUndo {
                label: ops::clip_text(&format!("Edit {}", column.label)),
                mode: OpUndoMode::Auto,
            }),
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: serde_json::json!({
                    "ref": key,
                    "expected_rev": revision,
                    "writes": [{"op": "set", "path": write_path, "value": value}],
                })
                .to_string(),
            }],
        };
        let mut context = OpContext {
            plugin_id: &owner,
            session: self,
        };
        let answer = crate::plugin::ops::invoke(&mut context, &request);
        let response = match answer {
            Ok(response) => response,
            Err(message) => {
                return self.host_table_commit_refused(panel_id, control_id, column, &message);
            }
        };
        match response.results.first().map(|result| &result.outcome) {
            Some(OpItemOutcome::Applied { summary_json }) => {
                self.host_table_commit_applied(panel_id, summary_json);
                let undo_step_id = response.undo_step.as_ref().map(|step| step.step_id);
                // The commit moved the drawing: the served rows are stale.
                // Refetch the first page so the panel shows what is stored.
                self.host_table_fetch_first(&owner, panel_id, control_id);
                CommitOutcome::Written { undo_step_id }
            }
            Some(OpItemOutcome::Rejected {
                code,
                message,
                field_errors,
            }) => {
                let errors = cell_errors(field_errors, write_path, code, message);
                self.host_table_commit_panel_fields(panel_id, errors, Vec::new());
                CommitOutcome::Refused {
                    reason: format!("{code}: {message}"),
                }
            }
            None => self.host_table_commit_refused(
                panel_id,
                control_id,
                column,
                "the op answered no item",
            ),
        }
    }

    /// The value a commit of `text` carries, in the form the op takes: a text
    /// field commits its text as it is, a whole-number field its parsed
    /// number. Anything else was refused at registration.
    fn host_table_cell_value(
        &self,
        binding: &HostTableBinding,
        column: &HostTableColumn,
        write_path: &str,
        key: &str,
        text: &str,
    ) -> Result<serde_json::Value, String> {
        let args = binding.args();
        let kind_id = args.get("kind").and_then(serde_json::Value::as_str);
        let param = kind_id
            .and_then(crate::plugin::kinds::find_kind)
            .and_then(|kind| kind.civil.iter().find(|param| param.path == write_path));
        match param.map(|param| param.kind) {
            Some("u32") => match text.trim().parse::<u32>() {
                Ok(number) => Ok(serde_json::json!(number)),
                Err(_) => Err("the cell text is no whole number the field takes".to_owned()),
            },
            // One element of a list field: the commit sets the field whole,
            // the stored list with the cell's number at the column's index.
            Some(VECTOR3_KIND) if column.read.as_deref() == Some(write_path) => {
                match (crate::plugin::reads::parse_handle(key), column.index, kind_id) {
                    (Some(handle), Some(index), Some(kind_id)) => {
                        element_set_value(self.document(), handle, kind_id, write_path, index, text)
                    }
                    _ => Err("the column names no element of the field the cell could write".to_owned()),
                }
            }
            _ => Ok(serde_json::json!(text)),
        }
    }

    /// One refused commit: the op's reason becomes the cell error the
    /// panel shows; the drawing is unchanged and no undo step landed.
    fn host_table_commit_refused(
        &mut self,
        panel_id: &str,
        _control_id: &str,
        column: &HostTableColumn,
        reason: &str,
    ) -> CommitOutcome {
        self.host_table_commit_panel_fields(
            panel_id,
            vec![ocs_plugin_api::dialog::PanelCellError {
                path: column.write.clone().unwrap_or_default(),
                code: "CommitRefused".to_owned(),
                message: ops::clip_text(reason),
            }],
            Vec::new(),
        );
        CommitOutcome::Refused {
            reason: reason.to_owned(),
        }
    }

    /// One applied commit: the summary's key figures reach the panel
    /// through `kpis`, and any earlier cell errors clear.
    fn host_table_commit_applied(&mut self, panel_id: &str, summary_json: &str) {
        let Ok(summary) = serde_json::from_str::<serde_json::Value>(summary_json) else {
            return;
        };
        let kpis: Vec<ocs_plugin_api::dialog::PanelKpi> = summary
            .as_object()
            .map(|object| {
                object
                    .iter()
                    .take(ocs_plugin_api::dialog::MAX_PANEL_VALUE_ENTRIES)
                    .map(|(label, value)| ocs_plugin_api::dialog::PanelKpi {
                        label: ops::clip_text(label),
                        value: ops::clip_text(&match value {
                            serde_json::Value::String(text) => text.clone(),
                            other => other.to_string(),
                        }),
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.host_table_commit_panel_fields(panel_id, Vec::new(), kpis);
    }

    /// Writes the direct-edit fields of a panel (api v51): the cell errors
    /// and key figures the view shows.
    fn host_table_commit_panel_fields(
        &mut self,
        panel_id: &str,
        cell_errors: Vec<ocs_plugin_api::dialog::PanelCellError>,
        kpis: Vec<ocs_plugin_api::dialog::PanelKpi>,
    ) {
        if let Some(panel) = self.app.plugin_panels.get_mut(panel_id) {
            panel.cell_errors = cell_errors;
            panel.kpis = kpis;
        }
    }

    /// Delivers one committed edit of a column without a direct binding to
    /// the panel's owner plugin: the existing v7 panel-action notification
    /// carries the action `table_edit` with the row's stable key, the
    /// column id, the edited text and the revision the row was served at.
    fn host_table_deliver_edit(
        &mut self,
        owner: &str,
        panel_id: &str,
        control_id: &str,
        row: ServedRow<'_>,
        column: &HostTableColumn,
        text: &str,
    ) {
        crate::plugin::v4_support::publish_panel_action_to_plugin(
            Some(owner),
            None,
            panel_id.to_owned(),
            control_id.to_owned(),
            "table_edit".to_owned(),
            Some(DialogValue::Fields(HashMap::from([
                (
                    "row_key".to_owned(),
                    DialogValue::Text(ops::clip_text(row.key)),
                ),
                (
                    "column_id".to_owned(),
                    DialogValue::Text(ops::clip_text(&column.id)),
                ),
                ("value".to_owned(), DialogValue::Text(ops::clip_text(text))),
                ("rev".to_owned(), DialogValue::Number(row.revision as f64)),
            ]))),
        );
    }

    /// Toggles one row's child rows (tree rows): collapsing drops the child
    /// rows the host served for the row; expanding fetches one page of the
    /// row's child source, with the row's key substituted into the
    /// template's `handle` argument. A binding without a child source, a
    /// row whose key is no handle, or a refused fetch leaves the row as it
    /// is — the reason shows with the table.
    pub(crate) fn host_table_expand_toggled(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        control_id: &str,
        row_index: usize,
    ) {
        let Some(binding) = self
            .app
            .plugin_panels
            .get(panel_id)
            .and_then(|panel| HostTableBinding::of(&panel.def.controls, control_id))
        else {
            return;
        };
        let Some((key, expanded)) =
            self.app
                .host_table_state(panel_id, control_id)
                .and_then(|state| {
                    state.rows.get(row_index).map(|row| {
                        (
                            row.key.clone(),
                            state.expanded.iter().any(|k| k == &row.key),
                        )
                    })
                })
        else {
            return;
        };
        if expanded {
            if let Some(state) = self.app.host_table_state_mut(panel_id, control_id) {
                state.expanded.retain(|k| k != &key);
                state
                    .rows
                    .retain(|row| row.parent_key.as_deref() != Some(key.as_str()));
            }
            self.host_table_publish(panel_id, control_id);
            return;
        }
        if !binding.tree {
            return;
        }
        let Some(child) = binding.child.as_ref() else {
            return;
        };
        if crate::plugin::reads::parse_handle(&key).is_none() {
            return;
        }
        let mut args: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str::<serde_json::Value>(&child.args_json)
                .ok()
                .and_then(|value| value.as_object().cloned())
                .unwrap_or_default();
        if args.get("handle").and_then(serde_json::Value::as_str) == Some("$row_key") {
            args.insert("handle".to_owned(), serde_json::json!(key));
        }
        // The child page rides the same grant as the table's own pages:
        // the binding names it, the read spends the owner's budget.
        if let Some(grant_id) = &binding.grant_id {
            args.insert("grant_id".to_owned(), serde_json::json!(grant_id));
        }
        let limit = args
            .get("range")
            .and_then(|range| range.get("limit"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(u64::from(ops::PAGE_DEFAULT_LIMIT));
        let mut range = serde_json::Map::new();
        range.insert("limit".to_owned(), serde_json::json!(limit));
        args.insert("range".to_owned(), serde_json::Value::Object(range));
        let request = OpRequest {
            request_id: next_request_id(),
            op_id: child.op.clone(),
            undo: None,
            apply: OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 1,
                args_json: serde_json::Value::Object(args).to_string(),
            }],
        };
        let mut context = OpContext {
            plugin_id,
            session: self,
        };
        let answer = crate::plugin::ops::invoke(&mut context, &request);
        let response = match answer {
            Ok(response) => response,
            Err(message) => {
                self.host_table_refuse(panel_id, control_id, &message);
                return;
            }
        };
        self.host_table_serve_children(panel_id, control_id, &binding, child, &response, &key);
    }

    /// Reads one applied child page into the state as the expanded row's
    /// child rows and publishes the projection.
    fn host_table_serve_children(
        &mut self,
        panel_id: &str,
        control_id: &str,
        binding: &HostTableBinding,
        child: &HostTableChild,
        response: &OpResponse,
        parent_key: &str,
    ) {
        let Some(item) = response.results.first() else {
            self.host_table_refuse(panel_id, control_id, "the child page answered no item");
            return;
        };
        let OpItemOutcome::Applied { summary_json } = &item.outcome else {
            let OpItemOutcome::Rejected { code, message, .. } = &item.outcome else {
                self.host_table_refuse(panel_id, control_id, "the child page answered no verdict");
                return;
            };
            self.host_table_refuse(
                panel_id,
                control_id,
                &format!("child rows: {code}: {message}"),
            );
            return;
        };
        let Ok(summary) = serde_json::from_str::<serde_json::Value>(summary_json) else {
            self.host_table_refuse(panel_id, control_id, "the child page answer is not JSON");
            return;
        };
        let rows_value = if child.op == ops::OP_LIST {
            summary
                .get("objects")
                .and_then(serde_json::Value::as_array)
                .cloned()
        } else {
            summary
                .get("rows")
                .and_then(serde_json::Value::as_array)
                .cloned()
        };
        let Some(revision) = summary.get("rev").and_then(serde_json::Value::as_u64) else {
            self.host_table_refuse(panel_id, control_id, "the child page names no revision");
            return;
        };
        let rows_value = rows_value.unwrap_or_default();
        let insertion_units = self.document().header.insertion_units;
        let child_args: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str::<serde_json::Value>(&child.args_json)
                .ok()
                .and_then(|value| value.as_object().cloned())
                .unwrap_or_default();
        let handle = child_args
            .get("handle")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let collection = child_args
            .get("collection")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let offset = self
            .app
            .host_table_state(panel_id, control_id)
            .map_or(0, |state| state.child_offset);
        let mut children: Vec<HostTableRow> = rows_value
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let key = if child.op == ops::OP_LIST {
                    row.get("ref")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_owned()
                } else {
                    format!("{handle}|{collection}|{}", offset + index)
                };
                let cells = binding
                    .columns
                    .iter()
                    .map(|column| host_table_cell_text(column, row, insertion_units))
                    .collect();
                HostTableRow {
                    key,
                    cells,
                    parent_key: Some(parent_key.to_owned()),
                    depth: 1,
                    expandable: false,
                }
            })
            .collect();
        let served = children.len();
        let Some(state) = self.app.host_table_state_mut(panel_id, control_id) else {
            return;
        };
        state.child_offset = offset + served;
        state.revision = revision;
        state.expanded.push(parent_key.to_owned());
        // The children land directly after the row they belong to, before
        // the next top-level row.
        let position = state
            .rows
            .iter()
            .position(|row| row.key == parent_key)
            .map(|position| {
                position
                    + 1
                    + state.rows[position + 1..]
                        .iter()
                        .take_while(|row| row.parent_key.is_some())
                        .count()
            })
            .unwrap_or(state.rows.len());
        state.rows.splice(position..position, children.drain(..));
        if state.rows.len() > MAX_HOST_TABLE_ROWS {
            let excess = state.rows.len() - MAX_HOST_TABLE_ROWS;
            state.rows.drain(0..excess);
        }
        self.host_table_publish(panel_id, control_id);
    }

    /// A press on a row's key cell. A press that does not fire the
    /// double-click window reports its row to the owner plugin as a
    /// `select` panel action; the second press on the same row within the
    /// window activates the row as before: the owner plugin receives the
    /// `activate` panel action. Either action carries the row object's
    /// reference and its registered kind. A row whose key is no registered
    /// object reports nothing, on a click and on a double click alike.
    pub(crate) fn host_table_row_clicked(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        control_id: &str,
        row_index: usize,
    ) {
        let activated = self
            .app
            .list_double_click(format!("host_table:{panel_id}:{control_id}"), row_index);
        let Some(key) = self
            .app
            .host_table_state(panel_id, control_id)
            .and_then(|state| state.rows.get(row_index))
            .map(|row| row.key.clone())
        else {
            return;
        };
        let Some(handle) = crate::plugin::reads::parse_handle(&key) else {
            return;
        };
        let kind_id = crate::plugin::reads::kind_of_handle(self.document(), handle)
            .map(|kind| kind.id.to_owned());
        let Some(kind_id) = kind_id else {
            return;
        };
        let action = if activated { "activate" } else { "select" };
        crate::plugin::v4_support::publish_panel_action_to_plugin(
            Some(plugin_id),
            None,
            panel_id.to_owned(),
            control_id.to_owned(),
            action.to_owned(),
            Some(DialogValue::Fields(HashMap::from([
                (
                    "ref".to_owned(),
                    DialogValue::Text(format!("{:X}", handle.value())),
                ),
                ("kind".to_owned(), DialogValue::Text(kind_id)),
            ]))),
        );
    }
}

/// The revision a table's served rows were read at is carried in the row
/// lookup above. The helper below serves the cell text only.
impl OpenCADStudio {
    /// The host-side state of one host-paged table.
    pub(crate) fn host_table_state(
        &self,
        panel_id: &str,
        control_id: &str,
    ) -> Option<&crate::app::plugin_host::host_tables::HostTableState> {
        self.plugin_host_tables
            .get(&(panel_id.to_owned(), control_id.to_owned()))
    }

    /// The host-side state of one host-paged table, for serving into.
    pub(crate) fn host_table_state_mut(
        &mut self,
        panel_id: &str,
        control_id: &str,
    ) -> Option<&mut crate::app::plugin_host::host_tables::HostTableState> {
        self.plugin_host_tables
            .get_mut(&(panel_id.to_owned(), control_id.to_owned()))
    }

    /// The host-side state of one host-paged table, created when missing:
    /// registration seeds an empty entry for every binding, so a fetch
    /// before the first page never refuses for a missing entry.
    pub(crate) fn host_table_state_entry(
        &mut self,
        panel_id: &str,
        control_id: &str,
    ) -> &mut crate::app::plugin_host::host_tables::HostTableState {
        self.plugin_host_tables
            .entry((panel_id.to_owned(), control_id.to_owned()))
            .or_default()
    }
}

/// The display text of one cell: the column's field of the row value, in
/// the column's format. A value the form carries as `null` shows as an
/// empty cell — the same answer "no value" gets on the reads.
fn host_table_cell_text(
    column: &HostTableColumn,
    row: &serde_json::Value,
    insertion_units: i16,
) -> String {
    if column.path == "ref" || column.path == "kind" {
        return row
            .get(&column.path)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_owned();
    }
    let value = if column.path.is_empty() {
        row
    } else {
        row.pointer(&column.path)
            .unwrap_or(&serde_json::Value::Null)
    };
    // An object list's rows carry no value of their own; an empty path on
    // one shows as an empty cell.
    if value.is_object() {
        return String::new();
    }
    format_cell_value(column, value, insertion_units)
}

/// One cell value in the column's format: `station` uses the host's own
/// station format, `unit` the plain value with the drawing's unit mark,
/// `number` and `text` the plain value.
fn format_cell_value(
    column: &HostTableColumn,
    value: &serde_json::Value,
    insertion_units: i16,
) -> String {
    match value {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Number(number) => {
            let plain = number.to_string();
            match (column.format.as_str(), number.as_f64()) {
                ("station", Some(value)) => {
                    crate::modules::civil::point_alignment::format_station(value)
                }
                ("unit", Some(_)) => format!(
                    "{plain}{}",
                    crate::modules::civil::point_alignment::unit_mark(insertion_units)
                ),
                _ => plain,
            }
        }
        serde_json::Value::Bool(flag) => flag.to_string(),
        other => other.to_string(),
    }
}

/// The field paths the one bounded `entity.get@1` per page names: each
/// write column's path — the stored value the cell shows — and each read
/// column's path, each once, in the columns' order.
fn table_get_paths(columns: &[HostTableColumn]) -> Vec<&str> {
    let mut paths: Vec<&str> = Vec::new();
    for column in columns {
        for path in [column.write.as_deref(), column.read.as_deref()]
            .into_iter()
            .flatten()
        {
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    paths
}

/// One read cell's value: the whole field value without an `index`, and
/// the element of a list-valued field at the `index` with one. With an
/// index a field that is no list — like an index past the list's length —
/// answers none, which shows as an empty cell; without an index the whole
/// value shows. Never a panic.
fn read_cell_element(value: &serde_json::Value, index: Option<u32>) -> Option<&serde_json::Value> {
    match index {
        None => Some(value),
        Some(index) => value
            .as_array()
            .and_then(|elements| elements.get(index as usize)),
    }
}

/// The cell errors of a rejected commit: the op's own field errors, or the
/// refusal itself at the path the cell writes.
fn cell_errors(
    field_errors: &[ocs_plugin_api::ops::OpFieldError],
    write_path: &str,
    code: &str,
    message: &str,
) -> Vec<ocs_plugin_api::dialog::PanelCellError> {
    use ocs_plugin_api::dialog::PanelCellError;
    if field_errors.is_empty() {
        return vec![PanelCellError {
            path: write_path.to_owned(),
            code: code.to_owned(),
            message: message.to_owned(),
        }];
    }
    field_errors
        .iter()
        .map(|error| PanelCellError {
            path: error.path.clone(),
            code: error.code.clone(),
            message: error.message.clone(),
        })
        .collect()
}

/// One applied page answer of an object list or a row page.
struct PageAnswer {
    rows: Option<Vec<serde_json::Value>>,
    total: Option<u64>,
    /// Whether rows follow this page.
    more: bool,
    cursor: Option<String>,
}

impl PageAnswer {
    fn read(summary: &serde_json::Value, op: &str) -> Self {
        let rows_of = |key: &str| {
            summary
                .get(key)
                .and_then(serde_json::Value::as_array)
                .cloned()
        };
        let cursor = summary
            .get("cursor")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        if op == ops::OP_LIST {
            Self {
                rows: rows_of("objects"),
                total: summary.get("total").and_then(serde_json::Value::as_u64),
                more: summary
                    .get("truncated")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false),
                cursor,
            }
        } else {
            Self {
                rows: rows_of("rows"),
                total: None,
                more: cursor.is_some(),
                cursor,
            }
        }
    }
}
