//! Client-neutral MCP adapter for the live desktop editor.
//!
//! `OpenCADStudio --mcp` speaks MCP over stdio. All drawing work is forwarded
//! to the authenticated GUI control bridge; this module contains no geometry.

use crate::mcp_ops::{batch_bindings, validate_execute_request};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
#[cfg(any(windows, target_os = "macos"))]
use std::collections::HashSet;
use std::{
    collections::{HashMap, VecDeque},
    fs::{File, OpenOptions},
    io::{self, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        mpsc::{Receiver, Sender, TryRecvError},
        Mutex,
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

const PROTOCOL_VERSION: &str = "2025-11-25";
const MODERN_PROTOCOL_VERSION: &str = "2026-07-28";
/// Pinned content digest of [`tool_definitions`].
///
/// The `tool_schema_digest_is_pinned` test fails whenever the MCP tool surface
/// changes, so schema drift (new params, renamed tools) is always a conscious,
/// reviewed edit — and clients can detect a stale bridge by comparing digests.
///
/// `block_delete` gained its optional `force` parameter. With API v11
/// `grip_drag` became optional-`handle` (built-in entity grips) plus optional
/// `plugin` (dragging a plugin-declared custom grip, routed to its owner).
/// Sixteen generated intent tools now follow the four facades. `node_graph`
/// joined the execute ops; the action list gained `extraction_outdated`,
/// `print_all` and `recovery_accept`.
/// `input` gained `handles`, so a selection prompt can be handed a set
/// without a round trip through `select`; the dialog actions gained
/// `dialog_discard` and `dialog_cancel`.
/// The attribute form an attributed insertion raises is answerable from a
/// script, so the action list gained `dialog_answer`.
/// Table cells are driven from a script: `table_cell_dialog`,
/// `table_cell_warning`, `table_cell_tab` and `command_submit`.
/// `set_properties` lists its `name` selector and takes a colour as a
/// number or `{"rgb":[r,g,b]}`, which its example shows on a layer.
/// `command_escape` presses Esc once, where `cancel` ends the command.
/// The Block Definition dialog is driveable from a script: its `block_def_dialog`
/// fields cover mode, annotative, orientation, uniform scale, exploding, unit,
/// description and hyperlink. `dialog_ok`, `dialog_discard` and `dialog_cancel`
/// now answer the dirty-close (`BlockEditChanges`) prompt; the Write Block
/// dialog is driveable from a script: `wblock_dialog` fields cover source,
/// block, base point, unit, object mode and path, and `dialog_ok` applies it.
/// Native dock panels are driven through `panel_input` and `panel_button`:
/// form-only input, then the declared synchronous document-bound command.
/// The attribute form pages fifteen rows at a time: `dialog_page`.
/// Layout list/read operations joined the read facade; rename, activate and
/// delete joined layout creation and page-setup writes in the execute facade.
/// Atomic entity common-property writes and direct DGN import joined execute.
/// Fresh xref reads joined the read facade; six direct-reference lifecycle
/// writes joined execute with operation-local unknown-field rejection.
/// The Text Editor tab's windows are driveable from a script: `mtext_dialog`.
/// The enhanced attribute editor joined them: `attr_editor`.
/// Find and Replace is driveable from a script: `find_replace_dialog`.
/// `save` describes its `target_version` as the DWG version.
/// `ocs_capture` / `ocs_render` gained `layout`, `aspect_fit`, and `renderer` (`document_id` on `ocs_capture`) for headless off-screen capture.
/// The surface list of the Create Points > Surface commands: `surface_list_dialog`.
/// The windows of the Create Points tools: `points_tool_dialog`.
/// The windows of the Surfaces menu: `surface_dialog`.
/// The question a drawing with large surfaces asks as it opens: `surface_detail_dialog`.
/// The windows and the layout pallet of the Parcel menu: `parcel_dialog`.
/// The Create Points pallet's bars fold, its point group list drops down and
/// picks, the picked group's properties open, and it floats and docks from a
/// script: `points_pallet`.
/// The Create Points pallet's Point Creation Settings window: `points_settings`.
/// The Traverse Editor pallet and its windows: `traverse_editor`; Traverse
/// Adjustment and its settings: `traverse_adjust`.
/// `wblock` refuses an existing target unless it is given `overwrite`.
/// `query`, `text_search`, `entities_create`, `entities_set`, `entities_transform`,
/// `set_properties`, and `embed_image` gained optional `layout` targeting;
/// the query and text_search filter is a non-empty name, as ocs_read says.
/// `batch` gained `steps_file` and `entities_create` gained `entities_file` for file-backed payloads.
/// `plot` gained `layouts` for ordered multi-layout merged PDF export.
/// `ocs_read`, `ocs_execute`, and `ocs_capture` made `ocs_session_id` optional when one session is open;
/// `ocs_find_text` gained `text` alias; intent tools gained optional `document_id`.
/// `viewport_create` joined execute for declarative Paper Space viewport creation.
/// `block_import` joined execute for importing block definitions from external DWG/DXF files.
/// `takeoff` and `check_clearances` joined `ocs_read` for quantity takeoff and spatial overlap checks.
/// `plugin_reload` joined execute for hot-reloading shadow-copied native plugins.
/// `page_setup_set` gained `roll_width` and `roll_margin` for roll media auto-fit.
/// `compare_captures` joined `ocs_read` for stateless visual diffing of cached captures (with optional `include_diff_image`).
/// `takeoff` gained optional `output_path` and `format` for direct CSV/JSON file export.
/// `draworder` joined execute for declarative front/back/above/below entity reordering.
/// `check_clearances` gained `size`, `search_radius`, and `step` for clear-placement search near a point.
/// `measure_text` joined `ocs_read` for exact rendered text/MText bounding-box measurement.
/// `blocks` gained `include_definitions` for block definition local extents and entity counts.
/// `hatch_patterns` joined `ocs_read` for offline catalog inspection with base line spacing.
/// `records_create` joined execute for generic serde-backed creation of any document entity type.
/// `script_run` joined execute for synchronous multi-line CAD command scripts in one undo step.
/// `command` joined execute for declarative dispatch of any registered CAD command with typed args and handles.
/// `batch` now allows read-only inspection ops as steps so batches can read, bind, and mutate in one call.
/// `ocs_render` gained `document_id`; `ocs_capture`/`ocs_render` gained `include_spatial`, `fit_layer`, and `visible_layers`; `entities_delete` and `query` gained `layer_prefix` (`layers` on `query`).
/// The action list gained the actions it handled but did not list: `layout_switch`,
/// `plot_printer`, `plot_commit`, `context_menu_customize` and the `pointer_*` events.
/// `ocs_capture` and `ocs_render` gained optional `output_path` to write rendered PNGs directly to disk.
/// `pointer` gained optional `settle`: the rollover is picked while its modifier keys are held.
#[cfg(test)]
const TOOL_SCHEMA_DIGEST: &str = "ef441f6618b0b02265af19d1579d0717d97600818d5f561bef5578b72d0575d6";
const MAX_REQUEST: usize = 1_048_576;
const MAX_RESPONSE: u64 = 16 * 1024 * 1024;
const CACHE_TTL_MS: u64 = 3_600_000;
/// Freshness for resources/*, which vary as sessions open and snapshots
/// land. Tools and discovery are static by comparison, so they keep the hour.
const RESOURCE_TTL_MS: u64 = 60_000;
const TASK_TTL_MS: u64 = 3_600_000;
pub const INSTRUCTIONS: &str = "Prefer intent tools: ocs_inspect, ocs_query, ocs_run, ocs_new/open/save, ocs_render. Inspect and drive plugin panel surfaces with ocs_panels and ocs_panel_action. Use ocs_read/ocs_execute for advanced work and explicit envelopes. ocs_session_id is optional with one session. Intent calls need no request_id, but reuse one to retry a mutation; after an uncertain outcome query the operation, and never replay a mutation with a new id. Read capabilities and record_schema before unfamiliar ops; use entity_schema for creation, validate for preflight. Preserve document_id and revision from state. running/waiting_input are not completion: follow state.command.accepts, options, input_example. Let the geometry kernel do the math. Before delivery audit the target format/version, then save_verified or ocs_save_verified to an absolute path. Announce the bridge build on connection and change. For batches use response_detail: summary; bindings reuse earlier results. Read guides via cad://guides/{name} or ocs_read op: guide, parameters.name: workflow, architecture, capture, plugin-panels, batch-bindings. Read architecture before floorplan vectorization; capture before visual verification.";
pub(crate) const READ_OPS: &[&str] = &[
    "state",
    "hello",
    "query",
    "civil_station_offset",
    "civil_surface_stats",
    "civil_surface_mesh",
    "list_objects",
    "get_object",
    "records",
    "record_schema",
    "capabilities",
    "tools",
    "entities",
    "blocks",
    "layers",
    "layouts",
    "xrefs",
    "page_setup_get",
    "header",
    "properties",
    "measure",
    "measure_text",
    "takeoff",
    "check_clearances",
    "snap",
    "grips",
    "history",
    "commands",
    "events",
    "operation",
    "batch_result",
    "guide",
    "entity_schema",
    "hatch_patterns",
    "validate",
    "xdata_get",
    "audit",
    "text_search",
    "text_audit",
    "keytips",
    "design_center",
    "plugins",
    "capture",
    "compare_captures",
    "plugin_panels",
    "plugin_ops",
    "plugin_commands",
];
pub(crate) const EXECUTE_OPS: &[&str] = &[
    "new",
    "open",
    "activate",
    "switch_document",
    "run",
    "script_run",
    "command",
    "start",
    "input",
    "cancel",
    "undo",
    "redo",
    "select",
    "property",
    "grip_drag",
    "click",
    "pointer",
    "key",
    "set_properties",
    "panel_input",
    "panel_button",
    "panel_action",
    "plugin_panel_action",
    "action",
    "embed_image",
    "dgn_import",
    "wblock",
    "plot",
    "entities_create",
    "records_create",
    "entities_set",
    "xref_reload",
    "xref_unload",
    "xref_detach",
    "xref_bind",
    "xref_set_path",
    "xref_set_type",
    "entities_delete",
    "entities_transform",
    "node_graph",
    "text_replace",
    "block_define",
    "block_delete",
    "block_import",
    "xdata_set",
    "view_focus",
    "entities_copy_to",
    "group_create",
    "selection_set_save",
    "selection_set_load",
    "user_select",
    "getpoint",
    "close",
    "sysvar",
    "plugin_call",
    "plugin_reload",
    "layout_create",
    "layout_rename",
    "layout_activate",
    "layout_delete",
    "page_setup_set",
    "viewport_create",
    "draworder",
    "plugin_command",
    "file_identity",
    "save",
    "save_verified",
    "stop",
    "batch",
];
use crate::mcp_ops::MAX_BATCH_STEPS;
/// The tools this server offers, by name, read from the one catalog so a new
/// tool cannot be listed in one place and forgotten in the other.
fn available_tool_names() -> Vec<&'static str> {
    tool_definitions_cached()
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter_map(|tool| tool["name"].as_str())
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Clone, Deserialize)]
struct Descriptor {
    session_id: String,
    port: u16,
    token: String,
    /// GUI process id when the descriptor writer knows it. Used to skip dead
    /// sessions without a (possibly hanging) TCP probe; absent on legacy
    /// files, which keep the old probe path.
    #[serde(default)]
    pid: Option<u64>,
}

/// True when `pid` currently exists. Linux checks /proc (no spawn, no new
/// dependencies); other platforms go through one shared snapshot per
/// [`descriptors`] pass (see below) instead of per-pid spawns.
#[cfg(target_os = "linux")]
fn pid_alive(pid: u64) -> bool {
    // Fail open where /proc is unavailable (containers, chroots): without it
    // every pid would read "dead" and live sessions would be dropped en masse.
    Path::new("/proc").exists() && Path::new(&format!("/proc/{pid}")).exists()
}

