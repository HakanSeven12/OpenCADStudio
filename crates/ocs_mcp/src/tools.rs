//! Tool dispatch: the four facades (`ocs_sessions`, `ocs_read`,
//! `ocs_execute`, `ocs_capture`) plus the intent-tool fallback, and the
//! `resources/read` serving path. Local (non-editor) read ops â€”
//! `entity_schema`, `validate`, `guide`, `hatch_patterns`,
//! `compare_captures`, `tools`, `batch_result` â€” are handled here;
//! everything else forwards to the editor through `bridge::GuiClient`.

use crate::bridge::{
    GuiClient, cached_batch_result, client, hydrate_batch_steps_file, normalize_intent_arguments,
    refresh_client_states, resolve_intent_session, sessions, summarize_batch_response,
};
use crate::capture::{
    TempCaptureFile, manifest_layout_differs, parse_tile_subpath,
    private_capture_dir, read_private_capture, refuse_retired_capture_parameters,
    resolve_tile_base_bounds, serve_tile_resource, spatial_world_bounds,
};
use crate::capture_diff::{CompareCapturesOptions, compare_cached_captures};
use crate::catalog::{EXECUTE_OPS, INSTRUCTIONS, READ_OPS, tool_definitions};
use crate::config::McpConfig;
use crate::error::CallError;
use crate::guides::{guide_resource, guide_resources};
use crate::mcp_ops::{MAX_BATCH_STEPS, validate_execute_request};
use crate::protocol::with_bridge_identity;
use crate::pump::CancelPump;
use crate::resources::{
    ClientResources, ResourceStore, decode_uri_segment, encode_uri_segment,
};
use crate::util::{random_id, required_string};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
pub(crate) fn hatch_patterns_catalog_response(params: &Value) -> Value {
    let name_filter = params["name"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let search_filter = params["search"]
        .as_str()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let patterns: Vec<Value> = ocs_model::display::hatch_patterns::catalog()
        .iter()
        .filter(|entry| {
            if let Some(name) = name_filter {
                return entry.name.eq_ignore_ascii_case(name);
            }
            if let Some(ref needle) = search_filter {
                return entry.name.to_ascii_lowercase().contains(needle)
                    || entry.description.to_ascii_lowercase().contains(needle);
            }
            true
        })
        .map(|entry| {
            let is_solid = matches!(
                entry.gpu,
                ocs_model::display::hatch_model::HatchPattern::Solid
            );
            let mut min_sp = f64::INFINITY;
            let mut max_sp = 0.0_f64;
            for ln in &entry.pat_lines {
                let dy = f64::from(ln.dy).abs();
                if dy.is_finite() && dy > 1e-9 {
                    min_sp = min_sp.min(dy);
                    max_sp = max_sp.max(dy);
                }
            }
            let (base_spacing, max_spacing) = if min_sp.is_finite() {
                (json!(min_sp), json!(max_sp))
            } else {
                (Value::Null, Value::Null)
            };
            json!({
                "name": entry.name,
                "description": entry.description,
                "is_solid": is_solid,
                "line_count": entry.pat_lines.len(),
                "base_spacing": base_spacing,
                "max_spacing": max_spacing,
            })
        })
        .collect();
    json!({
        "ok": true,
        "status": "completed",
        "count": patterns.len(),
        "patterns": patterns,
    })
}

pub(crate) fn preflight_request(request: &Value) -> Value {
    let result =
        required_string(request, "op").and_then(|op| validate_execute_request(request, op));
    match result {
        Ok(validated) => {
            let deferred: Vec<Value> = request["steps"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
                .filter_map(|(index, step)| {
                    step.get("bindings")
                        .map(|bindings| json!({"step":index,"bindings":bindings}))
                })
                .collect();
            json!({"ok":true,"valid":true,"scope":"static","warnings":validated.warnings,"deferred_bindings":deferred,
                "not_checked":["live document revision, handles, blocks, styles and record property write rules","file access, command execution and non-creation geometry operations","values resolved from earlier batch results"],
                "executed":false})
        }
        Err(error) => {
            json!({"ok":false,"valid":false,"scope":"static","executed":false,"code":"validation_failed","error":error})
        }
    }
}

pub(crate) fn compact_state(state: &Value) -> Value {
    let mut compact = Map::new();
    for key in [
        "session_id",
        "document_id",
        "revision",
        "geometry_revision",
        "camera_revision",
        "selection",
        "selection_revision",
        "command",
        "modal",
        "event_cursor",
        "operation",
    ] {
        if let Some(value) = state.get(key) {
            compact.insert(key.into(), value.clone());
        }
    }
    Value::Object(compact)
}

pub(crate) fn response_handles(response: &Value) -> Vec<String> {
    let mut handles = Vec::new();
    if let Some(changes) = response["changes"].as_array() {
        for handle in changes
            .iter()
            .filter_map(|change| change["handle"].as_str())
        {
            if !handles.iter().any(|value| value == handle) {
                handles.push(handle.to_owned());
            }
        }
    }
    handles
}

pub(crate) fn shape_execute_response(
    mut response: Value,
    detail: &str,
    gui: &mut GuiClient,
    pump: &mut CancelPump,
) -> Result<Value, String> {
    if detail == "changed_entities" {
        let handles = response_handles(&response);
        if !handles.is_empty() {
            let entities = gui.request(
                json!({"op":"query","handles":handles,"detail":"geometry","limit":MAX_BATCH_STEPS * 100}),
                30.0,
                pump,
                None,
            )?;
            if let Some(object) = response.as_object_mut() {
                object.insert("changed_entities".into(), entities["entities"].clone());
            }
        }
    }
    if detail == "summary" {
        // One operation's changes as a count: the result names what it made.
        if let Some(changes) = response.as_object_mut().and_then(|object| object.remove("changes")) {
            let count = changes.as_array().map_or(0, Vec::len);
            response["change_count"] = json!(count);
        }
    }
    if detail != "full" {
        if let Some(state) = response.get("state").cloned() {
            if let Some(object) = response.as_object_mut() {
                object.insert("state".into(), compact_state(&state));
            }
        }
    }
    Ok(response)
}


pub(crate) fn read_resource(
    client_id: &str,
    uri: &str,
    clients: &mut HashMap<String, GuiClient>,
    resources: &mut ResourceStore,
    pump: &mut CancelPump,
    mcp_id: Option<&Value>,
) -> Result<Value, String> {
    if let Some(name) = uri.strip_prefix("cad://guides/") {
        return guide_resource(name);
    }
    if !uri.starts_with("cad://") {
        return Err(format!("Unsupported resource URI scheme: {uri}"));
    }
    // Check cached snapshot image: cad://session/{session_id}/snapshot/{hash}.png or latest.png
    if let Some(snapshot) = resources.get_by_uri(client_id, uri) {
        return Ok(json!({
            "contents": [
                {
                    "uri": uri,
                    "mimeType": snapshot.mime_type,
                    "blob": snapshot.data_base64
                }
            ]
        }));
    }
    // Check snapshot metadata json: cad://session/{session_id}/snapshot/{hash}.json
    if uri.ends_with(".json") {
        let png_uri = format!("{}.png", uri.trim_end_matches(".json"));
        if let Some(snapshot) = resources.get_by_uri(client_id, &png_uri) {
            return Ok(json!({
                "contents": [
                    {
                        "uri": uri,
                        "mimeType": "application/json",
                        "text": serde_json::to_string_pretty(&snapshot.metadata)
                            .unwrap_or_else(|_| snapshot.metadata.to_string())
                    }
                ]
            }));
        }
    }
    // Live viewport capture: cad://session/{session_id}/viewport.png, pyramid manifest, tiles, or state.json
    if let Some(rest) = uri.strip_prefix("cad://session/") {
        if let Some((session_id, subpath)) = rest.split_once('/') {
            if subpath == "pyramid/manifest.json" {
                if let Some(manifest) = resources.pyramid_manifest(client_id, session_id) {
                    let text = serde_json::to_string_pretty(manifest)
                        .unwrap_or_else(|_| manifest.to_string());
                    return Ok(json!({
                        "contents": [
                            {
                                "uri": uri,
                                "mimeType": "application/json",
                                "text": text
                            }
                        ]
                    }));
                }
                let mut bounds = [-100.0, -100.0, 100.0, 100.0];
                let mut unit = "Millimeters".to_string();
                if let Some(snap) = resources.latest_snapshot(client_id, session_id) {
                    if let Some(spatial) = snap.metadata.get("_spatial") {
                            if let Some(u) = spatial.get("unit").and_then(Value::as_str) {
                                unit = u.to_string();
                            }
                            if let Some(wb) = spatial.get("world_bounds") {
                                if let (Some(min), Some(max)) = (
                                    wb.get("min").and_then(Value::as_array),
                                    wb.get("max").and_then(Value::as_array),
                                ) {
                                    if min.len() >= 2 && max.len() >= 2 {
                                        if let (Some(x0), Some(y0), Some(x1), Some(y1)) = (
                                            min[0].as_f64(),
                                            min[1].as_f64(),
                                            max[0].as_f64(),
                                            max[1].as_f64(),
                                        ) {
                                            bounds = [x0, y0, x1, y1];
                                        }
                                    }
                                }
                            }
                        }
                    }
                let manifest = ocs_render::tiling::compute_pyramid_manifest(
                    session_id, &unit, bounds, 4, 512,
                );
                let manifest_val = serde_json::to_value(&manifest).map_err(|e| e.to_string())?;
                resources
                    .for_client(client_id)
                    .insert_pyramid_manifest(session_id, manifest_val.clone());
                pump.notify_resources_changed(client_id);
                let text = serde_json::to_string_pretty(&manifest_val)
                    .unwrap_or_else(|_| manifest_val.to_string());
                return Ok(json!({
                    "contents": [
                        {
                            "uri": uri,
                            "mimeType": "application/json",
                            "text": text
                        }
                    ]
                }));
            } else if let Some(layout_rest) = subpath.strip_prefix("layout/") {
                let Some((enc_layout, tail)) = layout_rest.split_once('/') else {
                    return Err(format!("Unsupported layout resource URI: {uri}"));
                };
                let Some(layout) = decode_uri_segment(enc_layout).filter(|s| !s.trim().is_empty())
                else {
                    return Err(format!("Invalid layout encoding in URI: {uri}"));
                };
                if tail == "pyramid/manifest.json" {
                    let manifest = resources
                        .get_layout_manifest(client_id, session_id, &layout)
                        .ok_or_else(|| {
                            format!("No cached pyramid manifest for layout '{layout}'; capture layout '{layout}' first")
                        })?;
                    let text = serde_json::to_string_pretty(manifest)
                        .unwrap_or_else(|_| manifest.to_string());
                    return Ok(json!({
                        "contents": [
                            {
                                "uri": uri,
                                "mimeType": "application/json",
                                "text": text
                            }
                        ]
                    }));
                } else if let Some(trimmed) = tail.strip_prefix("tile/") {
                    if let Some((level, x, y, is_json)) = parse_tile_subpath(trimmed) {
                        return serve_tile_resource(
                            client_id,
                            uri,
                            session_id,
                            Some(&layout),
                            level,
                            x,
                            y,
                            is_json,
                            clients,
                            resources,
                            pump,
                            mcp_id,
                        );
                    }
                }
                return Err(format!("Unsupported layout resource URI: {uri}"));
            } else if let Some(trimmed) = subpath.strip_prefix("tile/") {
                if let Some((level, x, y, is_json)) = parse_tile_subpath(trimmed) {
                    return serve_tile_resource(
                        client_id,
                        uri, session_id, None, level, x, y, is_json, clients, resources, pump,
                        mcp_id,
                    );
                }
            } else if subpath == "viewport.png" {
                let path = private_capture_dir()?.join(format!("ocs-resource-{}.png", random_id()?));
                let _capture_guard = TempCaptureFile(path.clone());
                let req = json!({
                    "op": "capture",
                    "path": path.to_string_lossy(),
                    "scope": "viewport",
                    "max_dimension": 1600,
                });
                let result = client(clients, session_id)?.request(req, 15.0, pump, mcp_id)?;
                if result["ok"].as_bool() != Some(true)
                    || result["status"].as_str() != Some("completed")
                {
                    return Err(result.to_string());
                }
                let bytes = read_private_capture(&path)?;
                drop(_capture_guard);

                let mut hasher = Sha256::new();
                hasher.update(&bytes);
                let hash = ocs_io::io::recovery::hex_digest(hasher.finalize());
                let b64 = BASE64.encode(&bytes);
                let bytes_len = bytes.len();
                let meta = result.get("result").cloned().unwrap_or_else(|| json!({}));

                resources
                    .for_client(client_id)
                    .insert(session_id, &hash, b64.clone(), bytes_len, meta);

                return Ok(json!({
                    "contents": [
                        {
                            "uri": uri,
                            "mimeType": "image/png",
                            "blob": b64
                        }
                    ]
                }));
            } else if subpath == "state.json" {
                let cli = client(clients, session_id)?;
                let state_text = serde_json::to_string_pretty(&cli.state)
                    .unwrap_or_else(|_| cli.state.to_string());
                return Ok(json!({
                    "contents": [
                        {
                            "uri": uri,
                            "mimeType": "application/json",
                            "text": state_text
                        }
                    ]
                }));
            }
        }
    }

    Err(format!("Resource not found: {uri}"))
}

#[cfg(test)]
pub(crate) fn call_tool(
    name: &str,
    arguments: &Value,
    clients: &mut HashMap<String, GuiClient>,
    resources: &mut ResourceStore,
    pump: &mut CancelPump,
    mcp_id: Option<&Value>,
) -> Result<Value, CallError> {
    call_tool_for(
        "stdio",
        name,
        arguments,
        clients,
        resources,
        &McpConfig::snapshot(),
        pump,
        mcp_id,
    )
}

/// Rebuild the dynamic plugin-command layer from the declared commands
/// of the given sessions, broadcasting `tools/list_changed` when the
/// advertised name set actually changed. Sessions that fail to answer
/// contribute nothing (their commands simply are not advertised).
fn refresh_dynamic_catalog(
    clients: &mut HashMap<String, GuiClient>,
    pump: &mut CancelPump,
    session_ids: &[String],
) {
    let mut by_session: Vec<(String, Vec<Value>)> = Vec::new();
    for session_id in session_ids {
        let Ok(gui) = client(clients, session_id) else {
            continue;
        };
        match gui.request(json!({"op": "plugin_commands"}), 2.0, pump, None) {
            Ok(response) => {
                if let Some(commands) = response["commands"].as_array() {
                    by_session.push((session_id.clone(), commands.clone()));
                }
            }
            Err(_) => continue,
        }
    }
    let (tools, routes) = crate::catalog::build_dynamic(&by_session);
    if crate::catalog::Catalog::shared().replace_dynamic(tools, routes) {
        let notification = json!({
            "jsonrpc": "2.0",
            "method": "notifications/tools/list_changed",
            "params": {}
        });
        pump.notify("stdio", notification.clone());
        for session in pump.hub.session_ids() {
            pump.notify(&session, notification.clone());
        }
    }
}

/// Run one generated plugin-command tool on its recorded session, with
/// the same validation, managed guard and compact shaping as the
/// `ocs_execute` facade's `plugin_command` op.
fn execute_generated_plugin_command(
    route: crate::catalog::DynamicRoute,
    arguments: &Value,
    clients: &mut HashMap<String, GuiClient>,
    config: &McpConfig,
    pump: &mut CancelPump,
) -> Result<Value, CallError> {
    let gui = client(clients, &route.session_id)?;
    let mut request = json!({
        "op": "plugin_command",
        "plugin_id": route.plugin_id,
        "command": route.command_id,
        "args": arguments,
    });
    if let Some(object) = request.as_object_mut() {
        object.insert("request_id".into(), Value::String(random_id()?));
    }
    let validation = validate_execute_request(&request, "plugin_command")?;
    gui.guard(
        &config.managed,
        request.as_object_mut().expect("request object"),
        pump,
    )?;
    let mut response = gui.request(request, 30.0, pump, None)?;
    if !validation.warnings.is_empty() {
        if let Some(object) = response.as_object_mut() {
            object.insert(
                "warnings".into(),
                Value::Array(
                    validation
                        .warnings
                        .into_iter()
                        .map(Value::String)
                        .collect(),
                ),
            );
        }
    }
    shape_execute_response(response, "compact", gui, pump).map_err(CallError::from)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn call_tool_for(
    client_id: &str,
    name: &str,
    arguments: &Value,
    clients: &mut HashMap<String, GuiClient>,
    resources: &mut ResourceStore,
    config: &McpConfig,
    pump: &mut CancelPump,
    mcp_id: Option<&Value>,
) -> Result<Value, CallError> {
    if let Some(route) = crate::catalog::Catalog::shared().route(name) {
        return execute_generated_plugin_command(route, arguments, clients, config, pump);
    }
    match name {
        "ocs_sessions" => {
            let launch = arguments["launch_if_none"].as_bool().unwrap_or(true);
            let listed = sessions(launch, config).map_err(CallError::Infra)?;
            refresh_client_states(clients);
            // Listing sessions is also when declared plugin commands are
            // (re)discovered for the dynamic tool layer.
            let mut session_ids: Vec<String> = listed
                .iter()
                .filter_map(|session| session["session_id"].as_str().map(str::to_string))
                .collect();
            let connected: Vec<String> = clients
                .keys()
                .filter(|&id| !session_ids.contains(id))
                .cloned()
                .collect();
            session_ids.extend(connected);
            refresh_dynamic_catalog(clients, pump, &session_ids);
            Ok(Value::Array(listed))
        }
        "ocs_read" => {
            let op = arguments["op"].as_str().unwrap_or("state");
            if !READ_OPS.contains(&op) {
                return Err("Use ocs_execute for mutations".to_string().into());
            }
            if op == "entity_schema" {
                return match arguments["parameters"]["type"].as_str() {
                    Some(kind) => Ok(
                        json!({"ok":true,"schema":ocs_commands::entity_creation::schema(kind)?,"validation":"Use op validate with parameters.request to preflight; live document checks still run on execution."}),
                    ),
                    None => Ok(
                        json!({"ok":true,"types":ocs_commands::entity_creation::TYPES,"aliases":{"Polyline":"LwPolyline"},"next":"Set parameters.type for one creation schema and example."}),
                    ),
                };
            }
            if op == "hatch_patterns" {
                return Ok(hatch_patterns_catalog_response(&arguments["parameters"]));
            }
            if op == "validate" {
                return Ok(preflight_request(&arguments["parameters"]["request"]));
            }
            if op == "guide" {
                let mut result = match arguments["parameters"]["name"].as_str() {
                    Some(name) => guide_resource(name).map_err(CallError::Tool)?,
                    None => json!({"guides":guide_resources()}),
                };
                result["ok"] = json!(true);
                result["status"] = json!("completed");
                return Ok(result);
            }
            if op == "compare_captures" {
                let params = &arguments["parameters"];
                let hash_a = required_string(params, "hash_a")?;
                let hash_b = required_string(params, "hash_b")?;
                let session_hint = arguments["ocs_session_id"].as_str();
                let opts = CompareCapturesOptions {
                    threshold: params["threshold"].as_u64().unwrap_or(0).min(255) as u8,
                    merge_distance: params["merge_distance"].as_u64().unwrap_or(8).clamp(1, 128) as u32,
                    max_regions: params["max_regions"].as_u64().unwrap_or(32).clamp(1, 256) as usize,
                    include_diff_image: params["include_diff_image"].as_bool().unwrap_or(false),
                };
                let (mut response, diff_png, target_session) = {
                    let snap_a = resources
                        .find_snapshot(client_id, hash_a, session_hint)
                        .map_err(CallError::Tool)?;
                    let snap_b = resources
                        .find_snapshot(client_id, hash_b, session_hint)
                        .map_err(CallError::Tool)?;
                    let target_session = session_hint
                        .map(str::to_string)
                        .unwrap_or_else(|| snap_b.session_id.clone());
                    let (resp, png) =
                        compare_cached_captures(snap_a, snap_b, opts).map_err(CallError::Tool)?;
                    (resp, png, target_session)
                };
                if let Some((diff_hash, png_bytes)) = diff_png {
                    let diff_bytes = png_bytes.len();
                    let diff_meta = json!({
                        "kind": "capture_diff",
                        "hash_a": response["hash_a"],
                        "hash_b": response["hash_b"],
                        "changed_pixels": response["changed_pixels"],
                        "changed_bounds": response["changed_bounds"],
                    });
                    let diff_uri = resources.for_client(client_id).insert_with_latest(
                        &target_session,
                        &diff_hash,
                        BASE64.encode(&png_bytes),
                        diff_bytes,
                        diff_meta,
                        false,
                    );
                    pump.notify_resources_changed(client_id);
                    response["diff_uri"] = json!(diff_uri);
                    response["diff_hash"] = json!(diff_hash);
                    response["diff_bytes"] = json!(diff_bytes);
                }
                return Ok(response);
            }
            let session_id = resolve_intent_session(arguments, clients, config)?;
            let session_id = session_id.as_str();
            if matches!(op, "batch_result" | "operation") {
                let request_id = required_string(&arguments["parameters"], "request_id")?;
                // `operation` with a batch's own id reads the batch (#5643).
                let known = clients.get(session_id).is_some_and(|gui| {
                    gui.batches
                        .iter()
                        .any(|batch| batch.id == request_id && batch.client == client_id)
                });
                if known {
                    if let Some(gui) = clients.get_mut(session_id) {
                        gui.refresh_batch_step(client_id, request_id, pump, mcp_id);
                    }
                }
                if op == "batch_result" || known {
                    return cached_batch_result(client_id, clients, session_id, request_id);
                }
            }
            if op == "capture" {
                // The GUI capture op needs a file path and lives behind the
                // ocs_capture tool; agents hitting the bare read op get
                // guidance instead of a cryptic missing-path failure.
                return Ok(json!({
                    "ok": false,
                    "status": "failed",
                    "code": "use_capture_tool",
                    "error": "Viewport captures run through the ocs_capture tool (scope, annotate, tiles). ocs_read exposes capture products already stored as resources, not new captures."
                }));
            }
            if op == "tools" {
                return Ok(json!({
                    "ok": true,
                    "status": "completed",
                    "tools": tool_definitions(),
                    "instructions": INSTRUCTIONS
                }));
            }
            let mut request = arguments["parameters"]
                .as_object()
                .cloned()
                .unwrap_or_default();
            request.insert("op".into(), Value::String(op.into()));
            let gui = client(clients, session_id)?;
            gui.guard(&config.managed, &mut request, pump)?;
            let response = gui.request(Value::Object(request), 30.0, pump, mcp_id)?;
            if matches!(op, "hello" | "capabilities") {
                Ok(with_bridge_identity(response))
            } else {
                Ok(response)
            }
        }
        "ocs_execute" => {
            let session_id = resolve_intent_session(arguments, clients, config)?;
            let session_id = session_id.as_str();
            let mut request = arguments["request"]
                .as_object()
                .cloned()
                .map(Value::Object)
                .ok_or_else(|| "Missing request object".to_string())?;
            let op = required_string(&request, "op")?.to_string();
            if !EXECUTE_OPS.contains(&op.as_str()) {
                return Err(CallError::Tool(format!("Unknown mutation operation: {op}")));
            }
            let request_id = required_string(&request, "request_id")?;
            if request_id.len() > 128 {
                return Err("request_id must not exceed 128 bytes".to_string().into());
            }
            if op == "batch" {
                // Managed mode confines a file of steps before the adapter
                // reads it; the steps are checked one by one as they run.
                if config.managed.managed() {
                    let object = request.as_object_mut().expect("request is an object");
                    crate::mcp_managed::confine_field(&config.managed, object, "steps_file")
                        .map_err(|error| CallError::Tool(format!("managed mode: {error}")))?;
                }
                hydrate_batch_steps_file(&mut request).map_err(CallError::Tool)?;
            }
            let val_res = validate_execute_request(&request, &op)?;
            let is_batch = op == "batch";
            let wait = arguments["wait_seconds"].as_f64().unwrap_or(30.0);
            let detail = arguments["response_detail"].as_str().unwrap_or("compact");
            let gui = client(clients, session_id)?;
            gui.guard(
                &config.managed,
                request.as_object_mut().expect("request is an object"),
                pump,
            )?;
            let mut response = if is_batch {
                gui.execute_batch(&config.managed, client_id, request, wait, pump, mcp_id)?
            } else {
                gui.request(request, wait, pump, mcp_id)?
            };
            if !val_res.warnings.is_empty() {
                if let Some(object) = response.as_object_mut() {
                    object.insert(
                        "warnings".into(),
                        Value::Array(val_res.warnings.into_iter().map(Value::String).collect()),
                    );
                }
            }
            let shaped = if is_batch && detail == "summary" {
                summarize_batch_response(response, session_id)
            } else {
                shape_execute_response(response, detail, gui, pump).map_err(CallError::from)?
            };
            if op == "plugin_reload" && shaped["ok"] == true {
                if let Ok(listed) = sessions(false, config) {
                    let mut ids: Vec<String> = listed
                        .iter()
                        .filter_map(|session| session["session_id"].as_str().map(str::to_string))
                        .collect();
                    let connected: Vec<String> = clients
                        .keys()
                        .filter(|&id| !ids.contains(id))
                        .cloned()
                        .collect();
                    ids.extend(connected);
                    refresh_dynamic_catalog(clients, pump, &ids);
                }
            }
            Ok(shaped)
        }
        "ocs_capture" => {
            let session_id = resolve_intent_session(arguments, clients, config)?;
            let session_id = session_id.as_str();
            let path = private_capture_dir()?.join(format!("ocs-capture-{}.png", random_id()?));
            let _capture_guard = TempCaptureFile(path.clone());
            let scope = arguments["scope"].as_str().unwrap_or("viewport");
            let max_dimension = arguments["max_dimension"].as_u64().unwrap_or(1600);
            let delivery = arguments["delivery"].as_str().unwrap_or("inline");
            refuse_retired_capture_parameters(arguments).map_err(CallError::from)?;
            let tile = arguments.get("tile");
            let want_manifest = arguments["pyramid_manifest"].as_bool().unwrap_or(false);
            let requested_layout = arguments.get("layout").and_then(Value::as_str);
            let requested_renderer = arguments.get("renderer").and_then(Value::as_str);
            let requested_doc_id = arguments.get("document_id").and_then(Value::as_u64);

            if tile.is_some()
                && arguments
                    .get("focus_handles")
                    .and_then(Value::as_array)
                    .is_some_and(|a| !a.is_empty())
            {
                return Err(CallError::Tool(
                    "tile cannot be combined with focus_handles; compute bounds from a capture or supply explicit 'bounds'".to_string(),
                ));
            }

            let mut tile_info: Option<(u32, u32, u32, [f64; 4])> = None;
            if let Some(tile_val) = tile {
                if let (Some(level), Some(x), Some(y)) = (
                    tile_val.get("level").and_then(Value::as_u64),
                    tile_val.get("x").and_then(Value::as_u64),
                    tile_val.get("y").and_then(Value::as_u64),
                ) {
                    let base_bounds = resolve_tile_base_bounds(
                        client_id,
                        arguments,
                        resources,
                        session_id,
                        requested_layout,
                    )
                    .map_err(CallError::Tool)?;
                    let tb = ocs_render::tiling::compute_tile_bounds(
                        base_bounds,
                        level as u32,
                        x as u32,
                        y as u32,
                    )?;
                    tile_info = Some((level as u32, x as u32, y as u32, tb));
                }
            }

            let mut req = json!({
                "op": "capture",
                "path": path.to_string_lossy(),
                "scope": scope,
                "max_dimension": if tile_info.is_some() && arguments.get("max_dimension").is_none() { 512 } else { max_dimension },
            });
            // The client's id wins when supplied (and is echoed back in
            // metadata); otherwise request() mints one for the GUI below.
            if let Some(request_id) = arguments.get("request_id").and_then(Value::as_str) {
                req["request_id"] = json!(request_id);
            }
            if let Some((_, _, _, tb)) = tile_info {
                req["view"] = json!("region");
                req["bounds"] = json!(tb);
            } else {
                if let Some(view) = arguments.get("view").and_then(Value::as_str) {
                    req["view"] = json!(view);
                }
                if let Some(bounds) = arguments.get("bounds").and_then(Value::as_array) {
                    req["bounds"] = json!(bounds);
                }
            }
            if let Some(focus) = arguments.get("focus_handles").and_then(Value::as_array) {
                req["focus_handles"] = json!(focus);
            }
            if let Some(hl) = arguments.get("highlight_handles").and_then(Value::as_array) {
                req["highlight_handles"] = json!(hl);
            }
            if let Some(annotate) = arguments.get("annotate").and_then(Value::as_bool) {
                req["annotate"] = json!(annotate);
            }
            if let Some(include_spatial) = arguments.get("include_spatial").and_then(Value::as_bool)
            {
                req["include_spatial"] = json!(include_spatial);
            }
            if let Some(fit_layer) = arguments.get("fit_layer").and_then(Value::as_str) {
                req["fit_layer"] = json!(fit_layer);
            }
            if let Some(visible_layers) = arguments.get("visible_layers").and_then(Value::as_array)
            {
                req["visible_layers"] = json!(visible_layers);
            }
            if let Some(layout) = requested_layout {
                req["layout"] = json!(layout);
            }
            if let Some(aspect_fit) = arguments.get("aspect_fit").and_then(Value::as_bool) {
                req["aspect_fit"] = json!(aspect_fit);
            }
            if let Some(renderer) = requested_renderer {
                req["renderer"] = json!(renderer);
            }
            if let Some(document_id) = requested_doc_id {
                req["document_id"] = json!(document_id);
            }
            let result = client(clients, session_id)?.request(req, 30.0, pump, mcp_id)?;
            if result["ok"].as_bool() != Some(true)
                || result["status"].as_str() != Some("completed")
            {
                // Failed capture response from the GUI: retryable, stays Tool.
                return Err(result.to_string().into());
            }
            let targets_other_doc = requested_doc_id.is_some_and(|doc_id| {
                clients
                    .get(session_id)
                    .and_then(|c| c.state["document_id"].as_u64())
                    .is_some_and(|active_id| active_id != doc_id)
            });
            let bytes = read_private_capture(&path).map_err(CallError::from)?;
            drop(_capture_guard);
            let saved_output_path = if let Some(out) = arguments
                .get("output_path")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let out_path = PathBuf::from(out);
                if let Some(parent) = out_path.parent().filter(|p| !p.as_os_str().is_empty()) {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        CallError::Tool(format!(
                            "Failed to create parent directory for output_path '{out}': {e}"
                        ))
                    })?;
                }
                std::fs::write(&out_path, &bytes).map_err(|e| {
                    CallError::Tool(format!("Failed to write output_path '{out}': {e}"))
                })?;
                Some(out.to_string())
            } else {
                None
            };
            let mut meta = result.get("result").cloned().unwrap_or_else(|| json!({}));
            if let Some(obj) = meta.as_object_mut() {
                obj.remove("path");
                if let Some(out) = saved_output_path {
                    obj.insert("output_path".into(), Value::String(out));
                }
                if let Some(request_id) = arguments["request_id"].as_str() {
                    obj.insert("request_id".into(), Value::String(request_id.into()));
                }
            }

            let mut hasher = Sha256::new();
            hasher.update(&bytes);
            let hash = ocs_io::io::recovery::hex_digest(hasher.finalize());
            let b64 = BASE64.encode(&bytes);
            let bytes_len = bytes.len();

            let uri = resources.for_client(client_id).insert_with_latest(
                session_id,
                &hash,
                b64.clone(),
                bytes_len,
                meta.clone(),
                !targets_other_doc,
            );
            pump.notify_resources_changed(client_id);
            if let Some(obj) = meta.as_object_mut() {
                obj.insert("uri".into(), Value::String(uri.clone()));
                if !targets_other_doc {
                    obj.insert(
                        "latest_uri".into(),
                        Value::String(format!("cad://session/{session_id}/snapshot/latest.png")),
                    );
                }
                obj.insert("hash".into(), Value::String(hash.clone()));
                obj.insert("bytes".into(), Value::from(bytes_len));
            }

            let effective_layout = meta
                .get("layout")
                .and_then(Value::as_str)
                .or(requested_layout)
                .map(str::to_string);
            let tile_layout = requested_layout.and(effective_layout.as_deref());

            let mut final_uri = uri.clone();
            if let Some((level, x, y, tb)) = tile_info {
                let tile_uri = ClientResources::tile_uri_for(session_id, tile_layout, level, x, y);
                let manifest_uri = ClientResources::manifest_uri_for(session_id, tile_layout);
                final_uri = tile_uri.clone();
                let pyr = json!({
                    "level": level,
                    "x": x,
                    "y": y,
                    "tile_world_bounds": tb,
                    "tile_uri": tile_uri,
                    "manifest_uri": manifest_uri,
                });
                if let Some(obj) = meta.as_object_mut() {
                    obj.insert("pyramid".into(), pyr);
                    obj.insert("uri".into(), Value::String(final_uri.clone()));
                }
                if !targets_other_doc {
                    resources.for_client(client_id).insert_tile_for_layout(
                        session_id,
                        tile_layout,
                        level,
                        x,
                        y,
                        b64.clone(),
                        bytes_len,
                        meta.clone(),
                    );
                }
            }

            let needs_manifest = if let Some(eff_lay) = tile_layout {
                want_manifest
                    || (!targets_other_doc
                        && tile_info.is_none()
                        && resources.get_layout_manifest(client_id, session_id, eff_lay).is_none())
            } else {
                let manifest_stale = manifest_layout_differs(
                    resources.pyramid_manifest(client_id, session_id),
                    effective_layout.as_deref(),
                );
                want_manifest
                    || (!targets_other_doc
                        && tile_info.is_none()
                        && (!resources.has_pyramid_manifest(client_id, session_id)
                            || manifest_stale))
            };
            if needs_manifest {
                let bounds = spatial_world_bounds(&meta).unwrap_or([-100.0, -100.0, 100.0, 100.0]);
                let unit = meta
                    .get("_spatial")
                    .and_then(|s| s.get("unit"))
                    .and_then(Value::as_str)
                    .unwrap_or("Millimeters")
                    .to_string();
                let manifest = ocs_render::tiling::compute_pyramid_manifest(
                    session_id, &unit, bounds, 4, 512,
                );
                if let Ok(mut manifest_val) = serde_json::to_value(&manifest) {
                    if let Some(renderer) = meta
                        .get("renderer")
                        .and_then(Value::as_str)
                        .or(requested_renderer)
                    {
                        if let Some(obj) = manifest_val.as_object_mut() {
                            obj.insert("renderer".into(), Value::String(renderer.to_string()));
                        }
                    }
                    let manifest_for_meta = if let Some(eff_lay) = tile_layout {
                        if !targets_other_doc {
                            resources.for_client(client_id).insert_layout_manifest(session_id, eff_lay, manifest_val);
                            resources.get_layout_manifest(client_id, session_id, eff_lay).cloned()
                        } else {
                            let enc = encode_uri_segment(eff_lay);
                            if let Some(obj) = manifest_val.as_object_mut() {
                                obj.insert("layout".into(), Value::String(eff_lay.to_string()));
                                obj.insert(
                                    "tile_uri_template".into(),
                                    Value::String(format!(
                                        "cad://session/{session_id}/layout/{enc}/tile/{{level}}/{{x}}/{{y}}.png"
                                    )),
                                );
                            }
                            Some(manifest_val)
                        }
                    } else {
                        if let Some(layout) = effective_layout.as_deref() {
                            if let Some(obj) = manifest_val.as_object_mut() {
                                obj.insert("layout".into(), Value::String(layout.to_string()));
                            }
                        }
                        if !targets_other_doc {
                            resources.for_client(client_id).insert_pyramid_manifest(session_id, manifest_val.clone());
                        }
                        Some(manifest_val)
                    };
                    if want_manifest {
                        if let Some(mval) = manifest_for_meta {
                            if let Some(obj) = meta.as_object_mut() {
                                obj.insert("pyramid_manifest".into(), mval);
                            }
                        }
                    }
                }
            }

            match delivery {
                "resource" => Ok(json!({
                    "$resource": {
                        "uri": final_uri,
                        "mimeType": "image/png",
                        "hash": hash,
                        "bytes": bytes_len,
                    },
                    "metadata": meta,
                })),
                "both" => Ok(json!({
                    "$image": b64,
                    "$resource": {
                        "uri": final_uri,
                        "mimeType": "image/png",
                        "hash": hash,
                        "bytes": bytes_len,
                    },
                    "metadata": meta,
                })),
                _ => Ok(json!({
                    "$image": b64,
                    "metadata": meta,
                })),
            }
        }
        _ => {
            let Some(descriptor) = crate::mcp_intent::find_descriptor(name) else {
                // Backstop: the dispatcher rejects unknown names first with -32602.
                return Err(CallError::Tool(format!("Unknown tool: {name}")));
            };
            let normalized = normalize_intent_arguments(name, arguments, clients, config)?;
            let session_id = normalized["ocs_session_id"]
                .as_str()
                .ok_or_else(|| CallError::Tool("missing normalized ocs_session_id".to_string()))?;
            let (facade, facade_arguments) =
                crate::mcp_intent::facade_arguments(descriptor, &normalized, session_id, None);
            call_tool_for(
                client_id,
                facade,
                &facade_arguments,
                clients,
                resources,
                config,
                pump,
                mcp_id,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::{BatchExecution, Descriptor};
    use crate::tasks::TaskStore;
    use std::collections::VecDeque;
    use crate::bridge::{batch_result, trim_batches};
    use crate::catalog::read_output_schema;
    use crate::guides::GUIDES;
    use crate::protocol::handle_message;
    use crate::testsupport::*;
    #[test]
    fn every_intent_dispatches_through_its_existing_facade() {
        for descriptor in crate::mcp_intent::DESCRIPTORS {
            let mut arguments = descriptor
                .op
                .map(|op| {
                    let example: Value = serde_json::from_str(op.example).unwrap();
                    let mut example = example.as_object().unwrap().clone();
                    example.remove("op");
                    for alias in descriptor.aliases {
                        if let Some(value) = example.remove(alias.backing) {
                            example.insert(alias.public.to_string(), value);
                        }
                    }
                    Value::Object(example)
                })
                .unwrap_or_else(|| json!({}));
            arguments["ocs_session_id"] = json!("offline");
            if descriptor.kind == crate::mcp_intent::IntentKind::Execute {
                arguments["request_id"] = json!("caller-id");
            }
            let error = call_tool(
                descriptor.name,
                &arguments,
                &mut HashMap::new(),
                &mut ResourceStore::default(),
                &mut detached_pump(),
                None,
            )
            .unwrap_err();
            assert!(
                matches!(error, CallError::Infra(_)),
                "{} did not reach its facade: {error:?}",
                descriptor.name
            );
        }
    }

    #[test]
    fn intent_execute_keeps_facade_request_id_validation() {
        let error = call_tool(
            "ocs_run",
            &json!({"ocs_session_id":"offline","command":"LINE","request_id":""}),
            &mut HashMap::new(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
            None,
        )
        .unwrap_err();
        assert!(matches!(error, CallError::Tool(message) if message == "Missing request_id"));
    }

    #[test]
    fn infrastructure_failures_are_marked_infra() {
        // A session id matching no live GUI is bridge/GUI infrastructure,
        // not a tool-domain error: must route to -32603, not isError text.
        let mut clients = HashMap::new();
        let mut resources = ResourceStore::default();
        let err = call_tool(
            "ocs_read",
            &json!({"ocs_session_id":"00000000","op":"state"}),
            &mut clients,
            &mut resources,
            &mut detached_pump(),
            None,
        )
        .unwrap_err();
        assert!(matches!(err, CallError::Infra(_)), "got {err:?}");
    }

    #[test]
    fn entity_schemas_and_preflight_are_local_and_never_dispatch() {
        let mut clients = HashMap::new();
        let mut resources = ResourceStore::default();
        let mut call = |op: &str, parameters: Value| {
            call_tool(
                "ocs_read",
                &json!({"op":op,"parameters":parameters}),
                &mut clients,
                &mut resources,
                &mut detached_pump(),
                None,
            )
            .unwrap()
        };
        let catalog = call("entity_schema", json!({}));
        assert_eq!(
            catalog["types"].as_array().unwrap().len(),
            ocs_commands::entity_creation::TYPES.len()
        );
        assert!(catalog.get("schema").is_none());
        let circle = call("entity_schema", json!({"type":"Circle"}));
        assert_eq!(
            circle["schema"]["required"],
            json!(["type", "center", "radius"])
        );
        let request = json!({"op":"entities_create","entities":[{"type":"Circle","center":[0,0],"radius":2}]});
        let validated = call("validate", json!({"request":request}));
        assert_eq!(validated["valid"], true);
        assert_eq!(validated["executed"], false);
        assert_eq!(validated["scope"], "static");
        ocs_base::schema_validation::validate_shape(&read_output_schema(), &validated, "").unwrap();
        let invalid = call(
            "validate",
            json!({"request":{"op":"entities_create","entities":[{"type":"Circle","center":["bad",0],"radius":2}]}}),
        );
        assert_eq!(invalid["valid"], false);
        assert!(
            invalid["error"]
                .as_str()
                .unwrap()
                .contains("/entities/0/center/0")
        );
        assert!(clients.is_empty());
        assert!(resources.clients.values().all(|r| r.latest.is_empty()));
        let rejected = call_tool(
            "ocs_execute",
            &json!({"ocs_session_id":"offline","request":{"op":"entities_create","request_id":"invalid","entities":[{"type":"Circle","center":[0,0],"radius":-1}]}}),
            &mut clients,
            &mut resources,
            &mut detached_pump(),
            None,
        );
        assert!(rejected.is_err());
        assert!(clients.is_empty());
    }

    #[test]
    fn preflight_checks_nested_data_envelopes_and_deferred_bindings() {
        let malformed = json!({"op":"set_properties","collection":"entities","handle":"A","updates":[{"path":123,"value":"Walls"}]});
        let error = preflight_request(&malformed);
        assert_eq!(error["valid"], false);
        assert!(error["error"].as_str().unwrap().contains("/updates/0/path"));
        for request in [
            json!({"op":"run","cmd":"LINE","document_id":-1}),
            json!({"op":"run","cmd":"LINE","request_id":""}),
            json!({"op":"run","cmd":"LINE","selection":[42]}),
            json!({"op":"not_an_operation"}),
        ] {
            assert_eq!(preflight_request(&request)["valid"], false);
        }
        let batch = json!({"op":"batch","steps":[{"op":"run","cmd":"LINE"},{"op":"group_create","name":"Walls","bindings":{"handles":{"step":0,"path":"/result/handles"}}}]});
        let validated = preflight_request(&batch);
        assert_eq!(validated["valid"], true);
        assert_eq!(validated["deferred_bindings"][0]["step"], 1);
        assert!(!validated["not_checked"].as_array().unwrap().is_empty());
        let mut invalid = batch;
        invalid["steps"][1]["bindings"]["handles"]["step"] = json!(1);
        assert_eq!(preflight_request(&invalid)["valid"], false);
    }

    #[test]
    fn read_tool_rejects_mutations_before_connecting() {
        let mut clients = HashMap::new();
        let called = handle_message(
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"ocs_read","arguments":{"ocs_session_id":"missing","op":"save"}}}),
            &mut clients,
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(called["result"]["isError"], true);
    }

    #[test]
    fn read_op_capture_points_at_the_capture_tool() {
        // ocs_read advertises "capture" but the GUI op needs a file path;
        // agents hitting it bare get guidance, not a cryptic failure.
        let guided = call_tool(
            "ocs_read",
            &json!({"ocs_session_id":"s","op":"capture"}),
            &mut HashMap::new(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
            None,
        )
        .unwrap();
        assert_eq!(guided["ok"], false);
        assert!(guided["error"].as_str().unwrap().contains("ocs_capture"));
    }

    #[test]
    fn execute_requires_a_visible_request_id() {
        let mut clients = HashMap::new();
        let called = handle_message(
            json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"ocs_execute","arguments":{"ocs_session_id":"missing","request":{"op":"undo"}}}}),
            &mut clients,
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(called["result"]["isError"], true);
        assert!(called["result"].get("structuredContent").is_none());
        assert!(
            called["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("request_id")
        );
    }

    #[test]
    fn execute_errors_explain_missing_operation_fields() {
        let mut clients = HashMap::new();
        let called = handle_message(
            json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"ocs_execute","arguments":{"ocs_session_id":"missing","request":{"op":"run","request_id":"run-1"}}}}),
            &mut clients,
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(called["result"]["isError"], true);
        assert!(called["result"].get("structuredContent").is_none());
        let error = called["result"]["content"][0]["text"].as_str().unwrap();
        assert!(error.contains("Missing cmd"), "{error}");
        assert!(error.contains("LINE 0,0 10,10"), "{error}");
    }

    #[test]
    fn guides_are_discoverable_without_a_gui_session() {
        assert!(INSTRUCTIONS.len() < 1200);
        assert!(INSTRUCTIONS.contains("state.command.accepts"));
        assert!(INSTRUCTIONS.contains("never replay a mutation"));
        let mut clients = HashMap::new();
        let mut resources = ResourceStore::default();
        let listed = handle_message(
            json!({"jsonrpc":"2.0","id":1,"method":"resources/list"}),
            &mut clients,
            &mut TaskStore::default(),
            &mut resources,
            &mut detached_pump(),
        )
        .unwrap();
        let tool_list = call_tool(
            "ocs_read",
            &json!({"ocs_session_id":"offline","op":"guide"}),
            &mut clients,
            &mut resources,
            &mut detached_pump(),
            None,
        )
        .unwrap();
        assert_eq!(tool_list["guides"].as_array().unwrap().len(), GUIDES.len());
        for (name, _, text) in GUIDES {
            let uri = format!("cad://guides/{name}");
            assert!(
                listed["result"]["resources"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|r| r["uri"] == uri)
            );
            let resource = read_resource(
                "stdio",
                &uri,
                &mut clients,
                &mut resources,
                &mut detached_pump(),
                None,
            )
            .unwrap();
            assert_eq!(resource["contents"][0]["text"], *text);
            let tool = call_tool(
                "ocs_read",
                &json!({"ocs_session_id":"offline","op":"guide","parameters":{"name":name}}),
                &mut clients,
                &mut resources,
                &mut detached_pump(),
                None,
            )
            .unwrap();
            assert_eq!(tool["contents"], resource["contents"]);
            assert_eq!(tool["ok"], true);
            assert_eq!(tool_list["ok"], true);
        }
        assert!(
            read_resource(
                "stdio",
                "cad://guides/missing",
                &mut clients,
                &mut resources,
                &mut detached_pump(),
                None
            )
            .is_err()
        );
        assert!(clients.is_empty());
    }

    #[test]
    fn read_op_tools_returns_current_schemas_and_instructions() {
        let mut clients = HashMap::new();
        let mut resources = ResourceStore::default();
        let req = json!({
            "name": "ocs_read",
            "arguments": {
                "ocs_session_id": "test_session",
                "op": "tools"
            }
        });
        let result = call_tool(
            "ocs_read",
            &req["arguments"],
            &mut clients,
            &mut resources,
            &mut detached_pump(),
            None,
        )
        .expect("ocs_read op: tools must succeed");
        assert_eq!(result["ok"], true);
        assert!(result["tools"].is_array());
        assert!(result["instructions"].is_string());
    }

    #[test]
    fn validates_batch_steps_and_compacts_state() {
        let batch = json!({
            "op":"batch",
            "request_id":"draw",
            "steps":[{"op":"run","cmd":"LINE 0,0 10,0"},{"op":"run","cmd":"CIRCLE 5,5 2"}]
        });
        assert!(validate_execute_request(&batch, "batch").is_ok());
        let invalid = json!({
            "op":"batch",
            "request_id":"draw",
            "steps":[{"op":"run","request_id":"nested","cmd":"LINE 0,0 10,0"}]
        });
        assert!(
            validate_execute_request(&invalid, "batch")
                .unwrap_err()
                .contains("omit request_id")
        );

        let compact = compact_state(&json!({
            "session_id":"s","document_id":3,"revision":4,"geometry_revision":5,
            "camera_revision":6,"selection":[],"command":null,"documents":[1,2,3],
            "camera":{"distance":100.0},"event_cursor":7
        }));
        assert_eq!(compact["revision"], 4);
        assert!(compact.get("camera").is_none());
        assert!(compact.get("documents").is_none());
    }

    #[test]
    fn batch_details_are_read_only_session_scoped_and_expire() {
        let batch = BatchExecution {
            client: "stdio".into(),
            id: "b1".into(),
            request: json!({"op":"batch","request_id":"b1","steps":[{"op":"run","cmd":"LINE 0,0 1,1"}]}),
            steps: vec![json!({"op":"run","cmd":"LINE 0,0 1,1"})],
            next: 0,
            active: Some("step1".into()),
            pending: Some(
                json!({"step":0,"op":"run","status":"running","result":{"prompt":"Pick point"},"warnings":["notice"]}),
            ),
            results: vec![],
            changes: vec![],
            state: Some(json!({"revision":4,"command":{"accepts":["point"]}})),
            terminal: None,
            atomic: false,
            tx_id: None,
            tx_open: false,
            rolled_back: false,
            require_checked: false,
            expect_checked: false,
            failure: None,
            tx_commit_result: None,
        };
        let running = batch_result(&batch, "running", true);
        let summary = summarize_batch_response(running.clone(), "s1");
        assert_eq!(summary["active_step"], running["active_step"]);
        assert_eq!(summary["state"]["command"]["accepts"], json!(["point"]));
        let mut clients = HashMap::new();
        clients.insert(
            "s1".into(),
            GuiClient {
                descriptor: Descriptor {
                    session_id: "s1".into(),
                    port: 0,
                    token: String::new(),
                    pid: None,
                },
                state: json!({}),
                client_id: "test".into(),
                batches: VecDeque::new(),
                inflight: HashMap::new(),
                dismissed: VecDeque::new(),
                conn: None,
            },
        );
        clients.get_mut("s1").unwrap().batches.push_back(batch);
        assert_eq!(cached_batch_result("stdio", &clients, "s1", "b1").unwrap(), running);
        assert_eq!(clients["s1"].batches[0].next, 0);
        let mut batch = clients.get_mut("s1").unwrap().batches.pop_front().unwrap();
        batch.next = 1;
        batch.active = None;
        batch.pending = None;
        batch.results = vec![
            json!({"step":0,"op":"run","ok":true,"status":"completed","result":{"handles":["A"]}}),
        ];
        let full = batch_result(&batch, "completed", true);
        for detail in ["compact", "full"] {
            let response = shape_execute_response(
                full.clone(),
                detail,
                clients.get_mut("s1").unwrap(),
                &mut detached_pump(),
            )
            .unwrap();
            assert_eq!(response["results"], full["results"]);
            assert_eq!(response["changes"], full["changes"]);
        }
        batch.terminal = Some(full.clone());
        clients.get_mut("s1").unwrap().batches.push_back(batch);
        let summary = summarize_batch_response(full.clone(), "s1");
        let read = |clients: &mut HashMap<String, GuiClient>, args: &Value| {
            call_tool(
                "ocs_read",
                args,
                clients,
                &mut ResourceStore::default(),
                &mut detached_pump(),
                None,
            )
        };
        assert_eq!(
            read(&mut clients, &summary["details"]["arguments"]).unwrap(),
            full
        );
        assert_eq!(clients["s1"].batches[0].terminal, Some(full.clone()));
        let mut wrong_session = summary["details"]["arguments"].clone();
        wrong_session["ocs_session_id"] = json!("s2");
        assert!(read(&mut clients, &wrong_session).is_err());
        assert_eq!(clients.len(), 1);
        // Idempotent replay still returns the complete cached result.
        let request = clients["s1"].batches[0].request.clone();
        assert_eq!(
            clients
                .get_mut("s1")
                .unwrap()
                .execute_batch(&crate::mcp_managed::Mode::Free, "stdio", request, 0.0, &mut detached_pump(), None)
                .unwrap(),
            full
        );
        for i in 0..64 {
            clients
                .get_mut("s1")
                .unwrap()
                .batches
                .push_back(BatchExecution {
                    client: "stdio".into(),
                    id: format!("other-{i}"),
                    request: json!({}),
                    steps: vec![],
                    next: 0,
                    active: None,
                    pending: None,
                    results: vec![],
                    changes: vec![],
                    state: None,
                    terminal: None,
                    atomic: false,
                    tx_id: None,
                    tx_open: false,
                    rolled_back: false,
                    require_checked: false,
                    expect_checked: false,
                    failure: None,
                    tx_commit_result: None,
                });
        }
        trim_batches(&mut clients.get_mut("s1").unwrap().batches);
        assert!(read(&mut clients, &summary["details"]["arguments"]).is_err());
    }
}

