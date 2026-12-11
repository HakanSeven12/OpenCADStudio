//! MCP/JSON-RPC protocol layer: handshake and discovery, legacy-vs-modern
//! result envelopes, error-code eras, `tools/call` rendering, and the
//! modern tasks extension. This layer is pure message translation â€” it
//! owns no session state; `server.rs` holds the state and feeds messages
//! here, and transports never see protocol shapes.
//!
//! Task polls take an operation fast path for single-op execute tasks
//! (one editor `operation` poll by request id, no re-validation or
//! re-dispatch); batch and capture tasks fall back to re-issuing the
//! retained call with a zero wait. A bridge completion report can replace
//! both without changing this layer's shapes.

use crate::catalog::{Catalog, INSTRUCTIONS, available_tool_names, tool_schema_digest};
use crate::config::McpConfig;
use crate::error::CallError;
use crate::bridge::{client, resolve_intent_session};
use crate::guides::{GUIDES, guide_prompt, guide_prompts, guide_resources};
use crate::mcp::{GuiClient, call_tool_for, descriptors, normalize_intent_arguments, read_resource};
use crate::pump::CancelPump;
use crate::resources::ResourceStore;
use crate::tools::shape_execute_response;
use crate::tasks::{McpTask, TASK_TTL_MS, TaskStore};
use crate::util::{iso8601_now, random_id};
use serde_json::{Value, json};
use std::collections::HashMap;

pub(crate) const PROTOCOL_VERSION: &str = "2025-11-25";
pub(crate) const MODERN_PROTOCOL_VERSION: &str = "2026-07-28";

pub(crate) const CACHE_TTL_MS: u64 = 3_600_000;
/// Freshness for resources/*, which vary as sessions open and snapshots
/// land. Tools and discovery are static by comparison, so they keep the hour.
pub(crate) const RESOURCE_TTL_MS: u64 = 60_000;
/// Era-aware rendering. On the modern protocol the structured content is
/// first-class, so the text copy is truncated to a summary instead of
/// sending every result twice on the wire (large reads are megabytes).
/// Legacy clients, and error results (which carry no structured content
/// to fall back on), always keep the full text.
pub(crate) fn tool_result_era(value: Value, modern: bool) -> Value {
    if value.get("$resource").is_some() || value.get("$image").is_some() {
        let mut content = Vec::new();
        if let Some(res) = value.get("$resource") {
            let uri = res["uri"].as_str().unwrap_or("");
            content.push(json!({
                "type": "text",
                "text": format!("Captured viewport to MCP resource: {uri}")
            }));
            content.push(json!({
                "type": "resource_link",
                "name": "Captured viewport",
                "uri": uri,
                "mimeType": res["mimeType"].as_str().unwrap_or("image/png")
            }));
        }
        if let Some(meta) = value.get("metadata") {
            let meta_text = serde_json::to_string_pretty(meta).unwrap_or_else(|_| meta.to_string());
            content.push(json!({"type":"text","text":meta_text}));
        }
        if let Some(image) = value.get("$image").and_then(Value::as_str) {
            content.push(json!({"type":"image","data":image,"mimeType":"image/png"}));
        }
        let structured = value.get("metadata").cloned().unwrap_or_else(|| json!({}));
        return json!({
            "content": content,
            "structuredContent": structured,
            "isError": false
        });
    }
    let is_err = value["ok"].as_bool() == Some(false);
    let text = if modern && !is_err {
        let full = value.to_string();
        if full.chars().count() <= 240 {
            full
        } else {
            format!("{}…", full.chars().take(240).collect::<String>())
        }
    } else {
        value.to_string()
    };
    let mut result = json!({
        "content":[{"type":"text","text":text}],
        "isError": is_err,
    });
    // Strict clients validate structuredContent against outputSchema, which
    // only describes successful results. Omitting it on errors keeps the real
    // message visible instead of masked by a schema complaint.
    if !is_err {
        result["structuredContent"] = if value.is_object() {
            value.clone()
        } else {
            json!({"result":value.clone()})
        };
    }
    result
}

pub(crate) fn error_result(message: impl ToString) -> Value {
    let message = message.to_string();
    json!({
        "content":[{"type":"text","text":message}],
        "isError":true
    })
}

pub(crate) fn response(id: Value, result: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":result})
}

/// Spec-pure implementation block: exactly name/title/version, so strict
/// clients (deny_unknown_fields, strict Zod schemas) never reject the
/// handshake. Build extras live canonically in [`bridge_identity`],
/// surfaced via `capabilities.experimental` and the in-band `bridge` stamp.
pub(crate) fn server_info() -> Value {
    json!({
        "name":"OpenCADStudio",
        "title":"Open CAD Studio",
        "version":ocs_base::APP_VERSION,
    })
}

/// Build identity agents CAN see. MCP `serverInfo` never reaches tool
/// callers, so the same fields ride on handshake payloads (`ocs_sessions`
/// states, `hello`/`capabilities` responses) under the `bridge` key.
pub(crate) fn bridge_identity() -> Value {
    json!({
        "name":"OpenCADStudio",
        "version":ocs_base::APP_VERSION,
        "build_rev":env!("OCS_GIT_REV"),
        "build_profile":env!("OCS_BUILD_PROFILE"),
        "tool_schema":tool_schema_digest(),
    })
}

/// Stamp a `bridge` identity onto a handshake payload. Non-objects pass
/// through untouched; an existing `bridge` key (GUI-provided) is kept.
pub(crate) fn with_bridge_identity(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.entry("bridge").or_insert_with(bridge_identity);
    }
    value
}

/// Sha256 hex digest of the canonical [`tool_definitions`] JSON.


pub(crate) fn modern_request(params: &Value) -> bool {
    params["_meta"]["io.modelcontextprotocol/protocolVersion"].as_str()
        == Some(MODERN_PROTOCOL_VERSION)
}

pub(crate) fn supports_tasks(params: &Value) -> bool {
    params["_meta"]["io.modelcontextprotocol/clientCapabilities"]["extensions"]
        ["io.modelcontextprotocol/tasks"]
        .is_object()
}

pub(crate) fn task_arguments(name: &str, arguments: &Value, response: &Value) -> Value {
    let mut retained = arguments.clone();
    if crate::mcp_intent::find_descriptor(name)
        .is_some_and(|descriptor| descriptor.kind == crate::mcp_intent::IntentKind::Execute)
        && arguments.get("request_id").is_none()
    {
        if let (Some(object), Some(request_id)) =
            (retained.as_object_mut(), response["request_id"].as_str())
        {
            object.insert("request_id".to_string(), json!(request_id));
        }
    }
    retained
}

pub(crate) fn task_value(task: &McpTask, status: &str) -> Value {
    let mut value = json!({
        "resultType":"complete",
        "taskId":task.id,
        "status":status,
        "createdAt":task.created_at,
        "lastUpdatedAt":task.last_updated_at,
        "ttlMs":TASK_TTL_MS,
        "pollIntervalMs":250
    });
    if let Some(result) = &task.result {
        value["result"] = result.clone();
    }
    if let Some(error) = &task.error {
        value["error"] = error.clone();
    }
    value
}

/// The editor operation a task can poll directly, when the retained
/// arguments carry one: facade `ocs_execute` calls (except `batch`, whose
/// steps the bridge drives) and execute intent tools. Capture tools have
/// no pollable operation id and read tools may not be running at all, so
/// those return `None` and the poll re-issues the call instead.
pub(crate) fn task_operation_request(task: &McpTask) -> Option<(String, Option<Value>)> {
    if task.name == "ocs_execute" {
        let request = &task.arguments["request"];
        if request["op"].as_str() == Some("batch") {
            return None;
        }
        let request_id = request["request_id"].as_str()?;
        return Some((request_id.to_string(), request.get("document_id").cloned()));
    }
    if crate::mcp_intent::find_descriptor(&task.name)
        .is_some_and(|descriptor| descriptor.kind == crate::mcp_intent::IntentKind::Execute)
    {
        let request_id = task.arguments["request_id"].as_str()?;
        return Some((
            request_id.to_string(),
            task.arguments.get("document_id").cloned(),
        ));
    }
    None
}