/// One snapshot of all live PIDs. `None` on any failure so callers fail open
/// (treat every descriptor as alive) instead of dropping live sessions
/// because enumeration broke.
#[cfg(windows)]
fn live_pids_snapshot() -> Option<HashSet<u64>> {
    use std::os::windows::process::CommandExt;
    // A GUI-subsystem process has no console to lend tasklist; without this
    // flag Windows opens a visible one for it.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = Command::new("tasklist")
        .args(["/FO", "CSV", "/NH"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let mut set = HashSet::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let mut fields = line.split("\",\"");
        fields.next()?;
        if let Some(pid) = fields
            .next()
            .and_then(|field| field.trim_matches('"').parse::<u64>().ok())
        {
            set.insert(pid);
        }
    }
    (!set.is_empty()).then_some(set)
}

/// macOS has no /proc: same one-snapshot approach as Windows via `ps`.
#[cfg(target_os = "macos")]
fn live_pids_snapshot() -> Option<HashSet<u64>> {
    let output = Command::new("ps").args(["-Ao", "pid="]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let mut set = HashSet::new();
    for token in String::from_utf8_lossy(&output.stdout).split_whitespace() {
        if let Ok(pid) = token.parse::<u64>() {
            set.insert(pid);
        }
    }
    (!set.is_empty()).then_some(set)
}

/// Process snapshots cost a spawn (~100ms), but `ocs_sessions` can run every
/// agent turn — cache each snapshot briefly. Failures cache as `None`, which
/// keeps the fail-open behavior below.
#[cfg(any(windows, target_os = "macos"))]
const PID_SNAPSHOT_TTL: Duration = Duration::from_secs(10);

#[cfg(any(windows, target_os = "macos"))]
std::thread_local! {
    static PID_SNAPSHOT_CACHE: std::cell::RefCell<(Instant, Option<HashSet<u64>>)> =
        std::cell::RefCell::new((Instant::now() - PID_SNAPSHOT_TTL - Duration::from_secs(1), None));
}

#[cfg(any(windows, target_os = "macos"))]
fn live_pids_cached() -> Option<HashSet<u64>> {
    PID_SNAPSHOT_CACHE.with(|cache| {
        {
            let (stamp, cached) = &*cache.borrow();
            if stamp.elapsed() < PID_SNAPSHOT_TTL {
                return cached.clone();
            }
        }
        let fresh = live_pids_snapshot();
        *cache.borrow_mut() = (Instant::now(), fresh.clone());
        fresh
    })
}

/// Drop the cached PID snapshot so the next discovery pass enumerates
/// fresh. Called after spawning a GUI: without this, the pre-spawn snapshot
/// does not contain the newborn pid, and the corpse cleanup below would
/// delete its just-written descriptor as "dead on arrival".
#[cfg(any(windows, target_os = "macos"))]
fn live_pids_invalidate() {
    PID_SNAPSHOT_CACHE.with(|cache| {
        *cache.borrow_mut() = (
            Instant::now() - PID_SNAPSHOT_TTL - Duration::from_secs(1),
            None,
        );
    });
}

#[cfg(not(any(windows, target_os = "macos")))]
fn live_pids_invalidate() {}

/// Descriptors younger than this are never deleted, even when their pid is
/// missing from the snapshot: the snapshot may predate the spawn, and slow
/// starters write late. Deletion stays for genuinely old corpses.
#[cfg(any(windows, target_os = "macos", test))]
const DESCRIPTOR_GRACE: Duration = Duration::from_secs(120);

/// Whether a pid missing from the snapshot authorizes deletion. Pure
/// predicate so the staleness rule is unit-testable: only old files go.
#[cfg(any(windows, target_os = "macos", test))]
fn stale_snapshot_may_delete(missing_from_snapshot: bool, file_age: Duration) -> bool {
    missing_from_snapshot && file_age >= DESCRIPTOR_GRACE
}

struct GuiClient {
    descriptor: Descriptor,
    state: Value,
    client_id: String,
    batches: VecDeque<BatchExecution>,
    /// MCP request id (as string) -> GUI request id for ops still pending
    /// server-side. Lets an idle-arriving `notifications/cancelled` find
    /// the GUI op to dismiss. Entries leave on terminal responses and
    /// dismissals; abandoned entries mirror GUI sessions that outlive
    /// interest (pre-existing behavior, two small strings each).
    inflight: HashMap<String, String>,
    /// GUI request ids dismissed by cancel/timeout: late completions and
    /// re-polls answer `cancelled` without touching the GUI. Capped.
    dismissed: VecDeque<String>,
}

/// One JSON-RPC message for the main loop, and where its answer goes.
/// `reply: None` is a stdin line, answered on stdout. `Some` is a message
/// posted over HTTP (`crate::mcp_http`): the answer goes back on that
/// channel, `None` meaning "no answer" (a notification, or a cancelled
/// request).
pub(crate) struct Inbound {
    pub(crate) line: String,
    pub(crate) reply: Option<Sender<Option<Value>>>,
    /// The MCP client this message belongs to: an HTTP session id, or
    /// "stdio" for the standard streams. Tasks and resources are scoped to it.
    pub(crate) client: String,
}

/// Inbox for incoming messages, fed by the stdin reader thread or the HTTP
/// connections. Senders never write output: the main loop (and, during
/// waits, the wait loop) is the only consumer, so stdout stays
/// single-writer. Non-cancel messages met during a wait are stowed in
/// `backlog` and handled in order once the wait ends.
struct CancelPump {
    rx: Receiver<Result<Inbound, String>>,
    backlog: VecDeque<Inbound>,
}

enum PumpEvent {
    Cancelled,
    Quiet,
}

impl CancelPump {
    fn next(&mut self) -> Option<Inbound> {
        if let Some(inbound) = self.backlog.pop_front() {
            return Some(inbound);
        }
        match self.rx.recv() {
            Ok(Ok(inbound)) => Some(inbound),
            Ok(Err(error)) => {
                eprintln!("MCP input error: {error}");
                None
            }
            Err(_) => None,
        }
    }

    /// Drain newly arrived lines for up to `quantum`: consume a cancel naming
    /// `mkey`, stow everything else in order. Never blocks past the quantum.
    fn wait_line(&mut self, quantum: Duration, mkey: Option<&str>) -> PumpEvent {
        let deadline = Instant::now() + quantum;
        loop {
            match self.rx.try_recv() {
                Ok(Ok(inbound)) => {
                    if mkey.is_some_and(|key| is_cancel_for(&inbound.line, key)) {
                        // A notification gets no answer; over HTTP that
                        // is a 202 for the POST that carried it.
                        if let Some(reply) = inbound.reply {
                            let _ = reply.send(None);
                        }
                        return PumpEvent::Cancelled;
                    }
                    // Stateless requests are answered now: the main loop is
                    // waiting on the GUI and would otherwise hold them.
                    let answer = serde_json::from_str::<Value>(&inbound.line)
                        .ok()
                        .and_then(|message| answer_without_state(&message));
                    match answer {
                        Some(answer) => match inbound.reply {
                            Some(reply) => {
                                let _ = reply.send(answer);
                            }
                            None => {
                                if let Some(answer) = answer {
                                    let _ = write_stdout_line(&answer);
                                }
                            }
                        },
                        None => self.backlog.push_back(inbound),
                    }
                }
                // Reader gone or input broken: end the wait quietly; the
                // main loop observes the closed channel right after.
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => return PumpEvent::Quiet,
                Err(TryRecvError::Empty) => {
                    if Instant::now() >= deadline {
                        return PumpEvent::Quiet;
                    }
                    thread::sleep(Duration::from_millis(5));
                }
            }
        }
    }
}

/// Write one response line to stdout. The main loop and a wait take turns on
/// the same thread, so the lock is taken per write, not held across the loop.
fn write_stdout_line(response: &Value) -> std::io::Result<()> {
    let mut line = response.to_string();
    line.push('\n');
    let mut out = io::stdout().lock();
    out.write_all(line.as_bytes())?;
    out.flush()
}

/// MCP request-id key for cancel matching. String and number ids stay
/// distinct (`7` vs `"7"`): both sides stringify the same JSON value.
fn mcp_key(id: &Value) -> String {
    id.to_string()
}

fn is_cancel_for(line: &str, mkey: &str) -> bool {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return false;
    };
    if message.get("method").and_then(Value::as_str) != Some("notifications/cancelled") {
        return false;
    }
    message
        .get("params")
        .and_then(|params| params.get("requestId"))
        .is_some_and(|id| mcp_key(id) == mkey)
}

fn wait_deadline(op: &str, wait_seconds: f64) -> Duration {
    let capped = if matches!(op, "user_select" | "getpoint") {
        wait_seconds.clamp(0.0, INTERACTIVE_MAX_WAIT.as_secs_f64())
    } else {
        wait_seconds.clamp(0.0, 60.0)
    };
    Duration::from_secs_f64(capped)
}

/// Only a wait that actually reaches the interactive ceiling dismisses the
/// prompt. Shorter waits return `running` so the agent can re-poll; without
/// this distinction the first short poll would kill every interactive op.
fn interactive_timeout(wait_seconds: f64) -> bool {
    wait_seconds >= INTERACTIVE_MAX_WAIT.as_secs_f64()
}

struct BatchExecution {
    id: String,
    /// The MCP client that made it; another client's id never finds it.
    client: String,
    request: Value,
    steps: Vec<Value>,
    next: usize,
    active: Option<String>,
    pending: Option<Value>,
    results: Vec<Value>,
    changes: Vec<Value>,
    state: Option<Value>,
    terminal: Option<Value>,
}

struct McpTask {
    id: String,
    name: String,
    arguments: Value,
    created_at: String,
    last_updated_at: String,
    result: Option<Value>,
    error: Option<Value>,
    /// Cooperative cancel acknowledged: polls report `cancelled` and late
    /// completions are discarded (checked before result/error).
    cancelled: bool,
}

struct StoredTask {
    expires_at: Instant,
    /// The MCP client that created it; another client never sees it.
    client: String,
    task: McpTask,
}

#[derive(Default)]
struct TaskStore {
    tasks: VecDeque<StoredTask>,
}

impl TaskStore {
    /// A task of the stdio client (tests and the single-client transport).
    fn insert(&mut self, task: McpTask) {
        self.insert_for("stdio", task);
    }

    fn insert_for(&mut self, client: &str, task: McpTask) {
        self.insert_at_for(client, task, Instant::now());
    }

    fn insert_at(&mut self, task: McpTask, now: Instant) {
        self.insert_at_for("stdio", task, now);
    }

    fn insert_at_for(&mut self, client: &str, task: McpTask, now: Instant) {
        self.evict_expired_at(now);
        self.tasks.push_back(StoredTask {
            expires_at: now + Duration::from_millis(TASK_TTL_MS),
            client: client.to_string(),
            task,
        });
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut McpTask> {
        self.get_mut_at(id, Instant::now())
    }

    fn get_mut_at(&mut self, id: &str, now: Instant) -> Option<&mut McpTask> {
        self.get_mut_at_for("stdio", id, now)
    }

    fn get_mut_for(&mut self, client: &str, id: &str) -> Option<&mut McpTask> {
        self.get_mut_at_for(client, id, Instant::now())
    }

    fn get_mut_at_for(&mut self, client: &str, id: &str, now: Instant) -> Option<&mut McpTask> {
        self.evict_expired_at(now);
        self.tasks
            .iter_mut()
            .find(|stored| stored.task.id == id && stored.client == client)
            .map(|stored| &mut stored.task)
    }

    fn evict_expired_at(&mut self, now: Instant) {
        self.tasks.retain(|stored| stored.expires_at > now);
    }
}

#[derive(Clone, Debug)]
struct CachedSnapshot {
    session_id: String,
    hash: String,
    created_at: String,
    mime_type: String,
    data_base64: String,
    bytes_len: usize,
    metadata: Value,
}

fn encode_uri_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn decode_uri_segment(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            let val = u8::from_str_radix(hex, 16).ok()?;
            out.push(val);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// What the MCP server remembers for each client (HTTP session or stdio):
/// captures, tiles and manifests are never shared across clients.
#[derive(Default)]
struct ResourceStore {
    clients: HashMap<String, ClientResources>,
}

impl ResourceStore {
    fn for_client(&mut self, client: &str) -> &mut ClientResources {
        self.clients.entry(client.to_string()).or_default()
    }

    fn of_client(&self, client: &str) -> Option<&ClientResources> {
        self.clients.get(client)
    }

    fn get_by_uri(&self, client: &str, uri: &str) -> Option<&CachedSnapshot> {
        self.of_client(client)?.get_by_uri(uri)
    }

    fn find_snapshot(
        &self,
        client: &str,
        id: &str,
        session_id: Option<&str>,
    ) -> Result<&CachedSnapshot, String> {
        match self.of_client(client) {
            Some(resources) => resources.find_snapshot(id, session_id),
            None => Err(format!("Cached capture not found for '{id}'")),
        }
    }

    fn get_layout_manifest(&self, client: &str, session_id: &str, layout: &str) -> Option<&Value> {
        self.of_client(client)?.get_layout_manifest(session_id, layout)
    }

    fn latest_snapshot(&self, client: &str, session_id: &str) -> Option<&CachedSnapshot> {
        let resources = self.of_client(client)?;
        resources.snapshots.get(resources.latest.get(session_id)?)
    }

    /// The newest snapshot of `client` that `matches`, in capture order.
    fn latest_snapshot_where(
        &self,
        client: &str,
        mut matches: impl FnMut(&CachedSnapshot) -> bool,
    ) -> Option<&CachedSnapshot> {
        let resources = self.of_client(client)?;
        resources
            .order
            .iter()
            .rev()
            .filter_map(|uri| resources.snapshots.get(uri))
            .find(|snapshot| matches(snapshot))
    }

    fn pyramid_manifest(&self, client: &str, session_id: &str) -> Option<&Value> {
        self.of_client(client)?.pyramid_manifests.get(session_id)
    }

    fn has_pyramid_manifest(&self, client: &str, session_id: &str) -> bool {
        self.of_client(client)
            .is_some_and(|resources| resources.pyramid_manifests.contains_key(session_id))
    }

    fn list_resources(&self, client: &str, active_session_ids: &[String]) -> Vec<Value> {
        self.of_client(client)
            .map(|resources| resources.list_resources(active_session_ids))
            .unwrap_or_default()
    }
}

/// The single-client form the tests use: they exercise one captured client.
#[cfg(test)]
impl ResourceStore {
    fn insert(
        &mut self,
        session_id: &str,
        hash: &str,
        data_base64: String,
        bytes_len: usize,
        metadata: Value,
    ) -> String {
        self.for_client("stdio")
            .insert(session_id, hash, data_base64, bytes_len, metadata)
    }

    fn insert_tile(
        &mut self,
        session_id: &str,
        level: u32,
        x: u32,
        y: u32,
        data_base64: String,
        bytes_len: usize,
        metadata: Value,
    ) -> String {
        self.for_client("stdio")
            .insert_tile(session_id, level, x, y, data_base64, bytes_len, metadata)
    }

    fn insert_tile_for_layout(
        &mut self,
        session_id: &str,
        layout: Option<&str>,
        level: u32,
        x: u32,
        y: u32,
        data_base64: String,
        bytes_len: usize,
        metadata: Value,
    ) -> String {
        self.for_client("stdio").insert_tile_for_layout(
            session_id,
            layout,
            level,
            x,
            y,
            data_base64,
            bytes_len,
            metadata,
        )
    }

    fn insert_pyramid_manifest(&mut self, session_id: &str, manifest: Value) -> String {
        self.for_client("stdio")
            .insert_pyramid_manifest(session_id, manifest)
    }

    fn insert_layout_manifest(
        &mut self,
        session_id: &str,
        layout: &str,
        manifest: Value,
    ) -> String {
        self.for_client("stdio")
            .insert_layout_manifest(session_id, layout, manifest)
    }
}

#[derive(Default)]
struct ClientResources {
    snapshots: HashMap<String, CachedSnapshot>,
    order: VecDeque<String>,
    latest: HashMap<String, String>,
    tiles: HashMap<String, CachedSnapshot>,
    tile_order: VecDeque<String>,
    pyramid_manifests: HashMap<String, Value>,
    layout_manifests: HashMap<(String, String), Value>,
}

const MAX_STORED_SNAPSHOTS: usize = 32;
const MAX_STORED_TILES: usize = 64;

impl ClientResources {
    fn insert(
        &mut self,
        session_id: &str,
        hash: &str,
        data_base64: String,
        bytes_len: usize,
        metadata: Value,
    ) -> String {
        self.insert_with_latest(session_id, hash, data_base64, bytes_len, metadata, true)
    }

    fn insert_with_latest(
        &mut self,
        session_id: &str,
        hash: &str,
        data_base64: String,
        bytes_len: usize,
        metadata: Value,
        update_latest: bool,
    ) -> String {
        let uri = format!("cad://session/{session_id}/snapshot/{hash}.png");
        let now = iso8601_now();
        let snapshot = CachedSnapshot {
            session_id: session_id.to_string(),
            hash: hash.to_string(),
            created_at: now,
            mime_type: "image/png".to_string(),
            data_base64,
            bytes_len,
            metadata,
        };

        if !self.snapshots.contains_key(&uri) {
            if self.order.len() >= MAX_STORED_SNAPSHOTS {
                if let Some(oldest) = self.order.pop_front() {
                    self.snapshots.remove(&oldest);
                }
            }
            self.order.push_back(uri.clone());
        }
        self.snapshots.insert(uri.clone(), snapshot);
        if update_latest {
            self.latest.insert(session_id.to_string(), uri.clone());
        }
        uri
    }

    fn insert_tile_entry(
        &mut self,
        session_id: &str,
        uri: String,
        hash: String,
        data_base64: String,
        bytes_len: usize,
        metadata: Value,
    ) -> String {
        let now = iso8601_now();
        let snapshot = CachedSnapshot {
            session_id: session_id.to_string(),
            hash,
            created_at: now,
            mime_type: "image/png".to_string(),
            data_base64,
            bytes_len,
            metadata,
        };

        if !self.tiles.contains_key(&uri) {
            if self.tile_order.len() >= MAX_STORED_TILES {
                if let Some(oldest) = self.tile_order.pop_front() {
                    self.tiles.remove(&oldest);
                }
            }
            self.tile_order.push_back(uri.clone());
        }
        self.tiles.insert(uri.clone(), snapshot);
        uri
    }

    fn insert_tile(
        &mut self,
        session_id: &str,
        level: u32,
        x: u32,
        y: u32,
        data_base64: String,
        bytes_len: usize,
        metadata: Value,
    ) -> String {
        let uri = format!("cad://session/{session_id}/tile/{level}/{x}/{y}.png");
        let hash = format!("tile-{level}-{x}-{y}");
        self.insert_tile_entry(session_id, uri, hash, data_base64, bytes_len, metadata)
    }

    fn tile_uri_for(session_id: &str, layout: Option<&str>, level: u32, x: u32, y: u32) -> String {
        match layout.map(str::trim).filter(|s| !s.is_empty()) {
            Some(lay) => {
                let enc = encode_uri_segment(lay);
                format!("cad://session/{session_id}/layout/{enc}/tile/{level}/{x}/{y}.png")
            }
            None => format!("cad://session/{session_id}/tile/{level}/{x}/{y}.png"),
        }
    }

    fn manifest_uri_for(session_id: &str, layout: Option<&str>) -> String {
        match layout.map(str::trim).filter(|s| !s.is_empty()) {
            Some(lay) => {
                let enc = encode_uri_segment(lay);
                format!("cad://session/{session_id}/layout/{enc}/pyramid/manifest.json")
            }
            None => format!("cad://session/{session_id}/pyramid/manifest.json"),
        }
    }

    fn insert_tile_for_layout(
        &mut self,
        session_id: &str,
        layout: Option<&str>,
        level: u32,
        x: u32,
        y: u32,
        data_base64: String,
        bytes_len: usize,
        metadata: Value,
    ) -> String {
        match layout.map(str::trim).filter(|s| !s.is_empty()) {
            Some(lay) => {
                let enc = encode_uri_segment(lay);
                let uri = Self::tile_uri_for(session_id, Some(lay), level, x, y);
                let hash = format!("tile-{enc}-{level}-{x}-{y}");
                self.insert_tile_entry(session_id, uri, hash, data_base64, bytes_len, metadata)
            }
            None => self.insert_tile(session_id, level, x, y, data_base64, bytes_len, metadata),
        }
    }

    fn insert_pyramid_manifest(&mut self, session_id: &str, manifest: Value) -> String {
        let uri = format!("cad://session/{session_id}/pyramid/manifest.json");
        self.pyramid_manifests
            .insert(session_id.to_string(), manifest);
        uri
    }

    fn insert_layout_manifest(
        &mut self,
        session_id: &str,
        layout: &str,
        mut manifest: Value,
    ) -> String {
        let enc = encode_uri_segment(layout);
        let uri = Self::manifest_uri_for(session_id, Some(layout));
        if let Some(obj) = manifest.as_object_mut() {
            obj.insert("layout".into(), Value::String(layout.to_string()));
            obj.insert(
                "tile_uri_template".into(),
                Value::String(format!(
                    "cad://session/{session_id}/layout/{enc}/tile/{{level}}/{{x}}/{{y}}.png"
                )),
            );
        }
        self.layout_manifests.insert(
            (session_id.to_string(), layout.to_ascii_lowercase()),
            manifest,
        );
        uri
    }

    fn get_layout_manifest(&self, session_id: &str, layout: &str) -> Option<&Value> {
        self.layout_manifests
            .get(&(session_id.to_string(), layout.to_ascii_lowercase()))
    }

    fn get_by_uri(&self, uri: &str) -> Option<&CachedSnapshot> {
        if uri.ends_with("/snapshot/latest.png") {
            if let Some(session_id) = uri
                .strip_prefix("cad://session/")
                .and_then(|s| s.strip_suffix("/snapshot/latest.png"))
            {
                if let Some(target_uri) = self.latest.get(session_id) {
                    return self.snapshots.get(target_uri);
                }
            }
            return None;
        }
        if uri.contains("/tile/") {
            return self.tiles.get(uri);
        }
        self.snapshots.get(uri)
    }

    fn find_snapshot(
        &self,
        id: &str,
        session_id: Option<&str>,
    ) -> Result<&CachedSnapshot, String> {
        let trimmed = id.trim();
        if trimmed.is_empty() {
            return Err("Capture hash must not be empty".to_string());
        }
        if trimmed.starts_with("cad://") {
            return self
                .get_by_uri(trimmed)
                .ok_or_else(|| format!("Cached capture not found for URI '{trimmed}'"));
        }
        if trimmed.eq_ignore_ascii_case("latest") {
            if let Some(sid) = session_id {
                if let Some(uri) = self.latest.get(sid) {
                    if let Some(snap) = self.snapshots.get(uri) {
                        return Ok(snap);
                    }
                }
            }
            if self.latest.len() == 1 {
                if let Some(uri) = self.latest.values().next() {
                    if let Some(snap) = self.snapshots.get(uri) {
                        return Ok(snap);
                    }
                }
            }
            return Err("No latest capture available for this session".to_string());
        }
        // Exact hash match (preferring requested session if provided)
        if let Some(sid) = session_id {
            if let Some(snap) = self
                .snapshots
                .values()
                .find(|s| s.session_id == sid && s.hash.eq_ignore_ascii_case(trimmed))
            {
                return Ok(snap);
            }
        }
        if let Some(snap) = self
            .snapshots
            .values()
            .find(|s| s.hash.eq_ignore_ascii_case(trimmed))
        {
            return Ok(snap);
        }
        // Prefix match (>= 6 hex chars)
        if trimmed.len() >= 6 {
            let needle = trimmed.to_ascii_lowercase();
            let mut matches: Vec<&CachedSnapshot> = self
                .snapshots
                .values()
                .filter(|s| {
                    session_id.is_none_or(|sid| s.session_id == sid)
                        && s.hash.to_ascii_lowercase().starts_with(&needle)
                })
                .collect();
            if matches.is_empty() && session_id.is_some() {
                matches = self
                    .snapshots
                    .values()
                    .filter(|s| s.hash.to_ascii_lowercase().starts_with(&needle))
                    .collect();
            }
            if matches.len() == 1 {
                return Ok(matches[0]);
            }
            if matches.len() > 1 {
                return Err(format!(
                    "Capture hash prefix '{trimmed}' is ambiguous ({} matches)",
                    matches.len()
                ));
            }
        }
        Err(format!("Cached capture not found for hash '{trimmed}'"))
    }

    fn list_resources(&self, active_session_ids: &[String]) -> Vec<Value> {
        let mut list = Vec::new();
        for session_id in active_session_ids {
            list.push(json!({
                "uri": format!("cad://session/{session_id}/viewport.png"),
                "name": format!("Active Viewport ({session_id})"),
                "description": format!("Live render of the active drawing viewport for session {session_id}."),
                "mimeType": "image/png"
            }));
            list.push(json!({
                "uri": format!("cad://session/{session_id}/pyramid/manifest.json"),
                "name": format!("Pyramid Manifest ({session_id})"),
                "description": format!("Multiscale DeepZoom pyramidal tiling manifest for session {session_id}."),
                "mimeType": "application/json"
            }));
            let mut session_layouts: Vec<(&str, &Value)> = self
                .layout_manifests
                .iter()
                .filter_map(|((sess, key_layout), manifest)| {
                    (sess == session_id).then_some((key_layout.as_str(), manifest))
                })
                .collect();
            session_layouts.sort_by(|(a, _), (b, _)| a.cmp(b));
            for (key_layout, manifest) in session_layouts {
                let layout_name = manifest
                    .get("layout")
                    .and_then(Value::as_str)
                    .unwrap_or(key_layout);
                list.push(json!({
                    "uri": Self::manifest_uri_for(session_id, Some(layout_name)),
                    "name": format!("Layout Pyramid Manifest ({session_id}: {layout_name})"),
                    "description": format!("Multiscale DeepZoom pyramidal tiling manifest for session {session_id}, layout {layout_name}."),
                    "mimeType": "application/json"
                }));
            }
            if let Some(latest_uri) = self.latest.get(session_id) {
                if let Some(snap) = self.snapshots.get(latest_uri) {
                    list.push(json!({
                        "uri": format!("cad://session/{session_id}/snapshot/latest.png"),
                        "name": format!("Latest Capture ({session_id})"),
                        "description": format!("Most recent viewport capture ({} bytes, captured at {})", snap.bytes_len, snap.created_at),
                        "mimeType": "image/png"
                    }));
                }
            }
        }
        for uri in &self.order {
            if let Some(snap) = self.snapshots.get(uri) {
                list.push(json!({
                    "uri": uri,
                    "name": format!("Snapshot {}", &snap.hash[..snap.hash.len().min(8)]),
                    "description": format!("Captured frame for session {} ({} bytes, captured at {})", snap.session_id, snap.bytes_len, snap.created_at),
                    "mimeType": "image/png"
                }));
            }
        }
        for uri in &self.tile_order {
            if let Some(tile) = self.tiles.get(uri) {
                list.push(json!({
                    "uri": uri,
                    "name": format!("Tile {}", tile.hash),
                    "description": format!("Pyramidal tile for session {} ({} bytes)", tile.session_id, tile.bytes_len),
                    "mimeType": "image/png"
                }));
            }
        }
        list
    }
}

fn decode_cached_rgba(snap: &CachedSnapshot) -> Result<image::RgbaImage, String> {
    let bytes = BASE64
        .decode(snap.data_base64.as_bytes())
        .map_err(|e| format!("Failed to decode cached capture '{}': {e}", snap.hash))?;
    let dyn_img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
        .or_else(|_| image::load_from_memory(&bytes))
        .map_err(|e| format!("Failed to parse PNG for capture '{}': {e}", snap.hash))?;
    Ok(dyn_img.to_rgba8())
}

struct CompareCapturesOptions {
    threshold: u8,
    merge_distance: u32,
    max_regions: usize,
    include_diff_image: bool,
}

type DiffOverlayPng = (String, Vec<u8>);

fn compare_cached_captures(
    snap_a: &CachedSnapshot,
    snap_b: &CachedSnapshot,
    opts: CompareCapturesOptions,
) -> Result<(Value, Option<DiffOverlayPng>), String> {
    let CompareCapturesOptions {
        threshold,
        merge_distance,
        max_regions,
        include_diff_image,
    } = opts;
    let img_a = decode_cached_rgba(snap_a)?;
    let (w_a, h_a) = img_a.dimensions();

    if snap_a.hash == snap_b.hash {
        let total = u64::from(w_a) * u64::from(h_a);
        return Ok((
            json!({
                "ok": true,
                "status": "completed",
                "hash_a": snap_a.hash,
                "hash_b": snap_b.hash,
                "identical": true,
                "dimension_mismatch": false,
                "width": w_a,
                "height": h_a,
                "total_pixels": total,
                "changed_pixels": 0,
                "changed_ratio": 0.0,
                "changed_bounds": Value::Null,
                "changed_regions": []
            }),
            None,
        ));
    }

    let img_b = decode_cached_rgba(snap_b)?;
    let (w_b, h_b) = img_b.dimensions();
    if (w_a, h_a) != (w_b, h_b) {
        return Ok((
            json!({
                "ok": true,
                "status": "completed",
                "hash_a": snap_a.hash,
                "hash_b": snap_b.hash,
                "identical": false,
                "dimension_mismatch": true,
                "width_a": w_a,
                "height_a": h_a,
                "width_b": w_b,
                "height_b": h_b,
                "changed_pixels": 0,
                "changed_ratio": 1.0,
                "changed_bounds": Value::Null,
                "changed_regions": []
            }),
            None,
        ));
    }

    let cell = merge_distance.max(1);
    let cols = w_a.div_ceil(cell) as usize;
    let rows = h_a.div_ceil(cell) as usize;
    #[derive(Clone, Copy)]
    struct CellStats {
        min_x: u32,
        min_y: u32,
        max_x: u32,
        max_y: u32,
        count: u64,
    }
    let mut grid: Vec<Option<CellStats>> = vec![None; cols * rows];

    let raw_a = img_a.as_raw();
    let raw_b = img_b.as_raw();
    let mut changed_pixels: u64 = 0;
    let mut g_min_x = u32::MAX;
    let mut g_min_y = u32::MAX;
    let mut g_max_x = 0u32;
    let mut g_max_y = 0u32;

    for y in 0..h_a {
        let row_base = (y as usize) * (w_a as usize) * 4;
        let cy = (y / cell) as usize;
        for x in 0..w_a {
            let idx = row_base + (x as usize) * 4;
            let dr = raw_a[idx].abs_diff(raw_b[idx]);
            let dg = raw_a[idx + 1].abs_diff(raw_b[idx + 1]);
            let db = raw_a[idx + 2].abs_diff(raw_b[idx + 2]);
            let da = raw_a[idx + 3].abs_diff(raw_b[idx + 3]);
            if dr > threshold || dg > threshold || db > threshold || da > threshold {
                changed_pixels += 1;
                g_min_x = g_min_x.min(x);
                g_min_y = g_min_y.min(y);
                g_max_x = g_max_x.max(x);
                g_max_y = g_max_y.max(y);
                let cx = (x / cell) as usize;
                let cell_idx = cy * cols + cx;
                match &mut grid[cell_idx] {
                    Some(st) => {
                        st.min_x = st.min_x.min(x);
                        st.min_y = st.min_y.min(y);
                        st.max_x = st.max_x.max(x);
                        st.max_y = st.max_y.max(y);
                        st.count += 1;
                    }
                    None => {
                        grid[cell_idx] = Some(CellStats {
                            min_x: x,
                            min_y: y,
                            max_x: x,
                            max_y: y,
                            count: 1,
                        });
                    }
                }
            }
        }
    }

    let total_pixels = u64::from(w_a) * u64::from(h_a);
    let changed_ratio = if total_pixels > 0 {
        (changed_pixels as f64) / (total_pixels as f64)
    } else {
        0.0
    };

    if changed_pixels == 0 {
        return Ok((
            json!({
                "ok": true,
                "status": "completed",
                "hash_a": snap_a.hash,
                "hash_b": snap_b.hash,
                "identical": true,
                "dimension_mismatch": false,
                "width": w_a,
                "height": h_a,
                "total_pixels": total_pixels,
                "changed_pixels": 0,
                "changed_ratio": 0.0,
                "changed_bounds": Value::Null,
                "changed_regions": []
            }),
            None,
        ));
    }

    // 8-connected components over occupied cells
    let mut visited = vec![false; cols * rows];
    let mut regions: Vec<(u64, u32, u32, u32, u32)> = Vec::new();
    let mut queue: VecDeque<(usize, usize)> = VecDeque::new();
    for cy in 0..rows {
        for cx in 0..cols {
            let start = cy * cols + cx;
            if visited[start] || grid[start].is_none() {
                continue;
            }
            visited[start] = true;
            queue.push_back((cx, cy));
            let mut r_min_x = u32::MAX;
            let mut r_min_y = u32::MAX;
            let mut r_max_x = 0u32;
            let mut r_max_y = 0u32;
            let mut r_count = 0u64;
            while let Some((ux, uy)) = queue.pop_front() {
                if let Some(st) = grid[uy * cols + ux] {
                    r_min_x = r_min_x.min(st.min_x);
                    r_min_y = r_min_y.min(st.min_y);
                    r_max_x = r_max_x.max(st.max_x);
                    r_max_y = r_max_y.max(st.max_y);
                    r_count += st.count;
                }
                for dy in -1isize..=1 {
                    for dx in -1isize..=1 {
                        if dx == 0 && dy == 0 {
                            continue;
                        }
                        let nx = ux as isize + dx;
                        let ny = uy as isize + dy;
                        if nx >= 0 && ny >= 0 && (nx as usize) < cols && (ny as usize) < rows {
                            let nidx = (ny as usize) * cols + (nx as usize);
                            if !visited[nidx] && grid[nidx].is_some() {
                                visited[nidx] = true;
                                queue.push_back((nx as usize, ny as usize));
                            }
                        }
                    }
                }
            }
            regions.push((r_count, r_min_x, r_min_y, r_max_x, r_max_y));
        }
    }
    regions.sort_by(|a, b| b.0.cmp(&a.0));
    let total_regions = regions.len();
    let changed_regions: Vec<Value> = regions
        .into_iter()
        .take(max_regions)
        .map(|(count, min_x, min_y, max_x, max_y)| {
            json!({
                "x": min_x,
                "y": min_y,
                "width": max_x - min_x + 1,
                "height": max_y - min_y + 1,
                "changed_pixels": count
            })
        })
        .collect();

    let diff_png = if include_diff_image {
        let mut out = image::RgbaImage::new(w_a, h_a);
        let out_raw = out.as_mut();
        for y in 0..h_a {
            let row_base = (y as usize) * (w_a as usize) * 4;
            for x in 0..w_a {
                let idx = row_base + (x as usize) * 4;
                let dr = raw_a[idx].abs_diff(raw_b[idx]);
                let dg = raw_a[idx + 1].abs_diff(raw_b[idx + 1]);
                let db = raw_a[idx + 2].abs_diff(raw_b[idx + 2]);
                let da = raw_a[idx + 3].abs_diff(raw_b[idx + 3]);
                if dr > threshold || dg > threshold || db > threshold || da > threshold {
                    out_raw[idx] = 255;
                    out_raw[idx + 1] = 0;
                    out_raw[idx + 2] = 200;
                    out_raw[idx + 3] = 255;
                } else {
                    let luma = (u16::from(raw_a[idx]) * 77
                        + u16::from(raw_a[idx + 1]) * 150
                        + u16::from(raw_a[idx + 2]) * 29)
                        >> 8;
                    // Dimmed grayscale context so magenta changes pop clearly
                    let dimmed = ((luma * 35 + 128 * 65) / 100) as u8;
                    out_raw[idx] = dimmed;
                    out_raw[idx + 1] = dimmed;
                    out_raw[idx + 2] = dimmed;
                    out_raw[idx + 3] = 255;
                }
            }
        }
        let mut buf = Vec::new();
        image::DynamicImage::ImageRgba8(out)
            .write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
            .map_err(|e| format!("Failed to encode diff PNG: {e}"))?;
        let mut hasher = Sha256::new();
        hasher.update(&buf);
        let diff_hash = ocs_io::io::recovery::hex_digest(hasher.finalize());
        Some((diff_hash, buf))
    } else {
        None
    };

    Ok((
        json!({
            "ok": true,
            "status": "completed",
            "hash_a": snap_a.hash,
            "hash_b": snap_b.hash,
            "identical": false,
            "dimension_mismatch": false,
            "width": w_a,
            "height": h_a,
            "total_pixels": total_pixels,
            "changed_pixels": changed_pixels,
            "changed_ratio": changed_ratio,
            "changed_bounds": {
                "x": g_min_x,
                "y": g_min_y,
                "width": g_max_x - g_min_x + 1,
                "height": g_max_y - g_min_y + 1
            },
            "total_regions": total_regions,
            "changed_regions": changed_regions
        }),
        diff_png,
    ))
}

/// (mtime, byte length) of this executable. A rebuild changes at least one of
/// the two, so a mismatch means this bridge serves a stale tool schema.
fn exe_fingerprint() -> Option<(SystemTime, u64)> {
    let exe = std::env::current_exe().ok()?;
    let meta = std::fs::metadata(exe).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// True when both fingerprints are known and differ (unknown counts as same
/// to avoid false-positive exits on locked-down filesystems).
fn exe_superseded(baseline: &Option<(SystemTime, u64)>) -> bool {
    match (baseline, &exe_fingerprint()) {
        (Some(before), Some(now)) => before != now,
        _ => false,
    }
}

fn random_id() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| error.to_string())?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn iso8601_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let days = seconds.div_euclid(86_400);
    let day_seconds = seconds.rem_euclid(86_400);
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    let hour = day_seconds / 3_600;
    let minute = day_seconds % 3_600 / 60;
    let second = day_seconds % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[cfg(unix)]
fn private_descriptor(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(file) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if file.file_type().is_symlink() || !file.file_type().is_file() {
        return false;
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    let Ok(directory) = std::fs::symlink_metadata(parent) else {
        return false;
    };
    if directory.file_type().is_symlink() || !directory.file_type().is_dir() {
        return false;
    }
    // SAFETY: geteuid() takes no arguments or pointers and returns the effective UID.
    let my_uid = unsafe { libc::geteuid() };
    file.uid() == my_uid
        && directory.uid() == my_uid
        && (file.mode() & 0o077) == 0
        && (directory.mode() & 0o077) == 0
}

#[cfg(windows)]
fn private_descriptor(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        EqualSid, GetFileSecurityW, GetSecurityDescriptorOwner, GetTokenInformation,
        OWNER_SECURITY_INFORMATION, PSID, TOKEN_OWNER, TOKEN_QUERY, TOKEN_USER, TokenOwner,
        TokenUser,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let Ok(file_meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if file_meta.file_type().is_symlink() || !file_meta.file_type().is_file() {
        return false;
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    let Ok(dir_meta) = std::fs::symlink_metadata(parent) else {
        return false;
    };
    if dir_meta.file_type().is_symlink() || !dir_meta.file_type().is_dir() {
        return false;
    }

    struct TokenHandle(HANDLE);
    impl Drop for TokenHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: self.0 is an open handle from OpenProcessToken.
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    let mut raw_token: HANDLE = std::ptr::null_mut();
    // SAFETY: GetCurrentProcess returns a pseudo-handle; raw_token receives the opened token.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw_token) } == 0
        || raw_token.is_null()
    {
        return false;
    }
    let token = TokenHandle(raw_token);

    let mut token_len: u32 = 0;
    // SAFETY: Querying required buffer length with null output buffer.
    unsafe {
        GetTokenInformation(token.0, TokenUser, std::ptr::null_mut(), 0, &mut token_len);
    }
    let min_token_len = std::mem::size_of::<TOKEN_USER>() as u32;
    if token_len < min_token_len || token_len > 65_536 {
        return false;
    }
    let mut token_buf = vec![0u64; (token_len as usize).div_ceil(8)];
    // SAFETY: token_buf is 8-byte aligned and has at least token_len bytes.
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            token_buf.as_mut_ptr().cast(),
            token_len,
            &mut token_len,
        )
    } == 0
    {
        return false;
    }
    // SAFETY: GetTokenInformation populated a valid TOKEN_USER header at token_buf start.
    let user_sid: PSID = unsafe { (*token_buf.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    if user_sid.is_null() {
        return false;
    }

    // Elevated GUI processes own files via TokenOwner (e.g. BUILTIN\Administrators).
    let mut owner_tok_len: u32 = 0;
    // SAFETY: Querying required buffer length for TokenOwner with null output buffer.
    unsafe {
        GetTokenInformation(token.0, TokenOwner, std::ptr::null_mut(), 0, &mut owner_tok_len);
    }
    let mut owner_tok_buf = Vec::<u64>::new();
    let token_owner_sid: PSID = if owner_tok_len >= std::mem::size_of::<TOKEN_OWNER>() as u32
        && owner_tok_len <= 65_536
    {
        owner_tok_buf.resize((owner_tok_len as usize).div_ceil(8), 0);
        // SAFETY: owner_tok_buf is 8-byte aligned and sized to owner_tok_len bytes.
        if unsafe {
            GetTokenInformation(
                token.0,
                TokenOwner,
                owner_tok_buf.as_mut_ptr().cast(),
                owner_tok_len,
                &mut owner_tok_len,
            )
        } != 0
        {
            // SAFETY: GetTokenInformation populated a valid TOKEN_OWNER header.
            unsafe { (*owner_tok_buf.as_ptr().cast::<TOKEN_OWNER>()).Owner }
        } else {
            std::ptr::null_mut()
        }
    } else {
        std::ptr::null_mut()
    };

    let owner_matches = |target: &Path| -> bool {
        let wide: Vec<u16> = target
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut needed: u32 = 0;
        // SAFETY: Querying required security descriptor buffer size for a null-terminated path.
        unsafe {
            GetFileSecurityW(
                wide.as_ptr(),
                OWNER_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                0,
                &mut needed,
            );
        }
        if needed == 0 || needed > 65_536 {
            return false;
        }
        let mut sd_buf = vec![0u64; (needed as usize).div_ceil(8)];
        // SAFETY: sd_buf is 8-byte aligned and sized to `needed` bytes.
        if unsafe {
            GetFileSecurityW(
                wide.as_ptr(),
                OWNER_SECURITY_INFORMATION,
                sd_buf.as_mut_ptr().cast(),
                needed,
                &mut needed,
            )
        } == 0
        {
            return false;
        }
        let mut owner: PSID = std::ptr::null_mut();
        let mut defaulted: i32 = 0;
        // SAFETY: sd_buf holds a valid self-relative security descriptor from GetFileSecurityW.
        if unsafe {
            GetSecurityDescriptorOwner(sd_buf.as_mut_ptr().cast(), &mut owner, &mut defaulted)
        } == 0
            || owner.is_null()
        {
            return false;
        }
        // SAFETY: owner, user_sid, and non-null token_owner_sid point to valid SIDs in live buffers.
        unsafe {
            EqualSid(owner, user_sid) != 0
                || (!token_owner_sid.is_null() && EqualSid(owner, token_owner_sid) != 0)
        }
    };

    owner_matches(path) && owner_matches(parent)
}

#[cfg(not(any(unix, windows)))]
fn private_descriptor(_: &Path) -> bool {
    false
}

struct TempCaptureFile(PathBuf);

impl Drop for TempCaptureFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        if let Some(dir) = self.0.parent() {
            let _ = std::fs::remove_dir(dir);
            if let Some(base) = dir.parent() {
                if base.file_name().is_some_and(|n| n == "capture-tmp") {
                    let _ = std::fs::remove_dir(base);
                }
            }
        }
    }
}

fn private_capture_dir() -> Result<PathBuf, String> {
    let base = match ocs_base::config::config_dir() {
        Some(dir) => dir.join("capture-tmp"),
        None => std::env::temp_dir().join(format!("ocs-capture-{}", std::process::id())),
    };
    let dir = base.join(format!("pid-{}", std::process::id()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
        if !base.exists() {
            let _ = std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&base);
        }
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .map_err(|error| error.to_string())?;
        let meta = std::fs::symlink_metadata(&dir).map_err(|error| error.to_string())?;
        // SAFETY: geteuid() takes no pointers and always succeeds.
        let my_uid = unsafe { libc::geteuid() };
        if meta.file_type().is_symlink() || !meta.file_type().is_dir() || meta.uid() != my_uid {
            return Err("private capture directory failed ownership/symlink check".to_string());
        }
        if (meta.mode() & 0o077) != 0 {
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
            let verified = std::fs::symlink_metadata(&dir).map_err(|error| error.to_string())?;
            if (verified.mode() & 0o077) != 0 {
                return Err("private capture directory failed permission check".to_string());
            }
        }
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        let meta = std::fs::symlink_metadata(&dir).map_err(|error| error.to_string())?;
        if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
            return Err("capture directory must not be a symlink".to_string());
        }
    }
    Ok(dir)
}

fn read_private_capture(path: &Path) -> Result<Vec<u8>, String> {
    let meta = std::fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return Err("refusing to read symlinked or non-regular capture output".to_string());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid() takes no pointers and always succeeds.
        if meta.uid() != unsafe { libc::geteuid() } {
            return Err("capture output ownership mismatch".to_string());
        }
    }
    std::fs::read(path).map_err(|error| error.to_string())
}

/// Tool-call failure split for error routing: Tool-domain failures carry
/// model-actionable guidance and stay `isError` results (SEP-1303); bridge
/// and GUI infrastructure failures (nothing the model can fix) become
/// JSON-RPC errors. `From<String>` defaults to Tool so existing sites keep
/// working unchanged; infrastructure sites opt in explicitly.
#[derive(Debug)]
enum CallError {
    Tool(String),
    Infra(String),
    /// Client cancelled the in-flight request: send nothing back.
    Cancelled,
}

/// Interactive picks may legitimately take a human minutes; everything else
/// keeps the 60 s clamp. This bounds a single call; agents re-poll with
/// small waits by design.
const INTERACTIVE_MAX_WAIT: Duration = Duration::from_secs(600);

impl From<String> for CallError {
    fn from(message: String) -> Self {
        CallError::Tool(message)
    }
}

impl From<&str> for CallError {
    fn from(message: &str) -> Self {
        CallError::Tool(message.to_string())
    }
}

// Collapses back to String where the caller maps everything to one code
// anyway (resources/read not-found codes); the routing decision is made
// by the caller, not the classification.
impl From<CallError> for String {
    fn from(error: CallError) -> Self {
        error.message().to_string()
    }
}

impl CallError {
    fn message(&self) -> &str {
        match self {
            CallError::Tool(message) | CallError::Infra(message) => message,
            CallError::Cancelled => "cancelled by client",
        }
    }

    fn infra(message: impl ToString) -> Self {
        CallError::Infra(message.to_string())
    }
}

fn exchange(
    descriptor: &Descriptor,
    request: Value,
    timeout: Duration,
) -> Result<Value, CallError> {
    let mut object = request
        .as_object()
        .cloned()
        .ok_or_else(|| CallError::infra("GUI request must be an object"))?;
    object.insert("token".into(), Value::String(descriptor.token.clone()));
    object.insert(
        "session_id".into(),
        Value::String(descriptor.session_id.clone()),
    );
    object.insert("protocol".into(), Value::from(1));
    let mut wire = serde_json::to_vec(&Value::Object(object)).map_err(CallError::infra)?;
    wire.push(b'\n');
    if wire.len() > MAX_REQUEST {
        // Caller-caused (batch too big): model-actionable, stays Tool.
        return Err("Request exceeds 1 MiB".to_string().into());
    }

    let mut stream = TcpStream::connect_timeout(
        &SocketAddr::from(([127, 0, 0, 1], descriptor.port)),
        timeout,
    )
    .map_err(CallError::infra)?;
    // One request line in, one reply line out: Nagle + the GUI's delayed ACK
    // would hold every reply's tail segment for ~200 ms per round. Matches
    // the GUI-side set_nodelay on the accepted stream (control/transport).
    let _ = stream.set_nodelay(true);
    stream
        .set_read_timeout(Some(timeout))
        .map_err(CallError::infra)?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(CallError::infra)?;
    stream.write_all(&wire).map_err(CallError::infra)?;

    let mut response = String::new();
    BufReader::new(stream)
        .take(MAX_RESPONSE + 1)
        .read_to_string(&mut response)
        .map_err(CallError::infra)?;
    if response.is_empty() || response.len() as u64 > MAX_RESPONSE {
        return Err(CallError::infra(
            "No valid OCS response; query request_id before retrying a mutation",
        ));
    }
    serde_json::from_str(response.trim_end()).map_err(CallError::infra)
}

fn descriptors() -> Result<Vec<(Descriptor, Value)>, String> {
    let directory = ocs_base::config::config_dir()
        .ok_or_else(|| "No user configuration directory".to_string())?
        .join("automation");
    let Ok(entries) = directory.read_dir() else {
        return Ok(Vec::new());
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|value| value.to_str()) == Some("json"))
        .collect();
    paths.sort();
    {
        // A descriptor that is gone takes its cached probe with it.
        let current: std::collections::HashSet<PathBuf> = paths.iter().cloned().collect();
        probe_cache().lock().unwrap().retain(|path, _| current.contains(path));
    }

    #[cfg(any(windows, target_os = "macos"))]
    let live_pids = live_pids_cached();
    let mut found = Vec::new();
    for path in &paths {
        if !private_descriptor(path) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(path) else {
            continue;
        };
        let Ok(descriptor) = serde_json::from_str::<Descriptor>(&text) else {
            continue;
        };
        // A dead GUI leaves its descriptor file behind; its TCP port may hang
        // instead of refusing, which used to stall discovery past client
        // timeouts. Skip (and delete) pid-verified corpses before probing.
        // Deletion waits out DESCRIPTOR_GRACE: the PID snapshot may predate
        // a spawn, and a newborn pid missing from it must never read "dead".
        // Unknown file age counts as newborn (fail open, probe instead).
        #[cfg(any(windows, target_os = "macos"))]
        let file_age = std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| SystemTime::now().duration_since(modified).ok())
            .unwrap_or(Duration::ZERO);
        let pid_dead = match descriptor.pid {
            Some(pid) => {
                #[cfg(target_os = "linux")]
                {
                    !pid_alive(pid)
                }
                #[cfg(any(windows, target_os = "macos"))]
                {
                    match &live_pids {
                        None => false,
                        Some(set) => stale_snapshot_may_delete(!set.contains(&pid), file_age),
                    }
                }
                #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
                {
                    let _ = pid;
                    false
                }
            }
            None => false,
        };
        if pid_dead {
            let _ = std::fs::remove_file(path);
            continue;
        }
        // Each probe is a TCP round trip with a one-second timeout, and the
        // MCP loop asks for descriptors on every sessions, resources and
        // connect call: reuse the answer while the file is unchanged.
        let stamp = std::fs::metadata(path)
            .map(|meta| (meta.modified().ok(), meta.len()))
            .unwrap_or((None, 0));
        let cached = probe_cache()
            .lock()
            .unwrap()
            .get(path)
            .filter(|probe| probe.stamp == stamp && probe.at.elapsed() < PROBE_TTL)
            .map(|probe| probe.state.clone());
        let state = match cached {
            Some(state) => state,
            None => {
                let Ok(state) = exchange(&descriptor, json!({"op":"hello"}), Duration::from_secs(1))
                else {
                    continue;
                };
                probe_cache().lock().unwrap().insert(
                    path.clone(),
                    CachedProbe {
                        stamp,
                        at: Instant::now(),
                        state: state.clone(),
                    },
                );
                state
            }
        };
        if state["ok"].as_bool() == Some(true)
            && state["session_id"].as_str() == Some(descriptor.session_id.as_str())
        {
            found.push((descriptor, state));
        }
    }
    Ok(found)
}