#[cfg(test)]
mod dynamic_catalog_tests {
    use super::*;
    use crate::bridge::Descriptor;
    use crate::catalog::Catalog;
    use crate::protocol::handle_message;
    use crate::tasks::TaskStore;
    use crate::testsupport::*;
    use serial_test::serial;
    use std::collections::{HashMap, VecDeque};
    use std::io::{BufRead, BufReader, Write};

    #[test]
    #[serial]
    fn generated_plugin_tools_are_listed_routed_and_announced() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (calls_tx, calls_rx) = std::sync::mpsc::channel::<String>();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 {
                    break;
                }
                let reply: &[u8] = if line.contains(r#""plugin_commands""#) {
                    b"{\"ok\":true,\"commands\":[{\"plugin\":\"test.civil.plugin\",\"id\":\"test.make_point\",\"title\":\"Make Point\",\"kind\":\"HostOp\",\"op\":\"opencad.civil.point\",\"input_schema\":{\"type\":\"object\",\"properties\":{\"kind\":{\"type\":\"string\"}},\"required\":[\"kind\"],\"additionalProperties\":false}}, {\"plugin\":\"test.civil.plugin\",\"id\":\"test.rebuild_surface\",\"title\":\"Rebuild Surface\",\"kind\":\"Recipe\",\"op\":null,\"input_schema\":{\"type\":\"object\",\"properties\":{}}}, {\"plugin\":\"test.civil.plugin\",\"id\":\"test.spawn_dialog\",\"title\":\"Spawn Dialog\",\"kind\":\"Command\",\"op\":null,\"input_schema\":{\"type\":\"object\"}}]}\n"
                } else if line.contains(r#""plugin_command""#) {
                    let _ = calls_tx.send(line.clone());
                    b"{\"ok\":true,\"status\":\"completed\",\"result\":{\"made\":1},\"state\":{\"document_id\":1,\"revision\":3}}\n"
                } else {
                    b"{\"ok\":true,\"status\":\"completed\",\"state\":{\"document_id\":1,\"revision\":3}}\n"
                };
                if stream.write_all(reply).is_err() {
                    break;
                }
            }
        });
        let mut clients: HashMap<String, GuiClient> = HashMap::new();
        clients.insert(
            "s1".to_string(),
            GuiClient {
                descriptor: Descriptor {
                    session_id: "s1".into(),
                    port,
                    token: "t".into(),
                    pid: None,
                },
                state: json!({"document_id": 1, "revision": 3}),
                client_id: "test".into(),
                batches: VecDeque::new(),
                inflight: HashMap::new(),
                dismissed: VecDeque::new(),
                conn: None,
            },
        );
        let mut pump = detached_pump();
        refresh_dynamic_catalog(&mut clients, &mut pump, &["s1".to_string()]);
        // The name set changed: exactly one stdio list_changed is queued.
        let changes: Vec<&Value> = pump
            .outbox
            .iter()
            .filter(|(client, _)| client == "stdio")
            .map(|(_, notification)| notification)
            .collect();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0]["method"], "notifications/tools/list_changed");

        let listed = handle_message(
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
            &mut clients,
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        let tools = listed["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"ocs_cmd_test_civil_plugin_test_make_point"), "{names:?}");
        assert!(names.contains(&"ocs_cmd_test_civil_plugin_test_rebuild_surface"));
        assert!(
            !names.contains(&"ocs_cmd_test_civil_plugin_test_spawn_dialog"),
            "Command-kind commands are not generated: {names:?}"
        );
        assert_eq!(tools.len(), 24, "22 static + 2 generated");

        let called = handle_message(
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "ocs_cmd_test_civil_plugin_test_make_point", "arguments": {"kind": "cogo_point"}}}),
            &mut clients,
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(
            called["result"]["structuredContent"]["result"]["made"],
            1,
            "{called}"
        );
        let sent: Value = serde_json::from_str(&calls_rx.recv().unwrap()).unwrap();
        assert_eq!(sent["op"], "plugin_command");
        assert_eq!(sent["plugin_id"], "test.civil.plugin");
        assert_eq!(sent["command"], "test.make_point");
        assert_eq!(sent["args"]["kind"], "cogo_point");

        // Leave the shared catalog as found.
        Catalog::shared().replace_dynamic(Vec::new(), HashMap::new());
        drop(clients);
        server.join().unwrap();
    }
}