pub(crate) fn poll_task(
    client_id: &str,
    task: &mut McpTask,
    clients: &mut HashMap<String, GuiClient>,
    resources: &mut ResourceStore,
    config: &McpConfig,
    pump: &mut CancelPump,
) -> Value {
    if task.cancelled {
        // Cancelled carries neither result nor error, even if a late
        // completion landed after the cancel was acknowledged.
        let mut value = task_value(task, "cancelled");
        if let Some(object) = value.as_object_mut() {
            object.remove("result");
            object.remove("error");
        }
        return value;
    }
    if task.result.is_some() {
        return task_value(task, "completed");
    }
    if task.error.is_some() {
        return task_value(task, "failed");
    }
    task.last_updated_at = iso8601_now();
    // Fast path: poll the editor operation directly by request id. This
    // skips re-validation and managed-mode re-guarding per poll; the
    // operation lookup is read-only and names no file. Batch/capture/read
    // tasks keep the re-issue path below, server-driven with no client
    // wait: no MCP id to match cancels against, and a cancel here only
    // means "stop polling".
    let polled: Result<Value, CallError> = match task_operation_request(task) {
        Some((request_id, document_id)) => {
            match resolve_intent_session(&task.arguments, clients, config) {
                Ok(session_id) => {
                    let mut request = json!({"op": "operation", "request_id": request_id});
                    if let Some(document_id) = document_id {
                        request["document_id"] = document_id;
                    }
                    match client(clients, &session_id) {
                        Ok(gui) => {
                            let raw = gui.request(request, 0.0, pump, None);
                            // A finished operation gets the same result
                            // shaping an immediate completion gets,
                            // at the detail the caller originally asked
                            // for; a still-running poll stays raw (its
                            // value is discarded for the working reply).
                            match raw {
                                Ok(response)
                                    if !matches!(
                                        response["status"].as_str(),
                                        Some("accepted" | "running")
                                    ) =>
                                {
                                    let detail = task
                                        .arguments["response_detail"]
                                        .as_str()
                                        .unwrap_or("compact");
                                    shape_execute_response(response, detail, gui, pump)
                                        .map_err(CallError::from)
                                }
                                other => other,
                            }
                        }
                        Err(error) => Err(error),
                    }
                }
                Err(error) => Err(error),
            }
        }
        None => {
            let mut arguments = task.arguments.clone();
            arguments["wait_seconds"] = Value::from(0);
            call_tool_for(client_id, &task.name, &arguments, clients, resources, config, pump, None)
        }
    };
    let value = match polled {
        Ok(value) if matches!(value["status"].as_str(), Some("accepted" | "running")) => {
            task_value(task, "working")
        }
        Ok(value) => {
            task.result = Some(tool_result_era(value, true));
            task_value(task, "completed")
        }
        // Don't cache a cancel as failure: the client moved on, and the
        // next poll simply re-issues (or re-polls the operation).
        Err(CallError::Cancelled) => task_value(task, "working"),
        Err(error) => {
            // Public code: the legacy -32000 range is grandfathered, and
            // new emissions stay out of it.
            task.error = Some(json!({"code": -32603, "message": error.message()}));
            task_value(task, "failed")
        }
    };
    if value["status"] == "working" {
        task.polls += 1;
        if let Some(token) = task.progress_token.clone() {
            pump.notify(
                client_id,
                json!({
                    "jsonrpc": "2.0",
                    "method": "notifications/progress",
                    "params": {
                        "progressToken": token,
                        "progress": task.polls,
                        "message": "Operation still running."
                    }
                }),
            );
        }
    }
    value
}

pub(crate) fn protocol_result(mut result: Value, modern: bool, ttl_ms: Option<u64>) -> Value {
    // SEP-2549 freshness hints are version-independent: legacy clients
    // ignore unknown fields, so list results always carry them. The modern
    // envelope (resultType/_meta) stays negotiated.
    if let Some(ttl_ms) = ttl_ms {
        if let Some(object) = result.as_object_mut() {
            object.insert("ttlMs".into(), Value::from(ttl_ms));
            object.insert("cacheScope".into(), Value::String("public".into()));
        }
    }
    if modern {
        let object = result
            .as_object_mut()
            .expect("MCP results are JSON objects");
        object
            .entry("resultType")
            .or_insert_with(|| Value::String("complete".into()));
        object.insert(
            "_meta".into(),
            json!({"io.modelcontextprotocol/serverInfo":server_info()}),
        );
    }
    result
}

/// A `notifications/message` log line for the pump outbox. Lifecycle
/// events the client otherwise never sees (stderr is invisible to a
/// remote or stdio client): rebuild supersession, input errors, schema
/// synchronization.
pub(crate) fn log_notification(level: &str, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "notifications/message",
        "params": {"level": level, "logger": "ocs-mcp", "data": message}
    })
}

pub(crate) fn rpc_error(id: Value, code: i64, message: impl ToString) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message.to_string()}})
}

pub(crate) fn unsupported_protocol(id: Value, requested: &str) -> Value {
    json!({
        "jsonrpc":"2.0",
        "id":id,
        "error":{
            "code":-32022,
            "message":format!("Unsupported protocol version: {requested}"),
            "data":{"requested":requested,"supported":[MODERN_PROTOCOL_VERSION,PROTOCOL_VERSION]}
        }
    })
}

#[cfg(test)]
pub(crate) fn handle_message(
    message: Value,
    clients: &mut HashMap<String, GuiClient>,
    tasks: &mut TaskStore,
    resources: &mut ResourceStore,
    pump: &mut CancelPump,
) -> Option<Value> {
    handle_message_for(
        "stdio",
        message,
        clients,
        tasks,
        resources,
        &McpConfig::snapshot(),
        pump,
    )
}

/// Answers that need no session state: the handshake, the catalog and ping.
/// `None` leaves the message to the main loop. The wait loop serves these while
/// a GUI request holds the main loop, so a second client is not blocked behind
/// a command waiting for a person.
pub(crate) fn answer_without_state(message: &Value) -> Option<Option<Value>> {
    let id = message.get("id").cloned()?;
    let method = message.get("method").and_then(Value::as_str)?;
    let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
    if let Some(requested) = params["_meta"]["io.modelcontextprotocol/protocolVersion"].as_str() {
        if requested != MODERN_PROTOCOL_VERSION {
            return Some(Some(unsupported_protocol(id, requested)));
        }
    }
    let modern = modern_request(&params);
    let reply = match method {
        "initialize" if modern => rpc_error(id, -32601, "Method not found: initialize"),
        "initialize" => {
            let requested = params["protocolVersion"]
                .as_str()
                .unwrap_or(PROTOCOL_VERSION);
            let protocol =
                if ["2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"].contains(&requested) {
                    requested
                } else {
                    PROTOCOL_VERSION
                };
            response(
                id,
                json!({
                    "protocolVersion":protocol,
                    "capabilities":{
                        "tools":{"listChanged":true},
                        "prompts":{"listChanged":false},
                        "completions":{},
                        "logging":{},
                        "resources":{"subscribe":false,"listChanged":true},
                        "experimental":{"opencadstudio.build":bridge_identity()}
                    },
                    "serverInfo":server_info(),
                    "instructions":INSTRUCTIONS
                }),
            )
        }
        "server/discover" => response(
            id,
            protocol_result(
                json!({
                    "supportedVersions":[MODERN_PROTOCOL_VERSION,PROTOCOL_VERSION],
                    "capabilities":{
                        "tools":{"listChanged":true},
                        "prompts":{},
                        "completions":{},
                        "logging":{},
                        "resources":{"listChanged":true},
                        "extensions":{"io.modelcontextprotocol/tasks":{}}
                    },
                    "instructions":INSTRUCTIONS
                }),
                true,
                Some(CACHE_TTL_MS),
            ),
        ),
        "ping" => response(id, protocol_result(json!({}), modern, None)),
        "resources/templates/list" => response(
            id,
            protocol_result(
                json!({"resourceTemplates": [
                    {
                        "uriTemplate": "cad://session/{session_id}/tile/{level}/{x}/{y}.png",
                        "name": "Pyramid tile",
                        "description": "DeepZoom viewport tile at zoom level, column x, row y.",
                        "mimeType": "image/png"
                    },
                    {
                        "uriTemplate": "cad://session/{session_id}/layout/{layout}/tile/{level}/{x}/{y}.png",
                        "name": "Layout pyramid tile",
                        "description": "DeepZoom off-screen tile for a specific layout at zoom level, column x, row y.",
                        "mimeType": "image/png"
                    },
                    {
                        "uriTemplate": "cad://session/{session_id}/snapshot/{hash}.png",
                        "name": "Viewport snapshot",
                        "description": "Captured viewport frame addressed by content hash.",
                        "mimeType": "image/png"
                    }
                ]}),
                modern,
                Some(RESOURCE_TTL_MS),
            ),
        ),
        "tools/list" => response(
            id,
            protocol_result(
                json!({"tools":Catalog::shared().tools_merged()}),
                modern,
                Some(CACHE_TTL_MS),
            ),
        ),
        "prompts/list" => response(
            id,
            protocol_result(
                json!({"prompts":guide_prompts()}),
                modern,
                Some(CACHE_TTL_MS),
            ),
        ),
        "prompts/get" => {
            let Some(name) = params["name"].as_str() else {
                return Some(Some(rpc_error(id, -32602, "Missing prompt name")));
            };
            match guide_prompt(name, params["arguments"]["focus"].as_str()) {
                Ok(prompt) => response(id, protocol_result(prompt, modern, None)),
                Err(error) => rpc_error(id, -32602, error),
            }
        }
        _ => return None,
    };
    Some(Some(reply))
}

