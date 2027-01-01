//! What a plugin that keeps data on the drawing's objects asks after a change
//! (API v104): `drawing.edits@1`, how whole objects were moved and copied
//! (#5967), and `drawing.drawn@1`, its word that it has dealt with the change
//! (#5940), for which a save can wait (#6026). And what it says of objects for
//! as long as the drawing is open: `drawing.marks@1` (API v112).

use document::Handle;
use ocs_plugin_api::ops::{self, MAX_OP_JSON_BYTES, OpItemOutcome, OpItemResult, OpRequest, OpResponse};
use serde_json::{Map, Value, json};

use super::ops::OpContext;
use super::reads::{parsed_args, refused};

/// Bytes of an answer kept for what stands beside its handles.
const ENVELOPE_BYTES: usize = 1024;

fn serve(
    context: &mut OpContext<'_, '_>,
    request: &OpRequest,
    keys: &[&str],
    mut item: impl FnMut(&mut OpContext<'_, '_>, &Map<String, Value>) -> Result<Value, String>,
) -> Result<OpResponse, String> {
    if let Some(refusal) = ops::check_registry_rules(request)? {
        return Ok(refusal);
    }
    let results = request
        .items
        .iter()
        .map(|asked| {
            let outcome = match parsed_args(&asked.args_json) {
                Err(outcome) => outcome,
                Ok(args) => {
                    let known = match args.keys().find(|key| !keys.contains(&key.as_str())) {
                        Some(key) => Err(format!("\"{key}\" is not one of {}", keys.join(", "))),
                        None => item(context, &args),
                    };
                    match known {
                        Ok(summary) => OpItemOutcome::Applied { summary_json: summary.to_string() },
                        Err(message) => refused("InvalidRequest", &message, Vec::new()),
                    }
                }
            };
            OpItemResult { item_id: asked.item_id, outcome }
        })
        .collect();
    Ok(OpResponse { request_id: request.request_id, results, undo_step: None })
}

fn whole(args: &Map<String, Value>, key: &str) -> Result<u64, String> {
    args.get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("\"{key}\" is a whole number"))
}

/// Serves `drawing.edits@1`.
pub(crate) fn edits(context: &mut OpContext<'_, '_>, request: &OpRequest) -> Result<OpResponse, String> {
    serve(context, request, &["after", "from"], |context, args| {
        let after = whole(args, "after")?;
        let from = if args.contains_key("from") { whole(args, "from")? as usize } else { 0 };
        let (version, kept) = context.session.native_edits();
        let (complete, found) = kept.since(after);
        let hex = |handle: Handle| format!("{:X}", handle.value());
        // One row for each handle, and one for an edit that names none.
        let (mut row, mut bytes, mut next) = (0, ENVELOPE_BYTES, None);
        let mut answer: Vec<Value> = Vec::new();
        'edits: for edit in found {
            let head = json!({
                "version": edit.epoch,
                "operation": edit.operation,
                "matrix": edit.matrix.iter().flatten().collect::<Vec<_>>(),
            });
            let size = head.to_string().len() + 16;
            let copies = edit.handles.first().is_some_and(|(_, copy)| copy.is_some());
            let mut rows = Vec::new();
            let mut open = false;
            for index in 0..edit.handles.len().max(1) {
                if row < from {
                    row += 1;
                    continue;
                }
                let shown = edit.handles.get(index).map(|(handle, copy)| match copy {
                    Some(copy) => json!([hex(*handle), hex(*copy)]),
                    None => json!(hex(*handle)),
                });
                let more = shown.as_ref().map_or(0, |shown| shown.to_string().len() + 1)
                    + if open { 0 } else { size };
                if bytes + more > MAX_OP_JSON_BYTES && row > from {
                    next = Some(row);
                } else {
                    bytes += more;
                    open = true;
                    rows.extend(shown);
                    row += 1;
                }
                if next.is_some() {
                    break;
                }
            }
            if open {
                let mut head = head;
                head[if copies { "copies" } else { "handles" }] = Value::Array(rows);
                answer.push(head);
            }
            if next.is_some() {
                break 'edits;
            }
        }
        Ok(json!({ "version": version, "complete": complete, "edits": answer, "next": next }))
    })
}

/// Serves `drawing.drawn@1`.
pub(crate) fn drawn(context: &mut OpContext<'_, '_>, request: &OpRequest) -> Result<OpResponse, String> {
    serve(context, request, &["version", "before_save", "before_plot"], |context, args| {
        let version = whole(args, "version")?;
        if let Some(wait) = args.get("before_save") {
            let wait = wait.as_bool().ok_or("\"before_save\" is true or false")?;
            context.session.set_save_waits_for(context.plugin_id, wait);
        }
        if let Some(wait) = args.get("before_plot") {
            let wait = wait.as_bool().ok_or("\"before_plot\" is true or false")?;
            context.session.set_plot_waits_for(context.plugin_id, wait);
        }
        Ok(json!({ "version": context.session.note_plugin_drawn(context.plugin_id, version) }))
    })
}

/// Serves `drawing.marks@1`.
pub(crate) fn marks(context: &mut OpContext<'_, '_>, request: &OpRequest) -> Result<OpResponse, String> {
    serve(context, request, &["clear", "raised", "halo_layers", "model_hidden_layers"], |context, args| {
        let clear = match args.get("clear") {
            None => false,
            Some(clear) => clear.as_bool().ok_or("\"clear\" is true or false")?,
        };
        let raised = match args.get("raised") {
            None => Vec::new(),
            Some(list) => list
                .as_array()
                .and_then(|list| list.iter().map(raised_object).collect())
                .ok_or("\"raised\" is a list of [handle, distance along Z]")?,
        };
        let layers = |key: &str| match args.get(key) {
            None => Ok(clear.then(Vec::new)),
            Some(list) => list
                .as_array()
                .and_then(|list| list.iter().map(|name| name.as_str().map(str::to_owned)).collect())
                .map(Some)
                .ok_or(format!("\"{key}\" is a list of layer names")),
        };
        let halo_layers: Option<Vec<String>> = layers("halo_layers")?;
        let model_hidden_layers = layers("model_hidden_layers")?;
        if clear {
            context.session.forget_raised(context.plugin_id);
        }
        if let Some(layers) = halo_layers {
            context.session.set_halo_layers(context.plugin_id, &layers);
        }
        if let Some(layers) = model_hidden_layers {
            context.session.set_model_hidden_layers(context.plugin_id, &layers);
        }
        let unknown = context.session.note_raised(context.plugin_id, &raised);
        let unknown: Vec<String> = unknown.iter().map(|handle| format!("{:X}", handle.value())).collect();
        Ok(json!({ "unknown": unknown }))
    })
}

fn raised_object(value: &Value) -> Option<(Handle, f64)> {
    let [handle, by] = value.as_array()?.as_slice() else { return None };
    Some((super::reads::parse_handle(handle.as_str()?)?, by.as_f64()?))
}

#[cfg(test)]
#[path = "native_edits_tests.rs"]
mod tests;