#[cfg(test)]
mod resources_changed_tests {
    use super::*;
    use crate::protocol::handle_message;
    use crate::tasks::TaskStore;
    use crate::testsupport::*;
    use std::io::Cursor;

    fn png_b64(pixels: &[[u8; 4]], width: u32, height: u32) -> String {
        let mut img = image::RgbaImage::new(width, height);
        for (index, pixel) in pixels.iter().enumerate() {
            img.put_pixel(
                index as u32 % width,
                index as u32 / width,
                image::Rgba(*pixel),
            );
        }
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        BASE64.encode(&bytes)
    }

    #[test]
    fn compare_diff_insert_notifies_resources_changed() {
        let mut resources = ResourceStore::default();
        let a = png_b64(&[[0, 0, 0, 255]; 64], 8, 8);
        let mut changed = vec![[0u8, 0, 0, 255]; 64];
        changed[0] = [255, 0, 0, 255];
        let b = png_b64(&changed, 8, 8);
        resources.insert("s1", "aaaa111122223333", a, 10, json!({}));
        resources.insert("s1", "bbbb444455556666", b, 10, json!({}));
        let mut pump = detached_pump();
        let called = handle_message(
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "ocs_read", "arguments": {"op": "compare_captures", "parameters": {"hash_a": "aaaa111122223333", "hash_b": "bbbb444455556666", "include_diff_image": true}}}}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut resources,
            &mut pump,
        )
        .unwrap();
        assert_eq!(called["result"]["structuredContent"]["ok"], true, "{called}");
        assert!(called["result"]["structuredContent"]["diff_uri"].as_str().is_some());
        let drained = pump.drain_outbox();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0]["method"], "notifications/resources/list_changed");
    }
}