/// What a descriptor last answered, with the file stamp it answered for.
struct CachedProbe {
    stamp: (Option<SystemTime>, u64),
    at: Instant,
    state: Value,
}

/// How long a probe answer is reused. Discovery is a TCP round trip per GUI,
/// up to its one-second timeout; a changed descriptor is probed at once, so
/// this only bounds how long a hung port can go unretried.
const PROBE_TTL: Duration = Duration::from_secs(1);

fn probe_cache() -> &'static Mutex<HashMap<PathBuf, CachedProbe>> {
    static CACHE: std::sync::OnceLock<Mutex<HashMap<PathBuf, CachedProbe>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn log_file() -> Result<File, String> {
    let directory = ocs_base::config::config_dir()
        .ok_or_else(|| "No user configuration directory".to_string())?
        .join("automation");
    std::fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(directory.join("gui.log"))
        .map_err(|error| error.to_string())
}

/// A launch already in flight keeps its claim here so concurrent
/// `ocs_sessions(launch_if_none: true)` calls wait for the same GUI instead
/// of spawning one window each. Content is `{"pid":..,"started":unix_secs}`.
const STARTUP_LOCK_FILE: &str = "starting.lock";
/// Claims older than this are abandoned (crashed starter, previous boot).
const STARTUP_LOCK_TTL_SECS: u64 = 60;