/// The `resources/list` payload for one client: guides plus the client's
/// cached captures/tiles across every session it can see, in stable order.
fn listed_resources(
    client_id: &str,
    clients: &HashMap<String, GuiClient>,
    resources: &ResourceStore,
) -> Vec<Value> {
    let mut session_ids = Vec::new();
    if let Ok(available) = descriptors() {
        for (desc, _) in available {
            session_ids.push(desc.session_id);
        }
    }
    for k in clients.keys() {
        if !session_ids.contains(k) {
            session_ids.push(k.clone());
        }
    }
    if let Some(own) = resources.of_client(client_id) {
        for k in own.latest.keys() {
            if !session_ids.contains(k) {
                session_ids.push(k.clone());
            }
        }
        for k in own.pyramid_manifests.keys() {
            if !session_ids.contains(k) {
                session_ids.push(k.clone());
            }
        }
        for (k, _) in own.layout_manifests.keys() {
            if !session_ids.contains(k) {
                session_ids.push(k.clone());
            }
        }
    }
    // Deterministic order: HashMap iteration is random, and stable
    // ordering keeps client caches and prompt caches hitting.
    session_ids.sort();
    let mut list = guide_resources();
    list.extend(resources.list_resources(client_id, &session_ids));
    list
}

pub(crate) fn handle_message_for(
    client_id: &str,
    message: Value,
    clients: &mut HashMap<String, GuiClient>,
    tasks: &mut TaskStore,
    resources: &mut ResourceStore,
    config: &McpConfig,
    pump: &mut CancelPump,
) -> Option<Value> {
    // Non-object input (batches included: the spec defines no batch
    // semantics for us) is Invalid Request, never silence: a sender must
    // not hang waiting for a response that will never come. Id-less
    // *objects* stay silent (notifications).
    if !message.is_object() {
        return Some(rpc_error(
            Value::Null,
            -32600,
            "Invalid request: expected a JSON-RPC object",
        ));
    }
    if let Some(answer) = answer_without_state(&message) {
        return answer;
    }
    let id = message.get("id").cloned();
    let method = message.get("method").and_then(Value::as_str)?;
    id.as_ref()?;
    let id = id.unwrap();
    let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
    if let Some(requested) = params["_meta"]["io.modelcontextprotocol/protocolVersion"].as_str() {
        if requested != MODERN_PROTOCOL_VERSION {
            return Some(unsupported_protocol(id, requested));
        }
    }
    let modern = modern_request(&params);
    Some(match method {
        "resources/list" => {
            let list = listed_resources(client_id, clients, resources);
            response(
                id,
                protocol_result(json!({ "resources": list }), modern, Some(RESOURCE_TTL_MS)),
            )
        }
        "resources/read" => {
            let Some(uri) = params["uri"].as_str() else {
                return Some(rpc_error(id, -32602, "Missing resource uri"));
            };
            match read_resource(client_id, uri, clients, resources, pump, Some(&id)) {
                Ok(contents) => {
                    response(id, protocol_result(contents, modern, Some(RESOURCE_TTL_MS)))
                }
                // -32002 was THE not-found code in 2025-11-25 and earlier;
                // 2026-07-28 says MUST NOT emit it, so modern gets -32602.
                Err(err) => rpc_error(id, if modern { -32602 } else { -32002 }, err),
            }
        }
        "completion/complete" => {
            let prefix = params["argument"]["value"].as_str().unwrap_or("");
            let candidates: Vec<String> = match params["ref"]["type"].as_str() {
                // Resource URIs this client can read (guides + its captures).
                Some("ref/resource") => listed_resources(client_id, clients, resources)
                    .iter()
                    .filter_map(|entry| entry["uri"].as_str().map(str::to_string))
                    .collect(),
                // Prompt argument values: `focus` is free text; anything
                // else completes guide (prompt) names. The argument
                // being completed is named by `argument.name` in a
                // standard request; `ref.argumentName` is accepted as a
                // fallback for clients that send it there instead.
                Some("ref/prompt") => {
                    let argument_name = params["argument"]["name"]
                        .as_str()
                        .or_else(|| params["ref"]["argumentName"].as_str());
                    if argument_name == Some("focus") {
                        Vec::new()
                    } else {
                        GUIDES.iter().map(|(name, _, _)| name.to_string()).collect()
                    }
                }
                other => {
                    return Some(rpc_error(
                        id,
                        -32602,
                        format!("Unknown completion reference type: {other:?}"),
                    ));
                }
            };
            let mut values: Vec<String> = candidates
                .into_iter()
                .filter(|candidate| candidate.starts_with(prefix))
                .collect();
            values.sort();
            values.dedup();
            let total = values.len();
            values.truncate(100);
            response(
                id,
                protocol_result(
                    json!({"completion": {"values": values, "total": total, "hasMore": total > 100}}),
                    modern,
                    None,
                ),
            )
        }
        "tools/call" => {
            let Some(name) = params["name"].as_str() else {
                return Some(rpc_error(id, -32602, "Missing tool name"));
            };
            // Unknown tools are Protocol Errors (-32602), never isError
            // results; the valid names ride along so the model can recover.
            let available = available_tool_names();
            if !available.iter().any(|candidate| candidate == name) {
                return Some(rpc_error(
                    id,
                    -32602,
                    format!(
                        "Unknown tool: {name}. Available tools: {}",
                        available.join(", ")
                    ),
                ));
            }
            let mut arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let called = match normalize_intent_arguments(name, &arguments, clients, config) {
                Ok(normalized) => {
                    arguments = normalized;
                    call_tool_for(client_id, name, &arguments, clients, resources, config, pump, Some(&id))
                }
                Err(error) => Err(error),
            };
            if modern && supports_tasks(&params) {
                if let Ok(value) = &called {
                    if matches!(value["status"].as_str(), Some("accepted" | "running")) {
                        let task_id =
                            random_id().unwrap_or_else(|_| format!("task-{}", iso8601_now()));
                        let now = iso8601_now();
                        tasks.insert_for(client_id, McpTask {
                            id: task_id.clone(),
                            name: name.to_owned(),
                            arguments: task_arguments(name, &arguments, value),
                            created_at: now.clone(),
                            last_updated_at: now,
                            result: None,
                            error: None,
                            cancelled: false,
                            progress_token: params
                                .get("_meta")
                                .and_then(|meta| meta.get("progressToken"))
                                .cloned(),
                            polls: 0,
                        });
                        return Some(response(
                            id,
                            protocol_result(
                                json!({
                                    "resultType":"task",
                                    "taskId":task_id,
                                    "status":"working",
                                    "statusMessage":"OCS operation is running.",
                                    "createdAt":tasks.tasks.back().unwrap().task.created_at,
                                    "lastUpdatedAt":tasks.tasks.back().unwrap().task.last_updated_at,
                                    "ttlMs":TASK_TTL_MS,
                                    "pollIntervalMs":250
                                }),
                                true,
                                None,
                            ),
                        ));
                    }
                }
            }
            // Tool-domain failures stay isError results (model-actionable);
            // infrastructure failures become -32603 (nothing to fix in-band);
            // a cancelled request gets no response at all (spec SHOULD).
            let result = match called {
                Ok(value) => tool_result_era(value, modern),
                Err(CallError::Tool(message)) => error_result(message),
                Err(CallError::Infra(message)) => return Some(rpc_error(id, -32603, message)),
                Err(CallError::Cancelled) => return None,
            };
            response(id, protocol_result(result, modern, None))
        }
        "tasks/get" if modern && supports_tasks(&params) => {
            let Some(task_id) = params["taskId"].as_str() else {
                return Some(rpc_error(id, -32602, "Missing taskId"));
            };
            let Some(task) = tasks.get_mut_for(client_id, task_id) else {
                return Some(rpc_error(id, -32602, "Unknown or expired taskId"));
            };
            response(
                id,
                protocol_result(poll_task(client_id, task, clients, resources, config, pump), true, None),
            )
        }
        "tasks/update" if modern && supports_tasks(&params) => {
            let Some(task_id) = params["taskId"].as_str() else {
                return Some(rpc_error(id, -32602, "Missing taskId"));
            };
            if tasks.get_mut_for(client_id, task_id).is_none() {
                return Some(rpc_error(id, -32602, "Unknown or expired taskId"));
            }
            response(id, protocol_result(json!({}), true, None))
        }
        "tasks/cancel" if modern && supports_tasks(&params) => {
            let Some(task_id) = params["taskId"].as_str() else {
                return Some(rpc_error(id, -32602, "Missing taskId"));
            };
            let Some(task) = tasks.get_mut_for(client_id, task_id) else {
                return Some(rpc_error(id, -32602, "Unknown or expired taskId"));
            };
            // Cooperative cancel, honored: the op is dropped (nothing
            // re-issues once cancelled) and polls report the terminal
            // `cancelled` state with neither result nor error.
            task.cancelled = true;
            task.result = None;
            task.error = None;
            task.last_updated_at = iso8601_now();
            response(id, protocol_result(json!({}), true, None))
        }
        _ => rpc_error(id, -32601, format!("Method not found: {method}")),
    })
}

