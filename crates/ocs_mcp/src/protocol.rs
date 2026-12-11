//! MCP/JSON-RPC protocol layer: handshake and discovery, legacy-vs-modern
//! result envelopes, error-code eras, `tools/call` rendering, and the
//! modern tasks extension. This layer is pure message translation — it
//! owns no session state; `server.rs` holds the state and feeds messages
//! here, and transports never see protocol shapes.
//!
//! Task polls take an operation fast path for single-op execute tasks
//! (one editor `operation` poll by request id, no re-validation or
//! re-dispatch); batch and capture tasks fall back to re-issuing the
//! retained call with a zero wait. A bridge completion report can replace
//! both without changing this layer's shapes.

use crate::catalog::{INSTRUCTIONS, available_tool_names, tool_definitions_cached, tool_schema_digest};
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
                        "tools":{"listChanged":false},
                        "prompts":{"listChanged":false},
                        "completions":{},
                        "logging":{},
                        "resources":{"subscribe":false,"listChanged":false},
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
                        "tools":{},
                        "prompts":{},
                        "completions":{},
                        "logging":{},
                        "resources":{},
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
                json!({"tools":tool_definitions_cached()}),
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
            if !available.contains(&name) {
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