fn startup_lock_path_for(directory: &Path) -> PathBuf {
    directory.join(STARTUP_LOCK_FILE)
}

fn now_unix_secs() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn write_startup_lock_at(directory: &Path, pid: u64, started: u64) -> Result<(), String> {
    let text = serde_json::to_string(&json!({"pid": pid, "started": started}))
        .map_err(|error| error.to_string())?;
    // On a profile that never ran the editor nothing has made the folder yet.
    std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    std::fs::write(startup_lock_path_for(directory), text).map_err(|error| error.to_string())
}

fn read_startup_lock_at(directory: &Path) -> Option<(u64, u64)> {
    let text = std::fs::read_to_string(startup_lock_path_for(directory)).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    Some((value.get("pid")?.as_u64()?, value.get("started")?.as_u64()?))
}

fn claim_pid_alive(pid: u64) -> bool {
    #[cfg(target_os = "linux")]
    {
        pid_alive(pid)
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        live_pids_cached().is_none_or(|set| set.contains(&pid))
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        let _ = pid;
        true
    }
}

/// True when this caller owns the startup claim and may spawn the GUI.
/// False means a live starter holds a fresh claim: wait for its descriptor
/// instead of spawning another window. Stale claims and claims from dead
/// pids are reclaimed. Fail open (claim granted) when the directory is
/// unusable so a broken lock can never wedge launching.
fn try_claim_startup_lock(directory: &Path, pid: u64) -> bool {
    let now = now_unix_secs();
    if let Some((owner, started)) = read_startup_lock_at(directory) {
        let fresh = now.saturating_sub(started) < STARTUP_LOCK_TTL_SECS;
        if fresh && claim_pid_alive(owner) {
            return false;
        }
    }
    write_startup_lock_at(directory, pid, now).is_ok()
}

fn release_startup_lock(directory: &Path) {
    let _ = std::fs::remove_file(startup_lock_path_for(directory));
}

static HEADLESS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static HEADLESS_READ_ONLY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// `--mcp --headless`: when no editor runs, start a session without a window.
pub fn set_headless() {
    HEADLESS.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// `--mcp --headless --read-only`: the session without a window that this
/// server starts is read-only.
pub fn set_headless_read_only() {
    HEADLESS_READ_ONLY.store(true, std::sync::atomic::Ordering::Relaxed);
}

fn headless() -> bool {
    HEADLESS.load(std::sync::atomic::Ordering::Relaxed)
        || std::env::var("OCS_MCP_HEADLESS").is_ok_and(|v| v == "1")
}

/// The arguments that start a session: the desktop editor in a new process,
/// or a session without a window, read-only when asked.
fn launch_args(headless: bool, read_only: bool) -> &'static [&'static str] {
    match (headless, read_only) {
        (false, _) => &["--new-instance"],
        (true, false) => &["--headless-session"],
        (true, true) => &["--headless-session", "--read-only"],
    }
}

fn start_gui() -> Result<Child, String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let log = log_file()?;
    let stderr = log.try_clone().map_err(|error| error.to_string())?;
    let read_only = HEADLESS_READ_ONLY.load(std::sync::atomic::Ordering::Relaxed);
    Command::new(executable)
        .args(launch_args(headless(), read_only))
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(stderr))
        .spawn()
        .map_err(|error| error.to_string())
}

fn automation_dir() -> Result<PathBuf, String> {
    let base =
        ocs_base::config::config_dir().ok_or_else(|| "No user configuration directory".to_string())?;
    Ok(base.join("automation"))
}

fn sessions(launch_if_none: bool) -> Result<Vec<Value>, String> {
    let mut available = descriptors()?;
    if available.is_empty() && launch_if_none {
        let directory = automation_dir()?;
        // A concurrent caller may already be starting the GUI: wait for its
        // descriptor instead of spawning another window.
        let claimed = try_claim_startup_lock(&directory, std::process::id() as u64);
        let mut child = if claimed {
            let child = start_gui()?;
            // The pre-spawn PID snapshot cannot contain the newborn GUI:
            // drop it so the next discovery pass enumerates fresh instead
            // of deleting the just-written descriptor as a corpse.
            live_pids_invalidate();
            Some(child)
        } else {
            None
        };
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            if let Some(child) = child.as_mut() {
                if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
                    if claimed {
                        release_startup_lock(&directory);
                    }
                    return Err(format!("OpenCADStudio exited while starting ({status})"));
                }
            }
            thread::sleep(Duration::from_millis(200));
            available = descriptors()?;
            if !available.is_empty() {
                break;
            }
        }
        if claimed {
            release_startup_lock(&directory);
        }
        if available.is_empty() {
            return Err("OpenCADStudio is still starting; call ocs_sessions again".into());
        }
    }
    Ok(available
        .into_iter()
        .map(|(_, state)| with_bridge_identity(state))
        .collect())
}

fn insert_default(object: &mut Map<String, Value>, key: &str, value: Value) {
    if !object.contains_key(key) {
        object.insert(key.into(), value);
    }
}