#[cfg(test)]
mod tests {
    use serial_test::serial;
    use super::*;
    use crate::bridge::Descriptor;
    use crate::pump::NotificationHub;
    use std::collections::VecDeque;
    use crate::capture::{manifest_layout_differs, resolve_tile_base_bounds};
    use crate::catalog::tool_definitions;
    use crate::testsupport::*;
    #[test]
    #[serial]
    fn negotiates_and_lists_tools() {
        let mut clients = HashMap::new();
        let initialized = handle_message(
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}),
            &mut clients,
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(initialized["result"]["protocolVersion"], "2025-11-25");
        assert_eq!(
            initialized["result"]["capabilities"]["resources"]["subscribe"],
            false
        );
        assert!(
            initialized["result"]["instructions"]
                .as_str()
                .unwrap()
                .contains("geometry kernel")
        );

        let listed = handle_message(
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
            &mut clients,
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(listed["result"]["tools"].as_array().unwrap().len(), 22);
        // SEP-2549: freshness hints ship on every protocol version; only
        // the modern envelope stays negotiated (see
        // legacy_list_results_carry_sep2549_ttl).
        assert_eq!(listed["result"]["ttlMs"], CACHE_TTL_MS);
        assert_eq!(listed["result"]["cacheScope"], "public");
        assert!(listed["result"].get("resultType").is_none());
    }

