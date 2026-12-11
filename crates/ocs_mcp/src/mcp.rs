//! Client-neutral MCP adapter for the live desktop editor.
//!
//! `OpenCADStudio --mcp` speaks MCP over stdio. All drawing work is forwarded
//! to the authenticated GUI control bridge; this module contains no geometry.
//!
//! This module is the public facade. The implementation lives in the
//! sibling layers: `server` (the loop and its state), `protocol` (JSON-RPC
//! shapes), `tools` (dispatch), `bridge` (editor sessions), `capture`,
//! `resources`, `tasks`, `catalog`, `pump`, `platform`, `capture_diff`,
//! `guides`, `agent_sync`, `error` and `util`. Items the HTTP transport
//! and the editor shell use are re-exported here under their historical
//! `crate::mcp::` paths.

// This facade re-exports layer items for sibling modules and for the
// unit tests below; not every re-export is used from here.
#![allow(unused_imports)]

pub use crate::agent_sync::sync_agent_tool_schemas;
pub use crate::config::{set_headless, set_headless_read_only};
pub use crate::catalog::{INSTRUCTIONS, tool_definitions};
pub use crate::server::run;

pub(crate) use crate::bridge::{GuiClient, descriptors, normalize_intent_arguments};
pub(crate) use crate::catalog::{
    EXECUTE_OPS, capture_input_schema, execute_output_schema, read_output_schema,
};
pub(crate) use crate::pump::Inbound;
pub(crate) use crate::server::serve_messages;
pub(crate) use crate::tools::{call_tool_for, read_resource};

