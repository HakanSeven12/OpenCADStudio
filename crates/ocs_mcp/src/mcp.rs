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