    #[test]
    fn supports_modern_stateless_discovery() {
        let mut clients = HashMap::new();
        let discovered = handle_message(
            json!({"jsonrpc":"2.0","id":"discover","method":"server/discover","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}),
            &mut clients,
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(discovered["result"]["resultType"], "complete");
        assert_eq!(discovered["result"]["ttlMs"], CACHE_TTL_MS);
        assert_eq!(discovered["result"]["cacheScope"], "public");
        assert_eq!(discovered["result"]["supportedVersions"][0], "2026-07-28");
        assert!(discovered["result"]["capabilities"]["resources"].is_object());
        assert!(
            discovered["result"]["capabilities"]["extensions"]["io.modelcontextprotocol/tasks"]
                .is_object()
        );
        assert_eq!(
            discovered["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
            "OpenCADStudio"
        );

        let listed = handle_message(
            json!({"jsonrpc":"2.0","id":"tools","method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}),
            &mut clients,
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(listed["result"]["resultType"], "complete");
        assert_eq!(listed["result"]["ttlMs"], CACHE_TTL_MS);
        assert_eq!(listed["result"]["cacheScope"], "public");
    }

    #[test]
    fn resource_lists_use_the_short_dynamic_ttl() {
        // resources/* vary as sessions open and snapshots land: 60 s.
        // Static tools/discover keep the hour.
        let listed = handle_message(
            json!({"jsonrpc":"2.0","id":"res","method":"resources/list"}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(listed["result"]["ttlMs"], RESOURCE_TTL_MS);
        assert_eq!(listed["result"]["ttlMs"], 60_000);
    }

    #[test]
    fn legacy_list_results_carry_sep2549_ttl() {
        // SEP-2549 makes ttlMs mandatory on list results; legacy clients
        // ignore unknown fields, so the stamp is version-independent while
        // the modern envelope (resultType/_meta) stays negotiated.
        for (method, ttl) in [
            ("tools/list", CACHE_TTL_MS),
            ("resources/list", RESOURCE_TTL_MS),
        ] {
            let listed = handle_message(
                json!({"jsonrpc":"2.0","id":method,"method":method}),
                &mut HashMap::new(),
                &mut TaskStore::default(),
                &mut ResourceStore::default(),
                &mut detached_pump(),
            )
            .unwrap();
            assert_eq!(listed["result"]["ttlMs"], ttl, "{method}");
            assert_eq!(listed["result"]["cacheScope"], "public", "{method}");
            assert!(listed["result"].get("resultType").is_none(), "{method}");
            assert!(listed["result"].get("_meta").is_none(), "{method}");
        }
    }

    #[test]
    fn initialize_is_spec_pure_with_experimental_build() {
        // serverInfo carries only the spec'd name/title/version; build
        // extras live canonically in capabilities.experimental (single
        // source: bridge_identity), never copied.
        let initialized = handle_message(
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        let info = &initialized["result"]["serverInfo"];
        assert_eq!(
            info.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["name", "title", "version"]
        );
        assert_eq!(info["name"], "OpenCADStudio");
        let build = &initialized["result"]["capabilities"]["experimental"]["opencadstudio.build"];
        assert_eq!(build["tool_schema"], Value::String(tool_schema_digest()));
        assert!(build["build_rev"].as_str().is_some());
        assert!(build["build_profile"].as_str().is_some());
        // Unknown versions fall back to our newest instead of erroring.
        let fallback = handle_message(
            json!({"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"2099-01-01"}}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(fallback["result"]["protocolVersion"], PROTOCOL_VERSION);
        assert!(fallback.get("error").is_none());
    }

    #[test]
    fn resource_not_found_code_follows_era() {
        // Modern path MUST NOT emit -32002 (2026-07-28); legacy path keeps
        // it (it was the code in 2025-11-25 and earlier).
        let modern = handle_message(
            json!({"jsonrpc":"2.0","id":1,"method":"resources/read","params":{"uri":"cad://session/nope/snapshot/nope.png","_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(modern["error"]["code"], -32602);
        let legacy = handle_message(
            json!({"jsonrpc":"2.0","id":2,"method":"resources/read","params":{"uri":"cad://session/nope/snapshot/nope.png"}}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(legacy["error"]["code"], -32002);
    }

    #[test]
    fn non_object_input_is_invalid_request() {
        // Batches and other non-objects get -32600 (so senders never hang)
        // while id-less objects stay silent (notifications).
        for bad in [json!([1, 2]), json!("tools/list"), json!(42), json!(null)] {
            let rejected = handle_message(
                bad,
                &mut HashMap::new(),
                &mut TaskStore::default(),
                &mut ResourceStore::default(),
                &mut detached_pump(),
            );
            assert_eq!(rejected.unwrap()["error"]["code"], -32600);
        }
        let silent = handle_message(
            json!({"jsonrpc":"2.0","method":"ping"}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        );
        assert!(silent.is_none());
    }

    #[test]
    fn unknown_tool_is_a_protocol_error_with_names() {
        // Spec lists unknown tools under Protocol Errors (-32602). The
        // message carries the valid names so the model can still recover.
        let unknown = handle_message(
            json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"ocs_frobnicate","arguments":{}}}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(unknown["error"]["code"], -32602);
        let message = unknown["error"]["message"].as_str().unwrap();
        for name in ["ocs_sessions", "ocs_read", "ocs_execute", "ocs_capture"]
            .into_iter()
            .chain(crate::mcp_intent::DESCRIPTORS.iter().map(|d| d.name))
        {
            assert!(message.contains(name), "{message}");
        }
    }

    #[test]
    fn every_advertised_intent_passes_the_unknown_tool_gate() {
        for (index, descriptor) in crate::mcp_intent::DESCRIPTORS.iter().enumerate() {
            let called = handle_message(
                json!({"jsonrpc":"2.0","id":index,"method":"tools/call","params":{"name":descriptor.name,"arguments":{"ocs_session_id":"offline"}}}),
                &mut HashMap::new(),
                &mut TaskStore::default(),
                &mut ResourceStore::default(),
                &mut detached_pump(),
            )
            .unwrap();
            assert_ne!(
                called["error"]["code"], -32602,
                "{} was rejected as unknown: {called}",
                descriptor.name
            );
        }
    }

    #[test]
    fn cancelled_notifications_are_accepted_silently() {
        // No response to notifications, even for cancel (nothing in flight
        // in a unit test; live waits honor it â€” see wait_deadline below).
        let silent = handle_message(
            json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":7}}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        );
        assert!(silent.is_none());
    }

    #[test]
    fn templates_list_serves_tile_and_snapshot_templates() {
        for params in [
            json!({}),
            json!({"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}),
        ] {
            let listed = handle_message(
                json!({"jsonrpc":"2.0","id":"tpl","method":"resources/templates/list","params":params}),
                &mut HashMap::new(),
                &mut TaskStore::default(),
                &mut ResourceStore::default(),
                &mut detached_pump(),
            )
            .unwrap();
            let templates = listed["result"]["resourceTemplates"].as_array().unwrap();
            assert!(
                templates
                    .iter()
                    .any(|t| t["uriTemplate"].as_str().unwrap().contains("{level}"))
            );
            assert!(
                templates
                    .iter()
                    .any(|t| t["uriTemplate"].as_str().unwrap().contains("{hash}"))
            );
            assert_eq!(listed["result"]["ttlMs"], RESOURCE_TTL_MS);
            assert_eq!(listed["result"]["cacheScope"], "public");
        }
    }

    #[test]
    fn malformed_requests_get_jsonrpc_errors() {
        let unknown = handle_message(
            json!({"jsonrpc":"2.0","id":1,"method":"frobnicate"}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(unknown["error"]["code"], -32601);
        let nameless = handle_message(
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{}}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(nameless["error"]["code"], -32602);
        let uriless = handle_message(
            json!({"jsonrpc":"2.0","id":3,"method":"resources/read","params":{}}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(uriless["error"]["code"], -32602);
    }

    #[test]
    fn rejects_unknown_modern_protocol_versions() {
        let mut clients = HashMap::new();
        let rejected = handle_message(
            json!({"jsonrpc":"2.0","id":4,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2099-01-01"}}}),
            &mut clients,
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(rejected["error"]["code"], -32022);
        assert_eq!(rejected["error"]["data"]["requested"], "2099-01-01");
        assert_eq!(
            rejected["error"]["data"]["supported"][0],
            MODERN_PROTOCOL_VERSION
        );
    }

    #[test]
    fn tasks_cancel_marks_cancelled_without_result() {
        let mut tasks = TaskStore::default();
        tasks.insert(stub_task("t-cancel"));
        let cancelled = handle_message(
            json!({"jsonrpc":"2.0","id":"c","method":"tasks/cancel","params":{"taskId":"t-cancel","_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{"extensions":{"io.modelcontextprotocol/tasks":{}}}}}}),
            &mut HashMap::new(),
            &mut tasks,
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert!(cancelled.get("error").is_none());
        let mut params = modern_params();
        params["taskId"] = Value::String("t-cancel".into());
        let status = handle_message(
            json!({"jsonrpc":"2.0","id":"g","method":"tasks/get","params":params}),
            &mut HashMap::new(),
            &mut tasks,
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(status["result"]["status"], "cancelled");
        assert!(status["result"].get("result").is_none());
        assert!(status["result"].get("error").is_none());
        // A late completion landing after the cancel is discarded.
        tasks.get_mut("t-cancel").unwrap().result = Some(json!({"ok": true}));
        let mut params = modern_params();
        params["taskId"] = Value::String("t-cancel".into());
        let again = handle_message(
            json!({"jsonrpc":"2.0","id":"g2","method":"tasks/get","params":params}),
            &mut HashMap::new(),
            &mut tasks,
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(again["result"]["status"], "cancelled");
        assert!(again["result"].get("result").is_none());
    }

    #[test]
    fn task_envelope_errors_use_public_codes() {
        // The legacy -32000 range is grandfathered, not for new use.
        let mut task = stub_task("t-fail");
        task.arguments = json!({"ocs_session_id":"00000000","op":"state","wait_seconds":0});
        let failed = poll_task(
            "stdio",
            &mut task,
            &mut HashMap::new(),
            &mut ResourceStore::default(),
            &McpConfig::snapshot(),
            &mut detached_pump(),
        );
        assert_eq!(failed["status"], "failed");
        assert_eq!(failed["error"]["code"], -32603);
    }

    #[test]
    fn task_metadata_uses_the_modern_shape() {
        let now = iso8601_now();
        assert_eq!(now.len(), 20);
        assert!(now.ends_with('Z'));
        let task = McpTask {
            id: "task".into(),
            name: "ocs_execute".into(),
            arguments: json!({}),
            created_at: now.clone(),
            last_updated_at: now,
            result: None,
            error: None,
            cancelled: false,
            progress_token: None,
            polls: 0,
        };
        let value = task_value(&task, "working");
        assert_eq!(value["resultType"], "complete");
        assert_eq!(value["status"], "working");
        assert_eq!(value["pollIntervalMs"], 250);
    }

    #[test]
    fn task_operation_request_selects_only_pollable_execute_tasks() {
        let task = |name: &str, arguments: Value| McpTask {
            id: "t".into(),
            name: name.into(),
            arguments,
            created_at: String::new(),
            last_updated_at: String::new(),
            result: None,
            error: None,
            cancelled: false,
            progress_token: None,
            polls: 0,
        };
        // Facade execute: pollable by its envelope request_id.
        assert_eq!(
            task_operation_request(&task(
                "ocs_execute",
                json!({"request": {"op": "run", "request_id": "r1", "document_id": 3}}),
            )),
            Some(("r1".to_string(), Some(json!(3))))
        );
        // Facade batch: the bridge drives the steps, so polls re-issue.
        assert_eq!(
            task_operation_request(&task(
                "ocs_execute",
                json!({"request": {"op": "batch", "request_id": "r1"}}),
            )),
            None
        );
        // Execute intent with the retained (possibly generated) id.
        assert_eq!(
            task_operation_request(&task("ocs_run", json!({"request_id": "r2"}))),
            Some(("r2".to_string(), None))
        );
        // Capture/read intents and id-less execute intents fall back.
        assert_eq!(task_operation_request(&task("ocs_render", json!({}))), None);
        assert_eq!(
            task_operation_request(&task("ocs_read", json!({"request_id": "r3"}))),
            None
        );
        assert_eq!(
            task_operation_request(&task("ocs_run", json!({"command": "LINE"}))),
            None
        );
    }

    #[test]
    fn task_poll_fast_path_polls_the_operation_not_the_tool() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut lines = Vec::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 {
                    break;
                }
                let reply = if line.contains(r#""query""#) {
                    b"{\"ok\":true,\"status\":\"completed\",\"entities\":[{\"handle\":\"2A\",\"type\":\"Line\"}]}\n".as_slice()
                } else {
                    b"{\"ok\":true,\"status\":\"completed\",\"request_id\":\"r1\",\"result\":{\"handles\":[\"2A\"]},\"changes\":[{\"handle\":\"2A\"}],\"state\":{\"document_id\":1,\"revision\":2,\"huge\":\"x\"}}\n".as_slice()
                };
                stream.write_all(reply).unwrap();
                lines.push(line);
            }
            lines
        });
        let mut clients = HashMap::new();
        clients.insert(
            "s1".to_string(),
            GuiClient {
                descriptor: Descriptor {
                    session_id: "s1".into(),
                    port,
                    token: "t".into(),
                    pid: None,
                },
                state: json!({"document_id": 1, "revision": 1}),
                client_id: "test".into(),
                batches: VecDeque::new(),
                inflight: HashMap::new(),
                dismissed: VecDeque::new(),
                conn: None,
            },
        );
        let mut task = stub_task("t-fast");
        task.name = "ocs_execute".into();
        task.arguments = json!({
            "ocs_session_id": "s1",
            "wait_seconds": 30,
            "request": {"op": "run", "request_id": "r1", "document_id": 1, "cmd": "LINE 0,0 1,1"},
        });
        let polled = poll_task(
            "stdio",
            &mut task,
            &mut clients,
            &mut ResourceStore::default(),
            &McpConfig::snapshot(),
            &mut detached_pump(),
        );
        assert_eq!(polled["status"], "completed");
        assert_eq!(
            task.result.as_ref().unwrap()["structuredContent"]["result"]["handles"],
            json!(["2A"])
        );
        // Shaping ran: the compact default stripped the state's
        // non-whitelisted keys from the stored result.
        let stored = task.result.as_ref().unwrap();
        assert_eq!(stored["structuredContent"]["state"]["document_id"], 1);
        assert!(stored["structuredContent"]["state"].get("huge").is_none());

        // A changed_entities task gets its geometry fetched at finish,
        // exactly like an immediate completion would.
        let mut task2 = stub_task("t-fast-2");
        task2.name = "ocs_execute".into();
        task2.arguments = json!({
            "ocs_session_id": "s1",
            "response_detail": "changed_entities",
            "request": {"op": "run", "request_id": "r1", "document_id": 1, "cmd": "LINE 0,0 1,1"},
        });
        let polled2 = poll_task(
            "stdio",
            &mut task2,
            &mut clients,
            &mut ResourceStore::default(),
            &McpConfig::snapshot(),
            &mut detached_pump(),
        );
        assert_eq!(polled2["status"], "completed");
        let stored2 = task2.result.as_ref().unwrap();
        assert_eq!(
            stored2["structuredContent"]["changed_entities"],
            json!([{"handle": "2A", "type": "Line"}])
        );
        assert!(stored2["structuredContent"]["state"].get("huge").is_none());

        drop(clients);
        let sent_lines = server.join().unwrap();
        let sent: Value = serde_json::from_str(&sent_lines[0]).unwrap();
        assert_eq!(sent["op"], "operation", "poll must not re-issue the run");
        assert_eq!(sent["request_id"], "r1");
        assert_eq!(sent["document_id"], 1);
    }

    #[test]
    fn working_task_polls_emit_progress_notifications() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            stream
                .write_all(b"{\"ok\":true,\"status\":\"running\",\"request_id\":\"r1\",\"state\":{\"document_id\":1,\"revision\":2}}\n")
                .unwrap();
            line
        });
        let mut clients = HashMap::new();
        clients.insert(
            "s1".to_string(),
            GuiClient {
                descriptor: Descriptor {
                    session_id: "s1".into(),
                    port,
                    token: "t".into(),
                    pid: None,
                },
                state: json!({"document_id": 1, "revision": 1}),
                client_id: "test".into(),
                batches: VecDeque::new(),
                inflight: HashMap::new(),
                dismissed: VecDeque::new(),
                conn: None,
            },
        );
        let mut task = stub_task("t-progress");
        task.name = "ocs_execute".into();
        task.arguments = json!({
            "ocs_session_id": "s1",
            "request": {"op": "run", "request_id": "r1", "document_id": 1, "cmd": "LINE 0,0 1,1"},
        });
        task.progress_token = Some(json!("tok-1"));
        let mut pump = detached_pump();
        let polled = poll_task(
            "stdio",
            &mut task,
            &mut clients,
            &mut ResourceStore::default(),
            &McpConfig::snapshot(),
            &mut pump,
        );
        assert_eq!(polled["status"], "working");
        assert_eq!(task.polls, 1);
        let drained = pump.drain_outbox();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0]["method"], "notifications/progress");
        assert_eq!(drained[0]["params"]["progressToken"], "tok-1");
        assert_eq!(drained[0]["params"]["progress"], 1);
        server.join().unwrap();
    }

    #[test]
    fn guides_are_prompts_with_completion() {
        let initialized = handle_message(
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(
            initialized["result"]["capabilities"]["prompts"]["listChanged"],
            false
        );

        let listed = handle_message(
            json!({"jsonrpc": "2.0", "id": 2, "method": "prompts/list"}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        let prompts = listed["result"]["prompts"].as_array().unwrap();
        assert_eq!(prompts.len(), GUIDES.len());
        assert!(prompts.iter().any(|p| p["name"] == "workflow"));
        assert_eq!(
            prompts[0]["arguments"][0]["name"], "focus",
            "every guide prompt takes the optional focus argument"
        );

        let got = handle_message(
            json!({"jsonrpc": "2.0", "id": 3, "method": "prompts/get", "params": {"name": "workflow", "arguments": {"focus": "floor plan"}}}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        let text = got["result"]["messages"][0]["content"]["text"].as_str().unwrap();
        assert!(text.ends_with("\n\nFocus: floor plan"), "{text:.80}…");
        assert_eq!(got["result"]["messages"][0]["role"], "user");

        let unknown = handle_message(
            json!({"jsonrpc": "2.0", "id": 4, "method": "prompts/get", "params": {"name": "nope"}}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(unknown["error"]["code"], -32602);

        let missing = handle_message(
            json!({"jsonrpc": "2.0", "id": 5, "method": "prompts/get", "params": {}}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(missing["error"]["code"], -32602);
    }

    #[test]
    fn completion_offers_resource_uris_and_prompt_names() {
        let complete = |params: Value| {
            handle_message(
                json!({"jsonrpc": "2.0", "id": 1, "method": "completion/complete", "params": params}),
                &mut HashMap::new(),
                &mut TaskStore::default(),
                &mut ResourceStore::default(),
                &mut detached_pump(),
            )
            .unwrap()
        };
        let guides = complete(json!({
            "ref": {"type": "ref/resource", "uri": "cad://guides/"},
            "argument": {"name": "uri", "value": "cad://guides/wor"},
        }));
        assert_eq!(
            guides["result"]["completion"]["values"],
            json!(["cad://guides/workflow"])
        );
        assert_eq!(guides["result"]["completion"]["total"], 1);
        assert_eq!(guides["result"]["completion"]["hasMore"], false);

        let names = complete(json!({
            "ref": {"type": "ref/prompt", "name": "workflow"},
            "argument": {"name": "name", "value": "arch"},
        }));
        assert_eq!(
            names["result"]["completion"]["values"],
            json!(["architecture"])
        );

        // Standard shape only (no ref.argumentName): the argument being
        // completed is named by argument.name.
        let free_text = complete(json!({
            "ref": {"type": "ref/prompt", "name": "workflow"},
            "argument": {"name": "focus", "value": ""},
        }));
        assert_eq!(free_text["result"]["completion"]["total"], 0);

        let bogus = complete(json!({
            "ref": {"type": "ref/bogus"},
            "argument": {"name": "x", "value": ""},
        }));
        assert_eq!(bogus["error"]["code"], -32602);
    }

    #[test]
    fn logging_is_advertised_and_input_errors_queue_a_log_line() {
        let initialized = handle_message(
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert!(initialized["result"]["capabilities"]["logging"].is_object());
        assert!(initialized["result"]["capabilities"]["completions"].is_object());
        assert_eq!(
            initialized["result"]["capabilities"]["resources"]["listChanged"],
            true
        );

        let discovered = handle_message(
            json!({"jsonrpc": "2.0", "id": 2, "method": "server/discover", "params": {"_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": {}}}}),
            &mut HashMap::new(),
            &mut TaskStore::default(),
            &mut ResourceStore::default(),
            &mut detached_pump(),
        )
        .unwrap();
        assert!(discovered["result"]["capabilities"]["logging"].is_object());
        assert!(discovered["result"]["capabilities"]["completions"].is_object());
        assert_eq!(
            discovered["result"]["capabilities"]["resources"]["listChanged"],
            true
        );

        let shaped = log_notification("error", "boom");
        assert_eq!(shaped["method"], "notifications/message");
        assert_eq!(shaped["params"]["level"], "error");
        assert_eq!(shaped["params"]["logger"], "ocs-mcp");
        assert_eq!(shaped["params"]["data"], "boom");

        // A reader error queues a stdio log notification as it ends next().
        let (tx, rx) = std::sync::mpsc::channel();
        let mut pump = CancelPump {
            rx,
            backlog: VecDeque::new(),
            outbox: VecDeque::new(),
            hub: NotificationHub::new(),
            expired_clients: crate::pump::expired_clients_queue(),
        };
        tx.send(Err("boom".to_string())).unwrap();
        assert!(pump.next().is_none());
        let drained = pump.drain_outbox();
        assert_eq!(drained.len(), 1);
        assert_eq!(drained[0]["method"], "notifications/message");
        assert_eq!(drained[0]["params"]["level"], "error");
        assert!(drained[0]["params"]["data"].as_str().unwrap().contains("boom"));
    }

    #[test]
    fn resources_list_and_read_snapshots() {
        let mut clients = HashMap::new();
        let mut tasks = TaskStore::default();
        let mut resources = ResourceStore::default();

        let dummy_data = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        let dummy_hash = "abcdef0123456789";
        let uri = resources.insert(
            "sess1",
            dummy_hash,
            dummy_data.to_string(),
            68,
            json!({"width": 100, "height": 100, "annotations": []}),
        );
        assert_eq!(uri, "cad://session/sess1/snapshot/abcdef0123456789.png");

        // Test resources/list
        let listed = handle_message(
            json!({"jsonrpc":"2.0","id":"r-list","method":"resources/list"}),
            &mut clients,
            &mut tasks,
            &mut resources,
            &mut detached_pump(),
        )
        .unwrap();
        let res_arr = listed["result"]["resources"].as_array().unwrap();
        assert!(res_arr.iter().any(|r| r["uri"] == uri));
        assert!(
            res_arr
                .iter()
                .any(|r| r["uri"] == "cad://session/sess1/snapshot/latest.png")
        );

        // Test resources/read with png
        let read_png = handle_message(
            json!({"jsonrpc":"2.0","id":"r-read","method":"resources/read","params":{"uri":uri}}),
            &mut clients,
            &mut tasks,
            &mut resources,
            &mut detached_pump(),
        )
        .unwrap();
        let contents = read_png["result"]["contents"].as_array().unwrap();
        assert_eq!(contents[0]["mimeType"], "image/png");
        assert_eq!(contents[0]["blob"], dummy_data);

        // Test resources/read with latest
        let read_latest = handle_message(
            json!({"jsonrpc":"2.0","id":"r-read-lat","method":"resources/read","params":{"uri":"cad://session/sess1/snapshot/latest.png"}}),
            &mut clients,
            &mut tasks,
            &mut resources,
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(read_latest["result"]["contents"][0]["blob"], dummy_data);

        // Test resources/read with json metadata
        let read_meta = handle_message(
            json!({"jsonrpc":"2.0","id":"r-read-meta","method":"resources/read","params":{"uri":"cad://session/sess1/snapshot/abcdef0123456789.json"}}),
            &mut clients,
            &mut tasks,
            &mut resources,
            &mut detached_pump(),
        )
        .unwrap();
        let text = read_meta["result"]["contents"][0]["text"].as_str().unwrap();
        assert!(text.contains("\"width\": 100"));

        // Legacy resources/read on non-existent resource keeps -32002
        // (modern gets -32602; see resource_not_found_code_follows_era)
        let read_err = handle_message(
            json!({"jsonrpc":"2.0","id":"r-err","method":"resources/read","params":{"uri":"cad://session/sess1/snapshot/nonexistent.png"}}),
            &mut clients,
            &mut tasks,
            &mut resources,
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(read_err["error"]["code"], -32002);
    }

    #[test]
    fn capture_layout_cache_isolates_bounds_across_layouts() {
        let mut resources = ResourceStore::default();
        let m_uri = resources.insert_layout_manifest(
            "s1",
            "Model",
            json!({"world_bounds":[0.0, 0.0, 1000.0, 500.0],"renderer":"gpu"}),
        );
        assert_eq!(m_uri, "cad://session/s1/layout/Model/pyramid/manifest.json");
        let s_uri = resources.insert_layout_manifest(
            "s1",
            "Sheet 1",
            json!({"world_bounds":[0.0, 0.0, 297.0, 210.0],"renderer":"cpu"}),
        );
        assert_eq!(
            s_uri,
            "cad://session/s1/layout/Sheet%201/pyramid/manifest.json"
        );

        assert_eq!(
            resolve_tile_base_bounds("stdio", &json!({}), &resources, "s1", Some("model")).unwrap(),
            [0.0, 0.0, 1000.0, 500.0]
        );
        assert_eq!(
            resolve_tile_base_bounds("stdio", &json!({}), &resources, "s1", Some("sheet 1")).unwrap(),
            [0.0, 0.0, 297.0, 210.0]
        );
        assert!(
            resolve_tile_base_bounds("stdio", &json!({}), &resources, "s1", Some("Uncaptured")).is_err()
        );
        assert_eq!(
            resolve_tile_base_bounds(
                "stdio",
                &json!({"bounds": [0.0, 0.0, 420.0, 297.0]}),
                &resources,
                "s1",
                Some("Uncaptured"),
            )
            .unwrap(),
            [0.0, 0.0, 420.0, 297.0]
        );

        let t_model = resources.insert_tile_for_layout(
            "s1",
            Some("Model"),
            1,
            0,
            0,
            "AAAA".into(),
            3,
            json!({"layout":"Model","tag":"model-tile"}),
        );
        let t_sheet = resources.insert_tile_for_layout(
            "s1",
            Some("Sheet 1"),
            1,
            0,
            0,
            "BBBB".into(),
            3,
            json!({"layout":"Sheet 1","tag":"sheet-tile"}),
        );
        assert_eq!(t_model, "cad://session/s1/layout/Model/tile/1/0/0.png");
        assert_eq!(t_sheet, "cad://session/s1/layout/Sheet%201/tile/1/0/0.png");

        let mut clients = HashMap::new();
        let mut tasks = TaskStore::default();
        let read_s_man = handle_message(
            json!({"jsonrpc":"2.0","id":"r-sman","method":"resources/read","params":{"uri":s_uri}}),
            &mut clients,
            &mut tasks,
            &mut resources,
            &mut detached_pump(),
        )
        .unwrap();
        let s_man_txt = read_s_man["result"]["contents"][0]["text"]
            .as_str()
            .unwrap();
        assert!(s_man_txt.contains("cad://session/s1/layout/Sheet%201/tile/{level}/{x}/{y}.png"));

        let read_m_tile = handle_message(
            json!({"jsonrpc":"2.0","id":"r-mtile","method":"resources/read","params":{"uri":t_model}}),
            &mut clients,
            &mut tasks,
            &mut resources,
            &mut detached_pump(),
        )
        .unwrap();
        assert_eq!(read_m_tile["result"]["contents"][0]["blob"], "AAAA");

        let read_s_tile_json = handle_message(
            json!({"jsonrpc":"2.0","id":"r-stile-json","method":"resources/read","params":{"uri":"cad://session/s1/layout/Sheet%201/tile/1/0/0.json"}}),
            &mut clients,
            &mut tasks,
            &mut resources,
            &mut detached_pump(),
        )
        .unwrap();
        assert!(
            read_s_tile_json["result"]["contents"][0]["text"]
                .as_str()
                .unwrap()
                .contains("sheet-tile")
        );

        let untagged = json!({"world_bounds": [0.0, 0.0, 10.0, 10.0]});
        let model = json!({"layout": "Model", "world_bounds": [0.0, 0.0, 10.0, 10.0]});
        assert!(!manifest_layout_differs(Some(&untagged), None));
        assert!(manifest_layout_differs(Some(&untagged), Some("Sheet1")));
        assert!(!manifest_layout_differs(Some(&model), Some("model")));
        assert!(manifest_layout_differs(Some(&model), Some("Sheet1")));
        assert!(manifest_layout_differs(Some(&model), None));
    }

    #[test]
    fn pyramid_tiling_protocol_and_resources() {
        let mut clients = HashMap::new();
        let mut tasks = TaskStore::default();
        let mut resources = ResourceStore::default();

        // 1. Verify ocs_capture schema properties
        let tools = tool_definitions();
        let capture_tool = tools
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "ocs_capture")
            .expect("ocs_capture tool exists");
        let props = &capture_tool["inputSchema"]["properties"];
        assert!(props.get("tile").is_some());
        assert_eq!(props["tile"]["type"], "object");
        assert!(props.get("pyramid_manifest").is_some());
        assert_eq!(props["pyramid_manifest"]["type"], "boolean");

        // 2. Insert pyramid manifest and tile
        let manifest = ocs_render::tiling::compute_pyramid_manifest(
            "sess1",
            "Millimeters",
            [0.0, 0.0, 500.0, 300.0],
            3,
            512,
        );
        let manifest_val = serde_json::to_value(&manifest).unwrap();
        let manifest_uri = resources.insert_pyramid_manifest("sess1", manifest_val);
        assert_eq!(manifest_uri, "cad://session/sess1/pyramid/manifest.json");

        let tile_data = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        let tile_uri = resources.insert_tile(
            "sess1",
            1,
            0,
            1,
            tile_data.to_string(),
            68,
            json!({
                "width": 512,
                "height": 512,
                "pyramid": {
                    "level": 1,
                    "x": 0,
                    "y": 1,
                    "tile_world_bounds": [0.0, 0.0, 250.0, 150.0]
                }
            }),
        );
        assert_eq!(tile_uri, "cad://session/sess1/tile/1/0/1.png");

        // 3. Test resources/list includes manifest and tile
        let listed = handle_message(
            json!({"jsonrpc":"2.0","id":"r-list-pyr","method":"resources/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}}}),
            &mut clients,
            &mut tasks,
            &mut resources,
            &mut detached_pump(),
        )
        .unwrap();
        let res_arr = listed["result"]["resources"].as_array().unwrap();
        assert!(res_arr.iter().any(|r| r["uri"] == manifest_uri));
        assert!(res_arr.iter().any(|r| r["uri"] == tile_uri));

        // 4. Test resources/read with manifest
        let read_man = handle_message(
            json!({"jsonrpc":"2.0","id":"r-read-man","method":"resources/read","params":{"uri":manifest_uri}}),
            &mut clients,
            &mut tasks,
            &mut resources,
            &mut detached_pump(),
        )
        .unwrap();
        let man_contents = read_man["result"]["contents"].as_array().unwrap();
        assert_eq!(man_contents[0]["mimeType"], "application/json");
        assert!(
            man_contents[0]["text"]
                .as_str()
                .unwrap()
                .contains("cad://session/sess1/tile/{level}/{x}/{y}.png")
        );

        // 5. Test resources/read with tile png
        let read_tile = handle_message(
            json!({"jsonrpc":"2.0","id":"r-read-tile","method":"resources/read","params":{"uri":tile_uri}}),
            &mut clients,
            &mut tasks,
            &mut resources,
            &mut detached_pump(),
        )
        .unwrap();
        let tile_contents = read_tile["result"]["contents"].as_array().unwrap();
        assert_eq!(tile_contents[0]["mimeType"], "image/png");
        assert_eq!(tile_contents[0]["blob"], tile_data);

        // 6. Test tool_result with tile payload
        let tile_tool_output = json!({
            "$resource": {
                "uri": tile_uri,
                "mimeType": "image/png",
                "hash": "tile-1-0-1",
                "bytes": 68
            },
            "metadata": {
                "width": 512,
                "height": 512,
                "pyramid": {
                    "level": 1,
                    "x": 0,
                    "y": 1,
                    "tile_world_bounds": [0.0, 0.0, 250.0, 150.0],
                    "tile_uri": tile_uri,
                    "manifest_uri": manifest_uri
                }
            }
        });
        let structured = tool_result_era(tile_tool_output, false);
        assert_eq!(structured["isError"], false);
        assert_eq!(structured["structuredContent"]["pyramid"]["level"], 1);
        assert_eq!(structured["structuredContent"]["pyramid"]["x"], 0);
        assert_eq!(structured["structuredContent"]["pyramid"]["y"], 1);
        assert_eq!(
            structured["structuredContent"]["pyramid"]["tile_uri"],
            tile_uri
        );
    }

    #[test]
    fn task_arguments_retain_a_generated_intent_request_id() {
        let arguments = task_arguments(
            "ocs_run",
            &json!({"command":"LINE","ocs_session_id":"session-1"}),
            &json!({"status":"running","request_id":"generated-id"}),
        );
        assert_eq!(
            arguments,
            json!({
                "command":"LINE",
                "ocs_session_id":"session-1",
                "request_id":"generated-id"
            })
        );

        let caller = task_arguments(
            "ocs_run",
            &json!({"command":"LINE","request_id":"caller-id"}),
            &json!({"status":"running","request_id":"generated-id"}),
        );
        assert_eq!(caller["request_id"], "caller-id");
        assert_eq!(
            task_arguments(
                "ocs_inspect",
                &json!({}),
                &json!({"status":"running","request_id":"generated-id"}),
            ),
            json!({})
        );
    }

    #[test]
    fn structured_results_conform_to_their_output_schemas() {
        // Spot-check the shape every schema'd result must have: an object
        // carrying ok, reachable through tool_result unchanged.
        let sample = json!({
            "ok": true,
            "status": "completed",
            "document_id": 1,
            "revision": 2,
            "geometry_revision": 3,
            "camera_revision": 4
        });
        let result = tool_result_era(sample, false);
        assert_eq!(result["isError"], false);
        assert_eq!(result["structuredContent"]["ok"], true);
        assert_eq!(result["structuredContent"]["revision"], 2);
    }

    #[test]
    fn modern_tool_results_deduplicate_the_text_copy() {
        let big = json!({"ok": true, "status": "completed", "payload": "x".repeat(1000)});
        // Legacy keeps the full text copy alongside structuredContent.
        let legacy = tool_result_era(big.clone(), false);
        assert_eq!(
            legacy["content"][0]["text"].as_str().unwrap().len(),
            big.to_string().len()
        );
        // Modern truncates the text copy; structuredContent stays whole.
        let modern = tool_result_era(big.clone(), true);
        let text = modern["content"][0]["text"].as_str().unwrap();
        assert!(text.len() < 300 && text.ends_with('…'), "{text:.40}…");
        assert_eq!(modern["structuredContent"], big);
        // Errors carry no structuredContent, so their text stays complete.
        let err = json!({"ok": false, "error": "x".repeat(1000)});
        let modern_err = tool_result_era(err.clone(), true);
        assert_eq!(modern_err["content"][0]["text"], err.to_string());
        assert!(modern_err.get("structuredContent").is_none());
    }

    #[test]
    fn tool_result_handles_resource_and_both_modes() {
        // Resource-only delivery mode
        let res_value = json!({
            "$resource": {
                "uri": "cad://session/s1/snapshot/hash123.png",
                "mimeType": "image/png",
                "hash": "hash123",
                "bytes": 1024
            },
            "metadata": {
                "width": 800,
                "height": 600,
                "_spatial": {
                    "crs": "CAD_WCS",
                    "unit": "Millimeters",
                    "pixel_to_world_matrix": [0.05, 0.0, 0.0, -0.05, -20.0, 15.0],
                    "world_to_pixel_matrix": [20.0, 0.0, 0.0, -20.0, 400.0, 300.0]
                }
            }
        });
        let res_res = tool_result_era(res_value, false);
        assert_eq!(res_res["isError"], false);
        assert_eq!(res_res["structuredContent"]["_spatial"]["crs"], "CAD_WCS");
        assert_eq!(
            res_res["structuredContent"]["_spatial"]["unit"],
            "Millimeters"
        );
        assert_eq!(
            res_res["structuredContent"]["_spatial"]["pixel_to_world_matrix"],
            json!([0.05, 0.0, 0.0, -0.05, -20.0, 15.0])
        );
        let content = res_res["content"].as_array().unwrap();
        assert_eq!(content[0]["type"], "text");
        assert!(
            content[0]["text"]
                .as_str()
                .unwrap()
                .contains("cad://session/s1/snapshot/hash123.png")
        );
        assert_eq!(content[1]["type"], "resource_link");
        assert_eq!(content[1]["name"], "Captured viewport");
        assert_eq!(content[1]["mimeType"], "image/png");
        assert!(content[1].get("resource").is_none());
        assert_eq!(content[1]["uri"], "cad://session/s1/snapshot/hash123.png");
        // Ensure no image block was sent
        assert!(!content.iter().any(|c| c["type"] == "image"));

        // Both mode
        let both_value = json!({
            "$image": "base64data",
            "$resource": {
                "uri": "cad://session/s1/snapshot/hash123.png",
                "mimeType": "image/png",
                "hash": "hash123",
                "bytes": 1024
            },
            "metadata": {"width": 800}
        });
        let both_res = tool_result_era(both_value, false);
        let both_content = both_res["content"].as_array().unwrap();
        assert!(both_content.iter().any(|c| c["type"] == "resource_link"));
        assert!(both_content.iter().any(|c| c["type"] == "image"));
    }

    #[test]
    fn gui_failures_are_mcp_errors() {
        let result = tool_result_era(json!({
            "ok":false,
            "status":"failed",
            "code":"stale_state",
            "error":"Refresh state before editing"
        }), false);
        assert_eq!(result["isError"], true);
        assert!(result.get("structuredContent").is_none());
        assert!(
            result["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("stale_state")
        );
    }

    #[test]
    fn every_capture_delivers_its_image() {
        for metadata in [
            json!({"hash":"hash-1","uri":"cad://session/s/snapshot/hash-1.png"}),
            json!({"hash":"hash-2","uri":"cad://session/s/snapshot/hash-2.png","revision":12}),
        ] {
            let result = tool_result_era(json!({
                "$image":"capture-png",
                "metadata":metadata
            }), false);
            assert_eq!(result["isError"], false);
            assert_eq!(result["structuredContent"], metadata);
            assert!(
                result["content"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|block| block["type"] == "image" && block["data"] == "capture-png")
            );
        }
    }

    #[test]
    fn bridge_identity_is_exposed_on_handshake_payloads() {
        // Agents never see MCP serverInfo, so the build announcement must
        // ride on payloads they do see: session states and hello/capabilities.
        let identity = bridge_identity();
        assert_eq!(identity["name"], "OpenCADStudio");
        assert!(identity["version"].as_str().is_some());
        assert!(identity["build_rev"].as_str().is_some());
        assert!(identity["build_profile"].as_str().is_some());
        assert_eq!(identity["tool_schema"], Value::String(tool_schema_digest()));

        let stamped = with_bridge_identity(json!({"ok": true, "session_id": "s"}));
        assert_eq!(stamped["bridge"]["name"], "OpenCADStudio");
        assert_eq!(stamped["ok"], true);
        // Non-objects pass through untouched.
        assert_eq!(with_bridge_identity(json!([1, 2])), json!([1, 2]));
    }
}