impl GuiClient {
    fn connect(session_id: &str) -> Result<Self, CallError> {
        let mut matching: Vec<_> = descriptors()
            .map_err(CallError::Infra)?
            .into_iter()
            .filter(|(descriptor, _)| descriptor.session_id == session_id)
            .collect();
        if matching.len() != 1 {
            return Err(CallError::infra(format!(
                "Choose session_id from ocs_sessions; found {} matching sessions",
                matching.len()
            )));
        }
        let (descriptor, state) = matching.remove(0);
        Ok(Self {
            descriptor,
            state,
            client_id: random_id().map_err(CallError::Infra)?,
            batches: VecDeque::new(),
            inflight: HashMap::new(),
            dismissed: VecDeque::new(),
        })
    }

    /// Best-effort dismiss of a GUI-pending interactive op: the GUI resolves
    /// a pending `user_select`/`getpoint` as cancelled on `op == "cancel"`
    /// (see `app::control`), and late completions are dropped bridge-side
    /// via `dismissed`. Failures are ignored: dismissal races a GUI that may
    /// already be gone, and the outcome (Cancelled/timeout) stands either way.
    fn dismiss(&mut self, gui_id: Option<&str>) {
        let Some(gui_id) = gui_id else { return };
        let cancel = json!({
            "op": "cancel",
            "request_id": random_id().unwrap_or_else(|_| format!("cancel-{}", iso8601_now())),
            "client_id": self.client_id.clone(),
            "document_id": self.state["document_id"].clone(),
        });
        let _ = exchange(&self.descriptor, cancel, Duration::from_secs(5));
        if !self.dismissed.iter().any(|id| id == gui_id) {
            if self.dismissed.len() >= 128 {
                self.dismissed.pop_front();
            }
            self.dismissed.push_back(gui_id.to_string());
        }
    }

    /// Managed mode (`crate::mcp_managed`): check a request an agent sent and
    /// rewrite its file fields before the editor sees it. Outside managed
    /// mode nothing changes.
    fn guard(
        &mut self,
        request: &mut Map<String, Value>,
        pump: &mut CancelPump,
    ) -> Result<(), CallError> {
        let mode = crate::mcp_managed::Mode::from_env();
        if !mode.managed() {
            return Ok(());
        }
        let client_id = self.client_id.clone();
        let mut read = |query: Value| -> Result<Value, String> {
            let answer = self
                .request(query, 30.0, &mut *pump, None)
                .map_err(String::from)?;
            if answer["ok"] == false {
                return Err(answer["error"]
                    .as_str()
                    .unwrap_or("the editor refused a read")
                    .to_string());
            }
            Ok(answer)
        };
        crate::mcp_managed::guard(&mode, request, &client_id, &mut read)
            .map_err(|error| CallError::Tool(format!("managed mode: {error}")))
    }

    fn request(
        &mut self,
        request: Value,
        wait_seconds: f64,
        pump: &mut CancelPump,
        mcp_id: Option<&Value>,
    ) -> Result<Value, CallError> {
        let mut object = request
            .as_object()
            .cloned()
            .ok_or_else(|| "request must be an object".to_string())?;
        let op = object
            .get("op")
            .and_then(Value::as_str)
            .ok_or_else(|| "request must contain op".to_string())?
            .to_string();
        // The GUI requires request_id on every non-query op, capture
        // included: without one the GUI rejects the request outright, so
        // the bridge always mints one (a client-supplied id wins).
        if !READ_OPS.contains(&op.as_str()) || op == "capture" {
            insert_default(&mut object, "request_id", Value::String(random_id()?));
        }
        // Capture reads the active tab, so it needs the document the
        // GUI requires on every non-query op (revision stays absent:
        // the GUI only checks revisions callers supply).
        if op == "capture" {
            insert_default(
                &mut object,
                "document_id",
                self.state["document_id"].clone(),
            );
        }
        if !READ_OPS.contains(&op.as_str()) {
            insert_default(
                &mut object,
                "client_id",
                Value::String(self.client_id.clone()),
            );
            if op != "entities_copy_to" {
                insert_default(
                    &mut object,
                    "document_id",
                    self.state["document_id"].clone(),
                );
            }
            // Leave `revision` absent unless the caller explicitly supplies it:
            // the GUI only enforces optimistic locking when `revision` is present,
            // so auto-injecting a cached revision would reject callers that omitted it.
            if [
                "input",
                "property",
                "run",
                "action",
                "undo",
                "redo",
            ]
            .contains(&op.as_str())
            {
                insert_default(&mut object, "selection", self.state["selection"].clone());
            }
        }

        let request_id = object.get("request_id").cloned();
        // Re-polls for dismissed interactions answer `cancelled` without
        // touching the GUI: the prompt is already gone.
        if op == "operation" {
            if let Some(polled) = request_id.as_ref().and_then(Value::as_str) {
                if self.dismissed.iter().any(|id| id == polled) {
                    return Ok(json!({"ok":false,"status":"cancelled","request_id":polled}));
                }
            }
        }
        let mut response = exchange(
            &self.descriptor,
            Value::Object(object),
            Duration::from_secs(15),
        )?;
        let gui_id = request_id
            .as_ref()
            .and_then(Value::as_str)
            .map(str::to_string);
        let mkey = mcp_id.map(mcp_key);
        // Track the GUI op while it stays pending so an idle-arriving
        // cancel can find and dismiss it. Terminal outcomes remove the
        // entry; deadline exits keep it (the agent re-polls and re-tracks).
        if let (Some(key), Some(gui)) = (mkey.as_ref(), gui_id.as_ref()) {
            self.inflight.insert(key.clone(), gui.clone());
        }
        let interactive = matches!(op.as_str(), "user_select" | "getpoint");
        let deadline = Instant::now() + wait_deadline(&op, wait_seconds);
        while matches!(response["status"].as_str(), Some("accepted" | "running"))
            && Instant::now() < deadline
        {
            let Some(request_id) = request_id.clone() else {
                break;
            };
            match pump.wait_line(Duration::from_millis(50), mkey.as_deref()) {
                PumpEvent::Cancelled => {
                    self.dismiss(gui_id.as_deref());
                    if let Some(key) = mkey.as_ref() {
                        self.inflight.remove(key);
                    }
                    return Err(CallError::Cancelled);
                }
                PumpEvent::Quiet => {}
            }
            response = exchange(
                &self.descriptor,
                json!({"op":"operation","request_id":request_id}),
                Duration::from_secs(15),
            )?;
        }
        let terminal = !matches!(response["status"].as_str(), Some("accepted" | "running"));
        if terminal {
            if let Some(key) = mkey.as_ref() {
                self.inflight.remove(key);
            }
            if interactive && response["status"].as_str() == Some("cancelled") {
                if let Some(gui) = gui_id.as_ref() {
                    if !self.dismissed.iter().any(|id| id == gui) {
                        if self.dismissed.len() >= 128 {
                            self.dismissed.pop_front();
                        }
                        self.dismissed.push_back(gui.clone());
                    }
                }
            }
        } else if interactive && interactive_timeout(wait_seconds) {
            // Only the ceiling itself dismisses: short waits keep the
            // classic running response so agents can re-poll. Hitting the
            // ten-minute ceiling means nobody is coming: dismiss the prompt
            // and say so plainly instead of parking it forever.
            self.dismiss(gui_id.as_deref());
            if let Some(key) = mkey.as_ref() {
                self.inflight.remove(key);
            }
            return Err(CallError::Tool(
                "timed out waiting for user (10 min); the prompt was dismissed".into(),
            ));
        }
        if response.get("state").is_some() {
            self.state = response["state"].clone();
        } else if matches!(op.as_str(), "hello" | "state") && response["ok"].as_bool() == Some(true)
        {
            self.state = response.clone();
        }
        Ok(response)
    }

    fn execute_batch(
        &mut self,
        client: &str,
        request: Value,
        wait_seconds: f64,
        pump: &mut CancelPump,
        mcp_id: Option<&Value>,
    ) -> Result<Value, CallError> {
        let id = required_string(&request, "request_id")?.to_owned();
        if self
            .batches
            .iter()
            .any(|batch| batch.id == id && batch.client != client)
        {
            // Another client's id: never reveal or resume its batch.
            return Err("request_id was already used for a different batch".into());
        }
        let mut batch = if let Some(position) = self
            .batches
            .iter()
            .position(|batch| batch.id == id && batch.client == client)
        {
            let batch = self
                .batches
                .remove(position)
                .expect("batch position exists");
            if batch.request != request {
                self.batches.push_back(batch);
                return Err("request_id was already used for a different batch".into());
            }
            batch
        } else {
            let steps = request["steps"]
                .as_array()
                .cloned()
                .ok_or_else(|| "batch requires a steps array".to_string())?;
            BatchExecution {
                id,
                client: client.to_string(),
                request,
                steps,
                next: 0,
                active: None,
                pending: None,
                results: Vec::new(),
                changes: Vec::new(),
                state: None,
                terminal: None,
            }
        };

        if let Some(result) = batch.terminal.clone() {
            self.batches.push_back(batch);
            return Ok(result);
        }

        let deadline = Instant::now() + Duration::from_secs_f64(wait_seconds.clamp(0.0, 60.0));
        let mut attempted = false;
        loop {
            if batch.next == batch.steps.len() {
                let waiting = batch
                    .state
                    .as_ref()
                    .is_some_and(|state| !state["command"].is_null());
                let result = batch_result(
                    &batch,
                    if waiting {
                        "waiting_input"
                    } else {
                        "completed"
                    },
                    true,
                );
                batch.terminal = Some(result.clone());
                self.batches.push_back(batch);
                trim_batches(&mut self.batches);
                return Ok(result);
            }
            if attempted && Instant::now() >= deadline {
                let result = batch_result(&batch, "running", true);
                self.batches.push_back(batch);
                trim_batches(&mut self.batches);
                return Ok(result);
            }
            attempted = true;

            // Cancel between steps: dismiss a pending interactive step so
            // no late answer fires, then abandon the batch (cancel = stop).
            if let PumpEvent::Cancelled =
                pump.wait_line(Duration::ZERO, mcp_id.map(mcp_key).as_deref())
            {
                self.dismiss(batch.active.as_deref());
                return Err(CallError::Cancelled);
            }
            let step_id = batch
                .active
                .clone()
                .unwrap_or_else(|| batch_step_id(&batch.id, batch.next));
            let response = if batch.active.is_some() {
                self.request(
                    json!({"op":"operation","request_id":step_id}),
                    deadline
                        .saturating_duration_since(Instant::now())
                        .as_secs_f64(),
                    pump,
                    mcp_id,
                )
            } else if let Err(error) =
                resolve_batch_step(&batch.steps[batch.next], batch.next, &batch.results)
            {
                Ok(
                    json!({"ok":false,"status":"failed","code":"invalid_batch_binding","error":error}),
                )
            } else {
                let resolved =
                    resolve_batch_step(&batch.steps[batch.next], batch.next, &batch.results)
                        .expect("step resolution just succeeded");
                let mut step = resolved
                    .as_object()
                    .cloned()
                    .ok_or_else(|| format!("batch step {} must be an object", batch.next))?;
                for key in [
                    "revision",
                    "geometry_revision",
                    "camera_revision",
                    "selection",
                    "client_id",
                ] {
                    step.remove(key);
                }
                let step_op = step.get("op").and_then(Value::as_str);
                let is_hatch_patterns = step_op == Some("hatch_patterns");
                let is_copy_to = step_op == Some("entities_copy_to");
                let step_is_read = step_op.is_some_and(crate::mcp_ops::is_batchable_read_op);
                if is_hatch_patterns {
                    Ok(hatch_patterns_catalog_response(&Value::Object(step)))
                } else {
                    if !step.contains_key("document_id") && !is_copy_to {
                        if let Some(doc_id) =
                            batch.request.get("document_id").filter(|v| !v.is_null())
                        {
                            step.insert("document_id".into(), doc_id.clone());
                        }
                    }
                    if !step_is_read {
                        step.insert("request_id".into(), Value::String(step_id.clone()));
                    }
                    // Managed mode checks each step as it runs: a binding can
                    // only be known once its source step has answered.
                    match self.guard(&mut step, pump) {
                        Ok(()) => self.request(
                            Value::Object(step),
                            deadline
                                .saturating_duration_since(Instant::now())
                                .as_secs_f64(),
                            pump,
                            mcp_id,
                        ),
                        Err(error) => Ok(json!({
                            "ok":false,"status":"failed","code":"managed_mode","error":error.message()
                        })),
                    }
                }
            };
            let response = match response {
                Ok(response) => response,
                // Cancelled abandons the batch outright: resuming would
                // re-poll a dismissed step.
                Err(CallError::Cancelled) => return Err(CallError::Cancelled),
                Err(error) => {
                    batch.active = Some(step_id);
                    self.batches.push_back(batch);
                    trim_batches(&mut self.batches);
                    return Err(error);
                }
            };

            // Keep the latest command/prompt state even while a step is running.
            if let Some(state) = response.get("state") {
                batch.state = Some(state.clone());
            }
            if matches!(response["status"].as_str(), Some("accepted" | "running")) {
                batch.active = Some(step_id);
                let mut pending = response.clone();
                if let Some(object) = pending.as_object_mut() {
                    object.remove("state");
                    object.insert("step".into(), Value::from(batch.next));
                    object.insert("op".into(), batch.steps[batch.next]["op"].clone());
                }
                batch.pending = Some(pending);
                let result = batch_result(&batch, "running", true);
                self.batches.push_back(batch);
                trim_batches(&mut self.batches);
                return Ok(result);
            }

            batch.active = None;
            batch.pending = None;
            if let Some(changes) = response["changes"].as_array() {
                batch
                    .changes
                    .extend(changes.iter().cloned().map(|mut change| {
                        if let Some(object) = change.as_object_mut() {
                            object.insert("step".into(), Value::from(batch.next));
                        }
                        change
                    }));
            }
            let mut compact = response.clone();
            if let Some(object) = compact.as_object_mut() {
                object.remove("state");
                object.remove("changes");
                if object.get("status").is_none() && object.get("ok") == Some(&Value::Bool(true)) {
                    object.insert("status".into(), Value::String("completed".into()));
                }
                object.insert("step".into(), Value::from(batch.next));
                object.insert("op".into(), batch.steps[batch.next]["op"].clone());
            }
            batch.results.push(compact);
            batch.next += 1;

            // Nothing ran: forget the batch so the same request_id can retry
            // against the state this reply just refreshed (#2488).
            if stale_before_first_step(&batch, &response) {
                return Ok(batch_result(&batch, "failed", false));
            }

            if response["ok"].as_bool() == Some(false)
                || matches!(response["status"].as_str(), Some("failed" | "cancelled"))
            {
                let result = batch_result(
                    &batch,
                    response["status"].as_str().unwrap_or("failed"),
                    false,
                );
                batch.terminal = Some(result.clone());
                self.batches.push_back(batch);
                trim_batches(&mut self.batches);
                return Ok(result);
            }
            if response["status"] == "waiting_input"
                && batch
                    .steps
                    .get(batch.next)
                    .and_then(|step| step["op"].as_str())
                    .is_none_or(|op| !matches!(op, "input" | "cancel"))
            {
                let result = batch_result(&batch, "waiting_input", true);
                batch.terminal = Some(result.clone());
                self.batches.push_back(batch);
                trim_batches(&mut self.batches);
                return Ok(result);
            }
        }
    }
}

/// `stale_state` on a batch's first step: the GUI refused before running
/// anything. On a later step, earlier steps have already run.
fn stale_before_first_step(batch: &BatchExecution, response: &Value) -> bool {
    batch.next == 1 && response["code"] == "stale_state"
}

/// A fresh `state` for each held connection, so an idle one is not left stale.
/// A connection whose active document changed keeps its state: the bridge
/// must not silently retarget its next edit.
fn refresh_client_states(clients: &mut HashMap<String, GuiClient>) {
    for client in clients.values_mut() {
        if let Ok(state) = exchange(
            &client.descriptor,
            json!({"op":"state"}),
            Duration::from_secs(5),
        ) {
            if adopt_refreshed_state(&client.state, &state) {
                client.state = state;
            }
        }
    }
}

fn adopt_refreshed_state(current: &Value, fresh: &Value) -> bool {
    fresh["ok"] == true && fresh["document_id"] == current["document_id"]
}

/// When a `batch` request supplies `steps_file` instead of inline `steps`,
/// load the JSON file from disk and hydrate `steps` before validation.
fn hydrate_batch_steps_file(request: &mut Value) -> Result<(), String> {
    let Some(obj) = request.as_object_mut() else {
        return Ok(());
    };
    let Some(path_val) = obj.get("steps_file").filter(|v| !v.is_null()) else {
        return Ok(());
    };
    if obj.get("steps").is_some_and(|v| !v.is_null()) {
        return Err("Supply either steps or steps_file for batch, not both".into());
    }
    let path = path_val
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "steps_file must be a non-empty file path string".to_string())?
        .to_string();
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("Could not read steps_file '{path}': {e}"))?;
    let parsed: Value = serde_json::from_str(&raw)
        .map_err(|e| format!("Invalid JSON in steps_file '{path}': {e}"))?;
    let steps = match parsed {
        Value::Array(arr) => arr,
        Value::Object(mut map) => map
            .remove("steps")
            .and_then(|v| match v {
                Value::Array(arr) => Some(arr),
                _ => None,
            })
            .ok_or_else(|| {
                format!("steps_file '{path}' must be a JSON array or an object with a 'steps' array")
            })?,
        _ => {
            return Err(format!(
                "steps_file '{path}' must be a JSON array or an object with a 'steps' array"
            ));
        }
    };
    obj.remove("steps_file");
    obj.insert("steps".into(), Value::Array(steps));
    Ok(())
}

fn batch_step_id(id: &str, step: usize) -> String {
    let hash = id
        .as_bytes()
        .iter()
        .fold(0xcbf29ce484222325u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
        });
    format!("batch-{hash:016x}-{step}")
}