// The unit tests below were written against the pre-split single module
// and reach the layers through this namespace.
#[cfg(test)]
use crate::mcp_ops::{MAX_BATCH_STEPS, batch_bindings, validate_execute_request};
#[cfg(test)]
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
#[cfg(test)]
use serde_json::{Value, json};
#[cfg(test)]
use std::collections::{HashMap, VecDeque};
#[cfg(test)]
use std::path::PathBuf;
#[cfg(test)]
use std::time::{Duration, Instant, SystemTime};
#[cfg(target_os = "linux")]
pub(crate) use crate::platform::pid_alive;
#[cfg(test)]
pub(crate) use crate::bridge::{
    BatchExecution, Descriptor, MAX_REQUEST, MAX_RESPONSE, adopt_refreshed_state,
    batch_result, cached_batch_result, claim_pid_alive, exchange,
    hydrate_batch_steps_file, insert_default, launch_args, log_file, now_unix_secs,
    read_startup_lock_at, refresh_client_states, release_startup_lock,
    resolve_batch_step, resolve_intent_session, select_session_candidate, sessions,
    stale_before_first_step, start_gui, startup_lock_path_for, summarize_batch_response,
    trim_batches, try_claim_startup_lock, write_startup_lock_at, STARTUP_LOCK_TTL_SECS,
};
#[cfg(test)]
pub(crate) use crate::capture::{
    TempCaptureFile, bounds_from_array, capture_layout_matches, manifest_layout_differs,
    parse_tile_subpath, private_capture_dir, read_private_capture,
    refuse_retired_capture_parameters, resolve_tile_base_bounds, serve_tile_resource,
    spatial_world_bounds,
};
#[cfg(test)]
pub(crate) use crate::config::McpConfig;
pub(crate) use crate::capture_diff::{
    CompareCapturesOptions, compare_cached_captures, decode_cached_rgba,
};
#[cfg(test)]
pub(crate) use crate::catalog::{
    READ_OPS, available_tool_names, execute_input_schema, tool_definitions_cached,
    tool_schema_digest, TOOL_SCHEMA_DIGEST,
};
#[cfg(test)]
#[allow(unused_imports)]
pub(crate) use crate::catalog::execute_request_schema;
#[cfg(test)]
pub(crate) use crate::error::CallError;
#[cfg(test)]
pub(crate) use crate::guides::{GUIDES, guide_resource, guide_resources};
#[cfg(test)]
pub(crate) use crate::platform::private_descriptor;
#[cfg(test)]
pub(crate) use crate::platform::live_pids_invalidate;
#[cfg(any(windows, target_os = "macos", test))]
pub(crate) use crate::platform::stale_snapshot_may_delete;
#[cfg(test)]
pub(crate) use crate::protocol::{
    CACHE_TTL_MS, MODERN_PROTOCOL_VERSION, PROTOCOL_VERSION, RESOURCE_TTL_MS,
    answer_without_state, bridge_identity, error_result, handle_message_for, log_notification,
    modern_request,
    poll_task, protocol_result, response, rpc_error, server_info, supports_tasks,
    task_arguments, task_operation_request, task_value, tool_result_era,
    unsupported_protocol, with_bridge_identity,
};
#[cfg(test)]
pub(crate) use crate::protocol::handle_message;
#[cfg(test)]
pub(crate) use crate::pump::{
    CancelPump, NotificationHub, PumpEvent, interactive_timeout, is_cancel_for, mcp_key,
    wait_deadline, write_stdout_line,
};
#[cfg(test)]
pub(crate) use crate::resources::{
    CachedSnapshot, ClientResources, ResourceStore, decode_uri_segment, encode_uri_segment,
};
#[cfg(test)]
pub(crate) use crate::server::{Server, TransportPolicy, idle_cancel, schema_sync_enabled};
#[cfg(test)]
pub(crate) use crate::tasks::{McpTask, StoredTask, TaskStore, TASK_TTL_MS};
#[cfg(test)]
pub(crate) use crate::tools::{
    call_tool, compact_state, hatch_patterns_catalog_response, preflight_request,
    response_handles, shape_execute_response,
};
#[cfg(test)]
pub(crate) use crate::util::{exe_fingerprint, exe_superseded, iso8601_now, random_id};

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    /// A pump with no reader: waits behave exactly as before (quiet
    /// immediately), so tests that never cancel need no other changes.
    fn detached_pump() -> CancelPump {
        let (_tx, rx) = std::sync::mpsc::channel();
        CancelPump {
            rx,
            backlog: VecDeque::new(),
            outbox: VecDeque::new(),
            hub: NotificationHub::new(),
            expired_clients: crate::pump::expired_clients_queue(),
        }
    }

    #[test]
    fn advertises_the_shared_tools() {
        let tools = tool_definitions();
        let names: Vec<_> = tools
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            &names[..4],
            ["ocs_sessions", "ocs_read", "ocs_execute", "ocs_capture"]
        );
        assert_eq!(names.len(), 22);
        // The build announcement must live in the entry-point tool
        // description: global instructions don't reliably reach agents.
        assert!(
            tools[0]["description"]
                .as_str()
                .unwrap()
                .contains("`bridge`"),
            "ocs_sessions description must point at the bridge build identity"
        );
        assert_eq!(tools[0]["annotations"]["readOnlyHint"], false);
        for tool in [&tools[1], &tools[2], &tools[3]] {
            assert!(
                tool["inputSchema"]["properties"]
                    .get("session_id")
                    .is_none()
            );
            assert!(
                tool["inputSchema"]["properties"]
                    .get("ocs_session_id")
                    .is_some()
            );
        }
        let read_schema = &tools[1]["inputSchema"];
        for op in ["guide", "entity_schema", "validate", "state"] {
            ocs_base::schema_validation::validate_shape(read_schema, &json!({"op":op}), "").unwrap();
        }
        assert_eq!(
            tools[2]["inputSchema"]["properties"]["request"]["required"],
            json!(["op", "request_id"])
        );
        let request_variants = tools[2]["inputSchema"]["properties"]["request"]["anyOf"]
            .as_array()
            .unwrap();
        assert_eq!(request_variants.len(), EXECUTE_OPS.len());
        assert_eq!(
            tools[2]["inputSchema"]["properties"]["request"]["properties"]["steps"]["maxItems"],
            MAX_BATCH_STEPS
        );
        assert_eq!(
            tools[2]["inputSchema"]["properties"]["response_detail"]["default"],
            "compact"
        );
        assert_eq!(
            tools[3]["inputSchema"]["properties"]["scope"]["default"],
            "viewport"
        );
        assert_eq!(
            tools[3]["inputSchema"]["properties"]["delivery"]["default"],
            "inline"
        );
        let find_variant = |op_name: &str| {
            request_variants
                .iter()
                .map(|v| {
                    tools[2]["inputSchema"]
                        .pointer(v["$ref"].as_str().unwrap().strip_prefix('#').unwrap())
                        .expect("operation reference resolves")
                })
                .find(|v| v["properties"]["op"]["enum"][0] == op_name)
                .cloned()
                .unwrap_or_else(|| panic!("variant for {op_name} exists"))
        };
        let run_var = find_variant("run");
        assert_eq!(run_var["properties"]["cmd"]["type"], "string");
        assert!(READ_OPS.contains(&"capabilities"));
        assert!(READ_OPS.contains(&"blocks"));
        assert!(READ_OPS.contains(&"records"));
        assert!(READ_OPS.contains(&"record_schema"));
        assert!(READ_OPS.contains(&"audit"));
        assert!(READ_OPS.contains(&"text_search"));
        assert!(READ_OPS.contains(&"text_audit"));
        assert!(EXECUTE_OPS.contains(&"set_properties"));
        assert!(EXECUTE_OPS.contains(&"save_verified"));
        assert!(EXECUTE_OPS.contains(&"text_replace"));
        assert!(crate::mcp_ops::find_op("text_replace").unwrap().batchable);
        let save_var = find_variant("save_verified");
        assert_eq!(save_var["properties"]["target_version"]["enum"][0], "R14");
        assert_eq!(
            tools[1]["inputSchema"]["properties"]["parameters"]["properties"]["where"]["items"]["properties"]
                ["op"]["enum"],
            json!([
                "eq",
                "ne",
                "lt",
                "lte",
                "gt",
                "gte",
                "contains",
                "starts_with",
                "ends_with",
                "in",
                "exists",
                "not_exists"
            ])
        );
        let set_props_var = find_variant("set_properties");
        assert_eq!(
            set_props_var["properties"]["updates"]["items"]["required"],
            json!(["path", "value"])
        );
        assert!(tools[0].get("outputSchema").is_some());
        assert!(tools[1].get("outputSchema").is_some());
        assert!(tools[2].get("outputSchema").is_some());
    }

    #[test]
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
    fn intent_task_redispatch_reuses_the_request_and_implicit_session() {
        let client = |session_id: &str| GuiClient {
            descriptor: Descriptor {
                session_id: session_id.into(),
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
        };
        let mut clients = HashMap::new();
        clients.insert("session-1".into(), client("session-1"));

        let normalized =
            normalize_intent_arguments("ocs_run", &json!({"command":"LINE"}), &clients, &McpConfig::snapshot()).unwrap();
        assert_eq!(normalized["ocs_session_id"], "session-1");
        let request_id = normalized["request_id"].as_str().unwrap();
        let descriptor = crate::mcp_intent::find_descriptor("ocs_run").unwrap();
        let (facade, initial) =
            crate::mcp_intent::facade_arguments(descriptor, &normalized, "session-1", None);
        assert_eq!(facade, "ocs_execute");
        assert_eq!(
            initial["request"],
            json!({"op":"run","cmd":"LINE","request_id":request_id})
        );

        let retained = task_arguments(
            "ocs_run",
            &normalized,
            &json!({"status":"running","request_id":request_id}),
        );
        clients.insert("session-2".into(), client("session-2"));
        let mut poll = normalize_intent_arguments("ocs_run", &retained, &clients, &McpConfig::snapshot()).unwrap();
        poll["wait_seconds"] = json!(0);
        let (_, polled) = crate::mcp_intent::facade_arguments(
            descriptor,
            &poll,
            poll["ocs_session_id"].as_str().unwrap(),
            None,
        );

        let mut expected = initial;
        expected["wait_seconds"] = json!(0);
        assert_eq!(polled, expected);
        assert_eq!(polled["ocs_session_id"], "session-1");
        assert_eq!(polled["request"]["request_id"], request_id);
        assert!(polled["request"].get("wait_seconds").is_none());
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
    fn intent_session_selection_prefers_an_explicit_non_empty_id() {
        let selected = select_session_candidate(
            Some("explicit"),
            &["connected".to_string()],
            &["discovered".to_string()],
        )
        .unwrap();
        assert_eq!(selected.as_deref(), Some("explicit"));

        let selected = select_session_candidate(
            Some(""),
            &["connected".to_string()],
            &["discovered".to_string()],
        )
        .unwrap();
        assert_eq!(selected.as_deref(), Some("connected"));
    }

    #[test]
    fn intent_session_selection_uses_the_sole_connected_or_discovered_session() {
        let connected = select_session_candidate(
            None,
            &["connected".to_string()],
            &["discovered-1".to_string(), "discovered-2".to_string()],
        )
        .unwrap();
        assert_eq!(connected.as_deref(), Some("connected"));

        let discovered = select_session_candidate(None, &[], &["discovered".to_string()]).unwrap();
        assert_eq!(discovered.as_deref(), Some("discovered"));
        assert_eq!(select_session_candidate(None, &[], &[]).unwrap(), None);
    }

    #[test]
    fn intent_session_selection_rejects_multiple_candidates() {
        for (connected, discovered) in [
            (vec!["one".to_string(), "two".to_string()], vec![]),
            (vec![], vec!["one".to_string(), "two".to_string()]),
        ] {
            let error = select_session_candidate(None, &connected, &discovered).unwrap_err();
            assert!(error.contains("Multiple"), "{error}");
            assert!(error.contains("ocs_session_id"), "{error}");
        }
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
    fn cancelled_notifications_are_accepted_silently() {
        // No response to notifications, even for cancel (nothing in flight
        // in a unit test; live waits honor it — see wait_deadline below).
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
    fn cancel_matching_and_wait_deadlines() {
        // Only a cancel naming our in-flight MCP id counts; anything else
        // (other ids, pings, results) is ignored by the wait, not eaten.
        assert!(is_cancel_for(
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":7}}"#,
            "7"
        ));
        assert!(!is_cancel_for(
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":8}}"#,
            "7"
        ));
        assert!(!is_cancel_for(
            r#"{"jsonrpc":"2.0","id":7,"method":"ping"}"#,
            "7"
        ));
        assert!(!is_cancel_for("not json at all", "7"));
        // String ids compare as strings: 7 != "7".
        assert!(!is_cancel_for(
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":7}}"#,
            "\"7\""
        ));
        // Interactive picks may legitimately take minutes; everything else
        // keeps the 60 s clamp.
        assert_eq!(
            wait_deadline("user_select", 3600.0),
            Duration::from_secs(600)
        );
        assert_eq!(wait_deadline("getpoint", 5.0), Duration::from_secs(5));
        assert_eq!(wait_deadline("run", 3600.0), Duration::from_secs(60));
        assert_eq!(wait_deadline("run", 5.0), Duration::from_secs(5));
        // The ceiling dismisses; anything below returns running for re-poll.
        assert!(!interactive_timeout(5.0));
        assert!(!interactive_timeout(599.0));
        assert!(interactive_timeout(600.0));
        assert!(interactive_timeout(3600.0));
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
    fn tool_titles_are_top_level_and_annotations_allowlisted() {
        // Title lives top-level (2026-07-28 Tool shape), not nested.
        let tools = tool_definitions();
        for tool in tools.as_array().unwrap() {
            assert!(tool["title"].as_str().is_some());
            assert!(tool["annotations"].get("title").is_none());
            let annotations = tool["annotations"].as_object().unwrap();
            for key in annotations.keys() {
                assert!(
                    [
                        "readOnlyHint",
                        "destructiveHint",
                        "idempotentHint",
                        "openWorldHint"
                    ]
                    .contains(&key.as_str()),
                    "unexpected annotation key: {key}"
                );
            }
        }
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
    fn outbox_routes_http_notifications_to_the_hub() {
        let hub = NotificationHub::new();
        let (_stream_id, events) = hub.register("http-1");
        let (_tx, rx) = std::sync::mpsc::channel();
        let mut pump = CancelPump {
            rx,
            backlog: VecDeque::new(),
            outbox: VecDeque::new(),
            hub: hub.clone(),
            expired_clients: crate::pump::expired_clients_queue(),
        };
        pump.notify("http-1", json!({"n": 1}));
        pump.notify("stdio", json!({"n": 2}));
        assert_eq!(pump.drain_outbox(), vec![json!({"n": 2})]);
        let (id, value) = events.recv().unwrap();
        assert_eq!(id, 1);
        assert_eq!(value, json!({"n": 1}));
        assert_eq!(hub.replay("http-1", 0), vec![(1, json!({"n": 1}))]);
        assert!(hub.replay("http-1", 1).is_empty());
    }

    #[test]
    fn outbox_drains_stdio_notifications_and_drops_http_ones() {
        let mut pump = detached_pump();
        pump.notify("stdio", json!({"n": 1}));
        pump.notify("http-session", json!({"n": 2}));
        pump.notify("stdio", json!({"n": 3}));
        assert_eq!(pump.drain_outbox(), vec![json!({"n": 1}), json!({"n": 3})]);
        assert!(pump.drain_outbox().is_empty());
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
    fn server_evicts_an_expired_clients_state() {
        let (_tx, rx) = std::sync::mpsc::channel();
        let mut server = Server::new(
            rx,
            NotificationHub::new(),
            McpConfig::snapshot(),
            crate::pump::expired_clients_queue(),
        );
        server.tasks.insert_for("http-1", stub_task("t1"));
        server.tasks.insert_for("stdio", stub_task("t2"));
        server
            .resources
            .for_client("http-1")
            .insert("s1", "h1", "eA==".into(), 2, json!({}));
        server
            .resources
            .for_client("stdio")
            .insert("s1", "h2", "eA==".into(), 2, json!({}));
        server.pump.notify("http-1", json!({"n": 1}));
        server.pump.notify("stdio", json!({"n": 2}));

        server.evict_client("http-1");

        assert!(server.tasks.get_mut_for("http-1", "t1").is_none());
        assert!(server.tasks.get_mut_for("stdio", "t2").is_some());
        assert!(server.resources.of_client("http-1").is_none());
        assert!(server.resources.of_client("stdio").is_some());
        assert_eq!(server.pump.drain_outbox(), vec![json!({"n": 2})]);
    }

    #[test]
    fn gui_client_reuses_one_connection_across_requests() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (accepted_tx, accepted_rx) = std::sync::mpsc::channel::<()>();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = accepted_tx.send(());
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 {
                    break;
                }
                stream
                    .write_all(b"{\"ok\":true,\"status\":\"completed\",\"state\":{\"document_id\":1,\"revision\":1}}\n")
                    .unwrap();
            }
        });
        let mut gui = GuiClient {
            descriptor: Descriptor {
                session_id: "s1".into(),
                port,
                token: "t".into(),
                pid: None,
            },
            state: json!({}),
            client_id: "test".into(),
            batches: VecDeque::new(),
            inflight: HashMap::new(),
            dismissed: VecDeque::new(),
            conn: None,
        };
        for _ in 0..2 {
            let reply = gui
                .request(json!({"op": "state"}), 0.0, &mut detached_pump(), None)
                .unwrap();
            assert_eq!(reply["status"], "completed");
        }
        // One accepted connection served both requests.
        accepted_rx.recv().unwrap();
        assert!(accepted_rx.try_recv().is_err());
        drop(gui);
        server.join().unwrap();
    }

    #[test]
    fn gui_client_reconnects_when_the_editor_closes_the_connection() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (accepted_tx, accepted_rx) = std::sync::mpsc::channel::<()>();
        let server = std::thread::spawn(move || {
            // Each connection answers exactly one request, then closes —
            // the pre-persistence editor shape.
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let _ = accepted_tx.send(());
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                stream
                    .write_all(b"{\"ok\":true,\"status\":\"completed\",\"state\":{\"document_id\":1,\"revision\":1}}\n")
                    .unwrap();
            }
        });
        let mut gui = GuiClient {
            descriptor: Descriptor {
                session_id: "s1".into(),
                port,
                token: "t".into(),
                pid: None,
            },
            state: json!({}),
            client_id: "test".into(),
            batches: VecDeque::new(),
            inflight: HashMap::new(),
            dismissed: VecDeque::new(),
            conn: None,
        };
        for _ in 0..2 {
            let reply = gui
                .request(json!({"op": "state"}), 0.0, &mut detached_pump(), None)
                .unwrap();
            assert_eq!(reply["status"], "completed");
        }
        assert!(accepted_rx.recv_timeout(Duration::from_secs(5)).is_ok());
        assert!(accepted_rx.recv_timeout(Duration::from_secs(5)).is_ok());
        drop(gui);
        server.join().unwrap();
    }

    #[test]
    fn refresh_prunes_clients_whose_editor_is_gone() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let live_port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            stream
                .write_all(b"{\"ok\":true,\"status\":\"completed\",\"document_id\":1,\"revision\":2}\n")
                .unwrap();
        });
        // A port with nothing listening: bind then drop to reserve-then-free.
        let dead_port = {
            let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
            probe.local_addr().unwrap().port()
        };
        let stub = |session_id: &str, port: u16| GuiClient {
            descriptor: Descriptor {
                session_id: session_id.into(),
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
        };
        let mut clients = HashMap::new();
        clients.insert("live".to_string(), stub("live", live_port));
        clients.insert("dead".to_string(), stub("dead", dead_port));
        refresh_client_states(&mut clients);
        assert!(clients.contains_key("live"), "answering editor stays");
        assert!(!clients.contains_key("dead"), "silent editor is pruned");
        assert_eq!(clients["live"].state["revision"], 2, "live state adopted");
        drop(clients);
        server.join().unwrap();
    }

    fn modern_params() -> Value {
        json!({"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{"extensions":{"io.modelcontextprotocol/tasks":{}}}}})
    }

    fn stub_task(id: &str) -> McpTask {
        McpTask {
            id: id.into(),
            name: "ocs_read".into(),
            arguments: json!({}),
            created_at: iso8601_now(),
            last_updated_at: iso8601_now(),
            result: None,
            error: None,
            cancelled: false,
            progress_token: None,
            polls: 0,
        }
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
    fn snapshot_and_tile_byte_budgets_evict_oldest_first() {
        let mut resources = ResourceStore::default();
        // Fake `bytes_len` values: the budget accounts the semantic size,
        // so no giant allocations are needed to exercise eviction.
        let big = 200 * 1024 * 1024;
        let first = resources.insert("s1", "aaaa1111", "eA==".into(), big, json!({}));
        let second = resources.insert("s1", "bbbb2222", "eA==".into(), big, json!({}));
        let own = resources.of_client("stdio").unwrap();
        assert!(!own.snapshots.contains_key(&first));
        assert!(own.snapshots.contains_key(&second));

        let mut resources = ResourceStore::default();
        let first = resources.insert_tile("s1", 0, 0, 0, "eA==".into(), big, json!({}));
        let second = resources.insert_tile("s1", 1, 0, 0, "eA==".into(), big, json!({}));
        let own = resources.of_client("stdio").unwrap();
        assert!(!own.tiles.contains_key(&first));
        assert!(own.tiles.contains_key(&second));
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
    #[serial]
    fn schema_sync_respects_opt_out() {
        std::env::set_var("OCS_SKIP_SCHEMA_SYNC", "1");
        assert!(!schema_sync_enabled());
        std::env::remove_var("OCS_SKIP_SCHEMA_SYNC");
        assert!(schema_sync_enabled());
    }

    #[test]
    fn stale_snapshots_never_delete_fresh_descriptors() {
        // Regression: a cached PID snapshot predates a GUI spawn, so the
        // newborn pid is "missing" from it. Deletion must still wait until
        // the file is older than the grace period (slow starters write
        // late); unknown snapshot state never deletes either.
        assert!(!stale_snapshot_may_delete(true, Duration::from_secs(0)));
        assert!(!stale_snapshot_may_delete(true, Duration::from_secs(59)));
        assert!(stale_snapshot_may_delete(true, Duration::from_secs(120)));
        assert!(stale_snapshot_may_delete(true, Duration::from_secs(3600)));
        assert!(!stale_snapshot_may_delete(false, Duration::from_secs(3600)));
    }

    #[test]
    fn capture_accepts_optional_request_id() {
        // Strict clients insist on sending request_id even though capture
        // is not idempotency-keyed: declare it optional so they can.
        let tools = tool_definitions();
        let capture = tools
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "ocs_capture")
            .unwrap();
        let prop = &capture["inputSchema"]["properties"]["request_id"];
        assert_eq!(prop["type"], "string");
        assert!(
            !capture["inputSchema"]
                .get("required")
                .and_then(Value::as_array)
                .is_some_and(|req| req.contains(&json!("request_id")))
        );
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
    fn capture_does_not_advertise_a_visual_diff() {
        let tools = tool_definitions();
        let capture_tool = tools
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "ocs_capture")
            .expect("ocs_capture tool exists");
        let props = &capture_tool["inputSchema"]["properties"];
        for retired in ["diff", "diff_mode", "reset_diff_baseline"] {
            assert!(
                props.get(retired).is_none(),
                "ocs_capture still advertises '{retired}'"
            );
        }
        assert_eq!(props["delivery"]["type"], "string");

        for retired in ["diff", "diff_mode", "reset_diff_baseline"] {
            let mut arguments = json!({"ocs_session_id": "s1"});
            arguments[retired] = json!(true);
            let error = refuse_retired_capture_parameters(&arguments)
                .expect_err("the retired parameter must be refused, not ignored");
            assert!(
                error.contains(retired),
                "'{retired}' must be named in the refusal: {error}"
            );
        }
        assert!(refuse_retired_capture_parameters(&json!({"ocs_session_id": "s1"})).is_ok());
    }

    #[test]
    fn capture_schema_exposes_layout_and_aspect_fit() {
        let schema = capture_input_schema();
        let props = schema["properties"].as_object().unwrap();
        assert_eq!(props["layout"]["type"], "string");
        assert_eq!(props["layout"]["minLength"], 1);
        assert_eq!(props["aspect_fit"]["type"], "boolean");
        assert_eq!(props["aspect_fit"]["default"], false);
        assert_eq!(props["renderer"]["type"], "string");
        assert_eq!(props["renderer"]["enum"], json!(["auto", "gpu", "cpu"]));
        assert_eq!(props["renderer"]["default"], "auto");
        assert_eq!(props["document_id"]["type"], "integer");
        assert_eq!(props["document_id"]["minimum"], 0);

        let required = schema
            .get("required")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        assert!(!required.contains(&json!("layout")));
        assert!(!required.contains(&json!("aspect_fit")));
        assert!(!required.contains(&json!("renderer")));
        assert!(!required.contains(&json!("document_id")));
        assert!(!required.contains(&json!("ocs_session_id")));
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
    fn task_store_evicts_tasks_past_their_advertised_ttl() {
        let mk = |id: &str| McpTask {
            id: id.into(),
            name: "ocs_execute".into(),
            arguments: json!({}),
            created_at: iso8601_now(),
            last_updated_at: iso8601_now(),
            result: None,
            error: None,
            cancelled: false,
            progress_token: None,
            polls: 0,
        };
        let t0 = Instant::now();
        let mut store = TaskStore::default();
        store.insert_at(mk("first"), t0);

        let within_ttl = t0 + Duration::from_millis(TASK_TTL_MS) - Duration::from_secs(1);
        assert!(store.get_mut_at("first", within_ttl).is_some());

        let past_ttl = t0 + Duration::from_millis(TASK_TTL_MS) + Duration::from_secs(1);
        assert!(store.get_mut_at("first", past_ttl).is_none());

        store.insert_at(mk("first"), t0);
        store.insert_at(mk("second"), past_ttl);
        assert_eq!(store.tasks.len(), 1);
        assert!(store.get_mut_at("second", past_ttl).is_some());
    }

    #[test]
    fn only_a_first_step_stale_state_is_retryable() {
        let stale = json!({"ok":false,"code":"stale_state"});
        let batch = |next| BatchExecution {
            client: "stdio".into(),
            id: "b".into(),
            request: json!({}),
            steps: Vec::new(),
            next,
            active: None,
            pending: None,
            results: Vec::new(),
            changes: Vec::new(),
            state: None,
            terminal: None,
        };
        assert!(stale_before_first_step(&batch(1), &stale));
        assert!(!stale_before_first_step(&batch(2), &stale), "step 0 ran");
        assert!(!stale_before_first_step(
            &batch(1),
            &json!({"ok":false,"code":"command_busy"})
        ));
    }

    #[test]
    fn a_refresh_never_retargets_another_document() {
        let current = json!({"document_id":2,"revision":1});
        assert!(adopt_refreshed_state(
            &current,
            &json!({"ok":true,"document_id":2,"revision":9})
        ));
        assert!(!adopt_refreshed_state(
            &current,
            &json!({"ok":true,"document_id":3,"revision":9})
        ));
        assert!(!adopt_refreshed_state(&current, &json!({"ok":false})));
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
    fn all_op_examples_pass_pre_dispatch_validation() {
        for op in crate::mcp_ops::OPS {
            let mut req: Value = serde_json::from_str(op.example)
                .unwrap_or_else(|e| panic!("invalid json example for {}: {e}", op.name));
            if let Some(obj) = req.as_object_mut() {
                obj.insert("request_id".into(), Value::String("example-id".into()));
            }
            let res = crate::mcp_ops::validate_request(&req, false);
            assert!(
                res.is_ok(),
                "example for op '{}' failed validation: {:?}",
                op.name,
                res.err()
            );

            if op.batchable {
                let mut batch_req: Value = serde_json::from_str(op.example).unwrap();
                if let Some(obj) = batch_req.as_object_mut() {
                    obj.remove("request_id");
                }
                let b_res = crate::mcp_ops::validate_request(&batch_req, true);
                assert!(
                    b_res.is_ok(),
                    "batch example for op '{}' failed validation: {:?}",
                    op.name,
                    b_res.err()
                );
            }
        }
    }

    #[test]
    fn pre_dispatch_validator_catches_unknown_parameters_as_warnings() {
        let req = json!({
            "op": "run",
            "request_id": "r1",
            "cmd": "LINE 0,0 10,0",
            "extra_param": 123
        });
        let res = crate::mcp_ops::validate_request(&req, false).expect("validation passes");
        assert_eq!(res.warnings.len(), 1);
        assert!(res.warnings[0].contains("unknown parameter 'extra_param' ignored for op 'run'"));

        // Batch step warnings propagation
        let batch = json!({
            "op": "batch",
            "request_id": "b1",
            "steps": [
                {"op": "run", "cmd": "LINE 0,0 10,0", "stray": true}
            ]
        });
        let batch_res = validate_execute_request(&batch, "batch").expect("batch passes");
        assert_eq!(batch_res.warnings.len(), 1);
        assert!(
            batch_res.warnings[0]
                .contains("batch step 0: unknown parameter 'stray' ignored for op 'run'")
        );
    }

    #[test]
    fn entities_set_rejects_unknown_fields_without_changing_legacy_warnings() {
        let request = json!({
            "op":"entities_set",
            "handles":["2A"],
            "layer":"Walls",
            "colour":"ByLayer"
        });
        let error = crate::mcp_ops::validate_request(&request, false).unwrap_err();
        assert!(error.contains("unknown parameter 'colour'"), "{error}");

        let bound_batch = json!({
            "op":"batch",
            "request_id":"entities-set-bound",
            "steps":[
                {"op":"entities_create","entities":[{"type":"Point","location":[0,0]}]},
                {"op":"entities_set","color":"ByLayer","bindings":{
                    "handles":{"step":0,"path":"/result/handles"}
                }}
            ]
        });
        validate_execute_request(&bound_batch, "batch").expect("bound entities_set batch");
    }

    #[test]
    fn xref_operations_reject_unknown_fields_and_require_a_path_choice() {
        for op in [
            "xref_reload",
            "xref_unload",
            "xref_detach",
            "xref_bind",
            "xref_set_path",
            "xref_set_type",
        ] {
            let mut request = json!({"op":op,"id":"2A","stray":true});
            if op == "xref_set_path" {
                request["path"] = json!("site.dwg");
            } else if op == "xref_set_type" {
                request["reference_type"] = json!("overlay");
            }
            let error = crate::mcp_ops::validate_request(&request, false).unwrap_err();
            assert!(error.contains("unknown parameter 'stray'"), "{op}: {error}");
        }
        let error =
            crate::mcp_ops::validate_request(&json!({"op":"xref_set_path","id":"2A"}), false)
                .unwrap_err();
        assert!(
            error.contains("Supply exactly one of path, path_type for xref_set_path"),
            "{error}"
        );
        let error = crate::mcp_ops::validate_request(
            &json!({"op":"xref_set_path","id":"2A","path":"site.dwg","path_type":"full"}),
            false,
        )
        .unwrap_err();
        assert!(error.contains("Supply exactly one"), "{error}");
        for request in [
            json!({"op":"xref_set_path","id":"2A","path":null}),
            json!({"op":"xref_set_path","id":"2A","path":null,"path_type":"full"}),
            json!({"op":"xref_set_path","id":"2A","path":"site.dwg","path_type":null}),
        ] {
            let error = crate::mcp_ops::validate_request(&request, false).unwrap_err();
            assert!(error.contains("Supply exactly one"), "{request}: {error}");
        }
        let schema = crate::mcp_ops::op_schema(
            crate::mcp_ops::find_op("xref_set_path").expect("xref_set_path schema"),
        );
        assert_eq!(schema["oneOf"].as_array().map(Vec::len), Some(2));
    }

    #[test]
    fn pre_dispatch_validator_enforces_required_fields_and_rules() {
        // Missing required field
        let missing_cmd = json!({"op": "run", "request_id": "r1"});
        let err = crate::mcp_ops::validate_request(&missing_cmd, false).unwrap_err();
        assert!(
            err.contains("Missing cmd for run. Example request:"),
            "{err}"
        );

        // Required-when rule (scale requires factor)
        let scale_missing_factor = json!({
            "op": "entities_transform",
            "request_id": "r2",
            "handles": ["2A"],
            "action": "scale"
        });
        let err2 = crate::mcp_ops::validate_request(&scale_missing_factor, false).unwrap_err();
        assert!(
            err2.contains("Missing factor for entities_transform. Example request:"),
            "{err2}"
        );

        // Hex handle enforcement
        let invalid_handle = json!({
            "op": "entities_delete",
            "request_id": "r3",
            "handles": ["NOT_A_HEX_HANDLE!"]
        });
        let err3 = crate::mcp_ops::validate_request(&invalid_handle, false).unwrap_err();
        assert!(err3.contains("hexadecimal handle strings"), "{err3}");

        // Non-batchable op rejected in batch
        let stop_in_batch = json!({"op": "stop"});
        let err4 = crate::mcp_ops::validate_request(&stop_in_batch, true).unwrap_err();
        assert!(
            err4.contains("operation 'stop' cannot be used in a batch step"),
            "{err4}"
        );
    }

    #[test]
    fn execute_schema_shares_operations_and_resolves_local_references() {
        fn check_refs(value: &Value, root: &Value) {
            match value {
                Value::Object(object) => {
                    if let Some(reference) = object.get("$ref") {
                        let pointer = reference.as_str().unwrap().strip_prefix('#').unwrap();
                        assert!(root.pointer(pointer).is_some(), "unresolved {reference}");
                    }
                    for child in object.values() {
                        check_refs(child, root);
                    }
                }
                Value::Array(array) => {
                    for child in array {
                        check_refs(child, root);
                    }
                }
                _ => {}
            }
        }
        let schema = execute_input_schema();
        check_refs(&schema, &schema);
        let standalone = execute_request_schema();
        check_refs(&standalone, &standalone);
        assert!(schema["properties"]["request"].get("$defs").is_none());
        let variants = schema["properties"]["request"]["anyOf"].as_array().unwrap();
        let batch = schema["$defs"]["batch_step"]["anyOf"].as_array().unwrap();
        for (op, variant) in crate::mcp_ops::OPS.iter().zip(variants) {
            assert_eq!(variant, &json!({"$ref":format!("#/$defs/op_{}", op.name)}));
            assert_eq!(batch.contains(variant), op.batchable);
            assert_eq!(
                schema["$defs"][format!("op_{}", op.name)],
                crate::mcp_ops::op_schema(op)
            );
        }

        // Reconstruct the old duplicated layout using the same operation
        // definitions, so the size comparison stays meaningful as ops evolve.
        let mut old = standalone.clone();
        old["anyOf"] = json!(
            crate::mcp_ops::OPS
                .iter()
                .map(|op| crate::mcp_ops::op_schema(op))
                .collect::<Vec<_>>()
        );
        old["$defs"]["batch_step"]["anyOf"] = json!(
            crate::mcp_ops::OPS
                .iter()
                .filter(|op| op.batchable)
                .map(|op| crate::mcp_ops::op_schema(op))
                .collect::<Vec<_>>()
        );
        old["$defs"]
            .as_object_mut()
            .unwrap()
            .retain(|key, _| !key.starts_with("op_"));
        let before = old.to_string().len();
        let after = standalone.to_string().len();
        eprintln!("Execute request schema: {before} -> {after} bytes");
        assert!(after * 100 < before * 70, "expected at least 30% reduction");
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
    fn batch_bindings_validate_and_preserve_types() {
        let step = json!({"op":"group_create","name":"walls","bindings":{"handles":{"step":0,"path":"/result/a~1b~0c"}}});
        let request = json!({"op":"batch","steps":[{"op":"run","cmd":"LINE 0,0 1,1"},step]});
        assert!(
            validate_execute_request(&request, "batch")
                .unwrap()
                .warnings
                .is_empty()
        );
        let results = vec![json!({"ok":true,"status":"completed","result":{"a/b~c":["A","B"]}})];
        let resolved = resolve_batch_step(&step, 1, &results).unwrap();
        assert_eq!(resolved["handles"], json!(["A", "B"]));
        assert!(resolved.get("bindings").is_none());
        assert!(
            resolve_batch_step(
                &step,
                1,
                &[json!({"status":"completed","result":{"a/b~c":42}})]
            )
            .is_err()
        );
        assert!(resolve_batch_step(&step, 1, &[json!({"status":"running"})]).is_err());
        assert!(resolve_batch_step(&step, 1, &[json!({"status":"completed"})]).is_err());
        for binding in [
            json!({"step":1,"path":"/result"}),
            json!({"step":2,"path":"/result"}),
            json!({"step":0,"path":"/bad~2"}),
            json!({"step":0,"path":"result"}),
            json!({"step":0,"path":"","extra":true}),
        ] {
            let mut invalid = request.clone();
            invalid["steps"][1]["bindings"]["handles"] = binding;
            assert!(validate_execute_request(&invalid, "batch").is_err());
        }
        for key in ["op", "request_id", "revision", "unknown"] {
            let invalid = json!({"op":"group_create","name":"walls","bindings":{key:{"step":0,"path":"/result"}}});
            assert!(batch_bindings(&invalid, 1).is_err());
        }
        let mut conflict = step.clone();
        conflict["handles"] = json!(["A"]);
        assert!(batch_bindings(&conflict, 1).is_err());
        let mut missing = request.clone();
        missing["steps"][1].as_object_mut().unwrap().remove("name");
        assert!(validate_execute_request(&missing, "batch").is_err());
    }

    #[test]
    fn batch_binding_failure_is_cached_without_dispatch() {
        let step = json!({"op":"group_create","name":"walls","bindings":{"handles":{"step":0,"path":"/missing"}}});
        let request = json!({"op":"batch","request_id":"binding-test","steps":[{"op":"run","cmd":"LINE"},step]});
        let mut client = GuiClient {
            descriptor: Descriptor {
                session_id: "test".into(),
                port: 0,
                token: String::new(),
                pid: None,
            },
            state: json!({}),
            client_id: "test".into(),
            inflight: HashMap::new(),
            dismissed: VecDeque::new(),
            conn: None,
            batches: VecDeque::from([BatchExecution {
                client: "stdio".into(),
                id: "binding-test".into(),
                request: request.clone(),
                steps: request["steps"].as_array().unwrap().clone(),
                next: 1,
                active: None,
                pending: None,
                results: vec![json!({"ok":true,"status":"completed"})],
                changes: vec![],
                state: None,
                terminal: None,
            }]),
        };
        let failed = client
            .execute_batch(&crate::mcp_managed::Mode::Free, "stdio", request.clone(), 0.0, &mut detached_pump(), None)
            .unwrap();
        assert_eq!(failed["status"], "failed");
        assert_eq!(failed["results"][1]["code"], "invalid_batch_binding");
        assert_eq!(
            client
                .execute_batch(&crate::mcp_managed::Mode::Free, "stdio", request, 0.0, &mut detached_pump(), None)
                .unwrap(),
            failed
        );
    }

    #[test]
    fn batch_summary_is_small_and_keeps_actionable_information() {
        let full = json!({
            "ok":true,"status":"completed","request_id":"b1",
            "completed_steps":64,"total_steps":64,"next_step":null,
            "results":(0..64).map(|i| json!({
                "step":i,"op":"run","ok":true,"status":"completed",
                "result":{"payload":"x".repeat(1000)}
            })).collect::<Vec<_>>(),
            "changes":(0..64).map(|i| json!({"step":i,"handle":format!("{i:X}")})).collect::<Vec<_>>(),
            "warnings":["top-level warning"],
            "state":{"document_id":7,"revision":65,"selection":[],"command":null,"documents":[{"large":"payload"}]}
        });
        let summary = summarize_batch_response(full.clone(), "s1");
        assert!(summary.get("results").is_none());
        assert!(summary.get("changes").is_none());
        assert_eq!(summary["change_count"], 64);
        assert_eq!(summary["failed_steps"], 0);
        assert_eq!(summary["completed_steps"], 64);
        assert_eq!(summary["warnings"], full["warnings"]);
        assert_eq!(summary["state"]["revision"], 65);
        assert!(summary.to_string().len() * 10 < full.to_string().len());
        assert_eq!(
            summary["details"]["arguments"]["parameters"]["request_id"],
            "b1"
        );
        let mut resolved = full.clone();
        resolved["results"] = json!([
            {"step":0,"status":"waiting_input"},
            {"step":1,"status":"completed"}
        ]);
        assert_eq!(
            summarize_batch_response(resolved, "s1")["attention"],
            json!([])
        );
        let early = summarize_batch_response(
            json!({
                "ok":true,"status":"running","request_id":"early","state":null
            }),
            "s1",
        );
        assert!(tool_result_era(early, false)["structuredContent"]["state"].is_object());

        for status in ["failed", "cancelled", "waiting_input"] {
            let step = json!({"step":1,"op":"run","status":status,
                "ok":status == "waiting_input", "code":"needs_attention",
                "error":"reason", "result":{"input_example":"10,20"}});
            let state = json!({"revision":3,"command":{"accepts":["point"],"input_example":"10,20"},"modal":{"title":"Input"}});
            let mut detailed = full.clone();
            detailed["status"] = json!(status);
            detailed["ok"] = json!(status == "waiting_input");
            detailed["state"] = state.clone();
            detailed["results"] = json!([
                {"step":0,"op":"run","ok":true,"status":"completed","warnings":["approximation"],"result":{"big":"x".repeat(1000)}},
                step.clone()
            ]);
            let summary = summarize_batch_response(detailed.clone(), "s1");
            assert_eq!(summary["ok"], detailed["ok"]);
            assert_eq!(summary["status"], status);
            assert_eq!(
                summary["failed_steps"],
                if status == "waiting_input" { 0 } else { 1 }
            );
            assert_eq!(
                summary["attention"][0]["warnings"],
                json!(["approximation"])
            );
            assert!(summary["attention"][0].get("result").is_none());
            assert_eq!(summary["attention"][1], step);
            assert_eq!(summary["state"], state);
        }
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
                });
        }
        trim_batches(&mut clients.get_mut("s1").unwrap().batches);
        assert!(read(&mut clients, &summary["details"]["arguments"]).is_err());
    }

    #[test]
    fn schema_size_and_defs_structure() {
        let schema = execute_request_schema();
        assert_eq!(
            schema["$schema"],
            "https://json-schema.org/draft/2020-12/schema"
        );
        assert!(schema["$defs"]["handle"].is_object());
        assert!(schema["$defs"]["point"].is_object());
        assert!(schema["$defs"]["window"].is_object());
        assert!(schema["$defs"]["batch_step"].is_object());
        let json_str = schema.to_string();
        // Generates cleanly without exponential blowup: compact schema budget
        // accounts for the execute ops (including records_create, script_run,
        // command) and batch read-step schema without duplicating $defs.
        // The declared-command run `plugin_command` (api v47, S07) joined the
        // execute facade, so the budget follows it.
        assert!(
            json_str.len() < 57_500,
            "schema size is {} bytes",
            json_str.len()
        );
    }

    #[test]
    fn export_agent_tool_schemas() {
        let synced = sync_agent_tool_schemas();
        let home = std::env::var("USERPROFILE")
            .or_else(|_| std::env::var("HOME"))
            .unwrap_or_default();
        let base_dir = std::path::PathBuf::from(home)
            .join(".gemini")
            .join("antigravity")
            .join("mcp")
            .join("opencadstudio");
        if base_dir.exists() {
            assert!(
                synced,
                "sync_agent_tool_schemas must succeed when directory exists"
            );
            assert!(base_dir.join("ocs_capture.json").exists());
            assert!(base_dir.join("ocs_execute.json").exists());
            assert!(base_dir.join("ocs_read.json").exists());
            assert!(base_dir.join("ocs_sessions.json").exists());
            assert!(base_dir.join("instructions.md").exists());
        }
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
    fn tool_schema_digest_is_pinned() {
        // If this fails, the MCP tool surface changed: review the diff, then
        // update TOOL_SCHEMA_DIGEST deliberately (never blindly).
        assert_eq!(tool_schema_digest(), TOOL_SCHEMA_DIGEST);
    }

    /// Release 1 coverage (S12a): every operation of the host's registry
    /// must name the bridge call that reaches it, so an operation added to
    /// `builtin_ops()` without a bridge path fails here before it ships.
    /// The bridge pins its tool surface, so a path rides an existing tool:
    /// the two catalog reads are served directly by `ocs_read` ops, and
    /// every other operation is reached through the declared-command run
    /// `plugin_command` (`ocs_execute`), which forwards the operation frame
    /// under the declaring plugin's identity once the plugin declares a
    /// HostOp command that names the operation. The declaration each
    /// operation needs is checked with the host's own command parser, so a
    /// registry operation the validation refuses also fails here.
    #[test]
    fn every_registry_operation_has_a_bridge_path() {
        // (operation, ocs_read op): the host answers both reads from the
        // same registry the operation catalog read serves a plugin.
        const DIRECT_READS: &[(&str, &str)] = &[
            (ocs_plugin_api::ops::OP_CATALOG, "plugin_ops"),
            (ocs_plugin_api::ops::OP_COMMANDS, "plugin_commands"),
        ];
        const COMMAND_RUN: &str = "plugin_command";
        assert!(
            EXECUTE_OPS.contains(&COMMAND_RUN),
            "the declared-command run {COMMAND_RUN} left the execute facade"
        );
        for read_op in ["plugin_ops", "plugin_commands"] {
            assert!(
                READ_OPS.contains(&read_op),
                "the bridge read {read_op} left the read facade"
            );
        }
        let ops = ocs_plugin_api::ops::builtin_ops();
        for op in ops {
            if let Some((_, read_op)) =
                DIRECT_READS.iter().find(|(op_id, _)| *op_id == op.op_id)
            {
                assert!(
                    READ_OPS.contains(read_op),
                    "operation {} names the bridge read {read_op}, which the \
                     bridge does not serve",
                    op.op_id
                );
                continue;
            }
            // The path runs through `plugin_command`, and the run takes
            // only an operation a plugin may declare as a HostOp command;
            // the host's own parser is the gate the declaration passes.
            let id = format!(
                "bridge_path_{}",
                op.op_id.replace(['.', '@'], "_")
            );
            let declarations = serde_json::json!({
                "commands": [{
                    "id": id,
                    "title": "Coverage: the bridge path of one operation",
                    "kind": "HostOp",
                    "op": op.op_id,
                    "input_schema": { "type": "object" },
                    "undo_label": "Coverage",
                }]
            });
            let known = |_: &str| true;
            let (commands, problems) = ocs_plugin_api::ops::parse_declared_commands(
                &declarations,
                &ocs_plugin_api::ops::DeclaredCommandGate::kinds_only(
                    ocs_plugin_api::manifest::API_VERSION,
                    &known,
                ),
            );
            assert!(
                problems.is_empty(),
                "operation {} cannot be declared for the bridge run: {}",
                op.op_id,
                problems.join("; ")
            );
            assert_eq!(commands.len(), 1, "operation {}", op.op_id);
            assert_eq!(
                commands[0].op.as_deref(),
                Some(op.op_id),
                "operation {}",
                op.op_id
            );
        }
    }

    #[test]
    fn find_text_accepts_text_alias_and_audit_accepts_document_id() {
        let tools = tool_definitions();
        let list = tools.as_array().unwrap();
        let find_text = list.iter().find(|t| t["name"] == "ocs_find_text").unwrap();
        ocs_base::schema_validation::validate_shape(
            &find_text["inputSchema"],
            &json!({"text":"DOOR","layout":"Layout1"}),
            "",
        )
        .expect("ocs_find_text accepts text alias and layout");

        let audit = list.iter().find(|t| t["name"] == "ocs_audit").unwrap();
        ocs_base::schema_validation::validate_shape(
            &audit["inputSchema"],
            &json!({"document_id": 1, "target_format": "dwg"}),
            "",
        )
        .expect("ocs_audit accepts optional document_id");
    }

    #[test]
    fn batch_steps_file_hydrates_array_and_object_payloads() {
        let dir = std::env::temp_dir().join(format!("ocs-steps-file-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let arr_path = dir.join("steps_arr.json");
        let obj_path = dir.join("steps_obj.json");
        std::fs::write(&arr_path, r#"[{"op":"run","cmd":"LINE 0,0 1,1"}]"#).unwrap();
        std::fs::write(
            &obj_path,
            r#"{"steps":[{"op":"entities_create","entities_file":"x.json"}]}"#,
        )
        .unwrap();

        let mut req1 = json!({
            "op": "batch",
            "request_id": "bf-1",
            "steps_file": arr_path.display().to_string(),
        });
        hydrate_batch_steps_file(&mut req1).expect("array steps_file hydrates");
        assert!(req1.get("steps_file").is_none());
        assert_eq!(req1["steps"].as_array().unwrap().len(), 1);
        validate_execute_request(&req1, "batch").expect("hydrated batch validates");

        let mut req2 = json!({
            "op": "batch",
            "request_id": "bf-2",
            "steps_file": obj_path.display().to_string(),
        });
        hydrate_batch_steps_file(&mut req2).expect("object steps_file hydrates");
        validate_execute_request(&req2, "batch").expect("hydrated batch with entities_file validates");

        let mut both = json!({
            "op": "batch",
            "request_id": "bf-3",
            "steps": [{"op":"run","cmd":"LINE 0,0 1,1"}],
            "steps_file": arr_path.display().to_string(),
        });
        assert!(hydrate_batch_steps_file(&mut both).is_err());

        let _ = std::fs::remove_dir_all(&dir);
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

    #[test]
    fn a_headless_launch_can_be_read_only() {
        assert_eq!(launch_args(false, true), ["--new-instance"]);
        assert_eq!(launch_args(true, false), ["--headless-session"]);
        assert_eq!(launch_args(true, true), ["--headless-session", "--read-only"]);
    }

    #[test]
    fn startup_lock_serializes_concurrent_launches() {
        // A fresh lock held by a live pid means another GUI is already
        // starting: the second caller must wait, never spawn.
        let dir = std::env::temp_dir().join(format!(
            "ocs-startup-lock-test-{}-{}",
            std::process::id(),
            random_id().unwrap()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        // No lock yet: first caller claims it and may spawn.
        assert!(try_claim_startup_lock(&dir, std::process::id() as u64));
        // Second caller sees the fresh live claim and must wait.
        assert!(!try_claim_startup_lock(&dir, u64::MAX - 1));

        // A stale lock (previous boot left it behind) is reclaimable.
        let stale = now_unix_secs().saturating_sub(STARTUP_LOCK_TTL_SECS + 60);
        write_startup_lock_at(&dir, 12345, stale).unwrap();
        assert!(try_claim_startup_lock(&dir, std::process::id() as u64));

        // A fresh lock from a dead pid is reclaimable (crashed starter).
        let fresh = now_unix_secs();
        write_startup_lock_at(&dir, u64::MAX - 2, fresh).unwrap();
        assert!(try_claim_startup_lock(&dir, std::process::id() as u64));

        release_startup_lock(&dir);
        assert!(!startup_lock_path_for(&dir).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn private_capture_dir_and_input_schema_work_cleanly() {
        let dir = private_capture_dir().expect("private capture dir");
        assert!(dir.is_dir());
        let file = dir.join(format!("test-{}.png", random_id().unwrap()));
        std::fs::write(&file, b"png").unwrap();
        assert_eq!(read_private_capture(&file).unwrap(), b"png");
        let _ = std::fs::remove_file(&file);

        let schema = execute_input_schema();
        assert_eq!(
            schema["$schema"],
            "https://json-schema.org/draft/2020-12/schema"
        );
        assert!(schema["$defs"].is_object());
        assert!(schema["properties"]["request"].get("$defs").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn private_descriptor_rejects_symlinks_and_group_readable_modes() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!(
            "ocs-priv-desc-{}-{}",
            std::process::id(),
            random_id().unwrap()
        ));
        let dir = root.join("0700");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();

        let good = dir.join("good.json");
        std::fs::write(&good, b"{}").unwrap();
        std::fs::set_permissions(&good, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(private_descriptor(&good));

        let leaky = dir.join("leaky.json");
        std::fs::write(&leaky, b"{}").unwrap();
        std::fs::set_permissions(&leaky, std::fs::Permissions::from_mode(0o640)).unwrap();
        assert!(!private_descriptor(&leaky));

        let sym = dir.join("sym.json");
        std::os::unix::fs::symlink(&good, &sym).unwrap();
        assert!(!private_descriptor(&sym));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn compare_captures_reports_changed_pixels_and_regions() {
        let encode_png = |img: &image::RgbaImage| -> (String, usize) {
            let mut buf = Vec::new();
            image::DynamicImage::ImageRgba8(img.clone())
                .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
                .unwrap();
            let len = buf.len();
            (BASE64.encode(&buf), len)
        };

        let img_a = image::RgbaImage::from_pixel(64, 64, image::Rgba([255, 255, 255, 255]));
        let mut img_b = img_a.clone();
        // Region 1: 4x4 red square at (4, 6) -> 16 pixels
        for y in 6..10 {
            for x in 4..8 {
                img_b.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
            }
        }
        // Region 2: 6x5 blue rectangle at (40, 44) -> 30 pixels
        for y in 44..49 {
            for x in 40..46 {
                img_b.put_pixel(x, y, image::Rgba([0, 0, 255, 255]));
            }
        }
        let img_c = image::RgbaImage::from_pixel(32, 32, image::Rgba([255, 255, 255, 255]));

        let (b64_a, len_a) = encode_png(&img_a);
        let (b64_b, len_b) = encode_png(&img_b);
        let (b64_c, len_c) = encode_png(&img_c);

        let mut resources = ResourceStore::default();
        resources.insert("s1", "aaaa111122223333", b64_a, len_a, json!({}));
        resources.insert("s1", "bbbb444455556666", b64_b, len_b, json!({}));
        resources.insert("s1", "cccc777788889999", b64_c, len_c, json!({}));

        // Diff two different captures using short prefixes + diff overlay PNG
        let snap_a = resources.find_snapshot("stdio", "aaaa1111", Some("s1")).unwrap();
        let snap_b = resources.find_snapshot("stdio", "bbbb4444", Some("s1")).unwrap();
        let (diff, diff_png) = compare_cached_captures(
            snap_a,
            snap_b,
            CompareCapturesOptions {
                threshold: 0,
                merge_distance: 4,
                max_regions: 16,
                include_diff_image: true,
            },
        )
        .unwrap();
        assert_eq!(diff["ok"], true);
        assert_eq!(diff["identical"], false);
        assert_eq!(diff["changed_pixels"], 46);
        assert_eq!(diff["changed_bounds"], json!({"x": 4, "y": 6, "width": 42, "height": 43}));
        let regions = diff["changed_regions"].as_array().unwrap();
        assert_eq!(regions.len(), 2);
        // Sorted by changed_pixels descending: 30-px box first, 16-px box second
        assert_eq!(regions[0], json!({"x": 40, "y": 44, "width": 6, "height": 5, "changed_pixels": 30}));
        assert_eq!(regions[1], json!({"x": 4, "y": 6, "width": 4, "height": 4, "changed_pixels": 16}));
        let (diff_hash, png_bytes) = diff_png.expect("diff overlay PNG");
        assert!(!diff_hash.is_empty());
        let decoded = image::load_from_memory_with_format(&png_bytes, image::ImageFormat::Png)
            .unwrap()
            .to_rgba8();
        assert_eq!(decoded.dimensions(), (64, 64));
        // Changed pixel is vivid magenta; unchanged white pixel is dimmed neutral gray
        assert_eq!(decoded.get_pixel(4, 6).0, [255, 0, 200, 255]);
        let bg = decoded.get_pixel(0, 0).0;
        assert_eq!(bg[0], bg[1]);
        assert_eq!(bg[1], bg[2]);
        assert!(bg[0] < 200 && bg[0] > 140);

        // Identical fast path
        let (same, same_png) = compare_cached_captures(
            snap_a,
            snap_a,
            CompareCapturesOptions {
                threshold: 0,
                merge_distance: 8,
                max_regions: 16,
                include_diff_image: true,
            },
        )
        .unwrap();
        assert_eq!(same["identical"], true);
        assert_eq!(same["changed_pixels"], 0);
        assert!(same_png.is_none());

        // Dimension mismatch
        let snap_c = resources.find_snapshot("stdio", "cccc7777", Some("s1")).unwrap();
        let (mismatch, mismatch_png) = compare_cached_captures(
            snap_a,
            snap_c,
            CompareCapturesOptions {
                threshold: 0,
                merge_distance: 8,
                max_regions: 16,
                include_diff_image: true,
            },
        )
        .unwrap();
        assert_eq!(mismatch["dimension_mismatch"], true);
        assert_eq!(mismatch["width_a"], 64);
        assert_eq!(mismatch["width_b"], 32);
        assert!(mismatch_png.is_none());
    }

    #[test]
    fn batch_allows_read_steps_and_resolves_read_bindings() {
        let batch_req = json!({
            "op": "batch",
            "request_id": "rb-1",
            "steps": [
                {"op": "query", "layer": "WALLS"},
                {
                    "op": "set_properties",
                    "collection": "entities",
                    "bindings": {
                        "handle": {"step": 0, "path": "/entities/0/handle"}
                    },
                    "updates": [{"path": "/common/color", "value": 1}]
                }
            ]
        });
        assert!(
            validate_execute_request(&batch_req, "batch").is_ok(),
            "batch containing read step + bound mutation must validate"
        );

        let read_reply = json!({
            "ok": true,
            "step": 0,
            "op": "query",
            "entities": [{"handle": "2A", "type": "Line"}]
        });
        let resolved = resolve_batch_step(&batch_req["steps"][1], 1, &[read_reply])
            .expect("binding from read step must resolve");
        assert_eq!(resolved["handle"], json!("2A"));
    }
}

/// Property-style checks for the hand-written parsers on the MCP boundary:
/// arbitrary input must never panic, and what a parser accepts must rebuild
/// to the same value. A small deterministic generator keeps a failure
/// reproducible without adding a fuzzing dependency.
#[cfg(test)]
mod parser_properties {
    use super::*;

    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0 >> 33
        }

        /// A string from a pool of the characters these parsers split on.
        fn text(&mut self, max_len: usize) -> String {
            const POOL: &[&str] = &[
                "%", "2", "F", "0", "/", ":", "[", "]", "-", ".", "p", "n", "g", " ", "\t",
                "\"", "é", "中", "\u{2028}", "\\", "+", "&", "=", "1", "9",
            ];
            let len = (self.next() as usize) % (max_len + 1);
            (0..len).map(|_| POOL[(self.next() as usize) % POOL.len()]).collect()
        }
    }

    #[test]
    fn the_uri_segment_codec_is_a_round_trip_and_never_panics() {
        let mut rng = Lcg(7);
        for _ in 0..2000 {
            let text = rng.text(24);
            assert_eq!(decode_uri_segment(&encode_uri_segment(&text)), Some(text));
            // Whatever an untrusted URI holds, decoding answers, it does not panic.
            let _ = decode_uri_segment(&rng.text(24));
        }
        for bad in ["%", "%2", "%zz", "%FF", "%C3"] {
            assert_eq!(decode_uri_segment(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_tile_subpath_parser_never_panics_and_round_trips() {
        let mut rng = Lcg(11);
        for _ in 0..2000 {
            let raw = rng.text(32);
            if let Some((level, x, y, is_json)) = parse_tile_subpath(&raw) {
                let rebuilt = format!(
                    "{level}/{x}/{y}{}",
                    if is_json { ".json" } else { ".png" }
                );
                assert_eq!(
                    parse_tile_subpath(&rebuilt),
                    Some((level, x, y, is_json)),
                    "{raw:?}"
                );
            }
        }
        assert_eq!(parse_tile_subpath("1/2/3"), Some((1, 2, 3, false)));
        assert_eq!(parse_tile_subpath("1/2/3.json"), Some((1, 2, 3, true)));
        assert_eq!(parse_tile_subpath("1/2"), None);
        assert_eq!(parse_tile_subpath("4294967296/0/0"), None);
    }
}

/// What one MCP client stores is invisible to another, whichever store it is.
#[cfg(test)]
mod isolation_tests {
    use super::*;

    #[test]
    fn tasks_batches_and_captures_stay_with_their_client() {
        let mut tasks = TaskStore::default();
        tasks.insert_for(
            "client-a",
            McpTask {
                id: "t-1".into(),
                name: "ocs_inspect".into(),
                arguments: json!({}),
                created_at: iso8601_now(),
                last_updated_at: iso8601_now(),
                result: None,
                error: None,
                cancelled: false,
                progress_token: None,
                polls: 0,
            },
        );
        assert!(tasks.get_mut_for("client-a", "t-1").is_some());
        assert!(tasks.get_mut_for("client-b", "t-1").is_none());

        let mut resources = ResourceStore::default();
        let uri = resources.for_client("client-a").insert(
            "s1",
            "aaaa111122223333",
            "AAAA".into(),
            3,
            json!({}),
        );
        assert!(resources.get_by_uri("client-a", &uri).is_some());
        assert!(resources.get_by_uri("client-b", &uri).is_none());
        assert!(resources
            .find_snapshot("client-a", "aaaa1111", Some("s1"))
            .is_ok());
        assert!(resources
            .find_snapshot("client-b", "aaaa1111", Some("s1"))
            .is_err());
    }
}

/// The wait loop serves what needs no state, and keeps everything else.
#[cfg(test)]
mod dispatcher_tests {
    use super::*;

    #[test]
    fn stateless_requests_are_answered_from_the_wait() {
        assert!(answer_without_state(&json!({"jsonrpc":"2.0","id":1,"method":"ping"})).is_some());
        assert!(answer_without_state(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).is_some());
        assert!(answer_without_state(&json!({"jsonrpc":"2.0","id":3,"method":"server/discover"})).is_some());
        assert!(answer_without_state(&json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"ocs_inspect","arguments":{}}})).is_none());
        // A notification has no id and stays for the main loop.
        assert!(answer_without_state(&json!({"jsonrpc":"2.0","method":"notifications/initialized"})).is_none());
    }

    #[test]
    fn a_wait_serves_ping_and_keeps_the_rest_in_order() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut pump = CancelPump { rx, backlog: VecDeque::new(), outbox: VecDeque::new(), hub: NotificationHub::new(), expired_clients: crate::pump::expired_clients_queue() };
        let (reply, answered) = std::sync::mpsc::channel();
        tx.send(Ok(Inbound {
            line: r#"{"jsonrpc":"2.0","id":9,"method":"ping"}"#.into(),
            reply: Some(reply),
            client: "c1".into(),
        }))
        .unwrap();
        tx.send(Ok(Inbound {
            line: r#"{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"ocs_inspect","arguments":{}}}"#.into(),
            reply: None,
            client: "c1".into(),
        }))
        .unwrap();
        assert!(matches!(pump.wait_line(Duration::from_millis(10), None), PumpEvent::Quiet));
        let answer = answered.try_recv().expect("ping answered during the wait");
        assert_eq!(answer.unwrap()["id"], 9);
        assert_eq!(pump.backlog.len(), 1, "the stateful request waits its turn");
        assert!(pump.backlog[0].line.contains("tools/call"));
    }
}