fn batch_result(batch: &BatchExecution, status: &str, ok: bool) -> Value {
    let mut result = json!({
        "ok":ok,
        "status":status,
        "request_id":batch.id,
        "completed_steps":batch.next,
        "total_steps":batch.steps.len(),
        "next_step":(batch.next < batch.steps.len()).then_some(batch.next),
        "results":batch.results,
        "changes":batch.changes,
        "state":batch.state
    });
    if let Some(pending) = &batch.pending {
        result["active_step"] = pending.clone();
    }
    result
}

/// Project only the outgoing response; retained batch results stay lossless.
fn summarize_batch_response(mut response: Value, session_id: &str) -> Value {
    let mut attention = Vec::new();
    let mut failed_steps = 0;
    if let Some(results) = response["results"].as_array() {
        for (index, step) in results.iter().enumerate() {
            let failed = step["ok"].as_bool() == Some(false)
                || matches!(step["status"].as_str(), Some("failed" | "cancelled"));
            if failed {
                failed_steps += 1;
            }
            let awaiting_input = response["status"] == "waiting_input"
                && index + 1 == results.len()
                && step["status"] == "waiting_input";
            if failed || awaiting_input {
                // Error and interactive payloads may carry recovery guidance.
                attention.push(step.clone());
            } else if step
                .get("warnings")
                .is_some_and(|v| !v.is_null() && v != &json!([]))
            {
                attention.push(json!({
                    "step":step["step"], "op":step["op"],
                    "status":step["status"], "warnings":step["warnings"]
                }));
            }
        }
    }
    let change_count = response["changes"].as_array().map_or(0, Vec::len);
    let request_id = response["request_id"].clone();
    if let Some(object) = response.as_object_mut() {
        object.remove("results");
        object.remove("changes");
        object.insert("change_count".into(), json!(change_count));
        object.insert("failed_steps".into(), json!(failed_steps));
        object.insert("attention".into(), json!(attention));
        object.insert(
            "details".into(),
            json!({
                "tool":"ocs_read", "arguments":{
                    "ocs_session_id":session_id, "op":"batch_result",
                    "parameters":{"request_id":request_id}
                }
            }),
        );
        if let Some(state) = object.get_mut("state") {
            *state = compact_state(state);
        }
    }
    response
}

fn cached_batch_result(
    client: &str,
    clients: &HashMap<String, GuiClient>,
    session_id: &str,
    request_id: &str,
) -> Result<Value, CallError> {
    // Do not connect, poll, resume or recreate a batch on this read-only path.
    let batch = clients.get(session_id)
        .and_then(|gui| gui.batches.iter().find(|batch| batch.id == request_id && batch.client == client))
        .ok_or_else(|| CallError::Tool(
            "Batch result absent or expired in this MCP connection; do not replay a mutation to retrieve it".into()
        ))?;
    let mut result = batch
        .terminal
        .clone()
        .unwrap_or_else(|| batch_result(batch, "running", true));
    let validation = validate_execute_request(&batch.request, "batch")?;
    if !validation.warnings.is_empty() {
        result["warnings"] = json!(validation.warnings);
    }
    Ok(result)
}

fn trim_batches(batches: &mut VecDeque<BatchExecution>) {
    while batches.len() > 64 {
        batches.pop_front();
    }
}

fn client<'a>(
    clients: &'a mut HashMap<String, GuiClient>,
    session_id: &str,
) -> Result<&'a mut GuiClient, CallError> {
    if !clients.contains_key(session_id) {
        clients.insert(session_id.into(), GuiClient::connect(session_id)?);
    }
    Ok(clients.get_mut(session_id).expect("client inserted"))
}

fn required_string<'a>(arguments: &'a Value, key: &str) -> Result<&'a str, String> {
    arguments[key]
        .as_str()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("Missing {key}"))
}

fn select_session_candidate(
    explicit: Option<&str>,
    connected: &[String],
    discovered: &[String],
) -> Result<Option<String>, String> {
    if let Some(session_id) = explicit.filter(|id| !id.is_empty()) {
        return Ok(Some(session_id.to_string()));
    }
    let candidates = if connected.is_empty() {
        discovered
    } else {
        connected
    };
    match candidates {
        [] => Ok(None),
        [session_id] => Ok(Some(session_id.clone())),
        _ => Err(
            "Multiple OpenCADStudio sessions are available; provide ocs_session_id from ocs_sessions"
                .to_string(),
        ),
    }
}

fn resolve_intent_session(
    arguments: &Value,
    clients: &HashMap<String, GuiClient>,
) -> Result<String, CallError> {
    let explicit = arguments["ocs_session_id"].as_str();
    let connected: Vec<String> = clients.keys().cloned().collect();
    if explicit.is_some_and(|id| !id.is_empty()) || !connected.is_empty() {
        return select_session_candidate(explicit, &connected, &[])?
            .ok_or_else(|| CallError::Tool("No OpenCADStudio session is available".to_string()));
    }
    let discovered = sessions(true).map_err(CallError::Infra)?;
    let discovered: Vec<String> = discovered
        .iter()
        .filter_map(|session| session["session_id"].as_str().map(str::to_string))
        .collect();
    select_session_candidate(None, &[], &discovered)?
        .ok_or_else(|| CallError::Tool("No OpenCADStudio session is available".to_string()))
}

fn normalize_intent_arguments(
    name: &str,
    arguments: &Value,
    clients: &HashMap<String, GuiClient>,
) -> Result<Value, CallError> {
    let Some(descriptor) = crate::mcp_intent::find_descriptor(name) else {
        return Ok(arguments.clone());
    };
    let mut normalized = arguments.clone();
    normalized["ocs_session_id"] = json!(resolve_intent_session(arguments, clients)?);
    if descriptor.kind == crate::mcp_intent::IntentKind::Execute
        && normalized.get("request_id").is_none()
    {
        normalized["request_id"] = json!(random_id()?);
    }
    Ok(normalized)
}

fn resolve_batch_step(step: &Value, index: usize, results: &[Value]) -> Result<Value, String> {
    batch_bindings(step, index)?;
    let mut resolved = step.clone();
    if let Some(bindings) = resolved
        .as_object_mut()
        .ok_or("batch step must be an object")?
        .remove("bindings")
    {
        for (target, source) in bindings.as_object().expect("validated bindings") {
            let previous = results
                .get(source["step"].as_u64().unwrap() as usize)
                .ok_or("source step result unavailable")?;
            if previous["ok"] == false
                || (previous["status"] != "completed" && !previous["status"].is_null())
            {
                return Err("binding source step has not completed successfully".into());
            }
            let path = source["path"].as_str().unwrap();
            resolved[target] = previous
                .pointer(path)
                .ok_or_else(|| format!("binding '{target}' path '{path}' not found"))?
                .clone();
        }
    }
    crate::mcp_ops::validate_request(&resolved, true)?;
    Ok(resolved)
}

fn hatch_patterns_catalog_response(params: &Value) -> Value {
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

fn preflight_request(request: &Value) -> Value {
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

fn compact_state(state: &Value) -> Value {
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

fn response_handles(response: &Value) -> Vec<String> {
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

fn shape_execute_response(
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
    if detail != "full" {
        if let Some(state) = response.get("state").cloned() {
            if let Some(object) = response.as_object_mut() {
                object.insert("state".into(), compact_state(&state));
            }
        }
    }
    Ok(response)
}

const GUIDES: &[(&str, &str, &str)] = &[
    (
        "workflow",
        "CAD automation workflow",
        include_str!("../../../docs/automation/guides/workflow.md"),
    ),
    (
        "architecture",
        "Architectural vectorization",
        include_str!("../../../docs/automation/guides/architecture.md"),
    ),
    (
        "capture",
        "Captures and visual verification",
        include_str!("../../../docs/automation/guides/capture.md"),
    ),
    (
        "plugin-panels",
        "Plugin panel surfaces",
        include_str!("../../../docs/automation/guides/plugin-panels.md"),
    ),
    (
        "batch-bindings",
        "Dependent batch steps",
        include_str!("../../../docs/automation/batch-bindings.md"),
    ),
];

fn guide_resources() -> Vec<Value> {
    GUIDES.iter().map(|(name, title, _)| json!({
        "uri":format!("cad://guides/{name}"), "name":name, "title":title, "mimeType":"text/markdown"
    })).collect()
}

fn guide_resource(name: &str) -> Result<Value, String> {
    let (_, _, text) = GUIDES.iter().find(|(key, _, _)| *key == name)
        .ok_or_else(|| format!("Unknown guide '{name}'; use ocs_read op guide without parameters.name to list guides"))?;
    Ok(
        json!({"contents":[{"uri":format!("cad://guides/{name}"),"mimeType":"text/markdown","text":text}]}),
    )
}

fn parse_tile_subpath(trimmed: &str) -> Option<(u32, u32, u32, bool)> {
    let is_json = trimmed.ends_with(".json");
    let core = trimmed.trim_end_matches(".png").trim_end_matches(".json");
    let parts: Vec<&str> = core.split('/').collect();
    if parts.len() != 3 {
        return None;
    }
    let level = parts[0].parse::<u32>().ok()?;
    let x = parts[1].parse::<u32>().ok()?;
    let y = parts[2].parse::<u32>().ok()?;
    Some((level, x, y, is_json))
}

#[allow(clippy::too_many_arguments)]
fn serve_tile_resource(
    client_id: &str,
    uri: &str,
    session_id: &str,
    layout_opt: Option<&str>,
    level: u32,
    x: u32,
    y: u32,
    is_json: bool,
    clients: &mut HashMap<String, GuiClient>,
    resources: &mut ResourceStore,
    pump: &mut CancelPump,
    mcp_id: Option<&Value>,
) -> Result<Value, String> {
    let png_uri = ClientResources::tile_uri_for(session_id, layout_opt, level, x, y);
    if is_json {
        if let Some(tile_snap) = resources
            .of_client(client_id)
            .and_then(|resources| resources.tiles.get(&png_uri))
        {
            let meta_text = serde_json::to_string_pretty(&tile_snap.metadata)
                .unwrap_or_else(|_| tile_snap.metadata.to_string());
            return Ok(json!({
                "contents": [
                    {
                        "uri": uri,
                        "mimeType": "application/json",
                        "text": meta_text
                    }
                ]
            }));
        }
    }
    if let Some(tile_snap) = resources
        .of_client(client_id)
        .and_then(|resources| resources.tiles.get(&png_uri))
    {
        return Ok(json!({
            "contents": [
                {
                    "uri": png_uri,
                    "mimeType": "image/png",
                    "blob": tile_snap.data_base64
                }
            ]
        }));
    }

    let manifest = match layout_opt {
        Some(lay) => Some(resources.get_layout_manifest(client_id, session_id, lay).ok_or_else(|| {
            format!("No cached pyramid manifest for layout '{lay}'; capture layout '{lay}' first")
        })?),
        None => resources.pyramid_manifest(client_id, session_id),
    };
    let manifest_layout = layout_opt
        .or_else(|| {
            manifest
                .and_then(|m| m.get("layout"))
                .and_then(Value::as_str)
        })
        .map(str::to_string);
    let manifest_renderer = manifest
        .and_then(|m| m.get("renderer"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let base_bounds = match manifest {
        Some(m) => m
            .get("world_bounds")
            .and_then(Value::as_array)
            .and_then(|arr| bounds_from_array(arr, true))
            .ok_or_else(|| "Cached pyramid manifest is missing valid world_bounds".to_string())?,
        None => [-100.0, -100.0, 100.0, 100.0],
    };

    let tile_bounds = ocs_render::tiling::compute_tile_bounds(base_bounds, level, x, y)?;
    let path = private_capture_dir()?.join(format!("ocs-tile-{}.png", random_id()?));
    let _capture_guard = TempCaptureFile(path.clone());
    let mut req = json!({
        "op": "capture",
        "path": path.to_string_lossy(),
        "scope": "viewport",
        "view": "region",
        "bounds": tile_bounds,
        "max_dimension": 512,
    });
    if let Some(ref lay) = manifest_layout {
        req["layout"] = json!(lay);
        req["aspect_fit"] = json!(true);
    }
    if let Some(ref rend) = manifest_renderer {
        req["renderer"] = json!(rend);
    }

    let result = client(clients, session_id)?.request(req, 20.0, pump, mcp_id)?;
    if result["ok"].as_bool() != Some(true) || result["status"].as_str() != Some("completed") {
        return Err(result.to_string());
    }
    let bytes = read_private_capture(&path)?;
    drop(_capture_guard);
    let b64 = BASE64.encode(&bytes);
    let bytes_len = bytes.len();
    let manifest_uri = ClientResources::manifest_uri_for(session_id, layout_opt);
    let mut meta = result.get("result").cloned().unwrap_or_else(|| json!({}));
    if let Some(obj) = meta.as_object_mut() {
        obj.remove("path");
        obj.insert("uri".into(), Value::String(png_uri.clone()));
        obj.insert(
            "pyramid".into(),
            json!({
                "level": level,
                "x": x,
                "y": y,
                "tile_world_bounds": tile_bounds,
                "tile_uri": png_uri,
                "manifest_uri": manifest_uri,
            }),
        );
    }
    resources.for_client(client_id).insert_tile_for_layout(
        session_id,
        layout_opt,
        level,
        x,
        y,
        b64.clone(),
        bytes_len,
        meta.clone(),
    );
    if is_json {
        let meta_text = serde_json::to_string_pretty(&meta).unwrap_or_else(|_| meta.to_string());
        return Ok(json!({
            "contents": [
                {
                    "uri": uri,
                    "mimeType": "application/json",
                    "text": meta_text
                }
            ]
        }));
    }
    Ok(json!({
        "contents": [
            {
                "uri": png_uri,
                "mimeType": "image/png",
                "blob": b64
            }
        ]
    }))
}

fn read_resource(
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
fn call_tool(
    name: &str,
    arguments: &Value,
    clients: &mut HashMap<String, GuiClient>,
    resources: &mut ResourceStore,
    pump: &mut CancelPump,
    mcp_id: Option<&Value>,
) -> Result<Value, CallError> {
    call_tool_for("stdio", name, arguments, clients, resources, pump, mcp_id)
}

fn call_tool_for(
    client_id: &str,
    name: &str,
    arguments: &Value,
    clients: &mut HashMap<String, GuiClient>,
    resources: &mut ResourceStore,
    pump: &mut CancelPump,
    mcp_id: Option<&Value>,
) -> Result<Value, CallError> {
    match name {
        "ocs_sessions" => {
            let launch = arguments["launch_if_none"].as_bool().unwrap_or(true);
            let listed = sessions(launch).map_err(CallError::Infra)?;
            refresh_client_states(clients);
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
                    response["diff_uri"] = json!(diff_uri);
                    response["diff_hash"] = json!(diff_hash);
                    response["diff_bytes"] = json!(diff_bytes);
                }
                return Ok(response);
            }
            let session_id = resolve_intent_session(arguments, clients)?;
            let session_id = session_id.as_str();
            if op == "batch_result" {
                let request_id = required_string(&arguments["parameters"], "request_id")?;
                return cached_batch_result(client_id, clients, session_id, request_id);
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
            gui.guard(&mut request, pump)?;
            let response = gui.request(Value::Object(request), 30.0, pump, mcp_id)?;
            if matches!(op, "hello" | "capabilities") {
                Ok(with_bridge_identity(response))
            } else {
                Ok(response)
            }
        }
        "ocs_execute" => {
            let session_id = resolve_intent_session(arguments, clients)?;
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
                let mode = crate::mcp_managed::Mode::from_env();
                if mode.managed() {
                    let object = request.as_object_mut().expect("request is an object");
                    crate::mcp_managed::confine_field(&mode, object, "steps_file")
                        .map_err(|error| CallError::Tool(format!("managed mode: {error}")))?;
                }
                hydrate_batch_steps_file(&mut request).map_err(CallError::Tool)?;
            }
            let val_res = validate_execute_request(&request, &op)?;
            let is_batch = op == "batch";
            let wait = arguments["wait_seconds"].as_f64().unwrap_or(30.0);
            let detail = arguments["response_detail"].as_str().unwrap_or("compact");
            let gui = client(clients, session_id)?;
            gui.guard(request.as_object_mut().expect("request is an object"), pump)?;
            let mut response = if is_batch {
                gui.execute_batch(client_id, request, wait, pump, mcp_id)?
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
            if is_batch && detail == "summary" {
                Ok(summarize_batch_response(response, session_id))
            } else {
                shape_execute_response(response, detail, gui, pump).map_err(CallError::from)
            }
        }
        "ocs_capture" => {
            let session_id = resolve_intent_session(arguments, clients)?;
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
            let normalized = normalize_intent_arguments(name, arguments, clients)?;
            let session_id = normalized["ocs_session_id"]
                .as_str()
                .ok_or_else(|| CallError::Tool("missing normalized ocs_session_id".to_string()))?;
            let (facade, facade_arguments) =
                crate::mcp_intent::facade_arguments(descriptor, &normalized, session_id, None);
            call_tool_for(client_id, facade, &facade_arguments, clients, resources, pump, mcp_id)
        }
    }
}

#[allow(dead_code)]
fn batch_step_schema() -> Value {
    crate::mcp_ops::batch_step_schema()
}

#[cfg(test)]
fn execute_request_schema() -> Value {
    crate::mcp_ops::execute_request_schema()
}

// Local references resolve from the tool input schema root, not from request.
fn execute_input_schema() -> Value {
    let (request_schema, defs, dialect) = crate::mcp_ops::execute_request_schema_parts();
    json!({
        "type": "object",
        "properties": {
            "ocs_session_id": {"type": "string", "minLength": 1, "description": "Optional when a single OpenCADStudio session is running; value of session_id returned by ocs_sessions."},
            "request": request_schema,
            "wait_seconds": {"type": "number", "minimum": 0, "maximum": 60, "default": 30, "description": "Total time to wait for completion before returning."},
            "response_detail": {"type": "string", "enum": ["compact", "summary", "changed_entities", "full"], "default": "compact", "description": "compact returns only state needed for the next edit; summary also replaces batch step results and changes with counts, attention items and a read-only details request (non-batch operations use compact); changed_entities also returns current geometry for changed handles; full preserves the complete editor state."}
        },
        "required": ["request"],
        "additionalProperties": false,
        "$defs": defs,
        "$schema": dialect
    })
}

pub(crate) fn read_output_schema() -> Value {
    json!({
        "type":"object",
        "properties":{
            "ok":{"type":"boolean"},"status":{"type":"string"},"code":{"type":"string"},
            "error":{"anyOf":[{"type":"string"},{"type":"null"}]},"document_id":{"type":"integer"},
            "revision":{"type":"integer"},"geometry_revision":{"type":"integer"},
            "camera_revision":{"type":"integer"}
        },
        "required":["ok"],"additionalProperties":true
    })
}

pub(crate) fn execute_output_schema() -> Value {
    json!({
        "type":"object",
        "properties":{
            "ok":{"type":"boolean"},
            "status":{"type":"string","enum":["accepted","running","waiting_input","completed","cancelled","failed"]},
            "request_id":{"type":"string"},"code":{"type":"string"},"error":{"anyOf":[{"type":"string"},{"type":"null"}]},
            "result":{"type":"object"},"changes":{"anyOf":[{"type":"array"},{"type":"null"}]},"state":{"type":"object"}
        },
        "required":["ok"],"additionalProperties":true
    })
}

pub(crate) fn capture_input_schema() -> Value {
    json!({
        "type":"object",
        "properties":{
            "ocs_session_id":{"type":"string","minLength":1,"description":"Optional when a single OpenCADStudio session is running; value of session_id returned by ocs_sessions."},
            "request_id":{"type":"string","description":"Optional client request id, accepted for schema compatibility and echoed in the result metadata. Captures are not idempotency-keyed."},
            "scope":{"type":"string","enum":["viewport","window"],"default":"viewport","description":"Capture only the drawing viewport by default, or the complete application window."},
            "max_dimension":{"type":"integer","minimum":256,"maximum":4096,"default":1600,"description":"Resize the longest image edge to at most this many pixels."},
            "delivery":{"type":"string","enum":["inline","resource","both"],"default":"inline","description":"Image delivery method: 'inline' embeds base64 in tool content, 'resource' returns an MCP cad:// URI reference without inlining image bytes, 'both' returns both inline image and cad:// URI."},
            "view":{"type":"string","enum":["current","extents","selection","region"],"default":"current","description":"Frame the camera before capture: extents fits all entities, selection fits selected entities, region fits explicit world bounds."},
            "bounds":{"type":"array","items":{"type":"number"},"minItems":4,"maxItems":4,"description":"World XY bounding box [min_x, min_y, max_x, max_y] to zoom and fit in view before capturing (used with view: 'region')."},
            "focus_handles":{"type":"array","items":{"type":"string"},"description":"Hex handles of entities to zoom and fit in view before capturing."},
            "highlight_handles":{"type":"array","items":{"type":"string"},"description":"Hex handles of entities to select/highlight before capturing."},
            "annotate":{"type":"boolean","default":false,"description":"Overlay Set-of-Marks numbered tags on visible entities for visual grounding."},
            "include_spatial":{"type":"boolean","default":true,"description":"Include _spatial grounding metadata, annotations, and visible_entities in the capture result (set false to reduce response size when only inspecting the rendered image)."},
            "output_path":{"type":"string","minLength":1,"description":"Optional local file path where a copy of the rendered PNG is written directly."},
            "fit_layer":{"type":"string","minLength":1,"description":"Fit the off-screen capture camera to the bounds of entities on this layer (case-insensitive) in the target layout."},
            "visible_layers":{"type":"array","minItems":1,"items":{"type":"string","minLength":1},"description":"Transiently isolate only matching layers (exact names or wildcard globs like 'PARC_*', case-insensitive) for this off-screen capture without mutating live layer visibility or undo history."},
            "layout":{"type":"string","minLength":1,"description":"Capture a specific layout ('Model' or any paper-space layout name) headlessly off-screen without switching the active GUI tab, moving the live camera, or mutating selection. Defaults aspect_fit to true unless aspect_fit: false is explicitly passed."},
            "aspect_fit":{"type":"boolean","default":false,"description":"Render off-screen with output pixel dimensions fitted to the aspect ratio of the framed bounds/extents (longest edge = max_dimension) instead of the live GUI viewport aspect ratio. On layout captures, defaults to true unless explicitly set false."},
            "renderer":{"type":"string","enum":["auto","gpu","cpu"],"default":"auto","description":"Off-screen rendering backend: 'auto' uses headless wgpu (WYSIWYG canvas) when available and falls back to CPU SVG/resvg, 'gpu' requires headless wgpu, 'cpu' forces vector SVG/resvg rasterization."},
            "document_id":{"type":"integer","minimum":0,"description":"Optional open document id (from ocs_sessions) to capture headlessly off-screen without activating its tab."},
            "tile":{"type":"object","properties":{"level":{"type":"integer","minimum":0,"maximum":6,"description":"Pyramid zoom level (0 = full overview, 1 = 2x2 grid, 2 = 4x4 grid, etc.)."},"x":{"type":"integer","minimum":0,"description":"Tile column index (0-indexed, left-to-right)."},"y":{"type":"integer","minimum":0,"description":"Tile row index (0-indexed, top-to-bottom)."}},"required":["level","x","y"],"description":"Fetch a specific DeepZoom pyramid tile. Automatically computes tile world bounds and frames the camera."},
            "pyramid_manifest":{"type":"boolean","default":false,"description":"If true, generates and returns the complete multiscale pyramid manifest (levels, grid dimensions, tile world spans and resource URIs) in the response metadata."}
        },
        "additionalProperties":true
    })
}

/// The tool catalog is fixed for the life of the process, and building it
/// allocates a large JSON tree, so it is built once: every handshake and
/// every tools/list asked for it again.
fn tool_definitions_cached() -> &'static Value {
    static TOOLS: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    TOOLS.get_or_init(tool_definitions)
}

pub fn tool_definitions() -> Value {
    let mut tools = json!([
        {
            "name":"ocs_sessions",
            "description":"List real OpenCADStudio GUI sessions and documents. Launch the installed editor if none is running. On first use, announce the build to the user from the `bridge` object in each result (OpenCADStudio version, build_rev, tool_schema digest); announce again if a later call reports a different build.",
            "inputSchema":{"type":"object","properties":{"launch_if_none":{"type":"boolean","default":true,"description":"Launch OpenCADStudio when no live session exists."}},"additionalProperties":false},
            "outputSchema":{"type":"object","properties":{"result":{"type":"array","items":{"type":"object","properties":{"ok":{"const":true},"session_id":{"type":"string"},"document_id":{"type":"integer"},"revision":{"type":"integer"},"selection":{"type":"array","items":{"type":"string"}},"documents":{"type":"array"}},"required":["ok","session_id","document_id","revision","selection","documents"],"additionalProperties":true}}},"required":["result"],"additionalProperties":false},
            "title":"List OCS sessions","annotations":{"readOnlyHint":false,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}
        },
        {
            "name":"ocs_read",
            "description":"Use entity_schema with parameters.type for creation fields/examples; omit type to list. Use validate with parameters.request to check an execute request without running it (no live document checks). Use guide with parameters.name to read workflow, architecture, capture, plugin-panels or batch-bindings guidance (omit name to list). Discover capabilities and record schemas, or read state, complete database records, command manifests, entities, blocks (semantic block instances with attributes, definition tags and dynamic properties), properties, kernel measurements and spatial relationships, history, events or operation status from a live OCS session. Use batch_result with parameters.request_id to retrieve retained batch details without executing steps; available only in the originating MCP connection, for up to 64 retained batches per session.",
            "inputSchema":{"type":"object","properties":{"ocs_session_id":{"type":"string","minLength":1,"description":"Optional when a single OpenCADStudio session is running; value of session_id returned by ocs_sessions."},"op":{"type":"string","enum":READ_OPS,"default":"state"},"parameters":{"type":"object","description":"Operation-specific filters.","properties":{"layout":{"type":"string","minLength":1,"description":"Layout name for op: page_setup_get; layout filter ('Model' or a Paper Space layout name) for query and text_search."},"request":{"type":"object","description":"Execute request to preflight without dispatch. request_id may be omitted. Batch bindings are checked structurally; result-dependent values require execution."},"name":{"type":"string","description":"Command name, block name/glob, or record name."},"names":{"type":"array","items":{"type":"string"},"description":"Block name or wildcard glob filters (e.g. ['*'], ['DOOR*']) for op: blocks."},"extract_attributes":{"type":"boolean","default":true,"description":"Extract ATTRIB values, ATTDEF defaults, and visible definition text tags (e.g. TAG, DIMS) for op: blocks."},"extract_dynamic_properties":{"type":"boolean","default":true,"description":"Extract dynamic block parameters, visibility states, and lookup values for op: blocks."},"include_anonymous":{"type":"boolean","default":false,"description":"Include unlinked internal anonymous blocks (*U..., *D..., *T...) in op: blocks."},"include_definitions":{"type":"boolean","default":false,"description":"Include block definition metadata (local_bounds, width, height, entity_count) matching name/names globs in op: blocks."},"search":{"type":"string","description":"Case-insensitive command or record-type search."},"find":{"type":"string","description":"Text query string for text_search."},"text":{"type":"string","description":"Alias for find in text_search, or text string to measure in op: measure_text."},"match_case":{"type":"boolean","default":false,"description":"Case-sensitive text search."},"whole_word":{"type":"boolean","default":false,"description":"Match only whole words."},"ignore_accents":{"type":"boolean","description":"Ignore accents/diacritics in text (defaults to true when match_case is false)."},"scope":{"type":"string","enum":["all","active_space","blocks"],"default":"all","description":"Text search scope."},"system_spellcheck":{"type":"boolean","default":false,"description":"Use native OS spell-checker (Windows, macOS, Linux)."},"language":{"type":"string","description":"Language tag for spell-checker (e.g. 'fr-FR', 'en-US', 'de-DE', 'es-ES')."},"suggest":{"type":"boolean","default":true,"description":"Include suggested corrections for misspelled words."},"check_terms":{"type":"array","items":{"type":"string"},"description":"List of terms or suspect misspellings to flag in text_audit."},"dictionary":{"type":"array","items":{"type":"string"},"description":"Known valid words for text_audit dictionary check."},"pairs":{"type":"array","description":"Find/replace pairs for dry-run simulation in text_audit.","items":{"type":"object","properties":{"find":{"type":"string"},"replace":{"type":"string"}},"required":["find","replace"]}},"dry_run_pairs":{"type":"array","description":"Alias for pairs in text_audit.","items":{"type":"object","properties":{"find":{"type":"string"},"replace":{"type":"string"}},"required":["find","replace"]}},"document_id":{"type":"integer","minimum":0},"path":{"type":"string","description":"Optional intended output path for audit; extension determines target format."},"target_format":{"type":"string","enum":["dwg","dxf"],"description":"Intended output format for audit."},"target_version":{"type":"string","enum":["R14","2000","2004","2007","2010","2013","2018","AC1014","AC1015","AC1018","AC1021","AC1024","AC1027","AC1032"],"description":"Intended CAD output version for audit."},"collection":{"type":"string","description":"Record collection, all for records, or omit to discover collections and schema types."},"class":{"type":"string","description":"AECC dictionary family for op: list_objects — a family id (point_group, grading_criteria, grading_criteria_set, grading_group, point_style, label_style) or an exact AECC_* class name; op: get_object takes handle instead. An unknown class lists empty."},"handle":{"type":"string"},"handles":{"type":"array","items":{"type":"string"},"description":"Exact entity or record handles."},"type":{"type":"string","description":"Entity or record type filter; for record_schema, returns its complete type graph and writable field paths."},"layer":{"type":"string","description":"Layer name filter for query; * and ? are wildcards."},"xdata_app":{"type":"string","description":"Only entities carrying XDATA of this application (query)."},"detail":{"type":"string","enum":["summary","geometry","full"],"default":"geometry","description":"Entity detail returned by query."},"fields":{"type":"array","items":{"type":"string"},"description":"Return only these entity fields plus handle."},"paths":{"type":"array","items":{"type":"string"},"description":"Project RFC 6901 JSON Pointer paths relative to record.properties."},"where":{"type":"array","description":"All property filters must match.","items":{"type":"object","properties":{"path":{"type":"string"},"op":{"type":"string","enum":["eq","ne","lt","lte","gt","gte","contains","starts_with","ends_with","in","exists","not_exists"],"default":"eq"},"value":{}},"required":["path"],"additionalProperties":false}},"near":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":3,"description":"Rank planar curves by exact kernel distance to this world XY point."},"point":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":3,"description":"World point whose object snap the snap op reports."},"from":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":3,"description":"Base point for perpendicular and tangent snaps (snap op)."},"contains_point":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":3,"description":"Return closed planar curves containing this world XY point."},"bounds":{"type":"array","items":{"type":"number"},"minItems":4,"maxItems":4,"description":"Filter entities whose world XY bounds overlap [min_x,min_y,max_x,max_y]."},"intersections":{"type":"array","items":{"type":"string"},"minItems":2,"maxItems":2,"description":"Return exact kernel intersections between two planar curve handles."},"after":{"type":"integer","minimum":0,"description":"Event cursor."},"request_id":{"type":"string","description":"Operation id to query."},"offset":{"type":"integer","minimum":0},"limit":{"type":"integer","minimum":1,"maximum":10000},"station":{"type":"number","description":"Alignment station for op: civil_station_offset."},"offset_distance":{"type":"number","description":"Signed perpendicular distance from the alignment, positive right of travel, for op: civil_station_offset."},"types":{"type":"array","items":{"type":"string"},"description":"Entity type filters for op: takeoff."},"layer_prefix":{"type":"string","description":"Layer prefix filter for query (case-insensitive; optional trailing '*' ignored)."},"layers":{"type":"array","items":{"type":"string"},"description":"List of layer names or wildcard patterns for query (matches if any pattern matches)."},"output_path":{"type":"string","minLength":1,"description":"Optional file path to write grouped takeoff rows directly to disk (CSV or JSON) without returning bulky groups inline for op: takeoff."},"format":{"type":"string","enum":["csv","json"],"description":"Export format when output_path is set for op: takeoff (inferred from extension if omitted)."},"target_layers":{"type":"array","items":{"type":"string"},"description":"Target layer wildcards for op: check_clearances."},"obstacle_layers":{"type":"array","items":{"type":"string"},"description":"Obstacle layer wildcards for op: check_clearances."},"margin":{"type":"number","minimum":0,"description":"Clearance padding margin in drawing units for op: check_clearances."},"size":{"type":"array","items":{"type":"number","exclusiveMinimum":0},"minItems":2,"maxItems":2,"description":"Target box [width, height] for clear-placement search near parameters.near in op: check_clearances."},"search_radius":{"type":"number","exclusiveMinimum":0,"description":"Maximum radial search distance from parameters.near in op: check_clearances."},"step":{"type":"number","exclusiveMinimum":0,"description":"Radial ring step size for clear-placement search in op: check_clearances."},"height":{"type":"number","exclusiveMinimum":0,"default":2.5,"description":"Text height in drawing units for op: measure_text."},"style":{"type":"string","description":"Text style name in the document for op: measure_text (defaults to 'Standard')."},"width":{"type":"number","minimum":0,"description":"Optional MText wrapping column width in drawing units for op: measure_text."},"multiline":{"type":"boolean","default":false,"description":"Measure as MText instead of single-line Text for op: measure_text."},"hash_a":{"type":"string","minLength":1,"description":"First cached capture hash, prefix, cad:// snapshot URI, or 'latest' for op: compare_captures."},"hash_b":{"type":"string","minLength":1,"description":"Second cached capture hash, prefix, cad:// snapshot URI, or 'latest' for op: compare_captures."},"threshold":{"type":"integer","minimum":0,"maximum":255,"default":0,"description":"Per-channel max RGBA delta above which a pixel counts as changed in op: compare_captures."},"merge_distance":{"type":"integer","minimum":1,"maximum":128,"default":8,"description":"Pixel clustering cell size for changed_regions bounding boxes in op: compare_captures."},"max_regions":{"type":"integer","minimum":1,"maximum":256,"default":32,"description":"Maximum number of changed region bounding boxes returned by op: compare_captures."},"include_diff_image":{"type":"boolean","default":false,"description":"When true, renders a highlighted diff overlay PNG (changed pixels in magenta over dimmed baseline) and caches it as a cad:// snapshot resource returned in diff_uri for op: compare_captures."},"handle":{"type":"string"},"handles":{"type":"array","items":{"type":"string"},"description":"Exact entity or record handles."}},"additionalProperties":false}},"additionalProperties":false},
            "outputSchema":read_output_schema(),
            "title":"Read OCS state","annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}
        },
        {
            "name":"ocs_execute",
            "description":"Execute semantic OCS actions, batch drafting, and mutations. Supports batch creation (entities_create), reference image underlays (embed_image), block definitions (block_define), and block reference insertions (INSERT). Read the architecture guide before floorplan vectorization.",
            "inputSchema":execute_input_schema(),
            "outputSchema":execute_output_schema(),
            "title":"Execute OCS action","annotations":{"readOnlyHint":false,"destructiveHint":true,"idempotentHint":true,"openWorldHint":false}
        },
        {
            "name":"ocs_capture",
            "description":"Capture the actual current OCS drawing viewport or window as a bounded PNG with optional camera framing, entity highlighting, spatial coordinates and Set-of-Marks annotations. Works quietly in background and overlapped window states without stealing focus. Read the capture guide for annotations, resource delivery and tiling.",
            "inputSchema":capture_input_schema(),
            "title":"Capture OCS window","annotations":{"readOnlyHint":true,"destructiveHint":false,"idempotentHint":true,"openWorldHint":false}
        }
    ]);
    tools
        .as_array_mut()
        .expect("tool definitions array")
        .extend(crate::mcp_intent::tool_definitions());
    tools
}

/// The capture used to compute a visual diff against the previous frame.
/// That comparison was never trustworthy — its baseline reset whenever the
/// camera moved and the on-screen command line counted as changed pixels —
/// so it was removed rather than repaired, and a request that still asks for
/// it is refused by name instead of quietly returning a plain capture.
fn refuse_retired_capture_parameters(arguments: &Value) -> Result<(), String> {
    const RETIRED: [&str; 3] = ["diff", "diff_mode", "reset_diff_baseline"];
    match RETIRED.iter().find(|key| arguments.get(**key).is_some()) {
        Some(key) => Err(format!(
            "ocs_capture no longer computes a visual diff; remove '{key}' (retired: {}) and compare two captures yourself",
            RETIRED.join(", ")
        )),
        None => Ok(()),
    }
}

fn capture_layout_matches(entry: &Value, requested_layout: Option<&str>) -> bool {
    match requested_layout {
        None => true,
        Some(req_lay) => entry
            .get("layout")
            .and_then(Value::as_str)
            .is_some_and(|lay| lay.eq_ignore_ascii_case(req_lay)),
    }
}

fn manifest_layout_differs(manifest: Option<&Value>, effective_layout: Option<&str>) -> bool {
    match (effective_layout, manifest) {
        (Some(eff_lay), Some(manifest)) => manifest
            .get("layout")
            .and_then(Value::as_str)
            .is_none_or(|lay| !lay.eq_ignore_ascii_case(eff_lay)),
        (None, Some(manifest)) => manifest.get("layout").is_some(),
        _ => false,
    }
}

fn bounds_from_array(arr: &[Value], exact_len: bool) -> Option<[f64; 4]> {
    let valid_len = if exact_len {
        arr.len() == 4
    } else {
        arr.len() >= 4
    };
    if !valid_len {
        return None;
    }
    Some([
        arr[0].as_f64()?,
        arr[1].as_f64()?,
        arr[2].as_f64()?,
        arr[3].as_f64()?,
    ])
}

fn spatial_world_bounds(meta: &Value) -> Option<[f64; 4]> {
    let wb = meta.get("_spatial")?.get("world_bounds")?;
    let min = wb.get("min")?.as_array()?;
    let max = wb.get("max")?.as_array()?;
    if min.len() < 2 || max.len() < 2 {
        return None;
    }
    Some([
        min[0].as_f64()?,
        min[1].as_f64()?,
        max[0].as_f64()?,
        max[1].as_f64()?,
    ])
}

fn resolve_tile_base_bounds(
    client_id: &str,
    arguments: &Value,
    resources: &ResourceStore,
    session_id: &str,
    requested_layout: Option<&str>,
) -> Result<[f64; 4], String> {
    const DEFAULT_BOUNDS: [f64; 4] = [-100.0, -100.0, 100.0, 100.0];
    if let Some(bounds_arr) = arguments.get("bounds").and_then(Value::as_array) {
        return bounds_from_array(bounds_arr, false)
            .filter(|b| b.iter().all(|v| v.is_finite()))
            .ok_or_else(|| {
                "bounds must be a 4-element finite numeric array [min_x, min_y, max_x, max_y]"
                    .to_string()
            });
    }
    if let Some(req_lay) = requested_layout {
        if let Some(bounds) = resources
            .get_layout_manifest(client_id, session_id, req_lay)
            .and_then(|m| m.get("world_bounds").and_then(Value::as_array))
            .and_then(|arr| bounds_from_array(arr, true))
        {
            return Ok(bounds);
        }
        if let Some(bounds) = resources
            .pyramid_manifest(client_id, session_id)
            .filter(|m| capture_layout_matches(m, Some(req_lay)))
            .and_then(|m| m.get("world_bounds").and_then(Value::as_array))
            .and_then(|arr| bounds_from_array(arr, true))
        {
            return Ok(bounds);
        }
        if let Some(bounds) = resources
            .latest_snapshot(client_id, session_id)
            .filter(|snap| capture_layout_matches(&snap.metadata, Some(req_lay)))
            .and_then(|snap| spatial_world_bounds(&snap.metadata))
        {
            return Ok(bounds);
        }
        if let Some(bounds) = resources
            .latest_snapshot_where(client_id, |snap| {
                snap.session_id == session_id
                    && capture_layout_matches(&snap.metadata, Some(req_lay))
            })
            .and_then(|snap| spatial_world_bounds(&snap.metadata))
        {
            return Ok(bounds);
        }
        return Err(format!(
            "No cached bounds or pyramid manifest for layout '{req_lay}'; capture layout '{req_lay}' first or supply explicit 'bounds'"
        ));
    }
    if let Some(manifest) = resources
        .pyramid_manifest(client_id, session_id)
        .filter(|m| capture_layout_matches(m, None))
    {
        if let Some(bounds) = manifest
            .get("world_bounds")
            .and_then(Value::as_array)
            .and_then(|arr| bounds_from_array(arr, true))
        {
            return Ok(bounds);
        }
    }
    if let Some(snap) = resources
        .latest_snapshot(client_id, session_id)
        .filter(|snap| capture_layout_matches(&snap.metadata, None))
    {
        if let Some(bounds) = spatial_world_bounds(&snap.metadata) {
            return Ok(bounds);
        }
    }
    Ok(DEFAULT_BOUNDS)
}

fn tool_result(value: Value) -> Value {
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
    let mut result = json!({
        "content":[{"type":"text","text":value.to_string()}],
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

fn error_result(message: impl ToString) -> Value {
    let message = message.to_string();
    json!({
        "content":[{"type":"text","text":message}],
        "isError":true
    })
}

fn response(id: Value, result: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":result})
}

/// Spec-pure implementation block: exactly name/title/version, so strict
/// clients (deny_unknown_fields, strict Zod schemas) never reject the
/// handshake. Build extras live canonically in [`bridge_identity`],
/// surfaced via `capabilities.experimental` and the in-band `bridge` stamp.
fn server_info() -> Value {
    json!({
        "name":"OpenCADStudio",
        "title":"Open CAD Studio",
        "version":ocs_base::APP_VERSION,
    })
}

/// Build identity agents CAN see. MCP `serverInfo` never reaches tool
/// callers, so the same fields ride on handshake payloads (`ocs_sessions`
/// states, `hello`/`capabilities` responses) under the `bridge` key.
fn bridge_identity() -> Value {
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
fn with_bridge_identity(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.entry("bridge").or_insert_with(bridge_identity);
    }
    value
}

/// Sha256 hex digest of the canonical [`tool_definitions`] JSON.
///
/// Published via `capabilities.experimental` and the in-band [`bridge_identity`]
/// stamp so MCP clients can detect a stale bridge (running an older binary
/// than the one on disk) without guessing.
fn tool_schema_digest() -> String {
    static DIGEST: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    DIGEST
        .get_or_init(|| {
            let canonical = serde_json::to_string(tool_definitions_cached()).unwrap_or_default();
            let mut hasher = Sha256::new();
            hasher.update(canonical.as_bytes());
            ocs_io::io::recovery::hex_digest(hasher.finalize())
        })
        .clone()
}

fn modern_request(params: &Value) -> bool {
    params["_meta"]["io.modelcontextprotocol/protocolVersion"].as_str()
        == Some(MODERN_PROTOCOL_VERSION)
}

fn supports_tasks(params: &Value) -> bool {
    params["_meta"]["io.modelcontextprotocol/clientCapabilities"]["extensions"]
        ["io.modelcontextprotocol/tasks"]
        .is_object()
}

fn task_arguments(name: &str, arguments: &Value, response: &Value) -> Value {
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

fn task_value(task: &McpTask, status: &str) -> Value {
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

fn poll_task(
    client_id: &str,
    task: &mut McpTask,
    clients: &mut HashMap<String, GuiClient>,
    resources: &mut ResourceStore,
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
    let mut arguments = task.arguments.clone();
    arguments["wait_seconds"] = Value::from(0);
    // Task re-issues are server-driven with no client wait: no MCP id to
    // match cancels against, and a cancel here only means "stop polling".
    match call_tool_for(client_id, &task.name, &arguments, clients, resources, pump, None) {
        Ok(value) if matches!(value["status"].as_str(), Some("accepted" | "running")) => {
            task_value(task, "working")
        }
        Ok(value) => {
            task.result = Some(tool_result(value));
            task_value(task, "completed")
        }
        // Don't cache a cancel as failure: the client moved on, and the
        // next poll simply re-issues.
        Err(CallError::Cancelled) => task_value(task, "working"),
        Err(error) => {
            // Public code: the legacy -32000 range is grandfathered, and
            // new emissions stay out of it.
            task.error = Some(json!({"code":-32603,"message":error.message()}));
            task_value(task, "failed")
        }
    }
}

fn protocol_result(mut result: Value, modern: bool, ttl_ms: Option<u64>) -> Value {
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

fn rpc_error(id: Value, code: i64, message: impl ToString) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message.to_string()}})
}

fn unsupported_protocol(id: Value, requested: &str) -> Value {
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
fn handle_message(
    message: Value,
    clients: &mut HashMap<String, GuiClient>,
    tasks: &mut TaskStore,
    resources: &mut ResourceStore,
    pump: &mut CancelPump,
) -> Option<Value> {
    handle_message_for("stdio", message, clients, tasks, resources, pump)
}

/// Answers that need no session state: the handshake, the catalog and ping.
/// `None` leaves the message to the main loop. The wait loop serves these while
/// a GUI request holds the main loop, so a second client is not blocked behind
/// a command waiting for a person.
fn answer_without_state(message: &Value) -> Option<Option<Value>> {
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
        _ => return None,
    };
    Some(Some(reply))
}

fn handle_message_for(
    client_id: &str,
    message: Value,
    clients: &mut HashMap<String, GuiClient>,
    tasks: &mut TaskStore,
    resources: &mut ResourceStore,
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
            let called = match normalize_intent_arguments(name, &arguments, clients) {
                Ok(normalized) => {
                    arguments = normalized;
                    call_tool_for(client_id, name, &arguments, clients, resources, pump, Some(&id))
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
                Ok(value) => tool_result(value),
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
                protocol_result(poll_task(client_id, task, clients, resources, pump), true, None),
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

/// Synchronize agent tool schemas and instructions to ~/.gemini/antigravity/mcp/opencadstudio/.
/// Returns true if the target directory was found or created and schemas were written.
pub fn sync_agent_tool_schemas() -> bool {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .unwrap_or_default();
    if home.is_empty() {
        return false;
    }
    let mcp_root = std::path::PathBuf::from(home)
        .join(".gemini")
        .join("antigravity")
        .join("mcp");
    if !mcp_root.exists() {
        return false;
    }
    let base_dir = mcp_root.join("opencadstudio");
    if std::fs::create_dir_all(&base_dir).is_err() {
        return false;
    }

    let tools = tool_definitions();
    let Some(tool_arr) = tools.as_array() else {
        return false;
    };
    for tool in tool_arr {
        let Some(name) = tool["name"].as_str() else {
            continue;
        };
        let schema = json!({
            "name": name,
            "description": tool["description"],
            "parameters": tool["inputSchema"]
        });
        let file_path = base_dir.join(format!("{name}.json"));
        if let Ok(pretty) = serde_json::to_string_pretty(&schema) {
            let _ = std::fs::write(&file_path, pretty);
        }
    }
    let instructions_path = base_dir.join("instructions.md");
    let _ = std::fs::write(instructions_path, INSTRUCTIONS);
    true
}

/// A cancel arriving while nothing waits targets an op that is pending
/// server-side between polls: find its GUI request via the inflight map and
/// dismiss it now, so the next poll answers `cancelled`. Unknown ids are
/// ignored (spec: fire-and-forget, races expected).
fn idle_cancel(clients: &mut HashMap<String, GuiClient>, params: &Value) {
    let Some(key) = params.get("requestId").map(|id| id.to_string()) else {
        return;
    };
    for gui in clients.values_mut() {
        if let Some(gui_id) = gui.inflight.remove(&key) {
            gui.dismiss(Some(&gui_id));
        }
    }
}

/// Agent schema sync is a local convenience, not protocol: operators
/// disable it with `OCS_SKIP_SCHEMA_SYNC` set to any value.
fn schema_sync_enabled() -> bool {
    std::env::var_os("OCS_SKIP_SCHEMA_SYNC").is_none()
}

/// Run the MCP stdio loop until the client closes stdin.
///
/// A reader thread feeds lines through a channel so wait loops can observe
/// `notifications/cancelled` mid-wait (see [`CancelPump`]). The reader never
/// writes: this loop is the only stdout writer.
pub fn run() {
    let (tx, rx) = std::sync::mpsc::channel::<Result<Inbound, String>>();
    let stdin = io::stdin();
    thread::spawn(move || {
        for line in
            ocs_io::io::line_read::lines_capped(stdin.lock(), ocs_io::io::line_read::MAX_LINE_BYTES)
        {
            let inbound = line
                .map(|line| Inbound { line, reply: None, client: "stdio".to_string() })
                .map_err(|error| error.to_string());
            if tx.send(inbound).is_err() {
                break;
            }
        }
    });
    serve_messages(rx, true);
}

/// The one JSON-RPC loop behind every transport: answer each message in
/// arrival order until every sender is gone. `stdio` also exits when the
/// binary was rebuilt, so the client respawns a fresh bridge; an HTTP server
/// has nobody to respawn it, so it keeps serving.
pub(crate) fn serve_messages(rx: Receiver<Result<Inbound, String>>, stdio: bool) {
    if schema_sync_enabled() && sync_agent_tool_schemas() {
        eprintln!("MCP agent schemas synchronized");
    }
    let exe_stamp = if stdio { exe_fingerprint() } else { None };
    let mut clients = HashMap::new();
    let mut tasks = TaskStore::default();
    let mut resources = ResourceStore::default();
    let mut pump = CancelPump {
        rx,
        backlog: VecDeque::new(),
    };
    loop {
        let Some(inbound) = pump.next() else {
            break;
        };
        // Serve the in-flight request with the old schema first (it was made
        // against it), then exit so the client respawns a fresh bridge. This
        // ordering means a rebuild never fails a call that is already running.
        let superseded = stdio && exe_superseded(&exe_stamp);
        let line = inbound.line;
        let response = if line.trim().is_empty() {
            None
        } else {
            match serde_json::from_str::<Value>(&line) {
                Ok(message) => {
                    if message.get("id").is_none()
                        && message.get("method").and_then(Value::as_str)
                            == Some("notifications/cancelled")
                    {
                        idle_cancel(&mut clients, &message["params"]);
                        None
                    } else {
                        handle_message_for(&inbound.client, message, &mut clients, &mut tasks, &mut resources, &mut pump)
                    }
                }
                Err(error) => Some(rpc_error(Value::Null, -32700, error)),
            }
        };
        if let Some(reply) = inbound.reply {
            // The HTTP connection may have gone; its answer is then moot.
            let _ = reply.send(response);
        } else if let Some(response) = response {
            // One String + one write_all: write_fmt on a Value Display would
            // stream every JSON token as its own write.
            if write_stdout_line(&response).is_err() {
                break;
            }
        }
        if superseded {
            eprintln!("MCP bridge superseded by rebuild; exiting for respawn");
            break;
        }
    }
}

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
        };
        let mut clients = HashMap::new();
        clients.insert("session-1".into(), client("session-1"));

        let normalized =
            normalize_intent_arguments("ocs_run", &json!({"command":"LINE"}), &clients).unwrap();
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
        let mut poll = normalize_intent_arguments("ocs_run", &retained, &clients).unwrap();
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
        let result = tool_result(sample);
        assert_eq!(result["isError"], false);
        assert_eq!(result["structuredContent"]["ok"], true);
        assert_eq!(result["structuredContent"]["revision"], 2);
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
            &mut detached_pump(),
        );
        assert_eq!(failed["status"], "failed");
        assert_eq!(failed["error"]["code"], -32603);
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
        let res_res = tool_result(res_value);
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
        let both_res = tool_result(both_value);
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
            let result = tool_result(json!({
                "$image":"capture-png",
                "metadata":metadata
            }));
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
        let structured = tool_result(tile_tool_output);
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
        let result = tool_result(json!({
            "ok":false,
            "status":"failed",
            "code":"stale_state",
            "error":"Refresh state before editing"
        }));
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
            .execute_batch("stdio", request.clone(), 0.0, &mut detached_pump(), None)
            .unwrap();
        assert_eq!(failed["status"], "failed");
        assert_eq!(failed["results"][1]["code"], "invalid_batch_binding");
        assert_eq!(
            client
                .execute_batch("stdio", request, 0.0, &mut detached_pump(), None)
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
        assert!(tool_result(early)["structuredContent"]["state"].is_object());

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
                .execute_batch("stdio", request, 0.0, &mut detached_pump(), None)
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
                op.op_id.replace('.', "_").replace('@', "_")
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
        let mut pump = CancelPump { rx, backlog: VecDeque::new() };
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
