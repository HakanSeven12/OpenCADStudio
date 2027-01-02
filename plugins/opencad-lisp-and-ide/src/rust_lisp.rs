//! Pure Rust OpenCAD LISP engine integration for OpenCAD Studio.
//! Bypasses Python completely, executing OpenCAD LISP via `lisp-core` and `lisp-cad`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use ocs_plugin_api::host::codec::entities::{
    Arc as CadArc, Circle, Dimension as CadDimension, Insert, Line, LwPolyline, LwVertex, MText, Point, Solid, Text as CadText,
};
use ocs_plugin_api::host::codec::types::{Vector2, Vector3};
use ocs_plugin_api::host::Document as CadDocument;
use ocs_plugin_api::host::codec::types::Transparency;
use ocs_plugin_api::host::{
    EntityType, ExtendedDataRecord, Handle, HostApi, HostSettingValue, LayerConfig,
    XDataValue, XRecordEntry, XRecordValue,
};

use lisp_cad::bridge::{CadBridge, DxfValue};
use lisp_cad::create_cad_env;
use lisp_core::{eval_str, Env, LispError, Value};

use crate::context::{active_interactive, set_active_interactive, with_host, WorkerMsg};
use crate::interactive::{InteractionMode, LispInteractiveBridge, RubberBandSpec};
use crate::write_batch::{BatchLookup, HostWriteBatch};

static REGISTERED_LISP_COMMANDS: OnceLock<Mutex<HashMap<u64, HashMap<String, String>>>> = OnceLock::new();
static TAB_BRIDGES: OnceLock<Mutex<HashMap<u64, Arc<Mutex<OpenCadRustBridge>>>>> = OnceLock::new();
static LISP_TASK_TX: OnceLock<std::sync::mpsc::Sender<LispTask>> = OnceLock::new();
static LISP_OUTPUT_BUFFER: Mutex<String> = Mutex::new(String::new());

/// Flush any buffered OpenCAD LISP output to the active host session.
///
/// While an interactive command is active, routes output through
/// `try_push_interactive_output` so prompts and status messages appear immediately;
/// if the interactive channel is unavailable, the text stays buffered until the command ends.
pub fn flush_lisp_output() {
    let text = {
        let mut buf = LISP_OUTPUT_BUFFER.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *buf)
    };
    if text.is_empty() {
        return;
    }
    if active_interactive().is_some() {
        if !try_push_interactive_output(&text) {
            let mut buf = LISP_OUTPUT_BUFFER.lock().unwrap_or_else(|e| e.into_inner());
            if buf.is_empty() {
                *buf = text;
            } else {
                buf.insert_str(0, &text);
            }
        }
        return;
    }
    for line in text.split('\n') {
        let msg = line.trim_end_matches('\r');
        if !msg.is_empty() {
            let _ = with_host(|h| {
                h.push_output(msg);
            });
        }
    }
}

/// Text interactive commands left behind when they ended, by ticket. Each is printed by
/// the `LSPFLUSH <ticket>` dispatch its command ends with, which runs with the real host.
static PENDING_COMMAND_OUTPUT: Mutex<Vec<(u64, String)>> = Mutex::new(Vec::new());
static NEXT_OUTPUT_TICKET: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Internal command an ending interactive command dispatches so its remaining text is printed.
pub const FLUSH_OUTPUT_COMMAND: &str = "LSPFLUSH";

/// Keep `text` for the flush dispatch and return the command line that prints it.
fn park_command_output(text: String) -> String {
    let ticket = NEXT_OUTPUT_TICKET.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut pending = PENDING_COMMAND_OUTPUT
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    // A command that ends by committing entities never dispatches; drop what it left.
    if pending.len() >= 16 {
        pending.remove(0);
    }
    pending.push((ticket, text));
    format!("{FLUSH_OUTPUT_COMMAND} {ticket}")
}

/// Print the text a finished interactive command parked under `ticket`.
pub fn flush_pending_command_output(host: &mut dyn HostApi, ticket: &str) {
    let Ok(ticket) = ticket.trim().parse::<u64>() else { return };
    let text = {
        let mut pending = PENDING_COMMAND_OUTPUT
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        match pending.iter().position(|(t, _)| *t == ticket) {
            Some(i) => pending.remove(i).1,
            None => return,
        }
    };
    for line in text.lines() {
        if !line.is_empty() {
            host.push_output(line);
        }
    }
}

static PANEL_VALUES: OnceLock<Mutex<HashMap<(String, String), ocs_plugin_api::dialog::DialogValue>>> = OnceLock::new();

fn get_panel_values() -> &'static Mutex<HashMap<(String, String), ocs_plugin_api::dialog::DialogValue>> {
    PANEL_VALUES.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn handle_panel_action(
    panel_id: &str,
    control_id: &str,
    action: &str,
    value: Option<&ocs_plugin_api::dialog::DialogValue>,
) {
    if let Some(val) = value {
        let key = (panel_id.to_lowercase(), control_id.to_lowercase());
        get_panel_values().lock().unwrap_or_else(|e| e.into_inner()).insert(key, val.clone());
    }
    if action == "click" {
        let candidates = [
            control_id.to_uppercase(),
            format!("{}_{}", panel_id, control_id).to_uppercase(),
        ];
        for cmd in &candidates {
            if has_lisp_command(cmd) {
                let _ = with_host(|h| h.execute_command(cmd));
                break;
            }
        }
    }
}

fn seed_panel_defaults(panel_id: &str, controls: &[ocs_plugin_api::dialog::DialogControl]) {
    use ocs_plugin_api::dialog::{DialogControl, DialogValue};
    let mut map = get_panel_values().lock().unwrap_or_else(|e| e.into_inner());
    let pid = panel_id.to_lowercase();
    for ctrl in controls {
        match ctrl {
            DialogControl::Label { id, text, .. } => {
                map.insert((pid.clone(), id.to_lowercase()), DialogValue::Text(text.clone()));
            }
            DialogControl::Checkbox { id, default, .. } => {
                map.insert((pid.clone(), id.to_lowercase()), DialogValue::Bool(*default));
            }
            DialogControl::Choice { id, options, default_index, .. }
            | DialogControl::RadioGroup { id, options, default_index, .. } => {
                let text = options.get(*default_index).cloned().unwrap_or_default();
                map.insert((pid.clone(), id.to_lowercase()), DialogValue::Choice { index: *default_index, text });
            }
            DialogControl::ListBox {
                id,
                options,
                default_selected,
                multi_select,
                ..
            } => {
                if *multi_select {
                    let texts = default_selected
                        .iter()
                        .filter_map(|&i| options.get(i).cloned())
                        .collect();
                    map.insert(
                        (pid.clone(), id.to_lowercase()),
                        DialogValue::MultiChoice {
                            indices: default_selected.clone(),
                            texts,
                        },
                    );
                } else {
                    let idx = default_selected.first().copied().unwrap_or(0);
                    let text = options.get(idx).cloned().unwrap_or_default();
                    map.insert(
                        (pid.clone(), id.to_lowercase()),
                        DialogValue::Choice { index: idx, text },
                    );
                }
            }
            DialogControl::Text { id, default, .. }
            | DialogControl::Password { id, default, .. }
            | DialogControl::Date { id, default, .. } => {
                map.insert((pid.clone(), id.to_lowercase()), DialogValue::Text(default.clone()));
            }
            DialogControl::Number { id, default, .. }
            | DialogControl::Slider { id, default, .. } => {
                map.insert((pid.clone(), id.to_lowercase()), DialogValue::Number(*default));
            }
            DialogControl::Color { id, default, .. } => {
                map.insert((pid.clone(), id.to_lowercase()), DialogValue::Color(*default));
            }
            DialogControl::FilePicker { id, default_path, .. }
            | DialogControl::FolderPicker { id, default_path, .. } => {
                map.insert(
                    (pid.clone(), id.to_lowercase()),
                    DialogValue::FilePath(default_path.clone()),
                );
            }
            DialogControl::Row { controls: sub, .. }
            | DialogControl::Column { controls: sub, .. }
            | DialogControl::Fields { controls: sub, .. } => {
                drop(map);
                seed_panel_defaults(panel_id, sub);
                map = get_panel_values().lock().unwrap_or_else(|e| e.into_inner());
            }
            _ => {}
        }
    }
}

static LAST_LISP_ERROR: OnceLock<Mutex<Option<String>>> = OnceLock::new();
static LAST_LISP_CMDLINE_ERROR: OnceLock<Mutex<Option<String>>> = OnceLock::new();

pub fn get_last_lisp_error() -> Option<String> {
    LAST_LISP_ERROR
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap()
        .clone()
}

pub fn get_last_lisp_cmdline_error() -> Option<String> {
    LAST_LISP_CMDLINE_ERROR
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap()
        .clone()
}

fn format_and_store_eval_error(err: &LispError) -> String {
    let (cmdline, full) = if let Some(diag) = lisp_core::get_last_error_diagnostic() {
        (diag.format_cmdline(), diag.format_full())
    } else {
        let s = err.to_string();
        (s.clone(), s)
    };
    *LAST_LISP_CMDLINE_ERROR
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap() = Some(cmdline);
    *LAST_LISP_ERROR
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap() = Some(full.clone());
    full
}

pub fn format_cmdline_with_prefix(prefix: &str, cmdline_err: &str) -> String {
    if prefix.is_empty() {
        cmdline_err.to_string()
    } else if cmdline_err.starts_with("in ") {
        format!("{prefix} {cmdline_err}")
    } else {
        format!("{prefix}: {cmdline_err}")
    }
}

/// Pushes only the concise function error to the OCS command line, and broadcasts
/// the full multi-line diagnostic report (including the DEFUN definition and call stack)
/// to the OCIDE console if OCIDE is open.
pub fn push_cad_error_and_notify_ide(host: &mut dyn HostApi, prefix: &str, full_err: &str) {
    if crate::ide::server::has_active_clients() {
        crate::ide::server::ide_log(&format!("\n[{prefix}] {full_err}\n"), true);
    }
    let cmdline = get_last_lisp_cmdline_error()
        .unwrap_or_else(|| full_err.lines().next().unwrap_or(full_err).to_string());
    let msg = format_cmdline_with_prefix(prefix, &cmdline);
    host.push_error(&msg);
}

pub fn push_formatted_error(host: &mut dyn HostApi, prefix: &str, err_text: &str) {
    let mut lines = err_text.lines();
    if let Some(first) = lines.next() {
        if prefix.is_empty() {
            host.push_error(first);
        } else {
            host.push_error(&format!("{prefix}: {first}"));
        }
        for detail in lines {
            host.push_output(&format!("  {detail}"));
        }
    }
}

fn get_registered_commands() -> &'static Mutex<HashMap<u64, HashMap<String, String>>> {
    REGISTERED_LISP_COMMANDS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn tab_bridges_map() -> &'static Mutex<HashMap<u64, Arc<Mutex<OpenCadRustBridge>>>> {
    TAB_BRIDGES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn bridge_for_tab(tab_id: u64) -> Arc<Mutex<OpenCadRustBridge>> {
    let mut map = tab_bridges_map().lock().unwrap_or_else(|e| e.into_inner());
    map.entry(tab_id)
        .or_insert_with(|| Arc::new(Mutex::new(OpenCadRustBridge::new())))
        .clone()
}

fn remove_tab_bridge(tab_id: u64) {
    let removed = tab_bridges_map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&tab_id);
    if let Some(br) = removed {
        let scope = Arc::as_ptr(&br) as *const _ as *const () as usize as u64;
        lisp_cad::activex::drop_scope(scope);
    }
    lisp_cad::activex::drop_scope(tab_id);
}

fn get_global_bridge() -> Arc<Mutex<OpenCadRustBridge>> {
    bridge_for_tab(crate::context::get_active_tab_id())
}

enum LispTask {
    Eval {
        code: String,
        resp: std::sync::mpsc::Sender<Result<Option<String>, String>>,
        worker_tx: std::sync::mpsc::Sender<WorkerMsg>,
    },
    EvalTracked {
        code: String,
        unspanned: bool,
        resp: std::sync::mpsc::Sender<Result<Option<String>, String>>,
        worker_tx: std::sync::mpsc::Sender<WorkerMsg>,
        finished_emitted: Arc<std::sync::atomic::AtomicBool>,
    },
    Load {
        path: PathBuf,
        /// What the file holds, when it was read already.
        code: Option<String>,
        resp: std::sync::mpsc::Sender<Result<(), String>>,
        worker_tx: std::sync::mpsc::Sender<WorkerMsg>,
    },
    ExecuteCommand {
        lisp_call: String,
        worker_tx: std::sync::mpsc::Sender<WorkerMsg>,
        done: std::sync::mpsc::Sender<()>,
    },
    CloseTab {
        tab_id: u64,
    },
    /// A reactor event from a host notification; `args` become the callback's list.
    FireReactors {
        event: &'static str,
        args: Vec<String>,
    },
    /// Appended, changed and erased objects from a host notification, for object
    /// and database reactors; `all` when the host cannot say which objects changed.
    FireObjectReactors {
        added: Vec<u64>,
        modified: Vec<u64>,
        deleted: Vec<u64>,
        all: bool,
    },
    /// A task a notification started, with the way to the drawing it names.
    From {
        sender: Arc<dyn ocs_plugin_api::host::PluginRequestSender>,
        task: Box<LispTask>,
    },
    WithTab {
        tab_id: u64,
        task: Box<LispTask>,
    },
}

static DEBUG_PAUSED_DURING_TASK: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static DEBUG_TASK_RUNNING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static DEBUG_PAUSE_DEPTH: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

pub struct DebugPauseGuard;
impl DebugPauseGuard {
    pub fn enter() -> Self {
        flush_global_host_writes();
        DEBUG_PAUSE_DEPTH.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Self
    }
}
impl Drop for DebugPauseGuard {
    fn drop(&mut self) {
        DEBUG_PAUSE_DEPTH.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

pub fn is_currently_paused_in_debugger() -> bool {
    DEBUG_PAUSE_DEPTH.load(std::sync::atomic::Ordering::SeqCst) > 0
}

pub fn was_paused_during_task() -> bool {
    DEBUG_PAUSED_DURING_TASK.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn is_debug_task_running() -> bool {
    DEBUG_TASK_RUNNING.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn set_debug_task_running(running: bool) {
    DEBUG_TASK_RUNNING.store(running, std::sync::atomic::Ordering::SeqCst);
}

pub fn is_debug_session_active() -> bool {
    is_currently_paused_in_debugger()
        || DEBUG_PAUSED_DURING_TASK.load(std::sync::atomic::Ordering::SeqCst)
        || DEBUG_TASK_RUNNING.load(std::sync::atomic::Ordering::SeqCst)
}

/// Send a lightweight read-only heartbeat request to the CAD host so any
/// in-flight synchronous V4 RPC (`Dispatch` or `InteractiveEvent`) refreshes
/// its call deadline while the user is inspecting state in the OCIDE debugger.
pub fn send_host_keepalive() {
    if let Some(sender) = crate::context::get_global_sender() {
        let _ = sender.request(ocs_plugin_api::ipc::protocol::PluginRequest::GetTabId);
    } else if active_interactive().is_none() && crate::context::get_worker_tx().is_some() {
        let _ = with_host(|h| {
            if let Some(sender) = h.plugin_request_sender() {
                let arc_sender: std::sync::Arc<dyn ocs_plugin_api::host::PluginRequestSender> =
                    std::sync::Arc::from(sender);
                crate::context::set_global_sender(Some(arc_sender.clone()));
                let _ = arc_sender.request(ocs_plugin_api::ipc::protocol::PluginRequest::GetTabId);
            }
        });
    }
}

/// How often a long evaluation tells the host it is still alive. The host's blocking call waits 30 s
/// and renews that deadline on every plugin request, so a few seconds is plenty.
const KEEPALIVE_INTERVAL: Duration = Duration::from_secs(2);

/// Lets a keepalive through at most once per interval. One per waiting loop or scan: the clock
/// starts when it is made, so a quick evaluation never sends anything.
struct KeepaliveThrottle {
    last: std::time::Instant,
}

impl KeepaliveThrottle {
    fn new() -> Self {
        Self { last: std::time::Instant::now() }
    }

    /// True when `interval` has passed since the throttle was made or last returned true.
    fn due(&mut self, interval: Duration) -> bool {
        let now = std::time::Instant::now();
        if now.duration_since(self.last) < interval {
            return false;
        }
        self.last = now;
        true
    }

    /// For the loops that wait for a LISP evaluation: one `send_host_keepalive` per interval.
    /// A no-op in unit tests, where the global sender belongs to the test that sets it.
    fn tick(&mut self) {
        if self.due(KEEPALIVE_INTERVAL) {
            #[cfg(not(test))]
            send_host_keepalive();
        }
    }

    /// Like `tick`, for code that already runs inside `with_host` (a long scan): it only uses
    /// the sender that is already set and never asks the host for one.
    fn tick_in_host(&mut self) {
        if self.due(KEEPALIVE_INTERVAL) {
            #[cfg(not(test))]
            if let Some(sender) = crate::context::get_global_sender() {
                let _ = sender.request(ocs_plugin_api::ipc::protocol::PluginRequest::GetTabId);
            }
        }
    }
}

/// File dialogs a routine has open. They are the system's own, so the host knows
/// nothing of them and only waits for the routine.
static FILE_DIALOGS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Whether a routine waits for the user to choose a file.
pub fn is_choosing_a_file() -> bool {
    FILE_DIALOGS.load(std::sync::atomic::Ordering::SeqCst) > 0
}

/// Runs `choose`, which shows a file dialog, and tells the host every `interval`
/// that the routine is alive: the host ends a plugin that is silent for 30 s,
/// and the user may look for a file longer than that (#6531).
fn while_choosing_a_file<T>(
    interval: Duration,
    sender: Option<std::sync::Arc<dyn ocs_plugin_api::host::PluginRequestSender>>,
    choose: impl FnOnce() -> T,
) -> T {
    use ocs_plugin_api::ipc::protocol::PluginRequest;
    use std::sync::atomic::Ordering;
    FILE_DIALOGS.fetch_add(1, Ordering::SeqCst);
    let chosen = std::thread::scope(|scope| {
        let (closed, open) = std::sync::mpsc::channel::<()>();
        if let Some(sender) = sender {
            scope.spawn(move || {
                while open.recv_timeout(interval) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                    let _ = sender.request(PluginRequest::GetTabId);
                }
            });
        }
        let chosen = choose();
        drop(closed);
        chosen
    });
    FILE_DIALOGS.fetch_sub(1, Ordering::SeqCst);
    chosen
}

/// Push non-empty output lines to the active host IPC sender when available.
fn try_push_interactive_output(msg: &str) -> bool {
    let Some(sender) = crate::context::get_global_sender() else {
        return false;
    };
    for line in msg.split('\n') {
        let trimmed = line.trim_end_matches('\r');
        if !trimmed.is_empty()
            && sender
                .request(ocs_plugin_api::ipc::protocol::PluginRequest::PushOutput(
                    trimmed.to_string(),
                ))
                .is_err()
        {
            return false;
        }
    }
    true
}

/// Emit text output during LISP execution, preferring synchronous host IPC while interactive
/// and falling back to buffering in `LISP_OUTPUT_BUFFER` for deferred/test delivery.
fn emit_interactive_output(msg: &str) {
    if active_interactive().is_some() && try_push_interactive_output(msg) {
        return;
    }
    for line in msg.split('\n') {
        let trimmed = line.trim_end_matches('\r');
        if trimmed.is_empty() {
            continue;
        }
        let sent = if active_interactive().is_some() {
            Err("deferred")
        } else {
            with_host(|h| {
                h.push_output(trimmed);
            })
        };
        if sent.is_err() {
            let mut buf = LISP_OUTPUT_BUFFER.lock().unwrap_or_else(|e| e.into_inner());
            if !buf.is_empty() {
                buf.push('\n');
            }
            buf.push_str(trimmed);
        }
    }
}

/// Runs `eval` between the lisp reactor events: `:vlr-lispWillStart` with `(code)`
/// first, then `:vlr-lispEnded`, or `:vlr-lispCancelled` when the code failed.
/// A failing callback is reported as output and does not stop the code.
fn with_lisp_reactors(
    code: &str,
    env: &mut std::rc::Rc<std::cell::RefCell<Env>>,
    eval: impl FnOnce(&mut std::rc::Rc<std::cell::RefCell<Env>>) -> Result<Value, LispError>,
) -> Result<Value, LispError> {
    use lisp_cad::reactors;
    let started = Value::from_slice(&[Value::Str(code.into())]);
    for e in reactors::fire_editor(env, ":VLR-LISPWILLSTART", started) {
        emit_interactive_output(&e);
    }
    let res = eval(env);
    let end = if res.is_ok() { ":VLR-LISPENDED" } else { ":VLR-LISPCANCELLED" };
    for e in reactors::fire_editor(env, end, Value::Nil) {
        emit_interactive_output(&e);
    }
    res
}

/// Runs the callbacks of the reactors waiting for `event`, with `args` as a list of strings.
fn fire_reactor_event(env: &mut std::rc::Rc<std::cell::RefCell<Env>>, event: &str, args: &[String]) -> Vec<String> {
    // A document manager callback gets (reactor (list document)).
    if event.starts_with(":VLR-DOCUMENT") {
        let doc = Value::from_slice(&[Value::VlaObject(lisp_cad::activex::VLA_DOC)]);
        return lisp_cad::reactors::fire_editor(env, event, doc);
    }
    let args: Vec<Value> = args.iter().map(|a| Value::Str(a.clone())).collect();
    lisp_cad::reactors::fire_editor(env, event, Value::from_slice(&args))
}

struct ObjectChanges<'a> {
    added: &'a [u64],
    modified: &'a [u64],
    deleted: &'a [u64],
    all: bool,
}

/// Runs the object reactors for erased and changed owners. An owner counts as
/// changed only when its data differs from `prints`, the data after its last
/// event: changes the callbacks make themselves (even to their own owner) do
/// not fire the reactors again, and `all` can check every owner.
fn fire_object_events(
    env: &mut std::rc::Rc<std::cell::RefCell<Env>>,
    prints: &mut HashMap<u64, String>,
    fingerprint: &dyn Fn(u64) -> Option<String>,
    changes: ObjectChanges,
) -> Vec<String> {
    use lisp_cad::reactors;
    let mut errors = Vec::new();
    // Database reactors (vlr-acdb-reactor): a changed object fires only when its
    // data differs from `prints`, so the echo of a callback's own edit does not
    // fire it again. Read before the object reactors below update `prints`.
    // ponytail: a callback that appends on :vlr-objectAppended loops, as it would elsewhere.
    let db_modified: Vec<u64> = if reactors::wants(":VLR-OBJECTMODIFIED") {
        changes
            .modified
            .iter()
            .copied()
            .filter(|h| fingerprint(*h).is_some_and(|now| prints.get(h) != Some(&now)))
            .collect()
    } else {
        Vec::new()
    };
    for h in reactors::watched_owners(":VLR-ERASED") {
        if changes.deleted.contains(&h) {
            errors.extend(reactors::fire_object(env, h, ":VLR-ERASED", Value::Nil));
        }
    }
    for h in changes.deleted {
        prints.remove(h);
    }
    let mut fired = false;
    for h in reactors::watched_owners(":VLR-MODIFIED") {
        if !(changes.all || changes.modified.contains(&h)) || changes.deleted.contains(&h) {
            continue;
        }
        let Some(now) = fingerprint(h) else { continue };
        if prints.get(&h) == Some(&now) {
            continue;
        }
        prints.insert(h, now);
        errors.extend(reactors::fire_object(env, h, ":VLR-MODIFIED", Value::Nil));
        fired = true;
    }
    if fired {
        for h in reactors::watched_owners(":VLR-MODIFIED") {
            if let Some(now) = fingerprint(h) {
                prints.insert(h, now);
            }
        }
    }
    // (callback reactor (list database ename)), as other CAD programs call it.
    let data = |h: u64| Value::from_slice(&[Value::VlaObject(lisp_cad::activex::VLA_DOC), Value::Ename(h)]);
    if reactors::wants(":VLR-OBJECTAPPENDED") {
        for &h in changes.added {
            errors.extend(reactors::fire_editor(env, ":VLR-OBJECTAPPENDED", data(h)));
        }
    }
    for &h in &db_modified {
        errors.extend(reactors::fire_editor(env, ":VLR-OBJECTMODIFIED", data(h)));
    }
    for h in db_modified {
        if let Some(now) = fingerprint(h) {
            prints.insert(h, now);
        }
    }
    if reactors::wants(":VLR-OBJECTERASED") {
        for &h in changes.deleted {
            errors.extend(reactors::fire_editor(env, ":VLR-OBJECTERASED", data(h)));
        }
    }
    errors
}

/// Queues `task`; one that a notification starts takes the way to its drawing along.
fn send_task(task: LispTask) {
    let task = match crate::context::task_sender() {
        Some(sender) => LispTask::From { sender, task: Box::new(task) },
        None => task,
    };
    let _ = get_task_tx().send(task);
}

/// Queues object changes for `tab_id`'s object reactors on the LISP worker.
pub(crate) fn queue_object_changes(tab_id: u64, added: Vec<u64>, modified: Vec<u64>, deleted: Vec<u64>, all: bool) {
    let task = LispTask::FireObjectReactors { added, modified, deleted, all };
    send_task(LispTask::WithTab { tab_id, task: Box::new(task) });
}

/// Queues a reactor event for `tab_id` on the LISP worker.
pub(crate) fn queue_reactor_event(tab_id: u64, event: &'static str, args: Vec<String>) {
    let task = LispTask::FireReactors { event, args };
    send_task(LispTask::WithTab { tab_id, task: Box::new(task) });
}

/// Flush any buffered host entity writes on the global bridge if it is not currently
/// locked by the caller (e.g., before entering an interactive bridge or OCIDE debug pause).
pub fn flush_global_host_writes() {
    if let Ok(br) = get_global_bridge().try_lock() {
        br.flush_host_writes_now();
    }
}

fn begin_host_dirty_batch(bridge: &Arc<Mutex<OpenCadRustBridge>>) {
    if let Ok(mut br) = bridge.lock() {
        br.defer_host_dirty = true;
        br.host_geometry_dirty
            .store(false, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut batch) = br.write_batch.lock() {
            batch.clear();
        }
    }
}

/// A batch that is one undo step: what an evaluation, a load or a LISP
/// command writes undoes with one U. The host drops the step when nothing
/// changed; inside an input the command it drives keeps its own steps.
fn begin_command_batch(bridge: &Arc<Mutex<OpenCadRustBridge>>) {
    begin_host_dirty_batch(bridge);
    if active_interactive().is_none() {
        let _ = crate::context::with_host(|h| h.push_undo("OpenCAD LISP"));
    }
}

fn finish_host_dirty_batch(bridge: &Arc<Mutex<OpenCadRustBridge>>) {
    let should_flush_dirty = if let Ok(mut br) = bridge.lock() {
        br.flush_host_writes_now();
        if let Ok(mut batch) = br.write_batch.lock() {
            batch.clear();
        }
        br.defer_host_dirty = false;
        br.host_geometry_dirty
            .swap(false, std::sync::atomic::Ordering::Relaxed)
    } else {
        false
    };
    if should_flush_dirty {
        let _ = crate::context::with_host(|h| {
            h.set_dirty();
            h.bump_geometry();
        });
    }
}

fn close_leaked_undo_marks(bridge: &Arc<Mutex<OpenCadRustBridge>>) {
    let should_end_now = {
        let mut br = bridge.lock().unwrap_or_else(|e| e.into_inner());
        if br.undo_mark_depth > 0 {
            br.undo_mark_depth = 0;
            br.sync_undoctl_group_bit();
            if active_interactive().is_some() {
                br.deferred_end_undo_group = true;
                false
            } else {
                br.deferred_end_undo_group = false;
                true
            }
        } else {
            false
        }
    };
    if should_end_now {
        let _ = crate::context::with_host(|h| {
            h.end_undo_group();
        });
    }
}

fn finish_interactive_or_eval(
    eval_res: Result<Value, LispError>,
    buffered: String,
    resp: Option<std::sync::mpsc::Sender<Result<Option<String>, String>>>,
    worker_tx: Option<&std::sync::mpsc::Sender<WorkerMsg>>,
    global_bridge: &Arc<Mutex<OpenCadRustBridge>>,
) {
    global_bridge
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .reset_stream();

    if let Some(active) = active_interactive() {
        let made = match &eval_res {
            Ok(_) => active.coordinator.take_entities_for_dispatch(has_deferred_edits(global_bridge)),
            Err(_) => Vec::new(),
        };
        let edits = park_deferred_edits(global_bridge, made);
        let mut dispatched = false;
        match eval_res {
            Ok(val) => {
                if edits.is_some() {
                    dispatched = true;
                    // Before the script's own commands, which work on the edited drawing.
                    active.coordinator.queue_command_first(FLUSH_OUTPUT_COMMAND.to_string());
                }
                let output = if val.is_quiet_symbol() {
                    if buffered.is_empty() {
                        None
                    } else {
                        Some(buffered)
                    }
                } else if resp.is_some() {
                    let val_str = format!("{}", val);
                    if buffered.is_empty() {
                        Some(val_str)
                    } else {
                        Some(format!("{}{}", buffered, val_str))
                    }
                } else if buffered.is_empty() {
                    None
                } else {
                    Some(buffered)
                };
                // Push output synchronously through the plugin request sender before finishing so
                // the host prints it in command history without dispatching `LSPFLUSH`. Fall back
                // to parking `LSPFLUSH` only when no IPC sender exists (e.g. unit tests) and no
                // pending entities would cause the host to skip queued commands.
                if let Some(msg) = output {
                    if !try_push_interactive_output(&msg) {
                        let has_pending_entities = active
                            .coordinator
                            .pending_entities
                            .lock()
                            .map(|e| !e.is_empty())
                            .unwrap_or(false);
                        if !has_pending_entities {
                            active.queue_command(park_command_output(msg));
                        }
                    }
                }
                active.finish();
            }
            // Esc at a prompt: the host says the command was cancelled.
            Err(LispError::Cad(ref msg)) if msg == lisp_core::FUNCTION_CANCELLED => {
                if !buffered.is_empty() {
                    let _ = try_push_interactive_output(&buffered);
                }
                active.fail(msg);
            }
            Err(ref e) => {
                if !buffered.is_empty() {
                    let _ = try_push_interactive_output(&buffered);
                }
                let err = format_and_store_eval_error(e);
                if crate::ide::server::has_active_clients() {
                    crate::ide::server::ide_log(
                        &format!("\n[OpenCAD LISP Error] {err}\n"),
                        true,
                    );
                }
                let cmdline = get_last_lisp_cmdline_error().unwrap_or_else(|| {
                    err.lines().next().unwrap_or(err.as_str()).to_string()
                });
                let err_msg = format_cmdline_with_prefix("OpenCAD LISP Error", &cmdline);
                if let Some(s) = crate::context::get_global_sender() {
                    let _ = s.request(ocs_plugin_api::ipc::protocol::PluginRequest::PushError(
                        err_msg.clone(),
                    ));
                }
                active.fail(&err_msg);
            }
        }
        set_active_interactive(None);
        if let Some(ticket) = edits {
            apply_deferred_edits_later(ticket, dispatched);
        }
        return;
    }

    if let Some(tx) = resp {
        let res = match eval_res {
            Ok(val) => {
                let combined = if val.is_quiet_symbol() {
                    if buffered.is_empty() {
                        None
                    } else {
                        Some(buffered)
                    }
                } else {
                    let val_str = format!("{}", val);
                    if buffered.is_empty() {
                        Some(val_str)
                    } else {
                        Some(format!("{}{}", buffered, val_str))
                    }
                };
                Ok(combined)
            }
            Err(e) => {
                if !buffered.is_empty() {
                    let _ = with_host(|h| h.push_output(&buffered));
                }
                Err(format_and_store_eval_error(&e))
            }
        };
        let _ = tx.send(res);
    } else if let Some(wtx) = worker_tx {
        if !buffered.is_empty() {
            let _ = with_host(|h| h.push_output(&buffered));
        }
        let _ = wtx.send(WorkerMsg::Finished(
            eval_res.map(|_| ()).map_err(|e| format_and_store_eval_error(&e)),
        ));
    }
}

static SESSION_LOAD_ALL: Mutex<Vec<String>> = Mutex::new(Vec::new());

thread_local! {
    static IN_LISP_WORKER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static REPLAYING_LOAD_ALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static PENDING_LOAD_ALL: std::cell::RefCell<Vec<(u64, String)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

struct ReplayLoadAllGuard(bool);

impl ReplayLoadAllGuard {
    fn enter() -> Self {
        let prev = REPLAYING_LOAD_ALL.with(|c| {
            let p = c.get();
            c.set(true);
            p
        });
        Self(prev)
    }
}

impl Drop for ReplayLoadAllGuard {
    fn drop(&mut self) {
        REPLAYING_LOAD_ALL.with(|c| c.set(self.0));
    }
}

fn replay_load_all_file(
    tab_id: u64,
    key: &str,
    env: &mut std::rc::Rc<std::cell::RefCell<Env>>,
    bridge: &Arc<Mutex<OpenCadRustBridge>>,
) {
    let _guard = ReplayLoadAllGuard::enter();
    let prev_tab = crate::context::get_active_tab_id();
    crate::context::set_thread_tab_id(Some(tab_id));
    lisp_cad::reactors::set_scope(tab_id);
    lisp_cad::activex::set_scope(tab_id);

    let direct = Path::new(key);
    let code_opt = if direct.is_file() {
        read_lsp_text(direct).ok()
    } else {
        resolve_lisp_script_path_for_env(key, bridge)
            .and_then(|p| read_lsp_text(&p).ok())
            .or_else(|| get_loaded_script(key))
    };
    if let Some(code) = code_opt {
        let _ = eval_str(&code, env);
    }

    crate::context::set_thread_tab_id(Some(prev_tab));
    lisp_cad::reactors::set_scope(prev_tab);
    lisp_cad::activex::set_scope(prev_tab);
}

fn replay_session_load_all(
    tab_id: u64,
    env: &mut std::rc::Rc<std::cell::RefCell<Env>>,
    bridge: &Arc<Mutex<OpenCadRustBridge>>,
) {
    let files = SESSION_LOAD_ALL
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    for key in files {
        replay_load_all_file(tab_id, &key, env, bridge);
    }
}

fn get_task_tx() -> &'static std::sync::mpsc::Sender<LispTask> {
    LISP_TASK_TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<LispTask>();
        std::thread::Builder::new()
            .name("opencad-lisp-worker".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                IN_LISP_WORKER.with(|c| c.set(true));
                let mut tab_envs: HashMap<u64, std::rc::Rc<std::cell::RefCell<Env>>> = HashMap::new();

                lisp_core::set_output_sink(Some(Box::new(|text: &str| {
                    if !text.is_empty() && !REPLAYING_LOAD_ALL.with(|c| c.get()) {
                        emit_interactive_output(text);
                    }
                })));

                lisp_core::set_debug_pause_callback(Some(Arc::new(
                    |info: &lisp_core::DebugPauseInfo| -> lisp_core::DebugResumeAction {
                        if !crate::ide::server::has_active_clients() {
                            return lisp_core::DebugResumeAction::Continue;
                        }
                        DEBUG_PAUSED_DURING_TASK.store(true, std::sync::atomic::Ordering::SeqCst);
                        let _pause_guard = DebugPauseGuard::enter();
                        let filename = crate::ide::server::get_active_debug_file();
                        let stack: Vec<(String, usize, String)> = info
                            .stack
                            .iter()
                            .map(|(fn_name, fn_line)| {
                                (
                                    fn_name.clone(),
                                    *fn_line,
                                    filename.clone(),
                                )
                            })
                            .collect();
                        crate::ide::server::broadcast_to_ide(
                            &crate::ide::protocol::PluginToIde::DebugEvt(
                                crate::ide::protocol::DebugEvent::Paused {
                                    filename,
                                    line: info.span.start_line as usize,
                                    col: info.span.start_col as usize,
                                    end_line: info.span.end_line as usize,
                                    end_col: info.span.end_col as usize,
                                    expr_preview: info.expr_preview.clone(),
                                    locals: info.locals.clone(),
                                    stack,
                                },
                            ),
                        );
                        let _ = crate::ide::server::focus_or_check_alive();
                        let cmd = crate::ide::server::wait_for_debug_command();
                        drop(_pause_guard);
                        match cmd {
                            crate::ide::protocol::DebugCommand::Continue => {
                                lisp_core::DebugResumeAction::Continue
                            }
                            crate::ide::protocol::DebugCommand::StepInto => {
                                lisp_core::DebugResumeAction::StepInto
                            }
                            crate::ide::protocol::DebugCommand::StepOver => {
                                lisp_core::DebugResumeAction::StepOver
                            }
                            crate::ide::protocol::DebugCommand::StepOut => {
                                lisp_core::DebugResumeAction::StepOut
                            }
                            crate::ide::protocol::DebugCommand::Stop => {
                                lisp_core::DebugResumeAction::Stop
                            }
                            crate::ide::protocol::DebugCommand::SetBreakpoints(_) => {
                                lisp_core::DebugResumeAction::Continue
                            }
                        }
                    },
                )));

                // Per tab: the data of each object-reactor owner after its last event.
                let mut owner_prints: HashMap<u64, HashMap<u64, String>> = HashMap::new();
                while let Ok(task) = rx.recv() {
                    let (sender, task) = match task {
                        LispTask::From { sender, task } => (Some(sender), *task),
                        task => (None, task),
                    };
                    let _sender = crate::context::TaskSenderGuard::enter(sender);
                    let (active_tab, task) = match task {
                        LispTask::CloseTab { tab_id } => {
                            tab_envs.remove(&tab_id);
                            owner_prints.remove(&tab_id);
                            remove_tab_bridge(tab_id);
                            let _ = take_deferred_edits(|e| e.tab_id == tab_id);
                            crate::interactive::clear_selection_for_tab(tab_id);
                            lisp_cad::reactors::drop_scope(tab_id);
                            continue;
                        }
                        LispTask::WithTab { tab_id, task } => (tab_id, *task),
                        other => (0, other),
                    };
                    let tab_bridge = bridge_for_tab(active_tab);
                    let task_outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        crate::context::set_thread_tab_id(Some(active_tab));
                        lisp_cad::reactors::set_scope(active_tab);
                        lisp_cad::activex::set_scope(active_tab);
                        let mut env = tab_envs
                            .entry(active_tab)
                            .or_insert_with(|| {
                                let mut new_env = create_cad_env(tab_bridge.clone());
                                register_cad_reflection_builtins(&mut new_env.borrow_mut(), tab_bridge.clone());
                                replay_session_load_all(active_tab, &mut new_env, &tab_bridge);
                                new_env
                            })
                            .clone();
                        match task {
                            LispTask::CloseTab { .. } | LispTask::WithTab { .. } | LispTask::From { .. } => unreachable!(),
                            LispTask::Eval { code, resp, worker_tx } => {
                                run_worker_eval_task(
                                    &code,
                                    false,
                                    resp,
                                    worker_tx,
                                    None,
                                    &mut env,
                                    &tab_bridge,
                                );
                            }
                            LispTask::EvalTracked {
                                code,
                                unspanned,
                                resp,
                                worker_tx,
                                finished_emitted,
                            } => {
                                run_worker_eval_task(
                                    &code,
                                    unspanned,
                                    resp,
                                    worker_tx,
                                    Some(&finished_emitted),
                                    &mut env,
                                    &tab_bridge,
                                );
                            }
                            LispTask::Load { path, code, resp, worker_tx } => {
                                DEBUG_PAUSED_DURING_TASK.store(false, std::sync::atomic::Ordering::SeqCst);
                                crate::ide::server::clear_debug_command_queue();
                                tab_bridge.lock().unwrap_or_else(|e| e.into_inner()).reset_stream();
                                LISP_OUTPUT_BUFFER.lock().unwrap_or_else(|e| e.into_inner()).clear();
                                crate::context::set_worker_tx(Some(worker_tx));
                                begin_command_batch(&tab_bridge);
                                let eval_res: Result<Value, LispError> = match code.map_or_else(|| read_lsp_text(&path), Ok) {
                                    Ok(content) => lisp_core::eval_file(&content, &path.to_string_lossy(), &mut env),
                                    Err(e) => Err(LispError::Io(e.to_string())),
                                };
                                finish_host_dirty_batch(&tab_bridge);
                                close_leaked_undo_marks(&tab_bridge);
                                crate::context::set_worker_tx(None);
                                lisp_core::set_debug_step_mode(lisp_core::DebugStepMode::None);
                                if DEBUG_PAUSED_DURING_TASK.swap(false, std::sync::atomic::Ordering::SeqCst) {
                                    crate::ide::server::broadcast_to_ide(
                                        &crate::ide::protocol::PluginToIde::DebugEvt(
                                            crate::ide::protocol::DebugEvent::Finished,
                                        ),
                                    );
                                }

                                let buffered = {
                                    let mut buf = LISP_OUTPUT_BUFFER.lock().unwrap_or_else(|e| e.into_inner());
                                    std::mem::take(&mut *buf)
                                };
                                let resp_res = match &eval_res {
                                    Ok(_) => Ok(()),
                                    Err(e) => Err(format_and_store_eval_error(e)),
                                };
                                if active_interactive().is_some() {
                                    finish_interactive_or_eval(eval_res, buffered, None, None, &tab_bridge);
                                } else {
                                    if !buffered.is_empty() {
                                        let _ = with_host(|h| h.push_output(&buffered));
                                    }
                                    tab_bridge.lock().unwrap_or_else(|e| e.into_inner()).reset_stream();
                                }
                                let _ = resp.send(resp_res);
                            }
                            LispTask::FireReactors { event, args } => {
                                // No caller waits: host calls go through the plugin's request sender.
                                crate::context::set_worker_tx(None);
                                tab_bridge.lock().unwrap_or_else(|e| e.into_inner()).reset_stream();
                                begin_host_dirty_batch(&tab_bridge);
                                for e in fire_reactor_event(&mut env, event, &args) {
                                    emit_interactive_output(&e);
                                }
                                finish_host_dirty_batch(&tab_bridge);
                                close_leaked_undo_marks(&tab_bridge);
                                flush_lisp_output();
                            }
                            LispTask::FireObjectReactors { added, modified, deleted, all } => {
                                crate::context::set_worker_tx(None);
                                tab_bridge.lock().unwrap_or_else(|e| e.into_inner()).reset_stream();
                                begin_host_dirty_batch(&tab_bridge);
                                let fingerprint = |h: u64| {
                                    tab_bridge.lock().ok()?.ent_get(h, None).ok().map(|recs| format!("{recs:?}"))
                                };
                                let prints = owner_prints.entry(active_tab).or_default();
                                let changes = ObjectChanges { added: &added, modified: &modified, deleted: &deleted, all };
                                for e in fire_object_events(&mut env, prints, &fingerprint, changes) {
                                    emit_interactive_output(&e);
                                }
                                finish_host_dirty_batch(&tab_bridge);
                                close_leaked_undo_marks(&tab_bridge);
                                flush_lisp_output();
                            }
                            LispTask::ExecuteCommand { lisp_call, worker_tx, done } => {
                                DEBUG_PAUSED_DURING_TASK.store(false, std::sync::atomic::Ordering::SeqCst);
                                crate::ide::server::clear_debug_command_queue();
                                tab_bridge.lock().unwrap_or_else(|e| e.into_inner()).reset_stream();
                                LISP_OUTPUT_BUFFER.lock().unwrap_or_else(|e| e.into_inner()).clear();
                                crate::context::set_worker_tx(Some(worker_tx.clone()));
                                begin_command_batch(&tab_bridge);
                                let eval_res = with_lisp_reactors(&lisp_call, &mut env, |env| {
                                    lisp_core::eval_str_unspanned(&lisp_call, env)
                                });
                                finish_host_dirty_batch(&tab_bridge);
                                close_leaked_undo_marks(&tab_bridge);
                                crate::context::set_worker_tx(None);
                                lisp_core::set_debug_step_mode(lisp_core::DebugStepMode::None);
                                let was_paused = DEBUG_PAUSED_DURING_TASK.swap(false, std::sync::atomic::Ordering::SeqCst);
                                let was_running = DEBUG_TASK_RUNNING.swap(false, std::sync::atomic::Ordering::SeqCst);
                                if was_paused || was_running {
                                    crate::ide::server::broadcast_to_ide(
                                        &crate::ide::protocol::PluginToIde::DebugEvt(
                                            crate::ide::protocol::DebugEvent::Finished,
                                        ),
                                    );
                                }

                                let buffered = {
                                    let mut buf = LISP_OUTPUT_BUFFER.lock().unwrap_or_else(|e| e.into_inner());
                                    std::mem::take(&mut *buf)
                                };
                                finish_interactive_or_eval(eval_res, buffered, None, Some(&worker_tx), &tab_bridge);
                                let _ = done.send(());
                            }
                        }
                    }));
                    let pending_loads = PENDING_LOAD_ALL.with(|q| std::mem::take(&mut *q.borrow_mut()));
                    if task_outcome.is_err() {
                        crate::context::set_worker_tx(None);
                        lisp_core::set_debug_step_mode(lisp_core::DebugStepMode::None);
                        DEBUG_PAUSED_DURING_TASK.store(false, std::sync::atomic::Ordering::SeqCst);
                        DEBUG_TASK_RUNNING.store(false, std::sync::atomic::Ordering::SeqCst);
                        if let Some(active) = active_interactive() {
                            active.fail("Internal panic during LISP evaluation");
                            set_active_interactive(None);
                        }
                        finish_host_dirty_batch(&tab_bridge);
                        close_leaked_undo_marks(&tab_bridge);
                        tab_bridge
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .reset_stream();
                    } else if !pending_loads.is_empty() {
                        for (origin_tab, key) in pending_loads {
                            for (&other_tab, other_env_rc) in &tab_envs {
                                if other_tab != origin_tab {
                                    let other_bridge = bridge_for_tab(other_tab);
                                    let mut other_env = other_env_rc.clone();
                                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                        replay_load_all_file(other_tab, &key, &mut other_env, &other_bridge);
                                    }));
                                }
                            }
                        }
                    }
                }
            })
            .expect("spawn opencad-lisp-worker thread");
        tx
    })
}

/// Evaluate an eval task (`Eval`, `EvalUnspanned`, or `EvalTracked`) on the worker thread.
fn run_worker_eval_task(
    code: &str,
    unspanned: bool,
    resp: std::sync::mpsc::Sender<Result<Option<String>, String>>,
    worker_tx: std::sync::mpsc::Sender<WorkerMsg>,
    finished_emitted: Option<&Arc<std::sync::atomic::AtomicBool>>,
    env: &mut std::rc::Rc<std::cell::RefCell<Env>>,
    global_bridge: &Arc<Mutex<OpenCadRustBridge>>,
) {
    DEBUG_PAUSED_DURING_TASK.store(false, std::sync::atomic::Ordering::SeqCst);
    crate::ide::server::clear_debug_command_queue();
    global_bridge.lock().unwrap_or_else(|e| e.into_inner()).reset_stream();
    LISP_OUTPUT_BUFFER.lock().unwrap_or_else(|e| e.into_inner()).clear();
    crate::context::set_worker_tx(Some(worker_tx));
    begin_command_batch(global_bridge);
    let eval_res = if unspanned {
        lisp_core::eval_str_unspanned(code, env)
    } else {
        with_lisp_reactors(code, env, |env| eval_str(code, env))
    };
    finish_host_dirty_batch(global_bridge);
    close_leaked_undo_marks(global_bridge);
    crate::context::set_worker_tx(None);
    lisp_core::set_debug_step_mode(lisp_core::DebugStepMode::None);
    if DEBUG_PAUSED_DURING_TASK.swap(false, std::sync::atomic::Ordering::SeqCst) {
        if let Some(flag) = finished_emitted {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        crate::ide::server::broadcast_to_ide(
            &crate::ide::protocol::PluginToIde::DebugEvt(
                crate::ide::protocol::DebugEvent::Finished,
            ),
        );
    }

    let buffered = {
        let mut buf = LISP_OUTPUT_BUFFER.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *buf)
    };
    finish_interactive_or_eval(eval_res, buffered, Some(resp), None, global_bridge);
}

fn extract_point(val: &Value) -> Result<[f64; 3], LispError> {
    if let Some(coords) = val.to_vec() {
        if coords.len() >= 2 {
            let x = match coords.first() { Some(Value::Real(r)) => *r, Some(Value::Int(n)) => *n as f64, _ => 0.0 };
            let y = match coords.get(1) { Some(Value::Real(r)) => *r, Some(Value::Int(n)) => *n as f64, _ => 0.0 };
            let z = match coords.get(2) { Some(Value::Real(r)) => *r, Some(Value::Int(n)) => *n as f64, _ => 0.0 };
            return Ok([x, y, z]);
        }
    }
    Err(LispError::TypeError { expected: "point coordinate list '(x y [z])", actual: val.to_string() })
}

fn register_cad_reflection_builtins(env: &mut Env, bridge: Arc<Mutex<OpenCadRustBridge>>) {
    // CAD:ADD-LINE and ADD-LINE
    for name in &["CAD:ADD-LINE", "ADD-LINE"] {
        let b = bridge.clone();
        env.def_subr(name, move |args, _| {
            if args.len() < 2 {
                return Err(LispError::WrongArgCount { expected: "2 or more", actual: args.len() });
            }
            let p1 = extract_point(&args[0])?;
            let p2 = extract_point(&args[1])?;
            let layer = if args.len() > 2 {
                if let Value::Str(s) = &args[2] { s.clone() } else { "0".to_string() }
            } else {
                "0".to_string()
            };
            let mut line = Line::from_coords(p1[0], p1[1], p1[2], p2[0], p2[1], p2[2]);
            line.common.layer = layer;
            if let Some(active) = active_interactive() {
                let handle = active.add_pending_entity(EntityType::Line(line));
                Ok(Value::Ename(handle))
            } else {
                let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
                let handle = br.ent_make(&[
                    (0, DxfValue::Str("LINE".into())),
                    (8, DxfValue::Str(line.common.layer.clone())),
                    (10, DxfValue::Point(p1)),
                    (11, DxfValue::Point(p2)),
                ]).map_err(LispError::Cad)?;
                Ok(Value::Ename(handle))
            }
        });
    }

    // CAD:ADD-CIRCLE and ADD-CIRCLE
    for name in &["CAD:ADD-CIRCLE", "ADD-CIRCLE"] {
        let b = bridge.clone();
        env.def_subr(name, move |args, _| {
            if args.len() < 2 {
                return Err(LispError::WrongArgCount { expected: "2 or more", actual: args.len() });
            }
            let center = extract_point(&args[0])?;
            let radius = match &args[1] {
                Value::Real(r) => *r,
                Value::Int(n) => *n as f64,
                other => return Err(LispError::TypeError { expected: "real or int", actual: other.to_string() }),
            };
            let layer = if args.len() > 2 {
                if let Value::Str(s) = &args[2] { s.clone() } else { "0".to_string() }
            } else {
                "0".to_string()
            };
            let mut circle = Circle::from_coords(center[0], center[1], center[2], radius);
            circle.common.layer = layer;
            if let Some(active) = active_interactive() {
                let handle = active.add_pending_entity(EntityType::Circle(circle));
                Ok(Value::Ename(handle))
            } else {
                let mut br = b.lock().unwrap_or_else(|e| e.into_inner());
                let handle = br.ent_make(&[
                    (0, DxfValue::Str("CIRCLE".into())),
                    (8, DxfValue::Str(circle.common.layer.clone())),
                    (10, DxfValue::Point(center)),
                    (40, DxfValue::Real(radius)),
                ]).map_err(LispError::Cad)?;
                Ok(Value::Ename(handle))
            }
        });
    }

    // CAD:LAST-ERROR -> returns the last formatted OpenCAD LISP error string (or nil)
    env.def_subr("CAD:LAST-ERROR", |_, _| {
        Ok(get_last_lisp_error()
            .map(Value::Str)
            .unwrap_or(Value::Nil))
    });

    // `ACAD` lists the support folders, as routines that look for files there expect.
    env.def_subr("GETENV", |args, _| {
        let name = match args {
            [Value::Str(name)] => name,
            [other] => return Err(LispError::TypeError { expected: "string variable name", actual: other.to_string() }),
            _ => return Err(LispError::WrongArgCount { expected: "1 (varname)", actual: args.len() }),
        };
        if let Some(value) = lisp_core::builtins::io::get_env_var(name) {
            return Ok(Value::Str(value));
        }
        if !name.eq_ignore_ascii_case("ACAD") {
            return Ok(Value::Nil);
        }
        made_records::ensure_linetype_file();
        let folders = search_folders().map(|dir| dir.to_string_lossy().into_owned());
        Ok(Value::Str(folders.join(";")))
    });

    // Host-aware FINDFILE: the name as given, then the drawing's folder, the
    // Support folder and the scripts folder.
    env.def_subr("FINDFILE", |args, env| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount { expected: "1", actual: args.len() });
        }
        let filename = match &args[0] {
            Value::Str(s) => s.clone(),
            other => return Err(LispError::TypeError { expected: "filename string", actual: other.to_string() }),
        };
        let direct = Path::new(&filename);
        let found = if direct.exists() {
            Some(direct.to_path_buf())
        } else if direct.is_absolute() {
            None
        } else {
            let getvar = env.borrow().get(&lisp_core::ast::Symbol::new("GETVAR"));
            let drawing_dir = getvar
                .and_then(|f| lisp_core::eval::apply(&f, &[Value::Str("DWGPREFIX".into())], env).ok())
                .and_then(|v| match v {
                    Value::Str(dir) if !dir.is_empty() => Some(PathBuf::from(dir)),
                    _ => None,
                });
            drawing_dir
                .into_iter()
                .chain(search_folders())
                .map(|dir| dir.join(&filename))
                .find(|candidate| candidate.exists())
        };
        if let Some(p) = found {
            // A full path, without the `\\?\` prefix `canonicalize` adds on Windows.
            if let Ok(abs) = std::path::absolute(&p) {
                return Ok(Value::Str(abs.to_string_lossy().into_owned()));
            }
            Ok(Value::Str(p.to_string_lossy().into_owned()))
        } else {
            Ok(Value::Nil)
        }
    });

    // Host-aware LOAD resolving against scripts_dir() and decoding UTF-8/BOM or Windows-1252
    let b_load = bridge.clone();
    env.def_subr("LOAD", move |args, env_rc| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "1 or 2 (filename [on-failure])", actual: args.len() });
        }
        let filename = match &args[0] {
            Value::Str(s) => s.clone(),
            Value::Sym(s) => s.to_string(),
            other => return Err(LispError::TypeError { expected: "filename string", actual: other.to_string() }),
        };
        if let Some(resolved) = resolve_lisp_script_path_for_env(&filename, &b_load) {
            match read_lsp_text(&resolved) {
                Ok(code) => {
                    if let Ok(mut map) = LOADED_LISP_SCRIPTS.lock() {
                        cache_script_keys(&mut map, &resolved.to_string_lossy(), &code);
                    }
                    return lisp_core::eval_file(&code, &resolved.to_string_lossy(), env_rc);
                }
                Err(e) => {
                    if args.len() == 2 {
                        return Ok(args[1].clone());
                    }
                    return Err(LispError::Io(format!("Cannot load file '{}': {}", resolved.display(), e)));
                }
            }
        }
        if let Some(in_mem_code) = get_loaded_script(&filename) {
            return lisp_core::eval_file(&in_mem_code, &filename, env_rc);
        }
        if args.len() == 2 {
            Ok(args[1].clone())
        } else {
            Err(LispError::Io(format!("Cannot load file '{}': No such file", filename)))
        }
    });

    // AUTOLOAD: commands that load their file at the first use.
    env.def_subr("AUTOLOAD", |args, env_rc| {
        if args.len() != 2 {
            return Err(LispError::WrongArgCount { expected: "2 (filename command-list)", actual: args.len() });
        }
        let Value::Str(filename) = &args[0] else {
            return Err(LispError::TypeError { expected: "filename string", actual: args[0].to_string() });
        };
        let file = filename.replace('\\', "\\\\").replace('"', "\\\"");
        let mut rest = &args[1];
        while let Value::Cons(cell) = rest {
            let name = match &cell.car {
                Value::Str(name) => name.to_uppercase(),
                Value::Sym(name) => name.to_string().to_uppercase(),
                other => return Err(LispError::TypeError { expected: "command name", actual: other.to_string() }),
            };
            let name = name.strip_prefix("C:").unwrap_or(&name);
            if name.is_empty() || name.contains(|c: char| c.is_whitespace() || "()\"';\\".contains(c)) {
                return Err(LispError::TypeError { expected: "command name", actual: cell.car.to_string() });
            }
            eval_str(&format!("(defun c:{name} () (oc-autoload-run \"{file}\" \"{name}\"))"), env_rc)?;
            rest = &cell.cdr;
        }
        Ok(Value::Nil)
    });

    // What a command made by AUTOLOAD does: load the file, then run what it defined.
    env.def_subr("OC-AUTOLOAD-RUN", |args, env_rc| {
        let [file @ Value::Str(filename), Value::Str(name)] = args else {
            return Err(LispError::WrongArgCount { expected: "2 (filename command)", actual: args.len() });
        };
        let command = lisp_core::ast::Symbol::new(&format!("C:{name}"));
        let before = env_rc.borrow().get(&command);
        let load = env_rc.borrow().get(&lisp_core::ast::Symbol::new("LOAD")).unwrap_or(Value::Nil);
        lisp_core::eval::apply(&load, std::slice::from_ref(file), env_rc)?;
        let after = env_rc.borrow().get(&command);
        match after {
            Some(defined) if !defined.is_nil() && Some(&defined) != before.as_ref() => {
                lisp_core::eval::apply(&defined, &[], env_rc)
            }
            _ => Err(LispError::UserError(format!("{filename} does not define the command {name}"))),
        }
    });

    // Host-aware VL-LOAD-ALL: loads the script into the active tab via LOAD, and propagates it to
    // every other open tab and every future tab opened during this session.
    let b_vl_load = bridge.clone();
    env.def_subr("VL-LOAD-ALL", move |args, env_rc| {
        if args.len() != 1 {
            return Err(LispError::WrongArgCount {
                expected: "1 (filename)",
                actual: args.len(),
            });
        }
        let filename = match &args[0] {
            Value::Str(s) => s.clone(),
            other => {
                return Err(LispError::TypeError {
                    expected: "filename string",
                    actual: other.to_string(),
                })
            }
        };
        let resolved_key = resolve_lisp_script_path_for_env(&filename, &b_vl_load)
            .map(|p| {
                std::path::absolute(&p)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .into_owned()
            })
            .unwrap_or_else(|| filename.clone());

        let load_fn = env_rc.borrow().get(&lisp_core::ast::Symbol::new("LOAD"));
        if let Some(f) = load_fn {
            lisp_core::eval::apply(&f, &[Value::Str(resolved_key.clone())], env_rc)?;
        }

        if IN_LISP_WORKER.with(|c| c.get()) && !REPLAYING_LOAD_ALL.with(|c| c.get()) {
            let origin_tab = crate::context::get_active_tab_id();
            if let Ok(mut list) = SESSION_LOAD_ALL.lock() {
                list.retain(|x| x != &resolved_key);
                list.push(resolved_key.clone());
            }
            PENDING_LOAD_ALL.with(|q| {
                let mut q = q.borrow_mut();
                let entry = (origin_tab, resolved_key);
                if !q.contains(&entry) {
                    q.push(entry);
                }
            });
        }
        Ok(Value::Nil)
    });
}

#[derive(Debug, Clone)]
pub enum StreamState {
    Line {
        points: Vec<[f64; 3]>,
    },
    Circle {
        center: Option<[f64; 3]>,
    },
    Point,
    Rectang {
        fillet: f64,
        first_corner: Option<[f64; 3]>,
        awaiting_fillet: bool,
    },
}

/// Whether `token` starts one of the commands the stream draws itself.
fn starts_stream(token: &str) -> bool {
    let verb = token.trim().trim_start_matches(['_', '.']).to_ascii_uppercase();
    matches!(verb.as_str(), "LINE" | "CIRCLE" | "POINT" | "RECTANG" | "RECTANGLE")
}

/// The command line words that bring the program to where `state` stands. The
/// segments a LINE has drawn stay, so it goes on from its last point.
// ponytail: "C" after such a pause closes to that point, not to the first one.
fn stream_so_far(state: &StreamState) -> Vec<String> {
    let at = |p: &[f64; 3]| format!("{},{},{}", p[0], p[1], p[2]);
    let (verb, rest) = match state {
        StreamState::Line { points } => ("_.LINE", points.last().map(at).into_iter().collect()),
        StreamState::Circle { center } => ("_.CIRCLE", center.as_ref().map(at).into_iter().collect()),
        StreamState::Point => ("_.POINT", Vec::new()),
        StreamState::Rectang { fillet, first_corner, awaiting_fillet } => {
            let mut rest = Vec::new();
            if *awaiting_fillet {
                rest.push("_F".to_string());
            } else if *fillet > 0.0 {
                rest.extend(["_F".to_string(), fillet.to_string()]);
            }
            rest.extend(first_corner.as_ref().map(at));
            ("_.RECTANG", rest)
        }
    };
    std::iter::once(verb.to_string()).chain(rest).collect()
}

/// OpenCAD Studio native bridge for OpenCAD LISP
pub struct OpenCadRustBridge {
    pub executed_commands: Vec<String>,
    pub stream_state: Option<StreamState>,
    pub current_color: Option<ocs_plugin_api::host::codec::types::Color>,
    pub sysvars: HashMap<String, DxfValue>,
    pub deferred_setvars: Vec<(String, DxfValue)>,
    pub deferred_entmods: Vec<(Handle, EntityType, Option<Vec<(String, Vec<(i16, DxfValue)>)>>)>,
    pub deferred_entmods_index: HashMap<Handle, usize>,
    pub deferred_entdels: Vec<Handle>,
    pub deferred_entdels_set: std::collections::HashSet<Handle>,
    /// True while a managed worker evaluation is running so `set_dirty` / `bump_geometry`
    /// and bulk entity writes can be coalesced instead of firing per entity.
    pub defer_host_dirty: bool,
    pub host_geometry_dirty: std::sync::atomic::AtomicBool,
    pub(crate) write_batch: Mutex<HostWriteBatch>,
    /// Names `regapp` took that the drawing may not list yet: it gets the
    /// entry with the first xdata written for the name.
    pub registered_apps: Vec<String>,
    pub active_host_command: Option<String>,
    pub init_dia_flag: bool,
    /// Pending `initget` bits and keyword string; consumed by the next get* call.
    pub init_get_state: Option<(i32, String)>,
    pub selection_sets: HashMap<u64, Vec<u64>>,
    pub next_ss_handle: u64,
    pub previous_selection: Vec<u64>,
    pub table_cursors: HashMap<String, usize>,
    pub undo_mark_depth: usize,
    pub deferred_end_undo_group: bool,
    /// What `sssetfirst` selected while a pick was open.
    pub deferred_selection: Option<Vec<u64>>,
    pub registry: lisp_cad::registry::RegistryStore,
    /// `vlax-ldata-*` values for this session: dictionary, key (as first
    /// written), value. Names match without regard to case.
    pub ldata: Vec<(String, String, String)>,
    pub table_obj_handles: HashMap<(String, String), u64>,
    pub table_obj_lookup: HashMap<u64, (String, String)>,
    pub next_table_obj_seq: u64,
    pub dict_objects: HashMap<u64, Vec<(i16, DxfValue)>>,
    pub dictionaries: HashMap<u64, Vec<(String, u64)>>,
    pub dict_parents: HashMap<u64, (u64, String)>,
    pub dict_cursors: HashMap<u64, usize>,
    pub next_dict_obj_seq: u64,
    /// `entmake` of BLOCK ... ENDBLK in progress.
    pub pending_block: Option<PendingBlock>,
    /// `entmake` of INSERT(66 . 1), ATTRIB..., SEQEND in progress.
    pub pending_insert: Option<Insert>,
    /// `entmake` of POLYLINE, VERTEX..., SEQEND in progress.
    pending_polyline: Option<dxf_entities::PendingPolyline>,
    /// The block definition that takes the entities made now, instead of the drawing.
    pub block_target: Option<String>,
    /// Name of the block the last ENDBLK defined, taken by `entmake` as its return value.
    pub made_block_name: Option<String>,
    /// Stand-in handles for entities that exist only inside an unfinished BLOCK or INSERT sequence.
    pub next_pending_seq: u64,
    /// The space (groups 67 and 410) of the INSERT or POLYLINE in progress.
    pending_space: Option<Handle>,
    /// XData `(-3 ...)` carried across `INSERT (66 . 1)` .. `SEQEND`.
    pending_insert_xdata: Option<Vec<(String, Vec<(i16, DxfValue)>)>>,
    /// XData `(-3 ...)` carried across `POLYLINE` .. `SEQEND`.
    pending_polyline_xdata: Option<Vec<(String, Vec<(i16, DxfValue)>)>>,
    /// Cached flattened `entnext` handle order and handle->index lookup for O(1) traversal.
    ent_next_cache: Mutex<Option<EntNextCache>>,
}

static ENT_NEXT_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub(crate) fn invalidate_ent_next_cache() {
    ENT_NEXT_EPOCH.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct EntNextKey {
    doc_ptr: usize,
    doc_blocks_len: usize,
    pending_len: usize,
    pending_last_handle: Option<u64>,
    epoch: u64,
}

struct EntNextCache {
    key: EntNextKey,
    handles: Vec<u64>,
    index: HashMap<u64, usize>,
    last_main_handle: Option<u64>,
}

/// A block definition being built by `entmake`: BLOCK, its entities, then ENDBLK.
pub struct PendingBlock {
    pub name: String,
    pub base_point: [f64; 3],
    pub entities: Vec<EntityType>,
}

fn dxf_to_str(val: &DxfValue) -> String {
    match val {
        DxfValue::Str(s) => s.clone(),
        DxfValue::Int(n) => n.to_string(),
        DxfValue::Real(r) => r.to_string(),
        DxfValue::Point(pt) => format!("{},{}", pt[0], pt[1]),
        DxfValue::Handle(h) => format!("{:X}", h),
        DxfValue::XData(_) => String::new(),
    }
}

pub fn xdata_record_to_dxf(rec: &ExtendedDataRecord) -> Vec<(i16, DxfValue)> {
    let mut pairs = Vec::with_capacity(rec.values.len());
    for val in &rec.values {
        match val {
            XDataValue::String(s) => pairs.push((1000, DxfValue::Str(s.clone()))),
            XDataValue::ControlString(s) => pairs.push((1002, DxfValue::Str(s.clone()))),
            XDataValue::LayerName(s) => pairs.push((1003, DxfValue::Str(s.clone()))),
            XDataValue::BinaryData(b) => {
                pairs.push((
                    1004,
                    DxfValue::Str(b.iter().map(|byte| format!("{:02X}", byte)).collect()),
                ));
            }
            XDataValue::Handle(h) => pairs.push((1005, DxfValue::Str(format!("{:X}", h.value())))),
            XDataValue::Point3D(p) | XDataValue::Position3D(p) => {
                pairs.push((1010, DxfValue::Point([p.x, p.y, p.z])));
            }
            XDataValue::Real(r) => pairs.push((1040, DxfValue::Real(*r))),
            XDataValue::Distance(d) => pairs.push((1041, DxfValue::Real(*d))),
            XDataValue::ScaleFactor(s) => pairs.push((1042, DxfValue::Real(*s))),
            XDataValue::Integer16(n) => pairs.push((1070, DxfValue::Int(*n as i64))),
            XDataValue::Integer32(n) => pairs.push((1071, DxfValue::Int(*n as i64))),
            _ => {}
        }
    }
    pairs
}

pub fn dxf_to_xdata_record(app_name: &str, records: &[(i16, DxfValue)]) -> ExtendedDataRecord {
    let mut rec = ExtendedDataRecord::new(app_name);
    for (code, val) in records {
        match *code {
            1000 => {
                if let DxfValue::Str(s) = val {
                    rec.add_value(XDataValue::String(s.clone()));
                }
            }
            1002 => {
                if let DxfValue::Str(s) = val {
                    rec.add_value(XDataValue::ControlString(s.clone()));
                }
            }
            1003 => {
                if let DxfValue::Str(s) = val {
                    rec.add_value(XDataValue::LayerName(s.clone()));
                }
            }
            1004 => {
                if let DxfValue::Str(s) = val {
                    let mut bytes = Vec::new();
                    for chunk in s.trim().as_bytes().chunks_exact(2) {
                        if let Ok(hex) = std::str::from_utf8(chunk) {
                            if let Ok(b) = u8::from_str_radix(hex, 16) {
                                bytes.push(b);
                            }
                        }
                    }
                    rec.add_value(XDataValue::BinaryData(bytes));
                }
            }
            1005 => {
                let h_val = match val {
                    DxfValue::Handle(h) => *h,
                    DxfValue::Str(s) => u64::from_str_radix(s.trim(), 16).unwrap_or(0),
                    DxfValue::Int(n) => *n as u64,
                    _ => 0,
                };
                rec.add_value(XDataValue::Handle(Handle::new(h_val)));
            }
            1010 | 1011 | 1012 | 1013 => {
                if let DxfValue::Point(pt) = val {
                    rec.add_value(XDataValue::Point3D(Vector3::new(pt[0], pt[1], pt[2])));
                }
            }
            1040 => {
                if let Some(r) = dxf_to_f64(val) {
                    rec.add_value(XDataValue::Real(r));
                }
            }
            1041 => {
                if let Some(r) = dxf_to_f64(val) {
                    rec.add_value(XDataValue::Distance(r));
                }
            }
            1042 => {
                if let Some(r) = dxf_to_f64(val) {
                    rec.add_value(XDataValue::ScaleFactor(r));
                }
            }
            1070 => {
                if let Some(n) = dxf_to_i64(val) {
                    rec.add_value(XDataValue::Integer16(n as i16));
                }
            }
            1071 => {
                if let Some(n) = dxf_to_i64(val) {
                    rec.add_value(XDataValue::Integer32(n as i32));
                }
            }
            _ => {}
        }
    }
    rec
}

fn dxf_to_f64(val: &DxfValue) -> Option<f64> {
    match val {
        DxfValue::Real(r) => Some(*r),
        DxfValue::Int(n) => Some(*n as f64),
        DxfValue::Str(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

fn dxf_to_i64(val: &DxfValue) -> Option<i64> {
    match val {
        DxfValue::Int(n) => Some(*n),
        DxfValue::Real(r) => Some(*r as i64),
        DxfValue::Str(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

/// MTEXT background mask groups (entget / entmake / entmod).
#[path = "mtext_mask.rs"]
mod mtext_mask;

/// MTEXT direction groups (entget / entmake / entmod).
#[path = "mtext_direction.rs"]
mod mtext_direction;

/// SPLINE groups (entget / entmake / entmod).
#[path = "spline.rs"]
mod spline;

/// ELLIPSE groups (entget / entmake / entmod).
#[path = "ellipse.rs"]
mod ellipse;

/// RAY, XLINE, 3DFACE, LEADER, TOLERANCE, SOLID, and heavy POLYLINE codecs.
#[path = "dxf_entities.rs"]
mod dxf_entities;

/// HATCH groups (entget / entmake / entmod).
#[path = "hatch.rs"]
mod hatch;

/// HATCH boundaries from drawing objects, copies and changes.
#[path = "hatch_loops.rs"]
mod hatch_loops;

/// WIPEOUT groups (entget / entmake / entmod).
#[path = "wipeout.rs"]
mod wipeout;

/// MULTILEADER content groups (entget / entmod).
#[path = "mleader.rs"]
mod mleader;

/// Attributes of several lines (entget / entmake / entmod).
#[path = "mtext_attribute.rs"]
mod mtext_attribute;

/// Block definitions: their record, members, and making them.
#[path = "block_objects.rs"]
mod block_objects;

/// The box around an entity, for `vla-GetBoundingBox`.
#[path = "extents.rs"]
pub(crate) mod extents;

/// LWPOLYLINE widths: group 43 and the vertex widths.
#[path = "polyline_width.rs"]
mod polyline_width;

/// Arc length dimensions (`entmake` of ARC_DIMENSION).
#[path = "arc_dimension.rs"]
mod arc_dimension;

/// Dynamic blocks: their objects and the values of an insert.
#[path = "dynamic_blocks.rs"]
pub(crate) mod dynamic_blocks;
#[path = "layout_copy.rs"]
mod layout_copy;

#[path = "entity_header.rs"]
mod entity_header;
#[path = "setvar_rules.rs"]
mod setvar_rules;

/// `entmake` of STYLE, LTYPE, APPID and UCS records, and the space (groups
/// 67 and 410) an entity is made in.
#[path = "made_records.rs"]
mod made_records;

fn dxf_to_bool(val: &DxfValue) -> Option<bool> {
    match val {
        DxfValue::Int(n) => Some(*n != 0),
        DxfValue::Real(r) => Some(*r != 0.0),
        DxfValue::Str(s) => match s.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "t" | "on" | "yes" => Some(true),
            "0" | "false" | "nil" | "off" | "no" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// CETRANSPARENCY as `getvar` gives it: -1 ByLayer, -2 ByBlock, else a percent.
fn transparency_number(value: Transparency) -> i64 {
    if value.is_by_layer() {
        -1
    } else if value.is_by_block() {
        -2
    } else {
        (value.as_percent() * 100.0).round() as i64
    }
}

/// The standard lineweights, in hundredths of a millimetre.
const LINEWEIGHTS: [i64; 24] = [
    0, 5, 9, 13, 15, 18, 20, 25, 30, 35, 40, 50, 53, 60, 70, 80, 90, 100, 106, 120, 140, 158, 200, 211,
];

/// The integer `setvar` may give CELWEIGHT or CETRANSPARENCY; any other value is refused.
fn valid_number_var(key: &str, val: &DxfValue) -> Result<i64, String> {
    let n = match val {
        DxfValue::Int(n) => Some(*n),
        DxfValue::Real(r) if r.fract() == 0.0 => Some(*r as i64),
        _ => None,
    };
    let ok = match (key, n) {
        ("CELWEIGHT", Some(n)) => (-3..=-1).contains(&n) || LINEWEIGHTS.contains(&n),
        ("CETRANSPARENCY", Some(n)) => n == -1 || n == -2 || (0..=90).contains(&n),
        _ => true,
    };
    match n {
        Some(n) if ok => Ok(n),
        _ => Err(format!("{key}: invalid value {}", dxf_to_str(val))),
    }
}

/// DIMTXSTY: the header's dimension text style (by handle, which survives
/// a rename, then by name), else the current dimension style's, else
/// Standard.
fn dim_text_style_name(doc: &CadDocument) -> String {
    let h = &doc.header;
    let by_handle = |handle: Handle| {
        (!handle.is_null()).then(|| doc.text_styles.iter().find(|s| s.handle == handle).map(|s| s.name.clone())).flatten()
    };
    by_handle(h.dim_text_style_handle)
        .or_else(|| (!h.dim_text_style_name.is_empty()).then(|| h.dim_text_style_name.clone()))
        .or_else(|| {
            let ds = doc.dim_styles.get(&h.current_dimstyle_name)?;
            by_handle(ds.dimtxsty_handle).or_else(|| (!ds.dimtxsty.is_empty()).then(|| ds.dimtxsty.clone()))
        })
        .unwrap_or_else(|| "Standard".to_string())
}

pub(crate) fn read_header_var(doc: &CadDocument, key: &str) -> Option<DxfValue> {
    let h = &doc.header;
    match key {
        "CLAYER" => Some(DxfValue::Str(h.current_layer_name.clone())),
        "CELWEIGHT" => Some(DxfValue::Int(i64::from(h.current_line_weight))),
        "CETRANSPARENCY" => Some(DxfValue::Int(transparency_number(doc.current_entity_transparency()))),
        "CELTYPE" => Some(DxfValue::Str(h.current_linetype_name.clone())),
        "TEXTSTYLE" => Some(DxfValue::Str(h.current_text_style_name.clone())),
        "DIMSTYLE" => Some(DxfValue::Str(h.current_dimstyle_name.clone())),
        "DIMTXSTY" => Some(DxfValue::Str(dim_text_style_name(doc))),
        "CMLSTYLE" => Some(DxfValue::Str(h.multiline_style.clone())),
        "CTABLESTYLE" => Some(DxfValue::Str(h.current_table_style_name.clone())),
        "LTSCALE" => Some(DxfValue::Real(h.linetype_scale)),
        "CELTSCALE" => Some(DxfValue::Real(h.current_entity_linetype_scale)),
        "PDSIZE" => Some(DxfValue::Real(h.point_display_size)),
        "TEXTSIZE" => Some(DxfValue::Real(h.text_height)),
        "PDMODE" => Some(DxfValue::Int(h.point_display_mode as i64)),
        "ORTHOMODE" => Some(DxfValue::Int(i64::from(h.ortho_mode))),
        "FILLMODE" => Some(DxfValue::Int(i64::from(h.fill_mode))),
        "MIRRTEXT" => Some(DxfValue::Int(i64::from(h.mirror_text))),
        "ATTREQ" => Some(DxfValue::Int(i64::from(h.attribute_request))),
        "ATTDIA" => Some(DxfValue::Int(i64::from(h.attribute_dialog))),
        "DIMASSOC" => Some(DxfValue::Int(h.dimension_associativity as i64)),
        "ANGBASE" => Some(DxfValue::Real(h.angle_base)),
        "ANGDIR" => Some(DxfValue::Int(h.angle_direction as i64)),
        "REGENMODE" => Some(DxfValue::Int(i64::from(h.regen_mode))),
        "BLIPMODE" => Some(DxfValue::Int(i64::from(h.blip_mode))),
        "SPLFRAME" => Some(DxfValue::Int(i64::from(h.spline_frame))),
        "PLINEGEN" => Some(DxfValue::Int(i64::from(h.polyline_linetype_generation))),
        "PSLTSCALE" => Some(DxfValue::Int(i64::from(h.paper_space_linetype_scaling))),
        "DISPSILH" => Some(DxfValue::Int(i64::from(h.display_silhouette))),
        "WORLDVIEW" => Some(DxfValue::Int(i64::from(h.world_view))),
        "LIMCHECK" => Some(DxfValue::Int(i64::from(h.limit_check))),
        "DRAGMODE" => Some(DxfValue::Int(h.drag_mode as i64)),
        "LUNITS" => Some(DxfValue::Int(h.linear_unit_format as i64)),
        "LUPREC" => Some(DxfValue::Int(h.linear_unit_precision as i64)),
        "DIMSCALE" => Some(DxfValue::Real(h.dim_scale)),
        "DIMASZ" => Some(DxfValue::Real(h.dim_arrow_size)),
        "DIMEXO" => Some(DxfValue::Real(h.dim_ext_line_offset)),
        "DIMDLI" => Some(DxfValue::Real(h.dim_line_increment)),
        "DIMEXE" => Some(DxfValue::Real(h.dim_ext_line_extension)),
        "DIMRND" => Some(DxfValue::Real(h.dim_rounding)),
        "DIMDLE" => Some(DxfValue::Real(h.dim_line_extension)),
        "DIMTXT" => Some(DxfValue::Real(h.dim_text_height)),
        "DIMCEN" => Some(DxfValue::Real(h.dim_center_mark)),
        "DIMTSZ" => Some(DxfValue::Real(h.dim_tick_size)),
        "DIMLFAC" => Some(DxfValue::Real(h.dim_linear_scale)),
        "DIMTVP" => Some(DxfValue::Real(h.dim_text_vertical_pos)),
        "DIMGAP" => Some(DxfValue::Real(h.dim_line_gap)),
        "DIMZIN" => Some(DxfValue::Int(h.dim_zero_suppression as i64)),
        "DIMTAD" => Some(DxfValue::Int(h.dim_text_above as i64)),
        "DIMADEC" => Some(DxfValue::Int(h.dim_angular_decimal_places as i64)),
        "DIMDEC" => Some(DxfValue::Int(h.dim_decimal_places as i64)),
        "DIMAUNIT" => Some(DxfValue::Int(h.dim_angular_units as i64)),
        "DIMFRAC" => Some(DxfValue::Int(h.dim_fraction_format as i64)),
        "DIMLUNIT" => Some(DxfValue::Int(h.dim_linear_unit_format as i64)),
        "DIMTMOVE" => Some(DxfValue::Int(h.dim_text_movement as i64)),
        "DIMJUST" => Some(DxfValue::Int(h.dim_horizontal_justification as i64)),
        "DIMLWD" => Some(DxfValue::Int(h.dim_line_weight as i64)),
        "DIMLWE" => Some(DxfValue::Int(h.dim_ext_line_weight as i64)),
        "DIMTOL" => Some(DxfValue::Int(i64::from(h.dim_tolerance))),
        "DIMLIM" => Some(DxfValue::Int(i64::from(h.dim_limits))),
        "DIMTIH" => Some(DxfValue::Int(i64::from(h.dim_text_inside_horizontal))),
        "DIMTOH" => Some(DxfValue::Int(i64::from(h.dim_text_outside_horizontal))),
        "DIMALT" => Some(DxfValue::Int(i64::from(h.dim_alternate_units))),
        "DIMPOST" => Some(DxfValue::Str(h.dim_post.clone())),
        "AUNITS" => Some(DxfValue::Int(h.angular_unit_format as i64)),
        "AUPREC" => Some(DxfValue::Int(h.angular_unit_precision as i64)),
        "THICKNESS" => Some(DxfValue::Real(h.thickness)),
        "ELEVATION" => Some(DxfValue::Real(h.elevation)),
        "INSUNITS" => Some(DxfValue::Int(h.insertion_units as i64)),
        "SPLINETYPE" => Some(DxfValue::Int(h.spline_type as i64)),
        "ISOLINES" => Some(DxfValue::Int(h.isolines as i64)),
        "DIMASO" => Some(DxfValue::Int(i64::from(h.associate_dimensions))),
        "DIMSHO" => Some(DxfValue::Int(i64::from(h.update_dimensions_while_dragging))),
        "QTEXTMODE" => Some(DxfValue::Int(i64::from(h.quick_text_mode))),
        "PLIMCHECK" => Some(DxfValue::Int(i64::from(h.paper_space_limit_check))),
        "VISRETAIN" => Some(DxfValue::Int(i64::from(h.retain_xref_visibility))),
        "USRTIMER" => Some(DxfValue::Int(i64::from(h.user_timer))),
        "ATTMODE" => Some(DxfValue::Int(h.attribute_visibility as i64)),
        "COORDS" => Some(DxfValue::Int(h.coords_mode as i64)),
        "OSMODE" => Some(DxfValue::Int(h.object_snap_mode as i64)),
        "PICKSTYLE" => Some(DxfValue::Int(h.pick_style as i64)),
        "SPLINESEGS" => Some(DxfValue::Int(h.spline_segments as i64)),
        "SURFU" => Some(DxfValue::Int(h.surface_u_density as i64)),
        "SURFV" => Some(DxfValue::Int(h.surface_v_density as i64)),
        "SURFTYPE" => Some(DxfValue::Int(h.surface_type as i64)),
        "SHADEDGE" => Some(DxfValue::Int(h.shade_edge as i64)),
        "MAXACTVP" => Some(DxfValue::Int(h.max_active_viewports as i64)),
        "CMLJUST" => Some(DxfValue::Int(h.multiline_justification as i64)),
        "CMLSCALE" => Some(DxfValue::Real(h.multiline_scale)),
        "TEXTQLTY" => Some(DxfValue::Int(h.text_quality as i64)),
        "SORTENTS" => Some(DxfValue::Int(h.sort_entities as i64)),
        "HALOGAP" => Some(DxfValue::Int(h.halo_gap as i64)),
        "TRACEWID" => Some(DxfValue::Real(h.trace_width)),
        "SKETCHINC" => Some(DxfValue::Real(h.sketch_increment)),
        "SKPOLY" => Some(DxfValue::Int(h.sketch_type as i64)),
        "SKTOLERANCE" => Some(DxfValue::Real(h.sketch_tolerance)),
        _ => None,
    }
}

/// Making a dimension style current loads its values into the DIM* variables, as other
/// CAD programs do. A name the drawing does not have changes nothing.
fn load_dimstyle_into_header(doc: &mut CadDocument, name: &str) {
    let Some(ds) = doc.dim_styles.get(name).cloned() else {
        return;
    };
    let real = |v: f64| DxfValue::Real(v);
    let int = |v: i64| DxfValue::Int(v);
    let flag = |v: bool| DxfValue::Int(i64::from(v));
    let values = [
        ("DIMSCALE", real(ds.dimscale)),
        ("DIMASZ", real(ds.dimasz)),
        ("DIMEXO", real(ds.dimexo)),
        ("DIMDLI", real(ds.dimdli)),
        ("DIMEXE", real(ds.dimexe)),
        ("DIMRND", real(ds.dimrnd)),
        ("DIMDLE", real(ds.dimdle)),
        ("DIMTXT", real(ds.dimtxt)),
        ("DIMCEN", real(ds.dimcen)),
        ("DIMTSZ", real(ds.dimtsz)),
        ("DIMLFAC", real(ds.dimlfac)),
        ("DIMTVP", real(ds.dimtvp)),
        ("DIMGAP", real(ds.dimgap)),
        ("DIMZIN", int(i64::from(ds.dimzin))),
        ("DIMTAD", int(i64::from(ds.dimtad))),
        ("DIMADEC", int(i64::from(ds.dimadec))),
        ("DIMDEC", int(i64::from(ds.dimdec))),
        ("DIMAUNIT", int(i64::from(ds.dimaunit))),
        ("DIMFRAC", int(i64::from(ds.dimfrac))),
        ("DIMLUNIT", int(i64::from(ds.dimlunit))),
        ("DIMTMOVE", int(i64::from(ds.dimtmove))),
        ("DIMJUST", int(i64::from(ds.dimjust))),
        ("DIMLWD", int(i64::from(ds.dimlwd))),
        ("DIMLWE", int(i64::from(ds.dimlwe))),
        ("DIMTOL", flag(ds.dimtol)),
        ("DIMLIM", flag(ds.dimlim)),
        ("DIMTIH", flag(ds.dimtih)),
        ("DIMTOH", flag(ds.dimtoh)),
        ("DIMALT", flag(ds.dimalt)),
        ("DIMPOST", DxfValue::Str(ds.dimpost.clone())),
    ];
    for (key, value) in values {
        let _ = write_header_var(doc, key, &value);
    }
}

pub(crate) fn write_header_var(doc: &mut CadDocument, key: &str, val: &DxfValue) -> Option<DxfValue> {
    if key == "CETRANSPARENCY" {
        let n = valid_number_var(key, val).ok()?;
        doc.set_current_entity_transparency(match n {
            -1 => Transparency::BY_LAYER,
            -2 => Transparency::BY_BLOCK,
            percent => Transparency::from_percent(percent as f64 / 100.0),
        });
        return Some(DxfValue::Int(n));
    }
    if key == "CELWEIGHT" {
        let n = valid_number_var(key, val).ok()?;
        doc.header.current_line_weight = n as i16;
        return Some(DxfValue::Int(n));
    }
    if key == "CTABLESTYLE" {
        let name = crate::table_ops::style_named(doc, dxf_to_str(val).trim())?.name.clone();
        doc.header.current_table_style_name = name.clone();
        return Some(DxfValue::Str(name));
    }
    let h = &mut doc.header;
    match key {
        "CLAYER" => {
            if let DxfValue::Str(s) = val {
                h.current_layer_name = s.clone();
                Some(DxfValue::Str(s.clone()))
            } else {
                None
            }
        }
        "CELTYPE" => {
            if let DxfValue::Str(s) = val {
                h.current_linetype_name = s.clone();
                Some(DxfValue::Str(s.clone()))
            } else {
                None
            }
        }
        "TEXTSTYLE" => {
            if let DxfValue::Str(s) = val {
                h.current_text_style_name = s.clone();
                Some(DxfValue::Str(s.clone()))
            } else {
                None
            }
        }
        "DIMSTYLE" => {
            if let DxfValue::Str(s) = val {
                h.current_dimstyle_name = s.clone();
                load_dimstyle_into_header(doc, s);
                Some(DxfValue::Str(s.clone()))
            } else {
                None
            }
        }
        "CMLSTYLE" => {
            if let DxfValue::Str(s) = val {
                h.multiline_style = s.clone();
                Some(DxfValue::Str(s.clone()))
            } else {
                None
            }
        }
        "LTSCALE" => dxf_to_f64(val).filter(|&x| x.is_finite() && x > 0.0).map(|x| {
            h.linetype_scale = x;
            DxfValue::Real(x)
        }),
        "CELTSCALE" => dxf_to_f64(val).filter(|&x| x.is_finite() && x > 0.0).map(|x| {
            h.current_entity_linetype_scale = x;
            DxfValue::Real(x)
        }),
        "PDSIZE" => dxf_to_f64(val).map(|x| {
            h.point_display_size = x;
            DxfValue::Real(x)
        }),
        "TEXTSIZE" => dxf_to_f64(val).map(|x| {
            h.text_height = x;
            DxfValue::Real(x)
        }),
        "PDMODE" => dxf_to_i64(val).map(|x| {
            h.point_display_mode = x as i16;
            DxfValue::Int(x)
        }),
        "ORTHOMODE" => dxf_to_bool(val).map(|b| {
            h.ortho_mode = b;
            DxfValue::Int(i64::from(b))
        }),
        "FILLMODE" => dxf_to_bool(val).map(|b| {
            h.fill_mode = b;
            DxfValue::Int(i64::from(b))
        }),
        "MIRRTEXT" => dxf_to_bool(val).map(|b| {
            h.mirror_text = b;
            DxfValue::Int(i64::from(b))
        }),
        "ATTREQ" => dxf_to_bool(val).map(|b| {
            h.attribute_request = b;
            DxfValue::Int(i64::from(b))
        }),
        "ATTDIA" => dxf_to_bool(val).map(|b| {
            h.attribute_dialog = b;
            DxfValue::Int(i64::from(b))
        }),
        "DIMASSOC" => dxf_to_i64(val).map(|x| {
            h.dimension_associativity = x as i16;
            DxfValue::Int(x)
        }),
        "ANGBASE" => dxf_to_f64(val).map(|x| {
            h.angle_base = x;
            DxfValue::Real(x)
        }),
        "ANGDIR" => dxf_to_i64(val).map(|x| {
            h.angle_direction = x as i16;
            DxfValue::Int(x)
        }),
        "REGENMODE" => dxf_to_bool(val).map(|b| {
            h.regen_mode = b;
            DxfValue::Int(i64::from(b))
        }),
        "BLIPMODE" => dxf_to_bool(val).map(|b| {
            h.blip_mode = b;
            DxfValue::Int(i64::from(b))
        }),
        "SPLFRAME" => dxf_to_bool(val).map(|b| {
            h.spline_frame = b;
            DxfValue::Int(i64::from(b))
        }),
        "PLINEGEN" => dxf_to_bool(val).map(|b| {
            h.polyline_linetype_generation = b;
            DxfValue::Int(i64::from(b))
        }),
        "PSLTSCALE" => dxf_to_bool(val).map(|b| {
            h.paper_space_linetype_scaling = b;
            DxfValue::Int(i64::from(b))
        }),
        "DISPSILH" => dxf_to_bool(val).map(|b| {
            h.display_silhouette = b;
            DxfValue::Int(i64::from(b))
        }),
        "WORLDVIEW" => dxf_to_bool(val).map(|b| {
            h.world_view = b;
            DxfValue::Int(i64::from(b))
        }),
        "LIMCHECK" => dxf_to_bool(val).map(|b| {
            h.limit_check = b;
            DxfValue::Int(i64::from(b))
        }),
        "DRAGMODE" => dxf_to_i64(val).map(|x| {
            h.drag_mode = x as i16;
            DxfValue::Int(x)
        }),
        "LUNITS" => dxf_to_i64(val).map(|x| {
            h.linear_unit_format = x as i16;
            DxfValue::Int(x)
        }),
        "DIMSCALE" => dxf_to_f64(val).filter(|x| x.is_finite()).map(|x| {
            h.dim_scale = x;
            DxfValue::Real(x)
        }),
        "DIMASZ" => dxf_to_f64(val).filter(|x| x.is_finite()).map(|x| {
            h.dim_arrow_size = x;
            DxfValue::Real(x)
        }),
        "DIMEXO" => dxf_to_f64(val).filter(|x| x.is_finite()).map(|x| {
            h.dim_ext_line_offset = x;
            DxfValue::Real(x)
        }),
        "DIMDLI" => dxf_to_f64(val).filter(|x| x.is_finite()).map(|x| {
            h.dim_line_increment = x;
            DxfValue::Real(x)
        }),
        "DIMEXE" => dxf_to_f64(val).filter(|x| x.is_finite()).map(|x| {
            h.dim_ext_line_extension = x;
            DxfValue::Real(x)
        }),
        "DIMRND" => dxf_to_f64(val).filter(|x| x.is_finite()).map(|x| {
            h.dim_rounding = x;
            DxfValue::Real(x)
        }),
        "DIMDLE" => dxf_to_f64(val).filter(|x| x.is_finite()).map(|x| {
            h.dim_line_extension = x;
            DxfValue::Real(x)
        }),
        "DIMTXT" => dxf_to_f64(val).filter(|x| x.is_finite()).map(|x| {
            h.dim_text_height = x;
            DxfValue::Real(x)
        }),
        "DIMCEN" => dxf_to_f64(val).filter(|x| x.is_finite()).map(|x| {
            h.dim_center_mark = x;
            DxfValue::Real(x)
        }),
        "DIMTSZ" => dxf_to_f64(val).filter(|x| x.is_finite()).map(|x| {
            h.dim_tick_size = x;
            DxfValue::Real(x)
        }),
        "DIMLFAC" => dxf_to_f64(val).filter(|x| x.is_finite()).map(|x| {
            h.dim_linear_scale = x;
            DxfValue::Real(x)
        }),
        "DIMTVP" => dxf_to_f64(val).filter(|x| x.is_finite()).map(|x| {
            h.dim_text_vertical_pos = x;
            DxfValue::Real(x)
        }),
        "DIMGAP" => dxf_to_f64(val).filter(|x| x.is_finite()).map(|x| {
            h.dim_line_gap = x;
            DxfValue::Real(x)
        }),
        "DIMZIN" => dxf_to_i64(val).map(|x| {
            h.dim_zero_suppression = x as i16;
            DxfValue::Int(x)
        }),
        "DIMTAD" => dxf_to_i64(val).map(|x| {
            h.dim_text_above = x as i16;
            DxfValue::Int(x)
        }),
        "DIMADEC" => dxf_to_i64(val).map(|x| {
            h.dim_angular_decimal_places = x as i16;
            DxfValue::Int(x)
        }),
        "DIMDEC" => dxf_to_i64(val).map(|x| {
            h.dim_decimal_places = x as i16;
            DxfValue::Int(x)
        }),
        "DIMAUNIT" => dxf_to_i64(val).map(|x| {
            h.dim_angular_units = x as i16;
            DxfValue::Int(x)
        }),
        "DIMFRAC" => dxf_to_i64(val).map(|x| {
            h.dim_fraction_format = x as i16;
            DxfValue::Int(x)
        }),
        "DIMLUNIT" => dxf_to_i64(val).map(|x| {
            h.dim_linear_unit_format = x as i16;
            DxfValue::Int(x)
        }),
        "DIMTMOVE" => dxf_to_i64(val).map(|x| {
            h.dim_text_movement = x as i16;
            DxfValue::Int(x)
        }),
        "DIMJUST" => dxf_to_i64(val).map(|x| {
            h.dim_horizontal_justification = x as i16;
            DxfValue::Int(x)
        }),
        "DIMLWD" => dxf_to_i64(val).map(|x| {
            h.dim_line_weight = x as i16;
            DxfValue::Int(x)
        }),
        "DIMLWE" => dxf_to_i64(val).map(|x| {
            h.dim_ext_line_weight = x as i16;
            DxfValue::Int(x)
        }),
        "DIMTOL" => dxf_to_bool(val).map(|b| {
            h.dim_tolerance = b;
            DxfValue::Int(i64::from(b))
        }),
        "DIMLIM" => dxf_to_bool(val).map(|b| {
            h.dim_limits = b;
            DxfValue::Int(i64::from(b))
        }),
        "DIMTIH" => dxf_to_bool(val).map(|b| {
            h.dim_text_inside_horizontal = b;
            DxfValue::Int(i64::from(b))
        }),
        "DIMTOH" => dxf_to_bool(val).map(|b| {
            h.dim_text_outside_horizontal = b;
            DxfValue::Int(i64::from(b))
        }),
        "DIMALT" => dxf_to_bool(val).map(|b| {
            h.dim_alternate_units = b;
            DxfValue::Int(i64::from(b))
        }),
        "DIMPOST" => match val {
            DxfValue::Str(t) => {
                h.dim_post = t.clone();
                Some(DxfValue::Str(t.clone()))
            }
            _ => None,
        },
        "LUPREC" => dxf_to_i64(val).map(|x| {
            let clamped = (x as i16).clamp(0, 8);
            h.linear_unit_precision = clamped;
            DxfValue::Int(clamped as i64)
        }),
        "AUNITS" => dxf_to_i64(val).map(|x| {
            h.angular_unit_format = x as i16;
            DxfValue::Int(x)
        }),
        "AUPREC" => dxf_to_i64(val).map(|x| {
            let clamped = (x as i16).clamp(0, 8);
            h.angular_unit_precision = clamped;
            DxfValue::Int(clamped as i64)
        }),
        "THICKNESS" => dxf_to_f64(val).map(|x| {
            h.thickness = x;
            DxfValue::Real(x)
        }),
        "ELEVATION" => dxf_to_f64(val).map(|x| {
            h.elevation = x;
            DxfValue::Real(x)
        }),
        "INSUNITS" => dxf_to_i64(val).map(|x| {
            h.insertion_units = x as i16;
            DxfValue::Int(x)
        }),
        "SPLINETYPE" => dxf_to_i64(val).map(|x| {
            h.spline_type = x as i16;
            DxfValue::Int(x)
        }),
        "ISOLINES" => dxf_to_i64(val).map(|x| {
            let clamped = (x as i16).clamp(0, 2047);
            h.isolines = clamped;
            DxfValue::Int(clamped as i64)
        }),
        "DIMASO" => dxf_to_bool(val).map(|b| {
            h.associate_dimensions = b;
            DxfValue::Int(i64::from(b))
        }),
        "DIMSHO" => dxf_to_bool(val).map(|b| {
            h.update_dimensions_while_dragging = b;
            DxfValue::Int(i64::from(b))
        }),
        "QTEXTMODE" => dxf_to_bool(val).map(|b| {
            h.quick_text_mode = b;
            DxfValue::Int(i64::from(b))
        }),
        "PLIMCHECK" => dxf_to_bool(val).map(|b| {
            h.paper_space_limit_check = b;
            DxfValue::Int(i64::from(b))
        }),
        "VISRETAIN" => dxf_to_bool(val).map(|b| {
            h.retain_xref_visibility = b;
            DxfValue::Int(i64::from(b))
        }),
        "USRTIMER" => dxf_to_bool(val).map(|b| {
            h.user_timer = b;
            DxfValue::Int(i64::from(b))
        }),
        "ATTMODE" => dxf_to_i64(val).map(|x| {
            h.attribute_visibility = x as i16;
            DxfValue::Int(x)
        }),
        "COORDS" => dxf_to_i64(val).map(|x| {
            h.coords_mode = x as i16;
            DxfValue::Int(x)
        }),
        "OSMODE" => dxf_to_i64(val).map(|x| {
            h.object_snap_mode = x as i32;
            DxfValue::Int(x)
        }),
        "PICKSTYLE" => dxf_to_i64(val).map(|x| {
            h.pick_style = x as i16;
            DxfValue::Int(x)
        }),
        "SPLINESEGS" => dxf_to_i64(val).map(|x| {
            h.spline_segments = x as i16;
            DxfValue::Int(x)
        }),
        "SURFU" => dxf_to_i64(val).map(|x| {
            h.surface_u_density = x as i16;
            DxfValue::Int(x)
        }),
        "SURFV" => dxf_to_i64(val).map(|x| {
            h.surface_v_density = x as i16;
            DxfValue::Int(x)
        }),
        "SURFTYPE" => dxf_to_i64(val).map(|x| {
            h.surface_type = x as i16;
            DxfValue::Int(x)
        }),
        "SHADEDGE" => dxf_to_i64(val).map(|x| {
            h.shade_edge = x as i16;
            DxfValue::Int(x)
        }),
        "MAXACTVP" => dxf_to_i64(val).map(|x| {
            h.max_active_viewports = x as i16;
            DxfValue::Int(x)
        }),
        "CMLJUST" => dxf_to_i64(val).map(|x| {
            h.multiline_justification = x as i16;
            DxfValue::Int(x)
        }),
        "CMLSCALE" => dxf_to_f64(val).map(|x| {
            h.multiline_scale = x;
            DxfValue::Real(x)
        }),
        "TEXTQLTY" => dxf_to_i64(val).map(|x| {
            h.text_quality = x as i16;
            DxfValue::Int(x)
        }),
        "SORTENTS" => dxf_to_i64(val).map(|x| {
            h.sort_entities = x as i16;
            DxfValue::Int(x)
        }),
        "HALOGAP" => dxf_to_i64(val).map(|x| {
            h.halo_gap = x as i16;
            DxfValue::Int(x)
        }),
        "TRACEWID" => dxf_to_f64(val).map(|x| {
            h.trace_width = x;
            DxfValue::Real(x)
        }),
        "SKETCHINC" => dxf_to_f64(val).filter(|&x| x.is_finite() && x > 0.0).map(|x| {
            h.sketch_increment = x;
            DxfValue::Real(x)
        }),
        "SKPOLY" => dxf_to_i64(val).map(|x| {
            h.sketch_type = x as i16;
            DxfValue::Int(x)
        }),
        "SKTOLERANCE" => dxf_to_f64(val).map(|x| {
            h.sketch_tolerance = x;
            DxfValue::Real(x)
        }),
        _ => None,
    }
}

fn parse_cecolor_str(col_str: &str) -> Option<(Option<ocs_plugin_api::host::codec::types::Color>, String)> {
    let upper = col_str.trim().to_uppercase();
    match upper.as_str() {
        "RED" | "1" => Some((Some(ocs_plugin_api::host::codec::types::Color::from_index(1)), "1".to_string())),
        "YELLOW" | "2" => Some((Some(ocs_plugin_api::host::codec::types::Color::from_index(2)), "2".to_string())),
        "GREEN" | "3" => Some((Some(ocs_plugin_api::host::codec::types::Color::from_index(3)), "3".to_string())),
        "CYAN" | "4" => Some((Some(ocs_plugin_api::host::codec::types::Color::from_index(4)), "4".to_string())),
        "BLUE" | "5" => Some((Some(ocs_plugin_api::host::codec::types::Color::from_index(5)), "5".to_string())),
        "MAGENTA" | "6" => Some((Some(ocs_plugin_api::host::codec::types::Color::from_index(6)), "6".to_string())),
        "WHITE" | "7" => Some((Some(ocs_plugin_api::host::codec::types::Color::from_index(7)), "7".to_string())),
        "BYLAYER" | "256" => Some((Some(ocs_plugin_api::host::codec::types::Color::ByLayer), "BYLAYER".to_string())),
        "BYBLOCK" | "0" => Some((Some(ocs_plugin_api::host::codec::types::Color::ByBlock), "BYBLOCK".to_string())),
        other => {
            if let Ok(n) = other.parse::<i16>() {
                if (1..=255).contains(&n) {
                    return Some((Some(ocs_plugin_api::host::codec::types::Color::from_index(n)), n.to_string()));
                }
            }
            None
        }
    }
}

/// POLARANG is in degrees in the host and in radians here, as the other angles.
fn in_radians(key: &str, value: DxfValue) -> DxfValue {
    match value {
        DxfValue::Real(degrees) if key == "POLARANG" => DxfValue::Real(degrees.to_radians()),
        value => value,
    }
}

/// The host sends every number as a float and a point as "x,y,z" text;
/// `getvar` answers with the type the variable has, which the local table
/// knows: an integer variable gives an integer, a point variable a list.
fn typed_host_value(value: HostSettingValue, known: Option<&DxfValue>) -> DxfValue {
    match (value, known) {
        (HostSettingValue::Number(n), Some(DxfValue::Int(_))) if n.fract() == 0.0 => DxfValue::Int(n as i64),
        (HostSettingValue::Number(n), _) => DxfValue::Real(n),
        (HostSettingValue::Text(s), Some(DxfValue::Point(_))) => {
            let parts: Vec<f64> = s.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            match parts[..] {
                [x, y] => DxfValue::Point([x, y, 0.0]),
                [x, y, z] => DxfValue::Point([x, y, z]),
                _ => DxfValue::Str(s),
            }
        }
        (HostSettingValue::Text(s), _) => DxfValue::Str(s),
    }
}

/// A folder as the `...PREFIX` variables give it: ending in a separator.
fn folder_prefix(dir: &std::path::Path) -> String {
    let mut text = dir.to_string_lossy().into_owned();
    if !text.ends_with(['\\', '/']) {
        text.push(std::path::MAIN_SEPARATOR);
    }
    text
}

fn default_sysvars() -> HashMap<String, DxfValue> {
    let mut m = HashMap::new();
    let default_doc = CadDocument::new();
    for key in [
        "CLAYER", "CELTYPE", "TEXTSTYLE", "CMLSTYLE", "CTABLESTYLE", "LTSCALE", "CELTSCALE",
        "PDSIZE", "TEXTSIZE", "PDMODE", "ORTHOMODE", "FILLMODE", "MIRRTEXT",
        "ATTREQ", "ATTDIA", "DIMASSOC", "ANGBASE", "ANGDIR", "REGENMODE",
        "BLIPMODE", "SPLFRAME", "PLINEGEN", "PSLTSCALE", "DISPSILH", "WORLDVIEW",
        "LIMCHECK", "DRAGMODE", "LUNITS", "LUPREC",
        "DIMSCALE", "DIMASZ", "DIMEXO", "DIMDLI", "DIMEXE", "DIMRND", "DIMDLE",
        "DIMTXT", "DIMCEN", "DIMTSZ", "DIMLFAC", "DIMTVP", "DIMGAP", "DIMZIN",
        "DIMTAD", "DIMADEC", "DIMDEC", "DIMAUNIT", "DIMFRAC", "DIMLUNIT", "DIMTMOVE",
        "DIMJUST", "DIMLWD", "DIMLWE", "DIMTOL", "DIMLIM", "DIMTIH", "DIMTOH",
        "DIMALT", "DIMPOST", "AUNITS", "AUPREC",
        "THICKNESS", "ELEVATION", "INSUNITS", "SPLINETYPE", "ISOLINES",
        "DIMASO", "DIMSHO", "QTEXTMODE", "PLIMCHECK", "VISRETAIN", "USRTIMER",
        "ATTMODE", "COORDS", "OSMODE", "PICKSTYLE", "SPLINESEGS", "SURFU",
        "SURFV", "SURFTYPE", "SHADEDGE", "MAXACTVP", "CMLJUST", "CMLSCALE",
        "TEXTQLTY", "SORTENTS", "HALOGAP", "TRACEWID", "SKETCHINC", "SKPOLY",
        "SKTOLERANCE", "CELWEIGHT", "CETRANSPARENCY",
    ] {
        if let Some(v) = read_header_var(&default_doc, key) {
            m.insert(key.to_string(), v);
        }
    }
    // Settings of the program: the host answers for those it keeps, and this
    // gives them their type; the rest keep their value here (#5849).
    for (name, value) in [
        ("COMMANDLINEFADETIME", 2), ("CROSSINGAREACOLOR", 90), ("DGNFRAME", 1), ("DIMCLRD", 0),
        ("DIMCLRE", 0), ("DIMCLRT", 0), ("DWFFRAME", 1), ("DYNDIGRIP", 31), ("DYNDIVIS", 1),
        ("FRAME", 3), ("GRIDDISPLAY", 2), ("GRIPCOLOR", 160), ("GRIPHOT", 1), ("GRIPHOVER", 11),
        ("GRIPS", 2), ("IMAGEFRAME", 1), ("INSUNITSDEFSOURCE", 1), ("INSUNITSDEFTARGET", 1),
        ("LOGFILEMODE", 0), ("LWDEFAULT", 25), ("LWDISPLAY", 0), ("MBUTTONPAN", 1),
        ("MSLTSCALE", 1), ("NAVVCUBEOPACITY", 50), ("PDFFRAME", 1), ("PICKAUTO", 5),
        ("PICKDRAG", 2), ("POLARMODE", 0), ("PROJMODE", 1), ("SAVETIME", 10),
        ("SELECTIONAREA", 1), ("SELECTIONAREAOPACITY", 25), ("SELECTIONEFFECT", 1),
        ("SELECTIONEFFECTCOLOR", 0), ("SELECTIONPREVIEW", 3), ("SNAPISOPAIR", 0), ("SNAPTYPE", 0),
        ("STARTUP", 3), ("STATUSBAR", 1), ("TEXTFILL", 1), ("UCSICON", 3), ("UCSVP", 1),
        ("VIEWRES", 1000), ("WINDOWAREACOLOR", 150), ("WIPEOUTFRAME", 1), ("XCLIPFRAME", 0),
        ("ZOOMFACTOR", 60), ("ZOOMWHEEL", 0),
    ] {
        m.insert(name.into(), DxfValue::Int(value));
    }
    m.insert("FACETRES".into(), DxfValue::Real(0.5));
    m.insert("POLARANG".into(), DxfValue::Real(std::f64::consts::FRAC_PI_2));
    m.insert("SNAPUNIT".into(), DxfValue::Point([0.5, 0.5, 0.0]));
    m.insert("LOGFILEPATH".into(), DxfValue::Str(String::new()));
    // Additional standard CAD / OpenCAD Studio system variables
    m.insert("CECOLOR".into(), DxfValue::Str("BYLAYER".into()));
    m.insert("CMDECHO".into(), DxfValue::Int(1));
    m.insert("CTAB".into(), DxfValue::Str("Model".into()));
    m.insert("SNAPANG".into(), DxfValue::Real(0.0));
    m.insert("SNAPMODE".into(), DxfValue::Int(0));
    m.insert("GRIDMODE".into(), DxfValue::Int(1));
    m.insert("DYNMODE".into(), DxfValue::Int(3));
    m.insert("AUTOSNAP".into(), DxfValue::Int(63));
    m.insert("CIRCLERAD".into(), DxfValue::Real(0.0));
    m.insert("FILLETRAD".into(), DxfValue::Real(0.0));
    m.insert("CHAMFERA".into(), DxfValue::Real(0.0));
    m.insert("CHAMFERB".into(), DxfValue::Real(0.0));
    m.insert("CHAMFERC".into(), DxfValue::Real(0.0));
    m.insert("CHAMFERD".into(), DxfValue::Real(0.0));
    m.insert("CHAMMODE".into(), DxfValue::Int(0));
    m.insert("TRIMMODE".into(), DxfValue::Int(1));
    m.insert("OFFSETDIST".into(), DxfValue::Real(-1.0));
    m.insert("PLINEWID".into(), DxfValue::Real(0.0));
    m.insert("DONUTID".into(), DxfValue::Real(0.5));
    m.insert("DONUTOD".into(), DxfValue::Real(1.0));
    m.insert("POLYSIDES".into(), DxfValue::Int(4));
    // Without a drawing, the values of a new one (ISO-25); a drawing answers
    // with its own header.
    m.insert("DIMSCALE".into(), DxfValue::Real(1.0));
    m.insert("DIMTXT".into(), DxfValue::Real(2.5));
    m.insert("DIMASZ".into(), DxfValue::Real(2.5));
    m.insert("DIMEXO".into(), DxfValue::Real(0.625));
    m.insert("DIMEXE".into(), DxfValue::Real(1.25));
    m.insert("DIMGAP".into(), DxfValue::Real(0.625));
    m.insert("DIMDEC".into(), DxfValue::Int(4));
    m.insert("DIMZIN".into(), DxfValue::Int(8));
    m.insert("DIMSTYLE".into(), DxfValue::Str("Standard".into()));
    m.insert("LASTPOINT".into(), DxfValue::Point([0.0, 0.0, 0.0]));
    m.insert("VIEWCTR".into(), DxfValue::Point([0.0, 0.0, 0.0]));
    m.insert("VIEWSIZE".into(), DxfValue::Real(100.0));
    m.insert("SCREENSIZE".into(), DxfValue::Point([1600.0, 900.0, 0.0]));
    m.insert("LIMMIN".into(), DxfValue::Point([0.0, 0.0, 0.0]));
    m.insert("LIMMAX".into(), DxfValue::Point([420.0, 297.0, 0.0]));
    m.insert("EXTMIN".into(), DxfValue::Point([0.0, 0.0, 0.0]));
    m.insert("EXTMAX".into(), DxfValue::Point([0.0, 0.0, 0.0]));
    m.insert("INSBASE".into(), DxfValue::Point([0.0, 0.0, 0.0]));
    m.insert("HIGHLIGHT".into(), DxfValue::Int(1));
    m.insert("PICKFIRST".into(), DxfValue::Int(1));
    m.insert("PICKADD".into(), DxfValue::Int(2));
    m.insert("PICKBOX".into(), DxfValue::Int(3));
    m.insert("APERTURE".into(), DxfValue::Int(10));
    m.insert("CURSORSIZE".into(), DxfValue::Int(5));
    m.insert("GRIPSIZE".into(), DxfValue::Int(5));
    m.insert("GRIPOBJLIMIT".into(), DxfValue::Int(100));
    m.insert("DELOBJ".into(), DxfValue::Int(1));
    m.insert("EXPERT".into(), DxfValue::Int(0));
    m.insert("FILEDIA".into(), DxfValue::Int(1));
    m.insert("CMDDIA".into(), DxfValue::Int(1));
    m.insert("NOMUTT".into(), DxfValue::Int(0));
    m.insert("ERRNO".into(), DxfValue::Int(0));
    m.insert("CMDACTIVE".into(), DxfValue::Int(0));
    // Read by routines to pick a space, test the UCS or an undo group; the
    // host answers some of them live, the rest keep these values.
    m.insert("TILEMODE".into(), DxfValue::Int(1));
    m.insert("CVPORT".into(), DxfValue::Int(2));
    m.insert("MEASUREMENT".into(), DxfValue::Int(1));
    m.insert("MATCHMODE".into(), DxfValue::Int(0));
    m.insert("WORLDUCS".into(), DxfValue::Int(1));
    m.insert("UCSORG".into(), DxfValue::Point([0.0, 0.0, 0.0]));
    m.insert("UCSXDIR".into(), DxfValue::Point([1.0, 0.0, 0.0]));
    m.insert("UCSYDIR".into(), DxfValue::Point([0.0, 1.0, 0.0]));
    m.insert("VIEWDIR".into(), DxfValue::Point([0.0, 0.0, 1.0]));
    m.insert("TARGET".into(), DxfValue::Point([0.0, 0.0, 0.0]));
    m.insert("UNDOCTL".into(), DxfValue::Int(53));
    m.insert("PSTYLEMODE".into(), DxfValue::Int(1));
    m.insert("DIMANNO".into(), DxfValue::Int(0));
    m.insert("DYNPROMPT".into(), DxfValue::Int(1));
    m.insert("TEMPPREFIX".into(), DxfValue::Str(folder_prefix(&std::env::temp_dir())));
    let local = std::env::var_os("LOCALAPPDATA")
        .map(|d| std::path::PathBuf::from(d).join("OpenCADStudio"))
        .unwrap_or_else(crate::paths::ocs_config_dir);
    m.insert("ROAMABLEROOTPREFIX".into(), DxfValue::Str(folder_prefix(&crate::paths::ocs_config_dir())));
    m.insert("LOCALROOTPREFIX".into(), DxfValue::Str(folder_prefix(&local)));
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).unwrap_or_default();
    let documents = std::path::PathBuf::from(home).join("Documents");
    m.insert("MYDOCUMENTSPREFIX".into(), DxfValue::Str(documents.to_string_lossy().into_owned()));
    m.insert("ACADVER".into(), DxfValue::Str("24.0".into()));
    m.insert("DWGNAME".into(), DxfValue::Str("Drawing1.dwg".into()));
    m.insert("DWGPREFIX".into(), DxfValue::Str("".into()));
    m.insert("LOGINNAME".into(), DxfValue::Str("User".into()));
    m.insert("PLATFORM".into(), DxfValue::Str("OpenCAD Studio".into()));
    for i in 1..=5 {
        m.insert(format!("USERI{i}"), DxfValue::Int(0));
        m.insert(format!("USERR{i}"), DxfValue::Real(0.0));
        m.insert(format!("USERS{i}"), DxfValue::Str(String::new()));
    }
    m
}

fn parse_point_token(tok: &str, last_pt: Option<[f64; 3]>) -> Option<[f64; 3]> {
    let t = tok.trim();
    let is_relative = t.starts_with('@');
    let clean = if is_relative { &t[1..] } else { t };
    if is_relative && clean.is_empty() {
        return last_pt;
    }
    if clean.contains('<') {
        let parts: Vec<&str> = clean.split('<').collect();
        if parts.len() == 2 {
            let dist = parts[0].trim().parse::<f64>().ok()?;
            let angle_deg = parts[1].trim().parse::<f64>().ok()?;
            let angle_rad = angle_deg.to_radians();
            let x = dist * angle_rad.cos();
            let y = dist * angle_rad.sin();
            if is_relative {
                if let Some(base) = last_pt {
                    return Some([base[0] + x, base[1] + y, base[2]]);
                }
            }
            return Some([x, y, 0.0]);
        }
    }
    let parts: Vec<&str> = clean.split(',').collect();
    if parts.len() >= 2 {
        let x = parts[0].trim().parse::<f64>().ok()?;
        let y = parts[1].trim().parse::<f64>().ok()?;
        let z = if parts.len() >= 3 {
            parts[2].trim().parse::<f64>().unwrap_or(0.0)
        } else {
            0.0
        };
        if is_relative {
            if let Some(base) = last_pt {
                Some([base[0] + x, base[1] + y, base[2] + z])
            } else {
                Some([x, y, z])
            }
        } else {
            Some([x, y, z])
        }
    } else {
        None
    }
}

fn add_stream_entity(entity: EntityType) {
    if let Some(active) = active_interactive() {
        active.add_pending_entity(entity);
    } else {
        let _ = with_host(|h| {
            let layer = entity.common().layer.clone();
            if !layer.is_empty() && layer != "0" && !h.document().layers.contains(&layer) {
                let _ = h.add_layer(LayerConfig {
                    name: layer,
                    ..Default::default()
                });
            }
            h.add_entity(entity);
            h.set_dirty();
            h.bump_geometry();
        });
    }
}

/// Dimension style variables the plugin keeps in its header. The host's SETVAR lays them
/// over the current dimension style as overrides for the next dimensions.
const DIM_STYLE_SETVARS: &[&str] = &[
    "DIMSCALE", "DIMASZ", "DIMEXO", "DIMDLI", "DIMEXE", "DIMRND", "DIMDLE", "DIMTXT", "DIMCEN",
    "DIMTSZ", "DIMLFAC", "DIMTVP", "DIMGAP", "DIMZIN", "DIMTAD", "DIMADEC", "DIMDEC", "DIMAUNIT",
    "DIMFRAC", "DIMLUNIT", "DIMTMOVE", "DIMJUST", "DIMLWD", "DIMLWE", "DIMTOL", "DIMLIM",
    "DIMTIH", "DIMTOH", "DIMALT",
];

pub fn is_host_setvar_supported(key: &str) -> bool {
    DIM_STYLE_SETVARS.contains(&key) || matches!(
        key,
        "PERSPECTIVE"
            | "GRIDMODE"
            | "GRIDUNIT"
            | "CETRANSPARENCY"
            | "CELWEIGHT"
            | "LTSCALE"
            | "CELTSCALE"
            | "PDMODE"
            | "PDSIZE"
            | "TEXTSIZE"
            | "ORTHOMODE"
            | "FILLMODE"
            | "MIRRTEXT"
            | "DYNMODE"
            | "ZOOMWHEEL"
            | "ZOOMFACTOR"
            | "SHORTCUTMENU"
            | "SHORTCUTMENUDURATION"
            | "CURSORSIZE"
            | "PICKBOX"
            | "CURSORTYPE"
            | "SNAPANG"
            | "TEXTFILL"
            | "CLIPROMPTLINES"
            | "COMMANDLINEFADETIME"
            | "ATTREQ"
            | "ATTDIA"
            | "DIMASSOC"
            | "DIMCONTINUEMODE"
            | "ANGBASE"
            | "ANGDIR"
            | "REGENMODE"
            | "BLIPMODE"
            | "SPLFRAME"
            | "DELOBJ"
            | "SOLIDHIST"
            | "SHOWHIST"
            | "FILLETRAD"
            | "CHAMFERA"
            | "CHAMFERB"
            | "CHAMFERC"
            | "CHAMMODE"
            | "TRIMMODE"
            | "OFFSETDIST"
            | "POLYSIDES"
            | "CIRCLERAD"
            | "PLINEWID"
            | "PLINEGEN"
            | "PSLTSCALE"
            | "DISPSILH"
            | "WORLDVIEW"
            | "LIMCHECK"
            | "DRAGMODE"
            | "LUNITS"
            | "LUPREC"
            | "AUNITS"
            | "AUPREC"
            | "THICKNESS"
            | "ELEVATION"
            | "INSUNITS"
            | "SPLINETYPE"
            | "ISOLINES"
            | "DIMASO"
            | "DIMSHO"
            | "QTEXTMODE"
            | "PLIMCHECK"
            | "VISRETAIN"
            | "USRTIMER"
            | "ATTMODE"
            | "COORDS"
            | "OSMODE"
            | "PICKSTYLE"
            | "SPLINESEGS"
            | "SURFU"
            | "SURFV"
            | "SURFTYPE"
            | "SHADEDGE"
            | "MAXACTVP"
            | "CMLJUST"
            | "CMLSCALE"
            | "TEXTQLTY"
            | "SORTENTS"
            | "HALOGAP"
            | "TRACEWID"
            | "SKETCHINC"
            | "SKPOLY"
            | "SKTOLERANCE"
            | "DONUTID"
            | "DONUTOD"
            | "CENTEREXE"
            | "CENTERLAYER"
            | "CENTERLTYPE"
            | "CENTERLTSCALE"
            | "CENTERLTYPEFILE"
            | "CENTERCROSSSIZE"
            | "CENTERCROSSGAP"
            | "CENTERMARKEXE"
            | "COLORTHEME"
            | "SELECTIONAREA"
            | "SELECTIONAREAOPACITY"
            | "SELECTIONEFFECT"
            | "SELECTIONEFFECTCOLOR"
            | "WINDOWSAREACOLOR"
            | "WINDOWAREACOLOR"
            | "CROSSINGAREACOLOR"
            | "SELECTIONPREVIEW"
            | "GRIPSIZE"
            | "GRIPCOLOR"
            | "GRIPHOT"
            | "GRIPHOVER"
            | "GRIPOBJLIMIT"
            | "CONSTRAINTSOLVEMODE"
            | "CONSTRAINTINFER"
            | "CONSTRAINTBARDISPLAY"
            | "CONSTRAINTBARMODE"
            | "CONSTRAINTNAMEFORMAT"
            | "DYNCONSTRAINTDISPLAY"
            | "CCONSTRAINTFORM"
            | "FRAME"
            | "IMAGEFRAME"
            | "PDFFRAME"
            | "GEOMARKERVISIBILITY"
            | "DWFFRAME"
            | "DGNFRAME"
            | "XCLIPFRAME"
            | "WIPEOUTFRAME"
            | "PDFOSNAP"
            | "DWFOSNAP"
            | "DGNOSNAP"
            | "UOSNAP"
            | "FIELDDISPLAY"
            | "SURFACEASSOCIATIVITY"
            | "UCSORTHO"
            | "UCSVIEW"
            | "PDFIMPORTMODE"
            | "PDFIMPORTFILTER"
            | "PDFIMPORTLAYERS"
            | "PDFIMPORTIMAGEPATH"
            | "XDWGFADECTL"
            | "POINTCLOUDCLIPFRAME"
            | "POINTCLOUDDENSITY"
            | "POINTCLOUDPOINTSIZE"
            | "POINTCLOUDLOCK"
            | "POINTCLOUDAUTOUPDATE"
            | "POINTCLOUDBOUNDARY"
            | "POINTCLOUDRTDENSITY"
            | "POINTCLOUDLOD"
            | "POINTCLOUDPOINTMAX"
            | "POINTCLOUDVISRETAIN"
            | "POINTCLOUDSHADING"
            | "POINTCLOUDCACHESIZE"
            | "POINTCLOUD2DVSDISPLAY"
            | "POINTCLOUDLIGHTING"
            | "POINTCLOUDLIGHTSOURCE"
            | "POINTCLOUDPOINTMAXLEGACY"
    )
}

/// Sets a variable in the program without its command line: a reactor sets
/// variables while the user's command runs, which must go on (#6470).
fn set_in_place(host: &mut dyn HostApi, key: &str, value: &DxfValue) {
    let value = match value {
        DxfValue::Int(n) => HostSettingValue::Number(*n as f64),
        DxfValue::Real(n) => HostSettingValue::Number(*n),
        other => HostSettingValue::Text(dxf_to_str(other)),
    };
    let _ = host.set_system_variable(key, value);
}

/// Apply a system variable change to the live OpenCAD Studio host across IPC.
pub fn apply_host_sysvar(host: &mut dyn HostApi, key: &str, val: &DxfValue) -> Result<DxfValue, String> {
    match key {
        "CTAB" => {
            let layout_name = dxf_to_str(val).trim().to_string();
            if layout_name.is_empty() {
                return Err("CTAB requires a layout name".to_string());
            }
            host.table_operation(ocs_plugin_api::host::TableOperation::LayoutSetCurrent {
                name: layout_name.clone(),
            })?;
            Ok(DxfValue::Str(layout_name))
        }
        "CLAYER" => {
            let trimmed = dxf_to_str(val).trim().to_string();
            if trimmed.is_empty() {
                return Err("CLAYER requires a layer name".to_string());
            }
            if trimmed != "0" && !host.document().layers.contains(&trimmed) {
                let _ = host.add_layer(LayerConfig {
                    name: trimmed.clone(),
                    ..Default::default()
                });
            }
            let _ = host.set_system_variable("CLAYER", HostSettingValue::Text(trimmed.clone()));
            host.document_mut().header.current_layer_name = trimmed.clone();
            Ok(DxfValue::Str(trimmed))
        }
        "ANGBASE" => {
            // Scripts give the angle in radians; the SETVAR command reads degrees.
            let Some(rad) = dxf_to_f64(val).filter(|a| a.is_finite()) else {
                return Err("ANGBASE requires a numeric angle".to_string());
            };
            let _ = write_header_var(host.document_mut(), key, &DxfValue::Real(rad));
            set_in_place(host, key, &DxfValue::Real(rad.to_degrees()));
            Ok(DxfValue::Real(rad))
        }
        "CHAMFERD" | "POLARANG" => {
            // In radians here, in degrees in the SETVAR command, as ANGBASE.
            let Some(rad) = dxf_to_f64(val).filter(|a| a.is_finite()) else {
                return Err(format!("{key} requires a numeric angle"));
            };
            set_in_place(host, key, &DxfValue::Real(rad.to_degrees()));
            Ok(DxfValue::Real(rad))
        }
        "SNAPANG" => {
            if let Some(ang) = dxf_to_f64(val) {
                let _ = host.set_system_variable("SNAPANG", HostSettingValue::Number(ang));
                Ok(DxfValue::Real(ang))
            } else {
                Err("SNAPANG requires a numeric angle".to_string())
            }
        }
        "CECOLOR" => {
            let raw_str = dxf_to_str(val);
            if let Some((col_opt, canonical)) = parse_cecolor_str(&raw_str) {
                set_in_place(host, key, &DxfValue::Str(canonical.clone()));
                if let Some(c) = col_opt {
                    host.document_mut().header.current_entity_color = c;
                }
                Ok(DxfValue::Str(canonical))
            } else {
                Err(format!("Invalid CECOLOR value: {}", raw_str))
            }
        }
        "CELTYPE" => {
            let lt_name = dxf_to_str(val).trim().to_string();
            set_in_place(host, key, &DxfValue::Str(lt_name.clone()));
            host.document_mut().header.current_linetype_name = lt_name.clone();
            Ok(DxfValue::Str(lt_name))
        }
        "TEXTSTYLE" => {
            let style_name = dxf_to_str(val).trim().to_string();
            let _ = host.table_operation(ocs_plugin_api::host::TableOperation::StyleSetCurrent {
                kind: ocs_plugin_api::host::TableStyleKind::Text,
                name: style_name.clone(),
            });
            host.document_mut().header.current_text_style_name = style_name.clone();
            Ok(DxfValue::Str(style_name))
        }
        "DIMSTYLE" => {
            let style_name = dxf_to_str(val).trim().to_string();
            let _ = host.table_operation(ocs_plugin_api::host::TableOperation::StyleSetCurrent {
                kind: ocs_plugin_api::host::TableStyleKind::Dim,
                name: style_name.clone(),
            });
            host.document_mut().header.current_dimstyle_name = style_name.clone();
            load_dimstyle_into_header(host.document_mut(), &style_name);
            Ok(DxfValue::Str(style_name))
        }
        "CTABLESTYLE" => {
            let set = write_header_var(host.document_mut(), key, val)
                .ok_or_else(|| format!("Table style '{}' not found", dxf_to_str(val)))?;
            // The host also shows the current style in its ribbon.
            set_in_place(host, key, &set);
            Ok(set)
        }
        _ => {
            let mut final_val = val.clone();
            if let Some(updated) = write_header_var(host.document_mut(), key, val) {
                final_val = updated;
            }
            // Whatever the host answers for is the program's to change.
            if is_host_setvar_supported(key) || host.system_variable(key).is_some() {
                set_in_place(host, key, &final_val);
            }
            Ok(final_val)
        }
    }
}

/// What a script changed while it had a pick open. The host takes no edits during an
/// interactive step, so they are made when the command has ended.
struct DeferredEdits {
    ticket: u64,
    tab_id: u64,
    made: Vec<EntityType>,
    vars: Vec<(String, DxfValue)>,
    mods: Vec<(Handle, EntityType, Option<Vec<(String, Vec<(i16, DxfValue)>)>>)>,
    dels: Vec<Handle>,
    end_undo_group: bool,
    selection: Option<Vec<u64>>,
}

impl DeferredEdits {
    fn apply(self, host: &mut dyn HostApi) {
        if !self.made.is_empty() {
            let records: Vec<Vec<_>> = self
                .made
                .iter()
                .map(|e| e.common().extended_data.records().to_vec())
                .collect();
            let handles = made_records::add_all(host, self.made);
            // The host lists an application name in the drawing when xdata is written for it.
            for (handle, records) in handles.into_iter().zip(records) {
                if handle.is_null() {
                    continue;
                }
                for rec in records {
                    let _ = host.write_record(handle, rec);
                }
            }
        }
        // Keep only the last value written for each variable, in its final-write
        // position, so toggling a variable (e.g. DIMZIN) during an interactive run
        // does not replay redundant intermediate writes on the host.
        let mut seen_vars = std::collections::HashSet::new();
        let mut final_vars = Vec::with_capacity(self.vars.len());
        for (k, v) in self.vars.into_iter().rev() {
            if seen_vars.insert(k.to_ascii_uppercase()) {
                final_vars.push((k, v));
            }
        }
        for (k, v) in final_vars.into_iter().rev() {
            let _ = apply_host_sysvar(host, &k, &v);
        }
        if !self.mods.is_empty() {
            let mut xdata_followups = Vec::new();
            let mut entities = Vec::with_capacity(self.mods.len());
            for (handle, entity, xdata_apps) in self.mods {
                entities.push(entity);
                if let Some(apps) = xdata_apps {
                    xdata_followups.push((handle, apps));
                }
            }
            let _ = host.update_entities(entities);
            for (handle, apps) in xdata_followups {
                for (app_name, records) in apps {
                    if records.is_empty() {
                        let _ = host.remove_record(handle, &app_name);
                    } else {
                        let _ = host.write_record(handle, dxf_to_xdata_record(&app_name, &records));
                    }
                }
            }
        }
        if !self.dels.is_empty() {
            let _ = host.remove_entities(self.dels);
        }
        if self.end_undo_group {
            host.end_undo_group();
        }
        // Last: the edits above may make or erase members.
        if let Some(handles) = self.selection {
            let handles: Vec<Handle> = handles.into_iter().map(Handle::new).collect();
            let _ = host.set_selection(&handles);
        }
    }
}

static DEFERRED_EDITS: Mutex<Vec<DeferredEdits>> = Mutex::new(Vec::new());

fn has_deferred_edits(bridge: &Arc<Mutex<OpenCadRustBridge>>) -> bool {
    bridge.lock().unwrap_or_else(|e| e.into_inner()).has_edits()
}

/// Set the bridge's deferred edits, and the entities `made`, aside for `apply_deferred_edits`.
fn park_deferred_edits(
    bridge: &Arc<Mutex<OpenCadRustBridge>>,
    made: Vec<EntityType>,
) -> Option<u64> {
    park_edits_of(&mut bridge.lock().unwrap_or_else(|e| e.into_inner()), made)
}

impl OpenCadRustBridge {
    fn sync_undoctl_group_bit(&mut self) {
        let cur = match self.sysvars.get("UNDOCTL") {
            Some(DxfValue::Int(n)) => *n,
            _ => 53,
        };
        let next = if self.undo_mark_depth > 0 {
            cur | 8
        } else {
            cur & !8
        };
        self.sysvars.insert("UNDOCTL".into(), DxfValue::Int(next));
    }

    fn has_edits(&self) -> bool {
        !(self.deferred_setvars.is_empty()
            && self.deferred_entmods.is_empty()
            && self.deferred_entdels.is_empty()
            && !self.deferred_end_undo_group
            && self.deferred_selection.is_none())
    }

    /// Give the drawing back to the host in the middle of a routine that is
    /// at an input of its own: what it made and edited goes in, the input
    /// ends, and the routine waits until `LSPRESUME` drives it on with the
    /// host, where commands run at once and see what it made (#5215).
    /// False when it cannot: a dialog is open or handling an event, or no
    /// dispatch drove the routine.
    fn leave_input(&mut self) -> bool {
        let Some(active) = active_interactive() else {
            return false;
        };
        if active.coordinator.has_modal_dialog() || active.in_dialog_event() {
            return false;
        }
        let Some(driver) = INPUT_DRIVER.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return false;
        };
        let made = active.coordinator.take_entities_for_dispatch(true);
        let edits = park_edits_of(self, made);
        let ticket = NEXT_OUTPUT_TICKET.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        active.queue_command(format!("{RESUME_COMMAND} {ticket}"));
        let (wake, woken) = std::sync::mpsc::channel();
        WAITING_ROUTINES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((ticket, driver, wake));
        active.finish();
        set_active_interactive(None);
        if let Some(edits) = edits {
            apply_deferred_edits_later(edits, true);
        }
        let _ = woken.recv();
        self.invalidate_ent_next_cache();
        true
    }
}

fn park_edits_of(br: &mut OpenCadRustBridge, made: Vec<EntityType>) -> Option<u64> {
    if made.is_empty() && !br.has_edits() {
        return None;
    }
    let edits = DeferredEdits {
        ticket: NEXT_OUTPUT_TICKET.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        tab_id: crate::context::get_active_tab_id(),
        made,
        vars: std::mem::take(&mut br.deferred_setvars),
        mods: std::mem::take(&mut br.deferred_entmods),
        dels: std::mem::take(&mut br.deferred_entdels),
        end_undo_group: std::mem::take(&mut br.deferred_end_undo_group),
        selection: br.deferred_selection.take(),
    };
    br.deferred_entmods_index.clear();
    br.deferred_entdels_set.clear();
    let ticket = edits.ticket;
    DEFERRED_EDITS.lock().unwrap_or_else(|e| e.into_inner()).push(edits);
    Some(ticket)
}

fn take_deferred_edits(wanted: impl Fn(&DeferredEdits) -> bool) -> Vec<DeferredEdits> {
    let mut all = DEFERRED_EDITS.lock().unwrap_or_else(|e| e.into_inner());
    let (taken, left) = std::mem::take(&mut *all).into_iter().partition(wanted);
    *all = left;
    taken
}

/// Make the edits earlier commands left for this drawing. Every dispatch starts with this,
/// so no expression or command sees the drawing without them.
pub fn apply_deferred_edits(host: &mut dyn HostApi) {
    let tab = match host.tab_id() {
        0 => crate::context::get_active_tab_id(),
        tab => tab,
    };
    for edits in take_deferred_edits(|e| e.tab_id == tab) {
        edits.apply(host);
    }
}

/// Make the edits of `ticket` from outside a dispatch, unless one has made them by then.
/// `dispatched`: the command ends with a dispatch that makes them, so this is for when that
/// does not come.
fn apply_deferred_edits_later(ticket: u64, dispatched: bool) {
    if let Some(sender) = crate::context::get_global_sender() {
        std::thread::spawn(move || {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            // The host must be done with the interactive step.
            std::thread::sleep(Duration::from_millis(if dispatched { 3000 } else { 25 }));
            let wanted_tab = {
                let all = DEFERRED_EDITS.lock().unwrap_or_else(|e| e.into_inner());
                all.iter().find(|e| e.ticket == ticket).map(|e| e.tab_id)
            };
            let Some(wanted_tab) = wanted_tab else {
                return;
            };
            let current_tab = match sender.request(PluginRequest::GetTabId) {
                Ok(PluginResponse::TabId(tid)) => tid,
                _ => 0,
            };
            if wanted_tab != 0 && current_tab != 0 && current_tab != wanted_tab {
                // Another drawing tab is active; keep edits parked until `apply_deferred_edits`
                // runs on `wanted_tab`.
                return;
            }
            let mut host = crate::context::DebugHost::new(Some(sender));
            for edits in take_deferred_edits(|e| e.ticket == ticket) {
                edits.apply(&mut host);
            }
        });
    }
}

impl OpenCadRustBridge {
    pub fn new() -> Self {
        let mut dictionaries = HashMap::new();
        dictionaries.insert(lisp_cad::activex::DICT_ROOT_HANDLE, Vec::new());
        Self {
            executed_commands: Vec::new(),
            stream_state: None,
            current_color: None,
            sysvars: default_sysvars(),
            deferred_setvars: Vec::new(),
            deferred_entmods: Vec::new(),
            deferred_entmods_index: HashMap::new(),
            deferred_entdels: Vec::new(),
            deferred_entdels_set: std::collections::HashSet::new(),
            defer_host_dirty: false,
            host_geometry_dirty: std::sync::atomic::AtomicBool::new(false),
            write_batch: Mutex::new(HostWriteBatch::default()),
            registered_apps: Vec::new(),
            active_host_command: None,
            init_dia_flag: false,
            init_get_state: None,
            selection_sets: HashMap::new(),
            next_ss_handle: 1,
            previous_selection: Vec::new(),
            table_cursors: HashMap::new(),
            undo_mark_depth: 0,
            deferred_end_undo_group: false,
            deferred_selection: None,
            registry: registry_disk_path()
                .map(|p| lisp_cad::registry::RegistryStore::load_from_file(&p))
                .unwrap_or_default(),
            ldata: Vec::new(),
            table_obj_handles: HashMap::new(),
            table_obj_lookup: HashMap::new(),
            next_table_obj_seq: 1,
            dict_objects: HashMap::new(),
            dictionaries,
            dict_parents: HashMap::new(),
            dict_cursors: HashMap::new(),
            next_dict_obj_seq: 1,
            pending_block: None,
            pending_insert: None,
            pending_polyline: None,
            made_block_name: None,
            block_target: None,
            next_pending_seq: 1,
            pending_space: None,
            pending_insert_xdata: None,
            pending_polyline_xdata: None,
            ent_next_cache: Mutex::new(None),
        }
    }

    fn dict_path_for(&self, mut dict_handle: u64) -> Vec<String> {
        let mut parts = Vec::new();
        let mut depth = 0usize;
        while dict_handle != lisp_cad::activex::DICT_ROOT_HANDLE && depth < 32 {
            let Some((parent, name)) = self.dict_parents.get(&dict_handle) else {
                break;
            };
            parts.push(name.clone());
            dict_handle = *parent;
            depth += 1;
        }
        parts.reverse();
        parts
    }

    /// The entries of a dictionary made by scripts, or of one in the drawing.
    fn dict_entries(&self, dict_handle: u64) -> Option<Vec<(String, u64)>> {
        self.dictionaries.get(&dict_handle).cloned().or_else(|| {
            with_document(|doc| dynamic_blocks::entries(doc, dict_handle))
                .ok()
                .flatten()
        })
    }

    /// The drawing's own entries of the named object dictionary (ACAD_GROUP, ACAD_LAYOUT, ...)
    /// under their real handles, so `dictsearch` / `dictnext` / `entget` reach them. Read only:
    /// `dictadd` refuses a dictionary that scripts did not make. XRecords come from the host below.
    fn mirror_drawing_dictionaries(&mut self) {
        use ocs_plugin_api::host::document::objects::ObjectType;
        let drawing: Vec<(String, u64)> = with_document(|doc| {
            doc.named_objects_dictionary()
                .map(|nod| {
                    nod.entries
                        .iter()
                        .filter(|(_, h)| !matches!(doc.objects.get(h), Some(ObjectType::XRecord(_))))
                        .map(|(key, h)| (key.clone(), h.value()))
                        .collect()
                })
                .unwrap_or_default()
        })
        .unwrap_or_default();
        let list = self.dictionaries.entry(lisp_cad::activex::DICT_ROOT_HANDLE).or_default();
        for (key, h) in drawing {
            if !list.iter().any(|(k, _)| k.eq_ignore_ascii_case(&key)) {
                list.push((key, h));
            }
        }
    }

    fn hydrate_host_dict(&mut self, dict_handle: u64) {
        if dict_handle != lisp_cad::activex::DICT_ROOT_HANDLE
            && !self.dictionaries.contains_key(&dict_handle)
        {
            return;
        }
        if dict_handle == lisp_cad::activex::DICT_ROOT_HANDLE {
            self.mirror_drawing_dictionaries();
        }
        let path = self.dict_path_for(dict_handle);
        let path_refs: Vec<&str> = path.iter().map(|s| s.as_str()).collect();
        let host_items: Vec<(String, Vec<XRecordEntry>)> = with_host(|h| {
            let Ok(names) = h.list_xrecords(&path_refs) else {
                return Vec::new();
            };
            let mut out = Vec::new();
            for name in names {
                if let Ok(entries) = h.read_xrecord(&path_refs, &name) {
                    out.push((name, entries));
                }
            }
            out
        })
        .unwrap_or_default();

        if host_items.is_empty() {
            return;
        }

        for (name, entries) in host_items {
            let already = self
                .dictionaries
                .get(&dict_handle)
                .is_some_and(|list| list.iter().any(|(k, _)| k.eq_ignore_ascii_case(&name)));
            if already {
                continue;
            }
            let obj_h = lisp_cad::activex::DICT_OBJ_PREFIX | self.next_dict_obj_seq;
            self.next_dict_obj_seq += 1;
            let recs = xrecord_entries_to_dxf(obj_h, dict_handle, &entries);
            self.dict_objects.insert(obj_h, recs);
            self.dictionaries
                .entry(dict_handle)
                .or_default()
                .push((name.clone(), obj_h));
            self.dict_parents.insert(obj_h, (dict_handle, name));
        }
    }

    pub fn reset_stream(&mut self) {
        self.stream_state = None;
        self.active_host_command = None;
        self.init_dia_flag = false;
        self.invalidate_ent_next_cache();
    }

    fn invalidate_ent_next_cache(&self) {
        invalidate_ent_next_cache();
        if let Ok(mut guard) = self.ent_next_cache.lock() {
            *guard = None;
        }
    }

    fn current_ent_next_key() -> Option<EntNextKey> {
        let (doc_ptr, doc_blocks_len) = with_host(|h| {
            let doc = h.document();
            (doc as *const CadDocument as usize, doc.block_records.len())
        })
        .ok()?;
        let (pending_len, pending_last_handle) = active_interactive()
            .and_then(|bridge| {
                bridge
                    .coordinator
                    .pending_entities
                    .lock()
                    .ok()
                    .map(|list| (list.len(), list.last().map(|e| e.common().handle.value())))
            })
            .unwrap_or((0, None));
        Some(EntNextKey {
            doc_ptr,
            doc_blocks_len,
            pending_len,
            pending_last_handle,
            epoch: ENT_NEXT_EPOCH.load(std::sync::atomic::Ordering::Acquire),
        })
    }

    fn build_ent_next_cache(key: EntNextKey) -> EntNextCache {
        let mut handles: Vec<u64> = Vec::new();
        let mut index: HashMap<u64, usize> = HashMap::new();
        let mut last_main_handle: Option<u64> = None;
        // Each handle is listed once: a second listing would send ENTNEXT
        // back to the first one's successor, and a walk to nil never ends
        // (#5219).
        let push = |hv: u64, handles: &mut Vec<u64>, index: &mut HashMap<u64, usize>| {
            if let std::collections::hash_map::Entry::Vacant(slot) = index.entry(hv) {
                slot.insert(handles.len());
                handles.push(hv);
            }
        };
        let _ = with_host(|h| {
            let doc = h.document();
            let chains = attrib_chains(doc);
            let flat: std::collections::HashSet<u64> =
                chains.iter().flat_map(|c| c.flat.iter().copied()).collect();
            let chain_by_insert: HashMap<u64, usize> = chains
                .iter()
                .enumerate()
                .map(|(i, c)| (c.insert.value(), i))
                .collect();
            let layouts: std::collections::HashSet<u64> = doc
                .block_records
                .iter()
                .filter(|r| r.is_layout())
                .map(|r| r.handle.value())
                .collect();
            for ent in doc.entities() {
                let owner = ent.common().owner_handle.value();
                if owner != 0 && !layouts.contains(&owner) {
                    continue;
                }
                let hv = ent.common().handle.value();
                last_main_handle = Some(hv);
                if matches!(ent, EntityType::AttributeEntity(_)) && flat.contains(&hv) {
                    continue; // listed with its INSERT
                }
                push(hv, &mut handles, &mut index);
                if let EntityType::Insert(_) = ent {
                    // An INSERT's ATTRIBs and closing SEQEND follow it, as in a drawing database.
                    if let Some(&ci) = chain_by_insert.get(&hv) {
                        let c = &chains[ci];
                        for &ah in &c.attribs {
                            push(ah, &mut handles, &mut index);
                        }
                        push(c.seqend, &mut handles, &mut index);
                    }
                } else if matches!(ent, EntityType::Polyline2D(_) | EntityType::Polyline3D(_)) {
                    // A heavy POLYLINE's VERTEX entities and closing SEQEND follow it.
                    let mut children = Vec::new();
                    dxf_entities::push_polyline_children(ent, hv, &mut children);
                    for child in children {
                        push(child, &mut handles, &mut index);
                    }
                }
            }
        });
        if let Some(bridge) = active_interactive() {
            if let Ok(list) = bridge.coordinator.pending_entities.lock() {
                for ent in list.iter() {
                    let hv = ent.common().handle.value();
                    if !index.contains_key(&hv) {
                        push(hv, &mut handles, &mut index);
                        let mut children = Vec::new();
                        dxf_entities::push_polyline_children(ent, hv, &mut children);
                        for child in children {
                            push(child, &mut handles, &mut index);
                        }
                    }
                }
            }
        }
        EntNextCache {
            key,
            handles,
            index,
            last_main_handle,
        }
    }

    pub fn current_layer(&self) -> String {
        if let Ok(DxfValue::Str(s)) = self.get_var("CLAYER") {
            if !s.is_empty() {
                return s;
            }
        }
        "0".to_string()
    }

    /// Process command tokens through the streaming CAD state machine.
    /// Handles progressive (command ...) pipelines across multiple OpenCAD LISP calls
    /// (e.g. (command "_.LINE" p1) followed by loop of (command pi) and ending with (command "C")).
    pub fn process_stream_tokens(&mut self, tokens: &[&str]) -> bool {
        let mut handled_anything = false;
        let mut idx = 0;
        // What `@` is measured from, also by the next command.
        let mut last_point = match self.sysvars.get("LASTPOINT") {
            Some(DxfValue::Point(point)) => *point,
            _ => [0.0; 3],
        };
        let mut point = |token: &str| {
            let read = parse_point_token(token, Some(last_point))?;
            last_point = read;
            Some(read)
        };

        while idx < tokens.len() {
            let tok = tokens[idx].trim();
            if tok.is_empty() {
                idx += 1;
                continue;
            }

            let upper_verb = tok.trim_start_matches(|c| c == '_' || c == '.').to_uppercase();

            // 1. Check for command verb starting a new stream
            match upper_verb.as_str() {
                "COLOR" => {
                    if idx + 1 < tokens.len() {
                        let col_str = tokens[idx + 1].trim().to_uppercase();
                        if let Some((col_opt, canonical)) = parse_cecolor_str(&col_str) {
                            self.current_color = col_opt;
                            self.sysvars.insert("CECOLOR".into(), DxfValue::Str(canonical));
                        } else {
                            self.current_color = None;
                        }
                        idx += 2;
                    } else {
                        idx += 1;
                    }
                    handled_anything = true;
                    continue;
                }
                "LINE" => {
                    self.stream_state = Some(StreamState::Line { points: Vec::new() });
                    handled_anything = true;
                    idx += 1;
                    continue;
                }
                "CIRCLE" => {
                    self.stream_state = Some(StreamState::Circle { center: None });
                    handled_anything = true;
                    idx += 1;
                    continue;
                }
                "POINT" => {
                    self.stream_state = Some(StreamState::Point);
                    handled_anything = true;
                    idx += 1;
                    continue;
                }
                "RECTANG" | "RECTANGLE" => {
                    self.stream_state = Some(StreamState::Rectang {
                        fillet: 0.0,
                        first_corner: None,
                        awaiting_fillet: false,
                    });
                    handled_anything = true;
                    idx += 1;
                    continue;
                }
                "LAYER" | "-LAYER" => {
                    self.update_layer_sysvar_from_tokens(tokens, idx + 1);
                    self.stream_state = None;
                    idx = tokens.len();
                    continue;
                }
                _ => {}
            }

            let cur_layer = self.current_layer();

            // 2. Feed token to active stream state
            match &mut self.stream_state {
                Some(StreamState::Line { points }) => {
                    if tok.eq_ignore_ascii_case("C") || tok.eq_ignore_ascii_case("CLOSE") {
                        if points.len() >= 3 {
                            let first = points[0];
                            let last = *points.last().unwrap();
                            let mut line = Line::from_coords(
                                last[0], last[1], last[2],
                                first[0], first[1], first[2],
                            );
                            line.common.layer = cur_layer;
                            if let Some(col) = self.current_color {
                                line.common.color = col;
                            }
                            add_stream_entity(EntityType::Line(line));
                        }
                        self.stream_state = None;
                        handled_anything = true;
                    } else if tok.eq_ignore_ascii_case("ENTER") {
                        self.stream_state = None;
                        handled_anything = true;
                    } else if let Some(pt) = point(tok) {
                        if let Some(prev) = points.last() {
                            let mut line = Line::from_coords(
                                prev[0], prev[1], prev[2],
                                pt[0], pt[1], pt[2],
                            );
                            line.common.layer = cur_layer;
                            if let Some(col) = self.current_color {
                                line.common.color = col;
                            }
                            add_stream_entity(EntityType::Line(line));
                        }
                        points.push(pt);
                        handled_anything = true;
                    }
                }
                Some(StreamState::Circle { center }) => {
                    if tok.eq_ignore_ascii_case("ENTER") {
                        self.stream_state = None;
                        handled_anything = true;
                    } else if center.is_none() {
                        if let Some(pt) = point(tok) {
                            *center = Some(pt);
                            handled_anything = true;
                        }
                    } else {
                        let c = center.unwrap();
                        if let Ok(r) = tok.parse::<f64>() {
                            let mut circle = Circle::from_coords(c[0], c[1], c[2], r);
                            circle.common.layer = cur_layer;
                            if let Some(col) = self.current_color {
                                circle.common.color = col;
                            }
                            add_stream_entity(EntityType::Circle(circle));
                            self.stream_state = None;
                            handled_anything = true;
                        } else if let Some(pt2) = point(tok) {
                            let dx = pt2[0] - c[0];
                            let dy = pt2[1] - c[1];
                            let dz = pt2[2] - c[2];
                            let r = (dx * dx + dy * dy + dz * dz).sqrt();
                            let mut circle = Circle::from_coords(c[0], c[1], c[2], r);
                            circle.common.layer = cur_layer;
                            if let Some(col) = self.current_color {
                                circle.common.color = col;
                            }
                            add_stream_entity(EntityType::Circle(circle));
                            self.stream_state = None;
                            handled_anything = true;
                        }
                    }
                }
                Some(StreamState::Point) => {
                    if tok.eq_ignore_ascii_case("ENTER") {
                        self.stream_state = None;
                        handled_anything = true;
                    } else if let Some(pt) = point(tok) {
                        let mut drawn = Point::from_coords(pt[0], pt[1], pt[2]);
                        drawn.common.layer = cur_layer;
                        if let Some(col) = self.current_color {
                            drawn.common.color = col;
                        }
                        add_stream_entity(EntityType::Point(drawn));
                        self.stream_state = None;
                        handled_anything = true;
                    }
                }
                Some(StreamState::Rectang { fillet, first_corner, awaiting_fillet }) => {
                    if tok.eq_ignore_ascii_case("_NON") || tok.eq_ignore_ascii_case("NON") {
                        handled_anything = true;
                    } else if tok.eq_ignore_ascii_case("_F") || tok.eq_ignore_ascii_case("F") {
                        *awaiting_fillet = true;
                        handled_anything = true;
                    } else if *awaiting_fillet {
                        if let Ok(f) = tok.parse::<f64>() {
                            *fillet = f;
                        }
                        *awaiting_fillet = false;
                        handled_anything = true;
                    } else if first_corner.is_none() {
                        if let Some(pt) = point(tok) {
                            *first_corner = Some(pt);
                            handled_anything = true;
                        }
                    } else {
                        if let Some(pt2) = point(tok) {
                            let pt1 = first_corner.unwrap();
                            let r = *fillet;
                            let min_x = pt1[0].min(pt2[0]);
                            let max_x = pt1[0].max(pt2[0]);
                            let min_y = pt1[1].min(pt2[1]);
                            let max_y = pt1[1].max(pt2[1]);

                            let mut poly = LwPolyline::new();
                            poly.is_closed = true;
                            if r > 0.0 && (max_x - min_x) > 2.0 * r && (max_y - min_y) > 2.0 * r {
                                let b = (std::f64::consts::PI / 8.0).tan();
                                let mut v1 = LwVertex::new(Vector2::new(max_x - r, min_y)); v1.bulge = b;
                                let v2 = LwVertex::new(Vector2::new(max_x, min_y + r));
                                let mut v3 = LwVertex::new(Vector2::new(max_x, max_y - r)); v3.bulge = b;
                                let v4 = LwVertex::new(Vector2::new(max_x - r, max_y));
                                let mut v5 = LwVertex::new(Vector2::new(min_x + r, max_y)); v5.bulge = b;
                                let v6 = LwVertex::new(Vector2::new(min_x, max_y - r));
                                let mut v7 = LwVertex::new(Vector2::new(min_x, min_y + r)); v7.bulge = b;
                                let v8 = LwVertex::new(Vector2::new(min_x + r, min_y));
                                poly.vertices = vec![v1, v2, v3, v4, v5, v6, v7, v8];
                            } else {
                                poly.vertices = vec![
                                    LwVertex::new(Vector2::new(min_x, min_y)),
                                    LwVertex::new(Vector2::new(max_x, min_y)),
                                    LwVertex::new(Vector2::new(max_x, max_y)),
                                    LwVertex::new(Vector2::new(min_x, max_y)),
                                ];
                            }
                            poly.common.layer = cur_layer;
                            if let Some(col) = self.current_color {
                                poly.common.color = col;
                            }
                            add_stream_entity(EntityType::LwPolyline(poly));
                            self.stream_state = None;
                            handled_anything = true;
                        }
                    }
                }
                None => {
                    // No active stream and not a stream verb
                    break;
                }
            }

            idx += 1;
        }

        if handled_anything {
            self.sysvars.insert("LASTPOINT".into(), DxfValue::Point(last_point));
        }
        handled_anything
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedSsgetMode {
    pub primary: String,        // "", "X", "W", "C", "WP", "CP", "F", "P", "L", "I"
    pub reject_locked: bool,    // :L
    pub single_select: bool,    // :S
    pub allow_duplicates: bool, // :D
    pub pickbox_select: bool,   // :E
    pub point_only: bool,       // :+ or +. or +
    pub nested: bool,           // :N
    pub subentity: bool,        // :U
    pub viewport: bool,         // :V
}

pub fn parse_ssget_mode(mode: &str) -> ParsedSsgetMode {
    let mut parsed = ParsedSsgetMode::default();
    let upper = mode.to_uppercase();
    let trimmed = upper.trim();

    // Check modifier flags anywhere in string
    if trimmed.contains(":L") {
        parsed.reject_locked = true;
    }
    if trimmed.contains(":S") {
        parsed.single_select = true;
    }
    if trimmed.contains(":D") {
        parsed.allow_duplicates = true;
    }
    if trimmed.contains(":E") {
        parsed.pickbox_select = true;
    }
    if trimmed.contains(":N") {
        parsed.nested = true;
    }
    if trimmed.contains(":U") {
        parsed.subentity = true;
    }
    if trimmed.contains(":V") {
        parsed.viewport = true;
    }
    if trimmed.contains("+.") || trimmed.contains(":+") || trimmed.starts_with('+') {
        parsed.point_only = true;
    }

    // Now extract primary mode:
    // Remove all colon-prefixed modifier tokens and leading underscores/plus signs
    let mut remaining = trimmed.trim_start_matches('_').to_string();
    for token in &[":L", ":S", ":D", ":E", ":N", ":U", ":V", ":+", "+.", "+"] {
        remaining = remaining.replace(token, "");
    }
    remaining = remaining.trim_matches(|c| c == ':' || c == '_' || c == ' ' || c == '+').to_string();

    // Match primary selection method (longest match first: "WP", "CP", "BOX" before single letters)
    if remaining == "WP" {
        parsed.primary = "WP".to_string();
    } else if remaining == "CP" {
        parsed.primary = "CP".to_string();
    } else if remaining == "BOX" || remaining == "B" {
        parsed.primary = "BOX".to_string();
    } else if remaining == "W" {
        parsed.primary = "W".to_string();
    } else if remaining == "C" {
        parsed.primary = "C".to_string();
    } else if remaining == "F" {
        parsed.primary = "F".to_string();
    } else if remaining == "P" {
        parsed.primary = "P".to_string();
    } else if remaining == "L" {
        parsed.primary = "L".to_string();
    } else if remaining == "I" {
        parsed.primary = "I".to_string();
    } else if remaining == "X" {
        parsed.primary = "X".to_string();
    } else if remaining == "A" {
        parsed.primary = "A".to_string();
    } else {
        parsed.primary = String::new(); // Interactive selection
    }

    parsed
}

fn extract_xdata_apps(elist: &[(i16, DxfValue)]) -> Option<Vec<(String, Vec<(i16, DxfValue)>)>> {
    elist.iter().find(|(code, _)| *code == -3).and_then(|(_, val)| {
        if let DxfValue::XData(apps) = val {
            Some(apps.clone())
        } else {
            None
        }
    })
}

fn apply_xdata_apps(
    common: &mut ocs_plugin_api::host::codec::entities::EntityCommon,
    apps: &[(String, Vec<(i16, DxfValue)>)],
) {
    for (app_name, records) in apps {
        if records.is_empty() {
            common.extended_data.remove_record(app_name);
        } else {
            let rec = dxf_to_xdata_record(app_name, records);
            common.extended_data.upsert_record(rec);
        }
    }
}

fn normalize_dxf_normal(elist: &[(i16, DxfValue)]) -> Option<Vector3> {
    let n = elist.iter().rev().find_map(|(c, v)| match v {
        DxfValue::Point(p) if *c == 210 => Some(*p),
        _ => None,
    })?;
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len > 1e-12 && len.is_finite() {
        Some(Vector3::new(n[0] / len, n[1] / len, n[2] / len))
    } else {
        None
    }
}

fn append_xdata_dxf(
    dxf: &mut Vec<(i16, DxfValue)>,
    common: &ocs_plugin_api::host::codec::entities::EntityCommon,
    h: Handle,
    app_list: Option<&[String]>,
    host_opt: Option<&dyn HostApi>,
) {
    if let Some(apps) = app_list {
        // Each name is a wildcard pattern ("*", "MY*", "A,B"); records keep their order.
        let mut xdata_apps: Vec<(String, Vec<(i16, DxfValue)>)> = Vec::new();
        for rec in common.extended_data.records() {
            if apps.iter().any(|p| lisp_cad::dxf_wildcard_match(&rec.application_name, p))
                && !xdata_apps
                    .iter()
                    .any(|(n, _)| n.eq_ignore_ascii_case(&rec.application_name))
            {
                xdata_apps.push((rec.application_name.clone(), xdata_record_to_dxf(rec)));
            }
        }
        for app_name in apps {
            if xdata_apps
                .iter()
                .any(|(n, _)| n.eq_ignore_ascii_case(app_name))
            {
                continue;
            }
            if let Some(rec) = host_opt.and_then(|host| host.read_record(h, app_name)) {
                if !xdata_apps
                    .iter()
                    .any(|(n, _)| n.eq_ignore_ascii_case(&rec.application_name))
                {
                    xdata_apps.push((rec.application_name.clone(), xdata_record_to_dxf(rec)));
                }
            } else if let Some(rec) = common.extended_data.get_record(app_name) {
                xdata_apps.push((rec.application_name.clone(), xdata_record_to_dxf(rec)));
            }
        }
        if !xdata_apps.is_empty() {
            dxf.push((-3, DxfValue::XData(xdata_apps)));
        }
    }
}

fn push_common_dxf_groups(
    list: &mut Vec<(i16, DxfValue)>,
    common: &ocs_plugin_api::host::codec::entities::EntityCommon,
) {
    if !common.linetype.is_empty() && !common.linetype.eq_ignore_ascii_case("BYLAYER") {
        list.push((6, DxfValue::Str(common.linetype.clone())));
    }
    match common.color {
        ocs_plugin_api::host::codec::types::Color::Index(idx) => {
            list.push((62, DxfValue::Int(idx as i64)));
        }
        ocs_plugin_api::host::codec::types::Color::ByBlock => {
            list.push((62, DxfValue::Int(0)));
        }
        _ => {}
    }
    if let Some(rgb) = common.color.to_true_color_value() {
        list.push((420, DxfValue::Int(rgb as i64)));
        if let Some(name) = &common.color_name {
            list.push((430, DxfValue::Str(name.clone())));
        }
    }
    if common.line_weight != ocs_plugin_api::host::codec::types::LineWeight::ByLayer {
        list.push((370, DxfValue::Int(common.line_weight.value() as i64)));
    }
    if (common.linetype_scale - 1.0).abs() > 1e-12 {
        list.push((48, DxfValue::Real(common.linetype_scale)));
    }
    if common.invisible {
        list.push((60, DxfValue::Int(1)));
    }
    let alpha = common.transparency.to_dxf_value();
    if alpha != 0 {
        list.push((440, DxfValue::Int(alpha as i64)));
    }
}

fn apply_common_dxf_groups(
    common: &mut ocs_plugin_api::host::codec::entities::EntityCommon,
    elist: &[(i16, DxfValue)],
) {
    for (code, val) in elist {
        match *code {
            8 => {
                if let DxfValue::Str(layer) = val {
                    if !layer.trim().is_empty() {
                        common.layer = layer.clone();
                    }
                }
            }
            6 => {
                if let DxfValue::Str(lt) = val {
                    common.linetype = if lt.eq_ignore_ascii_case("BYLAYER") {
                        String::new()
                    } else {
                        lt.clone()
                    };
                    common.linetype_handle = None;
                }
            }
            48 => {
                if let Some(x) = dxf_to_f64(val) {
                    common.linetype_scale = x;
                }
            }
            370 => {
                if let Some(n) = dxf_to_i64(val) {
                    common.line_weight =
                        ocs_plugin_api::host::codec::types::LineWeight::from_value(n as i16);
                }
            }
            60 => {
                if let Some(n) = dxf_to_i64(val) {
                    common.invisible = n != 0;
                }
            }
            440 => {
                if let Some(n) = dxf_to_i64(val) {
                    common.transparency =
                        ocs_plugin_api::host::codec::types::Transparency::from_alpha_value(n as u32);
                }
            }
            62 => {
                if let Some(color_idx) = dxf_to_i64(val) {
                    common.color = if color_idx == 256 {
                        ocs_plugin_api::host::codec::types::Color::ByLayer
                    } else if color_idx == 0 {
                        ocs_plugin_api::host::codec::types::Color::ByBlock
                    } else {
                        ocs_plugin_api::host::codec::types::Color::from_index(
                            color_idx.abs() as i16,
                        )
                    };
                }
            }
            _ => {}
        }
    }
    // Apply TrueColor (420) after ACI (62) so TrueColor always wins when both are supplied.
    for (code, val) in elist {
        if *code == 420 {
            if let Some(rgb) = dxf_to_i64(val) {
                common.color =
                    ocs_plugin_api::host::codec::types::Color::from_true_color_value(rgb as i32);
            }
        }
    }
    // The color book name belongs to the color given with it.
    if elist.iter().any(|(code, _)| matches!(code, 62 | 420)) {
        let name = elist.iter().find_map(|(code, val)| match val {
            DxfValue::Str(name) if *code == 430 && !name.is_empty() => Some(name.clone()),
            _ => None,
        });
        if common.color_name != name {
            common.color_name = name;
        }
    }
}

fn entity_to_dxf_with_xdata(
    ent: &EntityType,
    h: Handle,
    app_list: Option<&[String]>,
    host_opt: Option<&dyn HostApi>,
) -> Vec<(i16, DxfValue)> {
    let mut dxf = entity_to_dxf(ent);
    append_xdata_dxf(&mut dxf, ent.common(), h, app_list, host_opt);
    dxf
}

/// The justification groups of a text: 72 and 73, the point of 11, and where the text stands
/// once they are set. A justified text stands at 11, so a new 11 without a 10 takes it along.
fn justified_points(
    elist: &[(i16, DxfValue)],
    justified: bool,
    insertion: Vector3,
    alignment: Option<Vector3>,
) -> (Vector3, Option<Vector3>) {
    let point = |wanted: i16| {
        elist.iter().rev().find_map(|(code, val)| match val {
            DxfValue::Point(p) if *code == wanted => Some(Vector3::new(p[0], p[1], p[2])),
            _ => None,
        })
    };
    let given = point(10);
    let mut insertion_new = given.unwrap_or(insertion);
    if !justified {
        return (insertion_new, None);
    }
    let alignment_new = point(11).or(alignment).unwrap_or(insertion_new);
    if let Some(old) = alignment {
        if given.is_none() || given == Some(insertion) {
            insertion_new.x = insertion.x + alignment_new.x - old.x;
            insertion_new.y = insertion.y + alignment_new.y - old.y;
            insertion_new.z = insertion.z + alignment_new.z - old.z;
        }
    }
    (insertion_new, Some(alignment_new))
}

fn apply_elist_to_text(t: &mut CadText, elist: &[(i16, DxfValue)]) {
    use ocs_plugin_api::host::codec::entities::{TextHorizontalAlignment as H, TextVerticalAlignment as V};
    for (code, val) in elist {
        match (*code, val) {
            (1, DxfValue::Str(s)) => t.value = s.clone(),
            (7, DxfValue::Str(s)) => t.style = s.clone(),
            (210, DxfValue::Point(p)) => t.normal = Vector3::new(p[0], p[1], p[2]),
            (39 | 40 | 41 | 50 | 51, v) => {
                if let Some(r) = dxf_to_f64(v) {
                    match *code {
                        39 => t.thickness = r,
                        40 => t.height = r,
                        41 => t.width_factor = r,
                        50 => t.rotation = r,
                        _ => t.oblique_angle = r,
                    }
                }
            }
            (71 | 72 | 73, v) => {
                if let Some(n) = dxf_to_i64(v) {
                    match *code {
                        71 => t.generation_flags = n as i16,
                        72 => {
                            t.horizontal_alignment = match n {
                                1 => H::Center,
                                2 => H::Right,
                                3 => H::Aligned,
                                4 => H::Middle,
                                5 => H::Fit,
                                _ => H::Left,
                            }
                        }
                        _ => {
                            t.vertical_alignment = match n {
                                1 => V::Bottom,
                                2 => V::Middle,
                                3 => V::Top,
                                _ => V::Baseline,
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let justified = t.horizontal_alignment != H::Left || t.vertical_alignment != V::Baseline;
    (t.insertion_point, t.alignment_point) =
        justified_points(elist, justified, t.insertion_point, t.alignment_point);
}

/// Group codes of an ATTDEF (entmake and entmod).
fn apply_elist_to_attdef(
    a: &mut ocs_plugin_api::host::codec::entities::AttributeDefinition,
    elist: &[(i16, DxfValue)],
) {
    let parts = mtext_attribute::split(&mut *a, elist);
    let elist = parts.own.as_slice();
    use ocs_plugin_api::host::codec::entities::{
        AttributeFlags, HorizontalAlignment, VerticalAlignment,
    };
    let is_justified = |a: &ocs_plugin_api::host::codec::entities::AttributeDefinition| {
        a.horizontal_alignment != HorizontalAlignment::Left
            || a.vertical_alignment != VerticalAlignment::Baseline
    };
    let was_justified = is_justified(a);
    for (code, val) in elist {
        match (*code, val) {
            (1, DxfValue::Str(s)) => a.default_value = s.clone(),
            (2, DxfValue::Str(s)) => a.tag = s.clone(),
            (3, DxfValue::Str(s)) => a.prompt = s.clone(),
            (7, DxfValue::Str(s)) => a.text_style = s.clone(),
            (210, DxfValue::Point(p)) => a.normal = Vector3::new(p[0], p[1], p[2]),
            (39 | 40 | 41 | 50 | 51, v) => {
                if let Some(r) = dxf_to_f64(v) {
                    match *code {
                        39 => a.thickness = r,
                        40 => a.height = r,
                        41 => a.width_factor = r,
                        50 => a.rotation = r,
                        _ => a.oblique_angle = r,
                    }
                }
            }
            (70..=74 | 280, v) => {
                if let Some(n) = dxf_to_i64(v) {
                    match *code {
                        70 => a.flags = AttributeFlags::from_bits(n as i32),
                        71 => a.text_generation_flags = n as i16,
                        72 => a.horizontal_alignment = HorizontalAlignment::from_value(n as i16),
                        73 => a.field_length = n as i16,
                        74 => a.vertical_alignment = VerticalAlignment::from_value(n as i16),
                        // A version number can come first with the same code; the lock is the last.
                        _ => a.lock_position = n != 0,
                    }
                }
            }
            _ => {}
        }
    }
    let (insertion, alignment) = justified_points(
        elist,
        is_justified(a),
        a.insertion_point,
        was_justified.then_some(a.alignment_point),
    );
    a.insertion_point = insertion;
    if let Some(point) = alignment {
        a.alignment_point = point;
    }
    mtext_attribute::finish(a, &parts);
}

/// The ATTDEF an entmake list describes. The host refuses a bad one without a message.
fn attdef_from_elist(elist: &[(i16, DxfValue)]) -> Result<EntityType, String> {
    let mut a = ocs_plugin_api::host::codec::entities::AttributeDefinition::new(
        String::new(),
        String::new(),
        String::new(),
    );
    apply_elist_to_attdef(&mut a, elist);
    if a.tag.is_empty() || a.tag.contains(char::is_whitespace) {
        return Err("entmake ATTDEF needs a tag without spaces (group 2)".into());
    }
    if !(a.height.is_finite() && a.height > 0.0) {
        return Err("entmake ATTDEF needs a height above 0 (group 40)".into());
    }
    Ok(EntityType::AttributeDefinition(Box::new(a)))
}

fn apply_elist_to_mtext(mt: &mut MText, elist: &[(i16, DxfValue)]) {
    mtext_mask::apply(mt, elist);
    mtext_direction::apply(mt, elist);
    let before = (
        mt.value.clone(),
        mt.style.clone(),
        mt.height,
        mt.rectangle_width,
        mt.line_spacing_factor,
        mt.line_spacing_style,
    );
    let mut text_chunks = String::new();
    let mut saw_g3 = false;
    let mut first_g1: Option<String> = None;
    for (code, val) in elist {
        match (*code, val) {
            (3, DxfValue::Str(s)) => {
                text_chunks.push_str(s);
                saw_g3 = true;
            }
            (1, DxfValue::Str(s)) => {
                if first_g1.is_none() {
                    first_g1 = Some(s.clone());
                }
            }
            (7, DxfValue::Str(s)) => mt.style = s.clone(),
            (10, DxfValue::Point(p)) => mt.insertion_point = Vector3::new(p[0], p[1], p[2]),
            (40 | 41 | 44, v) => {
                if let Some(r) = dxf_to_f64(v) {
                    match *code {
                        40 => mt.height = r,
                        41 => mt.rectangle_width = r,
                        _ => mt.line_spacing_factor = r,
                    }
                }
            }
            (71, v) => {
                if let Some(n @ 1..=9) = dxf_to_i64(v) {
                    mt.attachment_point = (n as i16).into();
                }
            }
            (72, v) => {
                if let Some(n) = dxf_to_i64(v) {
                    mt.drawing_direction = match n {
                        3 => ocs_plugin_api::host::codec::entities::DrawingDirection::TopToBottom,
                        5 => ocs_plugin_api::host::codec::entities::DrawingDirection::ByStyle,
                        _ => ocs_plugin_api::host::codec::entities::DrawingDirection::LeftToRight,
                    };
                }
            }
            (73, v) => {
                if let Some(n) = dxf_to_i64(v) {
                    mt.line_spacing_style = (n as i16).into();
                }
            }
            _ => {}
        }
    }
    if saw_g3 || first_g1.is_some() {
        if let Some(tail) = first_g1 {
            text_chunks.push_str(&tail);
        }
        mt.value = text_chunks;
    }
    // The measured size belongs to the old text.
    if before
        != (
            mt.value.clone(),
            mt.style.clone(),
            mt.height,
            mt.rectangle_width,
            mt.line_spacing_factor,
            mt.line_spacing_style,
        )
    {
        mt.extents_width = 0.0;
        mt.extents_height = 0.0;
    }
}

fn apply_elist_to_attrib(
    a: &mut ocs_plugin_api::host::codec::entities::AttributeEntity,
    elist: &[(i16, DxfValue)],
) {
    let parts = mtext_attribute::split(&mut *a, elist);
    let elist = parts.own.as_slice();
    use ocs_plugin_api::host::codec::entities::{HorizontalAlignment, VerticalAlignment};
    let was_justified = a.horizontal_alignment != HorizontalAlignment::Left
        || a.vertical_alignment != VerticalAlignment::Baseline;
    apply_common_dxf_groups(&mut a.common, elist);
    for (code, val) in elist {
        match (*code, val) {
            (1, DxfValue::Str(s)) => a.value = s.clone(),
            (2, DxfValue::Str(s)) => a.tag = s.clone(),
            (7, DxfValue::Str(s)) => a.text_style = s.clone(),
            (39 | 40 | 41 | 50 | 51, v) => {
                if let Some(r) = dxf_to_f64(v) {
                    match *code {
                        39 => a.thickness = r,
                        40 => a.height = r,
                        41 => a.width_factor = r,
                        50 => a.rotation = r,
                        _ => a.oblique_angle = r,
                    }
                }
            }
            (71, v) => {
                if let Some(n) = dxf_to_i64(v) {
                    a.text_generation_flags = n as i16;
                }
            }
            (72, v) => {
                if let Some(n) = dxf_to_i64(v) {
                    a.horizontal_alignment = HorizontalAlignment::from_value(n as i16);
                }
            }
            (73, v) => {
                if let Some(n) = dxf_to_i64(v) {
                    a.field_length = n as i16;
                }
            }
            (74, v) => {
                if let Some(n) = dxf_to_i64(v) {
                    a.vertical_alignment = VerticalAlignment::from_value(n as i16);
                }
            }
            (70, v) => {
                if let Some(n) = dxf_to_i64(v) {
                    a.flags =
                        ocs_plugin_api::host::codec::entities::AttributeFlags::from_bits(n as i32);
                }
            }
            (280, v) => a.lock_position = dxf_to_i64(v).is_some_and(|n| n != 0),
            _ => {}
        }
    }
    if let Some(norm) = normalize_dxf_normal(elist) {
        a.normal = norm;
    }
    let justified = a.horizontal_alignment != HorizontalAlignment::Left
        || a.vertical_alignment != VerticalAlignment::Baseline;
    let (insertion, alignment) = justified_points(
        elist,
        justified,
        a.insertion_point,
        was_justified.then_some(a.alignment_point),
    );
    a.insertion_point = insertion;
    if let Some(point) = alignment {
        a.alignment_point = point;
    }
    mtext_attribute::finish(a, &parts);
}

/// The ATTRIB an entmod edits, as the host stores it: the INSERT's `idx`-th attribute with
/// the edit applied (when `elist` or `xdata_apps` is non-empty), its own handle and the INSERT as owner.
fn attrib_for_host(
    insert: Option<&EntityType>,
    attrib_idx: Option<usize>,
    insert_handle: Handle,
    attrib_handle: u64,
    elist: &[(i16, DxfValue)],
    xdata_apps: Option<&[(String, Vec<(i16, DxfValue)>)]>,
) -> Option<EntityType> {
    let idx = attrib_idx?;
    let EntityType::Insert(ins) = insert? else {
        return None;
    };
    let mut a = ins.attributes.get(idx)?.clone();
    if let Some(apps) = xdata_apps {
        apply_xdata_apps(&mut a.common, apps);
    }
    if !elist.is_empty() {
        apply_elist_to_attrib(&mut a, elist);
    }
    a.common.handle = Handle::new(attrib_handle);
    a.common.owner_handle = insert_handle;
    Some(EntityType::AttributeEntity(Box::new(a)))
}

/// Dimension measurement in DXF units: linear distance for linear/radial/arc/ordinate
/// dimensions, and radians (matching DXF group 42 and `actual_measurement`) for angular ones.
fn dimension_dxf_measurement(dim: &CadDimension) -> f64 {
    match dim {
        CadDimension::Angular2Ln(d) => d.measurement_radians(),
        CadDimension::Angular3Pt(d) => d.measurement_radians(),
        _ => dim.measurement(),
    }
}

/// Apply an entget style list to a dimension: text, style, text angle, and
/// subtype geometry for every dimension kind.
fn apply_elist_to_dimension(dim: &mut CadDimension, elist: &[(i16, DxfValue)]) {
    let point = |code: i16| {
        elist.iter().find_map(|(c, v)| match v {
            DxfValue::Point(p) if *c == code => Some(Vector3::new(p[0], p[1], p[2])),
            _ => None,
        })
    };
    let real = |code: i16| elist.iter().find(|(c, _)| *c == code).and_then(|(_, v)| dxf_to_f64(v));
    let int = |code: i16| elist.iter().find(|(c, _)| *c == code).and_then(|(_, v)| dxf_to_i64(v));
    let text = |code: i16| {
        elist.iter().find_map(|(c, v)| match v {
            DxfValue::Str(s) if *c == code => Some(s.clone()),
            _ => None,
        })
    };
    let before = dim.clone();
    match dim {
        CadDimension::Linear(d) => {
            d.first_point = point(13).unwrap_or(d.first_point);
            d.second_point = point(14).unwrap_or(d.second_point);
            d.definition_point = point(10).unwrap_or(d.definition_point);
            d.rotation = real(50).unwrap_or(d.rotation);
            d.ext_line_rotation = real(52).unwrap_or(d.ext_line_rotation);
            d.base.definition_point = d.definition_point;
        }
        CadDimension::Aligned(d) => {
            d.first_point = point(13).unwrap_or(d.first_point);
            d.second_point = point(14).unwrap_or(d.second_point);
            d.definition_point = point(10).unwrap_or(d.definition_point);
            d.ext_line_rotation = real(52).unwrap_or(d.ext_line_rotation);
            d.base.definition_point = d.definition_point;
        }
        CadDimension::Angular2Ln(d) => {
            d.first_point = point(13).unwrap_or(d.first_point);
            d.second_point = point(14).unwrap_or(d.second_point);
            d.angle_vertex = point(15).unwrap_or(d.angle_vertex);
            d.dimension_arc = point(16).unwrap_or(d.dimension_arc);
            d.definition_point = point(10).unwrap_or(d.definition_point);
            d.base.definition_point = d.definition_point;
        }
        CadDimension::Diameter(d) => {
            d.definition_point = point(10).unwrap_or(d.definition_point);
            d.angle_vertex = point(15).unwrap_or(d.angle_vertex);
            if let Some(ll) = real(40) {
                d.leader_length = ll;
            }
            d.base.definition_point = d.definition_point;
        }
        CadDimension::Radius(d) => {
            d.definition_point = point(10).unwrap_or(d.definition_point);
            d.angle_vertex = point(15).unwrap_or(d.angle_vertex);
            if let Some(ll) = real(40) {
                d.leader_length = ll;
            }
            d.base.definition_point = d.definition_point;
        }
        CadDimension::Angular3Pt(d) => {
            d.first_point = point(13).unwrap_or(d.first_point);
            d.second_point = point(14).unwrap_or(d.second_point);
            d.angle_vertex = point(15).unwrap_or(d.angle_vertex);
            d.definition_point = point(10).unwrap_or(d.definition_point);
            d.base.definition_point = d.definition_point;
        }
        CadDimension::Ordinate(d) => {
            d.definition_point = point(10).unwrap_or(d.definition_point);
            d.feature_location = point(13).unwrap_or(d.feature_location);
            d.leader_endpoint = point(14).unwrap_or(d.leader_endpoint);
            if let Some(flags) = int(70) {
                d.is_ordinate_type_x = (flags & 64) != 0;
            }
            d.base.definition_point = d.definition_point;
            d.refresh_measurement();
        }
        CadDimension::Arc(d) => {
            let old_pts = (
                d.definition_point,
                d.first_extension_point,
                d.second_extension_point,
                d.center_point,
            );
            d.definition_point = point(10).unwrap_or(d.definition_point);
            d.first_extension_point = point(13).unwrap_or(d.first_extension_point);
            d.second_extension_point = point(14).unwrap_or(d.second_extension_point);
            d.center_point = point(15).unwrap_or(d.center_point);
            d.base.definition_point = d.definition_point;
            let new_pts = (
                d.definition_point,
                d.first_extension_point,
                d.second_extension_point,
                d.center_point,
            );
            if new_pts != old_pts {
                let (s, e) = arc_dimension::measured_arc(
                    d.center_point,
                    d.first_extension_point,
                    d.second_extension_point,
                    d.definition_point,
                );
                d.arc_start_parameter = s;
                d.arc_end_parameter = e;
            }
            let arc_part = elist
                .iter()
                .position(|(c, _)| *c == 15)
                .map_or(&elist[..0], |i| &elist[i + 1..]);
            let arc_real = |code: i16| {
                arc_part
                    .iter()
                    .find(|(c, _)| *c == code)
                    .and_then(|(_, v)| dxf_to_f64(v))
            };
            let arc_int = |code: i16| {
                arc_part
                    .iter()
                    .find(|(c, _)| *c == code)
                    .and_then(|(_, v)| dxf_to_i64(v))
            };
            let arc_point = |code: i16| {
                arc_part.iter().find_map(|(c, v)| match v {
                    DxfValue::Point(p) if *c == code => Some(Vector3::new(p[0], p[1], p[2])),
                    _ => None,
                })
            };
            if new_pts == old_pts {
                if let (Some(s), Some(e)) = (arc_real(40), arc_real(41)) {
                    if (e - s).abs() > 1e-12 && s.is_finite() && e.is_finite() {
                        d.arc_start_parameter = s;
                        d.arc_end_parameter = e;
                    }
                }
            }
            if let Some(partial) = arc_int(70) {
                d.is_partial = partial != 0;
            }
            if let Some(leader) = arc_int(71) {
                d.has_leader = leader != 0;
            }
            if let Some(p16) = arc_point(16) {
                d.first_leader_point = p16;
            }
            if let Some(p17) = arc_point(17) {
                d.second_leader_point = p17;
            }
        }
        CadDimension::LargeRadial(d) => {
            d.definition_point = point(10).unwrap_or(d.definition_point);
            d.chord_point = point(13).unwrap_or(d.chord_point);
            d.override_center = point(14).unwrap_or(d.override_center);
            d.jog_point = point(15).unwrap_or(d.jog_point);
            if let Some(angle) = real(40) {
                d.jog_angle = angle;
            }
            d.base.definition_point = d.definition_point;
        }
    }
    let degenerate = match dim {
        CadDimension::Linear(d) => d.first_point == d.second_point,
        CadDimension::Aligned(d) => d.first_point == d.second_point,
        CadDimension::Radius(d) => d.definition_point == d.angle_vertex,
        CadDimension::Diameter(d) => d.definition_point == d.angle_vertex,
        CadDimension::Angular3Pt(d) => {
            d.first_point == d.angle_vertex || d.second_point == d.angle_vertex
        }
        CadDimension::Arc(d) => {
            d.first_extension_point == d.second_extension_point
                || (d.definition_point - d.center_point).length() <= 1e-12
                || (d.first_extension_point - d.center_point).length() <= 1e-12
                || (d.second_extension_point - d.center_point).length() <= 1e-12
        }
        CadDimension::LargeRadial(d) => d.definition_point == d.chord_point,
        _ => false,
    };
    let measurement = dimension_dxf_measurement(dim);
    if degenerate || !measurement.is_finite() {
        *dim = before;
        return;
    }
    let placed = !matches!(dim, CadDimension::Arc(_));
    let base = dim.base_mut();
    if let Some(flags) = int(70) {
        base.text_user_positioned = flags & 128 != 0;
    }
    base.actual_measurement = measurement;
    if placed && base.text_user_positioned {
        // Only a text the user moved has a place of its own.
        base.text_middle_point = point(11).unwrap_or(base.text_middle_point);
    }
    if let Some(new) = text(1) {
        let shown = base.user_text.as_ref().filter(|s| !s.is_empty()).unwrap_or(&base.text);
        if *shown != new {
            base.user_text = (!new.is_empty()).then(|| new.clone());
            base.text = new;
        }
    }
    base.style_name = text(3).unwrap_or_else(|| base.style_name.clone());
    base.text_rotation = real(53).unwrap_or(base.text_rotation);
    if *dim != before {
        let base = dim.base_mut();
        // The block holds the drawn geometry of the old state, and a zero point asks for
        // automatic text placement.
        base.block_name.clear();
        if placed && !base.text_user_positioned {
            base.text_middle_point = Vector3::ZERO;
        }
    }
}

/// `entmake` of a DIMENSION entity: linear (0), aligned (1), angular 2-line (2),
/// diameter (3), radius (4), angular 3-point (5), or ordinate (6).
fn dimension_from_elist(elist: &[(i16, DxfValue)]) -> Result<CadDimension, String> {
    use ocs_plugin_api::host::codec::entities::{
        DimensionAligned, DimensionAngular2Ln, DimensionAngular3Pt, DimensionDiameter,
        DimensionLinear, DimensionOrdinate, DimensionRadius,
    };
    let flags = elist.iter().find(|(c, _)| *c == 70).and_then(|(_, v)| dxf_to_i64(v)).unwrap_or(0);
    let need = |codes: &[i16]| -> Result<(), String> {
        for &code in codes {
            if !elist.iter().any(|(c, v)| *c == code && matches!(v, DxfValue::Point(_))) {
                return Err(format!("A DIMENSION needs a point in group {}", code));
            }
        }
        Ok(())
    };
    let mut dim = match flags & 7 {
        0 => {
            need(&[10, 13, 14])?;
            CadDimension::Linear(DimensionLinear::new(Vector3::ZERO, Vector3::ZERO))
        }
        1 => {
            need(&[10, 13, 14])?;
            CadDimension::Aligned(DimensionAligned::new(Vector3::ZERO, Vector3::ZERO))
        }
        2 => {
            need(&[10, 13, 14, 15, 16])?;
            CadDimension::Angular2Ln(DimensionAngular2Ln::default())
        }
        3 => {
            need(&[10, 15])?;
            CadDimension::Diameter(DimensionDiameter::new(Vector3::ZERO, Vector3::ZERO))
        }
        4 => {
            need(&[10, 15])?;
            CadDimension::Radius(DimensionRadius::new(Vector3::ZERO, Vector3::ZERO))
        }
        5 => {
            need(&[10, 13, 14, 15])?;
            CadDimension::Angular3Pt(DimensionAngular3Pt::new(
                Vector3::ZERO,
                Vector3::ZERO,
                Vector3::ZERO,
            ))
        }
        6 => {
            need(&[10, 13, 14])?;
            CadDimension::Ordinate(DimensionOrdinate::new(
                Vector3::ZERO,
                Vector3::ZERO,
                flags & 64 != 0,
            ))
        }
        other => return Err(format!("Unsupported entmake dimension type: {}", other)),
    };
    dim.base_mut().text_user_positioned = flags & 128 != 0;
    apply_elist_to_dimension(&mut dim, elist);
    match &dim {
        CadDimension::Linear(d) if d.first_point == d.second_point => {
            return Err("Linear DIMENSION needs distinct extension points (13 and 14)".into());
        }
        CadDimension::Aligned(d) if d.first_point == d.second_point => {
            return Err("Aligned DIMENSION needs distinct extension points (13 and 14)".into());
        }
        CadDimension::Radius(d) if d.definition_point == d.angle_vertex => {
            return Err("Radius DIMENSION needs distinct center (10) and chord point (15)".into());
        }
        CadDimension::Diameter(d) if d.definition_point == d.angle_vertex => {
            return Err("Diameter DIMENSION needs distinct opposite chord points (10 and 15)".into());
        }
        CadDimension::Angular3Pt(d)
            if d.first_point == d.angle_vertex || d.second_point == d.angle_vertex =>
        {
            return Err("Angular 3-point DIMENSION needs extension points (13, 14) distinct from vertex (15)".into());
        }
        _ => {}
    }
    if !dim.measurement().is_finite() {
        return Err("DIMENSION geometry does not define a finite measurement".into());
    }
    Ok(dim)
}

/// `entmake` of a LARGE_RADIAL_DIMENSION (jogged radius dimension).
fn large_radial_dimension_from_elist(elist: &[(i16, DxfValue)]) -> Result<CadDimension, String> {
    use ocs_plugin_api::host::codec::entities::DimensionLargeRadial;
    for code in [10, 13, 14, 15] {
        if !elist.iter().any(|(c, v)| *c == code && matches!(v, DxfValue::Point(_))) {
            return Err(format!("A LARGE_RADIAL_DIMENSION needs a point in group {}", code));
        }
    }
    let mut d = DimensionLargeRadial::default();
    d.jog_angle = std::f64::consts::FRAC_PI_4;
    let mut dim = CadDimension::LargeRadial(d);
    apply_elist_to_dimension(&mut dim, elist);
    if matches!(&dim, CadDimension::LargeRadial(lr) if lr.definition_point == lr.chord_point) {
        return Err("LARGE_RADIAL_DIMENSION needs distinct center (10) and chord point (13)".into());
    }
    if !dim.measurement().is_finite() {
        return Err("LARGE_RADIAL_DIMENSION geometry does not define a finite measurement".into());
    }
    Ok(dim)
}

fn apply_elist_to_entity(
    ent: &mut EntityType,
    elist: &[(i16, DxfValue)],
    xdata_apps: Option<&[(String, Vec<(i16, DxfValue)>)]>,
    attrib_idx: Option<usize>,
) {
    // An entmod list naming one of this INSERT's ATTRIBs edits that attribute only.
    if let (EntityType::Insert(ins), Some(i)) = (&mut *ent, attrib_idx) {
        if let Some(a) = ins.attributes.get_mut(i) {
            if let Some(apps) = xdata_apps {
                apply_xdata_apps(&mut a.common, apps);
            }
            apply_elist_to_attrib(a, elist);
            return;
        }
    }
    if let Some(apps) = xdata_apps {
        apply_xdata_apps(ent.common_mut(), apps);
    }

    apply_header_groups(ent, elist);

    match ent {
        EntityType::Table(table) => {
            for (code, val) in elist {
                if let (10, DxfValue::Point(pt)) = (*code, val) {
                    table.insertion_point = Vector3::new(pt[0], pt[1], pt[2]);
                }
            }
        }
        EntityType::Line(line) => {
            for (code, val) in elist {
                match *code {
                    10 => {
                        if let DxfValue::Point(pt) = val {
                            line.start = Vector3::new(pt[0], pt[1], pt[2]);
                        }
                    }
                    11 => {
                        if let DxfValue::Point(pt) = val {
                            line.end = Vector3::new(pt[0], pt[1], pt[2]);
                        }
                    }
                    39 => {
                        if let Some(t) = dxf_to_f64(val) {
                            line.thickness = t;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(norm) = normalize_dxf_normal(elist) {
                line.normal = norm;
            }
        }
        EntityType::Circle(circle) => {
            for (code, val) in elist {
                match *code {
                    10 => {
                        if let DxfValue::Point(pt) = val {
                            circle.center = Vector3::new(pt[0], pt[1], pt[2]);
                        }
                    }
                    39 => {
                        if let Some(t) = dxf_to_f64(val) {
                            circle.thickness = t;
                        }
                    }
                    40 => {
                        if let Some(r) = dxf_to_f64(val) {
                            circle.radius = r;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(norm) = normalize_dxf_normal(elist) {
                circle.normal = norm;
            }
        }
        EntityType::Arc(arc) => {
            for (code, val) in elist {
                match *code {
                    10 => {
                        if let DxfValue::Point(pt) = val {
                            arc.center = Vector3::new(pt[0], pt[1], pt[2]);
                        }
                    }
                    39 => {
                        if let Some(t) = dxf_to_f64(val) {
                            arc.thickness = t;
                        }
                    }
                    40 => {
                        if let Some(r) = dxf_to_f64(val) {
                            arc.radius = r;
                        }
                    }
                    50 => {
                        if let Some(r) = dxf_to_f64(val) {
                            arc.start_angle = r;
                        }
                    }
                    51 => {
                        if let Some(r) = dxf_to_f64(val) {
                            arc.end_angle = r;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(norm) = normalize_dxf_normal(elist) {
                arc.normal = norm;
            }
        }
        EntityType::Point(pt_ent) => {
            for (code, val) in elist {
                match *code {
                    10 => {
                        if let DxfValue::Point(pt) = val {
                            pt_ent.location = Vector3::new(pt[0], pt[1], pt[2]);
                        }
                    }
                    39 => {
                        if let Some(t) = dxf_to_f64(val) {
                            pt_ent.thickness = t;
                        }
                    }
                    50 => {
                        if let Some(a) = dxf_to_f64(val) {
                            if a.is_finite() {
                                pt_ent.x_axis_angle = a;
                            }
                        }
                    }
                    210 => {
                        if let DxfValue::Point(n) = val {
                            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                            if len > 1e-12 && len.is_finite() {
                                pt_ent.normal = Vector3::new(n[0] / len, n[1] / len, n[2] / len);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        EntityType::Dimension(dim) => apply_elist_to_dimension(dim, elist),
        EntityType::Text(txt) => apply_elist_to_text(txt, elist),
        EntityType::MText(mt) => apply_elist_to_mtext(mt, elist),
        EntityType::Insert(ins) => {
            for (code, val) in elist {
                match *code {
                    2 => {
                        if let DxfValue::Str(s) = val {
                            ins.block_name = s.clone();
                        }
                    }
                    10 => {
                        if let DxfValue::Point(pt) = val {
                            ins.insert_point = Vector3::new(pt[0], pt[1], pt[2]);
                        }
                    }
                    41 => {
                        if let Some(r) = dxf_to_f64(val) {
                            ins.set_x_scale(r);
                        }
                    }
                    42 => {
                        if let Some(r) = dxf_to_f64(val) {
                            ins.set_y_scale(r);
                        }
                    }
                    43 => {
                        if let Some(r) = dxf_to_f64(val) {
                            ins.set_z_scale(r);
                        }
                    }
                    50 => {
                        if let Some(r) = dxf_to_f64(val) {
                            ins.rotation = r;
                        }
                    }
                    _ => {}
                }
            }
            if let Some(norm) = normalize_dxf_normal(elist) {
                ins.normal = norm;
            }
        }
        EntityType::LwPolyline(poly) => {
            let mut new_verts: Vec<LwVertex> = Vec::new();
            for (code, val) in elist {
                match *code {
                    70 => {
                        if let Some(flags) = dxf_to_i64(val) {
                            poly.is_closed = (flags & 1) != 0;
                        }
                    }
                    38 => {
                        if let Some(elev) = dxf_to_f64(val) {
                            poly.elevation = elev;
                        }
                    }
                    39 => {
                        if let Some(t) = dxf_to_f64(val) {
                            poly.thickness = t;
                        }
                    }
                    10 => {
                        if let DxfValue::Point(pt) = val {
                            new_verts.push(LwVertex::new(Vector2::new(pt[0], pt[1])));
                        }
                    }
                    40 => {
                        if let Some(sw) = dxf_to_f64(val) {
                            if let Some(last) = new_verts.last_mut() {
                                last.start_width = sw;
                            }
                        }
                    }
                    41 => {
                        if let Some(ew) = dxf_to_f64(val) {
                            if let Some(last) = new_verts.last_mut() {
                                last.end_width = ew;
                            }
                        }
                    }
                    42 => {
                        if let Some(b) = dxf_to_f64(val) {
                            if let Some(last) = new_verts.last_mut() {
                                last.bulge = b;
                            }
                        }
                    }
                    _ => {}
                }
            }
            let had_vertices = !new_verts.is_empty();
            if had_vertices {
                poly.vertices = new_verts;
            }
            polyline_width::apply(poly, elist, had_vertices);
            if let Some(norm) = normalize_dxf_normal(elist) {
                poly.normal = norm;
            }
        }
        EntityType::AttributeDefinition(a) => apply_elist_to_attdef(a, elist),
        EntityType::Solid(s) => dxf_entities::solid_apply(s, elist),
        EntityType::Ray(r) => dxf_entities::ray_apply(r, elist),
        EntityType::Viewport(v) => dxf_entities::viewport_apply(v, elist),
        EntityType::XLine(x) => dxf_entities::xline_apply(x, elist),
        EntityType::Face3D(f) => dxf_entities::face3d_apply(f, elist),
        EntityType::Leader(l) => dxf_entities::leader_apply(l, elist),
        EntityType::Tolerance(t) => dxf_entities::tolerance_apply(t, elist),
        EntityType::Polyline2D(p) => dxf_entities::poly2d_apply(p, elist),
        EntityType::Polyline3D(p) => dxf_entities::poly3d_apply(p, elist),
        EntityType::Spline(s) => spline::apply(s, elist),
        EntityType::Ellipse(e) => ellipse::apply(e, elist),
        EntityType::Wipeout(w) => wipeout::apply(w, elist),
        EntityType::MultiLeader(ml) => mleader::apply(ml, elist),
        EntityType::Hatch(h) => {
            if let Err(e) = hatch::apply(h, elist) {
                eprintln!("[opencad_lisp] entmod: {e}");
            }
        }
        _ => {}
    }
}

fn is_command_terminator_token(tok: &str) -> bool {
    let trimmed = tok.trim();
    trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("ENTER")
        || trimmed.eq_ignore_ascii_case("RETURN")
        || trimmed.eq_ignore_ascii_case("ESC")
        || trimmed.eq_ignore_ascii_case("ESCAPE")
        || trimmed.eq_ignore_ascii_case("CANCEL")
}

fn is_cancel_token(tok: &str) -> bool {
    let trimmed = tok.trim();
    trimmed.eq_ignore_ascii_case("ESC")
        || trimmed.eq_ignore_ascii_case("ESCAPE")
        || trimmed.eq_ignore_ascii_case("CANCEL")
}

fn is_pause_token(tok: &str) -> bool {
    let trimmed = tok.trim();
    trimmed == "\\" || trimmed.eq_ignore_ascii_case("PAUSE")
}

/// Maps dual-mode CAD commands (which show a dialog/palette interactively) and
/// their standard aliases to their command-line `-` variants when invoked via
/// OpenCAD LISP `(command ...)` without `(initdia 1)`.
fn map_dual_mode_command_to_cmdline(upper_bare: &str, second_upper: &str) -> Option<&'static str> {
    match upper_bare {
        "LAYER" | "LAYERS" | "LA" => Some("-LAYER"),
        "LAYERSTATE" | "LAS" | "LMAN" => Some("-LAYERSTATE"),
        "LAYTRANS" => Some("-LAYTRANS"),
        "LAYERFILTER" => Some("-LAYERFILTER"),
        "INSERT" | "I" => Some("-INSERT"),
        "BLOCK" | "BMAKE" | "B" => Some("-BLOCK"),
        "WBLOCK" | "WB" | "W" => Some("-WBLOCK"),
        "BEDIT" | "BE" => Some("-BEDIT"),
        "ATTDEF" | "ATT" => Some("-ATTDEF"),
        "ATTEDIT" | "EATTEDIT" | "ATE" | "ATTE" => Some("-ATTEDIT"),
        "REFEDIT" => Some("-REFEDIT"),
        "XREF" | "XR" => Some("-XREF"),
        "XBIND" | "XB" => Some("-XBIND"),
        "ATTACH" | "XATTACH" | "XA" => Some("-ATTACH"),
        "STYLE" | "DDSTYLE" | "ST" => {
            if matches!(second_upper, "SET" | "FONT" | "WIDTH" | "OBLIQUE" | "DIALOG" | "UI") {
                None
            } else {
                Some("-STYLE")
            }
        }
        "DIMSTYLE" | "DDIM" | "D" => Some("-DIMSTYLE"),
        "LINETYPE" | "DDLTYPE" | "LT" => Some("-LINETYPE"),
        "TABLE" | "TB" => {
            if matches!(
                second_upper,
                "CELL"
                    | "INSERTROW"
                    | "DELETEROW"
                    | "INSERTCOLUMN"
                    | "INSERTCOL"
                    | "DELETECOLUMN"
                    | "DELETECOL"
                    | "MERGE"
                    | "UNMERGE"
                    | "ROWHEIGHT"
                    | "COLUMNWIDTH"
                    | "COLWIDTH"
                    | "LOCK"
                    | "BLOCK"
                    | "FORMULA"
                    | "FIELD"
            ) {
                None
            } else {
                Some("-TABLE")
            }
        }
        "TABLEDIT" => Some("-TABLEDIT"),
        "PURGE" | "PU" => Some("-PURGE"),
        "PLOT" | "PRINT" => Some("-PLOT"),
        "PAGESETUP" => Some("-PAGESETUP"),
        "PSETUPIN" => Some("-PSETUPIN"),
        "PUBLISH" => Some("-PUBLISH"),
        "PREVIEW" => Some("-PREVIEW"),
        "LAYOUT" => Some("-LAYOUT"),
        "RENAME" | "REN" => Some("-RENAME"),
        "VIEW" | "V" => Some("-VIEW"),
        "VPORTS" => Some("-VPORTS"),
        "VPSCALE" => Some("-VPSCALE"),
        "VPLOCK" => Some("-VPLOCK"),
        "VPMAX" => Some("-VPMAX"),
        "VPMIN" => Some("-VPMIN"),
        "OVERKILL" => Some("-OVERKILL"),
        "SETBYLAYER" => Some("-SETBYLAYER"),
        "HYPERLINK" => Some("-HYPERLINK"),
        "FIELD" => Some("-FIELD"),
        "TEXTMASK" => Some("-TEXTMASK"),
        "MTEXT" | "MT" => Some("-MTEXT"),
        "HATCH" | "H" | "BH" => Some("-HATCH"),
        "DIMINSPECT" => Some("-DIMINSPECT"),
        "DATAEXTRACTION" | "DX" => Some("-DATAEXTRACTION"),
        "PARAMETERS" | "PAR" => Some("-PARAMETERS"),
        "SCALELISTEDIT" => Some("-SCALELISTEDIT"),
        "OBJECTSCALE" => Some("-OBJECTSCALE"),
        "PDFIMPORT" => Some("-PDFIMPORT"),
        "PDFATTACH" => Some("-PDFATTACH"),
        "DWFATTACH" => Some("-DWFATTACH"),
        "DGNATTACH" => Some("-DGNATTACH"),
        "DGNIMPORT" => Some("-DGNIMPORT"),
        "POINTCLOUDATTACH" => Some("-POINTCLOUDATTACH"),
        "PCEXTRACTSECTION" => Some("-PCEXTRACTSECTION"),
        "IMAGEADJUST" | "IAD" => Some("-IMAGEADJUST"),
        "TOOLBAR" => Some("-TOOLBAR"),
        _ => None,
    }
}

fn is_multi_step_cad_command(upper_cmd: &str) -> bool {
    upper_cmd.starts_with('-')
        || matches!(
            upper_cmd,
            "LINE" | "PLINE" | "CIRCLE" | "ARC" | "RECTANG" | "RECTANGLE" | "POLYGON"
                | "SPLINE" | "ELLIPSE" | "MOVE" | "COPY" | "ROTATE" | "SCALE"
                | "MIRROR" | "ERASE" | "OFFSET" | "TRIM" | "EXTEND" | "FILLET"
                | "CHAMFER" | "ARRAY" | "STRETCH" | "BREAK" | "JOIN" | "EXPLODE"
                | "HATCH" | "TEXT" | "MTEXT" | "DIMLINEAR" | "DIMALIGNED" | "DIMRADIUS"
                | "DIMDIAMETER" | "DIMANGULAR" | "LEADER" | "QLEADER"
        )
}

fn dispatch_command_tokens_to_host(norm_args: &[String], mut send: impl FnMut(&str)) {
    if norm_args.is_empty() {
        return;
    }
    let verb = norm_args[0].trim();
    let second_upper = norm_args
        .get(1)
        .map(|s| s.trim().trim_start_matches('_').to_ascii_uppercase())
        .unwrap_or_default();

    if verb == "-DIMSTYLE" && norm_args.len() > 1 && !norm_args[1].trim_start().starts_with('[') {
        send("-DIMSTYLE");
        send(&join_command_tokens(&norm_args[1..]));
    } else if verb == "-LINETYPE"
        && norm_args.len() > 1
        && !(norm_args.len() == 4
            && matches!(second_upper.as_str(), "C" | "CREATE")
            && !norm_args[2..].iter().any(|a| a.eq_ignore_ascii_case("ENTER")))
    {
        send("-LINETYPE");
        send(&join_command_tokens(&norm_args[1..]));
    } else if verb == "-ATTEDIT"
        && norm_args.len() > 1
        && matches!(second_upper.as_str(), "Y" | "YES" | "N" | "NO" | "ENTER")
    {
        send("-ATTEDIT");
        send(&join_command_tokens(&norm_args[1..]));
    } else if verb == "-WBLOCK" && norm_args.len() > 1 {
        send(&format!("_-WBLOCKFILE {}", norm_args[1]));
        if norm_args.len() > 2 {
            send(&join_command_tokens(&norm_args[2..]));
        }
    } else {
        send(&join_command_tokens(norm_args));
    }
}

/// The command line words of `tokens`: a token holding a space stays one
/// answer, so it goes in double quotes (`(command "-DIMSTYLE" "_R" "RBCT DIM
/// 20")`, #5220). A token already in quotes is left as it is.
fn join_command_tokens(tokens: &[String]) -> String {
    tokens
        .iter()
        .map(|token| {
            if token.contains(char::is_whitespace) && !token.starts_with('"') {
                format!("\"{token}\"")
            } else {
                token.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl OpenCadRustBridge {
    fn update_layer_sysvar_from_tokens<S: AsRef<str>>(&mut self, tokens: &[S], start_idx: usize) {
        let mut i = start_idx;
        while i < tokens.len() {
            let sub = tokens[i].as_ref().trim().trim_start_matches('_').to_ascii_uppercase();
            if matches!(sub.as_str(), "M" | "MAKE" | "S" | "SET") {
                if i + 1 < tokens.len() {
                    let lay_name = tokens[i + 1].as_ref().trim();
                    if !lay_name.is_empty() && !is_command_terminator_token(lay_name) {
                        self.sysvars
                            .insert("CLAYER".into(), DxfValue::Str(lay_name.to_string()));
                    }
                    i += 2;
                    continue;
                }
            } else if matches!(
                sub.as_str(),
                "C" | "COLOR" | "L" | "LTYPE" | "LT" | "LW" | "LWEIGHT" | "T" | "TR" | "TRANSPARENCY"
            ) {
                if i + 2 < tokens.len() {
                    i += 3;
                    continue;
                }
            } else if matches!(
                sub.as_str(),
                "N" | "NEW" | "ON" | "OFF" | "F" | "FREEZE" | "TH" | "THAW" | "LO" | "LOCK" | "U" | "UNLOCK"
            ) {
                if i + 1 < tokens.len() {
                    i += 2;
                    continue;
                }
            }
            i += 1;
        }
    }

    /// Normalize OpenCAD LISP `(command ...)` tokens for host dispatch, resolving
    /// dual-mode commands to their `-` command-line equivalents unless `(initdia 1)`
    /// was called, and tracking multi-call prompt continuation state.
    fn normalize_and_track_command(&mut self, args: &[String]) -> Option<(Vec<String>, Option<String>)> {
        if args.is_empty() || (args.len() == 1 && args[0].is_empty()) {
            self.init_dia_flag = false;
            if self.active_host_command.take().is_some() {
                return Some((vec!["ESC".to_string()], None));
            }
            return None;
        }

        if is_cancel_token(&args[0]) {
            self.active_host_command = None;
            self.init_dia_flag = false;
            return Some((args.to_vec(), None));
        }

        let prev_active = self.active_host_command.clone();
        let mut norm_args = args.to_vec();

        if let Some(ref active_cmd) = prev_active {
            let has_terminator = norm_args.iter().any(|t| is_command_terminator_token(t));
            let ends_with_pause = norm_args.last().is_some_and(|t| is_pause_token(t));
            if has_terminator || (active_cmd != "-LAYER" && !ends_with_pause) {
                self.active_host_command = None;
            }
        } else {
            let use_dialog = std::mem::replace(&mut self.init_dia_flag, false);
            let bare = norm_args[0].trim().trim_start_matches(|c| c == '_' || c == '.');
            let upper = bare.to_ascii_uppercase();
            let second_upper = norm_args
                .get(1)
                .map(|s| s.trim().trim_start_matches('_').to_ascii_uppercase())
                .unwrap_or_default();

            if upper.starts_with('-') {
                norm_args[0] = upper;
            } else if !use_dialog {
                if let Some(dash_cmd) = map_dual_mode_command_to_cmdline(&upper, &second_upper) {
                    norm_args[0] = dash_cmd.to_string();
                }
            }

            let verb = norm_args[0]
                .trim()
                .trim_start_matches(|c| c == '_' || c == '.')
                .to_ascii_uppercase();
            let has_terminator = norm_args[1..].iter().any(|t| is_command_terminator_token(t));
            let ends_with_pause = norm_args.last().is_some_and(|t| is_pause_token(t));

            if verb == "-LAYER" {
                if !has_terminator {
                    self.active_host_command = Some("-LAYER".to_string());
                }
            } else if (norm_args.len() == 1 && is_multi_step_cad_command(&verb)) || ends_with_pause {
                self.active_host_command = Some(verb);
            }
        }

        Some((norm_args, prev_active))
    }
}

impl OpenCadRustBridge {
    /// Flush buffered entity updates and deletions to the host in single
    /// batched IPC frames (`update_entities` / `remove_entities`).
    fn flush_host_writes_now(&self) {
        let (updates, deletes) = match self.write_batch.lock() {
            Ok(mut batch) => batch.take_for_flush(),
            Err(_) => return,
        };
        if updates.is_empty() && deletes.is_empty() {
            return;
        }
        let structural = !deletes.is_empty()
            || updates.iter().any(|e| {
                matches!(
                    e,
                    EntityType::Insert(_)
                        | EntityType::Polyline2D(_)
                        | EntityType::Polyline3D(_)
                        | EntityType::AttributeEntity(_)
                        | EntityType::Seqend(_)
                )
            });
        let mut flushed_any = false;
        let _ = with_host(|h| {
            if !updates.is_empty() {
                let _ = h.update_entities(updates);
                flushed_any = true;
            }
            if !deletes.is_empty() {
                let _ = h.remove_entities(deletes);
                flushed_any = true;
            }
        });
        if flushed_any {
            self.host_geometry_dirty
                .store(true, std::sync::atomic::Ordering::Relaxed);
            if structural {
                self.invalidate_ent_next_cache();
            }
        }
    }

    /// Flush any buffered entity writes and coalesced `set_dirty` / `bump_geometry`
    /// call immediately (e.g. before `redraw`, `grread`, host commands, or
    /// transitioning into an interactive prompt).
    fn flush_host_dirty_now(&self) {
        self.flush_host_writes_now();
        if let Ok(mut batch) = self.write_batch.lock() {
            batch.clear_known_layers();
        }
        if self
            .host_geometry_dirty
            .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            let _ = with_host(|h| {
                h.set_dirty();
                h.bump_geometry();
            });
        }
    }

    fn get_or_start_interactive(
        &self,
        prompt: &str,
        mode: InteractionMode,
    ) -> Result<Arc<LispInteractiveBridge>, String> {
        if let Some(b) = active_interactive() {
            return Ok(b);
        }
        let Some(tx) = crate::context::get_worker_tx() else {
            return Err("Interactive input is unavailable in headless/background context".to_string());
        };
        let base_h = with_host(|h| h.document().next_handle()).unwrap_or(100);
        let doc = with_host(|h| Some(h.document().clone())).unwrap_or(None);
        let (b, cmd_box) = LispInteractiveBridge::new(prompt.to_string(), mode, base_h, doc);
        tx.send(WorkerMsg::InteractiveStarted(cmd_box))
            .map_err(|_| "Interactive host channel closed".to_string())?;
        set_active_interactive(Some(b.clone()));
        Ok(b)
    }

    fn prompt_point_with_initget(
        &mut self,
        prompt: &str,
        rb: Option<RubberBandSpec>,
    ) -> Result<lisp_cad::bridge::GetInput<[f64; 3]>, String> {
        use crate::interactive::PointOrTextResult;
        use lisp_cad::bridge::GetInput;

        self.flush_host_dirty_now();
        let (bits, keywords) = self.init_get_state.take().unwrap_or((0, String::new()));
        let kws = parse_initget_keywords(&keywords);
        flush_lisp_output();
        let number = point_step_number(bits, &kws);
        let bridge = self.get_or_start_interactive(prompt, InteractionMode::PointWithText { number })?;
        let p = if prompt.is_empty() { None } else { Some(prompt) };
        loop {
            match bridge.get_point_or_text_with_rubber_band(p, rb.clone(), number) {
                PointOrTextResult::Point(pt) => {
                    self.sysvars.insert("LASTPOINT".into(), DxfValue::Point(pt));
                    return Ok(GetInput::Value(pt));
                }
                PointOrTextResult::Enter => {
                    if bits & 1 != 0 {
                        emit_interactive_output("Point or option keyword required.");
                        continue;
                    }
                    return Ok(GetInput::None);
                }
                PointOrTextResult::Text(s) => {
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        if bits & 1 != 0 {
                            emit_interactive_output("Point or option keyword required.");
                            continue;
                        }
                        return Ok(GetInput::None);
                    }
                    if let Some(kw) = match_initget_keyword(&kws, trimmed) {
                        return Ok(GetInput::Keyword(kw));
                    }
                    if let Some(pt) = parse_coord_text(trimmed) {
                        self.sysvars.insert("LASTPOINT".into(), DxfValue::Point(pt));
                        return Ok(GetInput::Value(pt));
                    }
                    if bits & 128 != 0 {
                        return Ok(GetInput::Keyword(s));
                    }
                    emit_interactive_output("Invalid point or option keyword.");
                }
                PointOrTextResult::Cancelled => {
                    bridge.check_cancelled()?;
                    return Ok(GetInput::None);
                }
            }
        }
    }

    /// Put a made entity into the drawing (or the interactive command's pending list).
    fn commit_entity(
        &mut self,
        mut entity: EntityType,
        xdata_apps: Option<Vec<(String, Vec<(i16, DxfValue)>)>>,
    ) -> Result<u64, String> {
        if let Some(apps) = &xdata_apps {
            apply_xdata_apps(entity.common_mut(), apps);
        }
        if let Some(bridge) = active_interactive() {
            // The entity waits for the end of the command, so its xdata waits on it.
            for (app_name, records) in xdata_apps.iter().flatten() {
                if !records.is_empty() {
                    entity.common_mut().extended_data.upsert_record(dxf_to_xdata_record(app_name, records));
                }
            }
            let handle = bridge.add_pending_entity(entity);
            return Ok(handle);
        }

        let defer = self.defer_host_dirty;
        let layer = entity.common().layer.clone();
        let need_layer_check = !layer.is_empty()
            && layer != "0"
            && !(defer && self.write_batch.lock().unwrap_or_else(|e| e.into_inner()).is_known_layer(&layer));
        let mut touched = false;
        match with_host(|h| {
            if need_layer_check && !h.document().layers.contains(&layer) {
                let _ = h.add_layer(LayerConfig {
                    name: layer.clone(),
                    ..Default::default()
                });
            }
            let handle = made_records::add(h, entity);
            if handle.is_null() {
                return 0;
            }
            if let Some(apps) = &xdata_apps {
                for (app_name, records) in apps {
                    if !records.is_empty() {
                        let rec = dxf_to_xdata_record(app_name, records);
                        let _ = h.write_record(handle, rec);
                    }
                }
            }
            if defer {
                touched = true;
            } else {
                h.set_dirty();
                h.bump_geometry();
            }
            handle.value()
        }) {
            Ok(0) => Err("the drawing did not take the entity".into()),
            Ok(h) => {
                if defer && need_layer_check {
                    self.write_batch.lock().unwrap_or_else(|e| e.into_inner()).mark_known_layer(layer);
                }
                if touched {
                    self.host_geometry_dirty
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                }
                Ok(h)
            }
            Err(_) => {
                static OFFLINE_HANDLE_SEQ: std::sync::atomic::AtomicU64 =
                    std::sync::atomic::AtomicU64::new(1000);
                Ok(OFFLINE_HANDLE_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
            }
        }
    }

    /// An entity as it is now: made or changed by the running command, or from the drawing.
    fn find_entity<T: Send>(
        &self,
        handle: u64,
        f: impl FnOnce(&EntityType) -> Option<T> + Send,
    ) -> Result<Option<T>, String> {
        match active_interactive() {
            Some(active) => Ok(active.query_entity(handle, f).flatten()),
            None => {
                self.flush_host_writes_now();
                with_host(|host| host.document().get_entity(Handle::new(handle)).and_then(f))
                    .map_err(|e| e.to_string())
            }
        }
    }

    fn find_table(&self, handle: u64) -> Result<ocs_plugin_api::host::codec::entities::table::Table, String> {
        self.find_entity(handle, |ent| match ent {
            EntityType::Table(table) => Some((**table).clone()),
            _ => None,
        })?
        .ok_or_else(|| format!("{handle:X} is not a table"))
    }

    fn find_hatch(&self, handle: u64) -> Result<ocs_plugin_api::host::codec::entities::hatch::Hatch, String> {
        self.find_entity(handle, |ent| match ent {
            EntityType::Hatch(hatch) => Some((**hatch).clone()),
            _ => None,
        })?
        .ok_or_else(|| format!("{handle:X} is not a hatch"))
    }

    /// Put a changed entity back where [`Self::find_entity`] found it.
    fn store_entity(&mut self, ent: EntityType) -> Result<(), String> {
        let h = ent.common().handle;
        if let Some(active) = active_interactive() {
            let pending = active.coordinator.update_pending_entity(h, ent.clone());
            if let Ok(mut guard) = active.doc_snapshot.lock() {
                if let Some(slot) = guard.as_mut().and_then(|doc| doc.get_entity_mut(h)) {
                    *slot = ent.clone();
                }
            }
            if !pending {
                if active.coordinator.is_gr_read_active() {
                    active.coordinator.mark_gr_modified(h);
                }
                match self.deferred_entmods_index.get(&h).copied() {
                    Some(idx) => {
                        if let Some(slot) = self.deferred_entmods.get_mut(idx) {
                            slot.1 = ent;
                        }
                    }
                    None => {
                        self.deferred_entmods_index.insert(h, self.deferred_entmods.len());
                        self.deferred_entmods.push((h, ent, None));
                    }
                }
            }
            return Ok(());
        }
        let defer = self.defer_host_dirty;
        if defer {
            self.flush_host_writes_now();
        }
        let updated = with_host(|host| {
            let updated = host.update_entity(ent);
            if updated && !defer {
                host.set_dirty();
                host.bump_geometry();
            }
            updated
        })
        .map_err(|e| e.to_string())?;
        if !updated {
            return Err(format!("The entity {:X} could not be changed", h.value()));
        }
        if defer {
            self.host_geometry_dirty
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        Ok(())
    }

    fn pending_stand_in_handle(&mut self) -> u64 {
        let h = PENDING_MAKE_PREFIX | self.next_pending_seq;
        self.next_pending_seq += 1;
        h
    }

    /// An entity made while a BLOCK or an INSERT with attributes is open goes into that
    /// sequence instead of the drawing; the sequence is committed by ENDBLK / SEQEND.
    fn place_made_entity(
        &mut self,
        mut entity: EntityType,
        xdata_apps: Option<Vec<(String, Vec<(i16, DxfValue)>)>>,
    ) -> Result<u64, String> {
        if self.pending_block.is_some() {
            if let Some(apps) = &xdata_apps {
                apply_xdata_apps(entity.common_mut(), apps);
            }
            if let Some(pb) = self.pending_block.as_mut() {
                pb.entities.push(entity);
                return Ok(self.pending_stand_in_handle());
            }
        }
        if let Some(space) = self.pending_space.take() {
            entity.common_mut().owner_handle = space;
        }
        self.commit_entity(entity, xdata_apps)
    }

    /// BLOCK, ENDBLK, INSERT(66 . 1), ATTRIB, SEQEND and the entities between BLOCK and ENDBLK.
    /// `Ok(None)`: not part of a sequence, make the entity as usual.
    fn make_sequence_member(
        &mut self,
        elist: &[(i16, DxfValue)],
        obj_type: Option<&str>,
    ) -> Result<Option<u64>, String> {
        let str_of = |code: i16| {
            elist.iter().find(|(c, _)| *c == code).and_then(|(_, v)| match v {
                DxfValue::Str(s) => Some(s.clone()),
                _ => None,
            })
        };
        match obj_type {
            Some("BLOCK") => {
                if self.pending_block.is_some() {
                    self.pending_block = None;
                    self.pending_insert = None;
                    self.pending_insert_xdata = None;
                    self.pending_polyline = None;
                    self.pending_polyline_xdata = None;
                    return Err("entmake BLOCK: the previous BLOCK was not closed with ENDBLK".into());
                }
                let name = str_of(2)
                    .filter(|n| !n.trim().is_empty())
                    .ok_or("entmake BLOCK needs a name (group 2)")?;
                let base = elist
                    .iter()
                    .find_map(|(c, v)| match (c, v) {
                        (10, DxfValue::Point(p)) => Some(*p),
                        _ => None,
                    })
                    .unwrap_or([0.0; 3]);
                self.pending_block = Some(PendingBlock { name, base_point: base, entities: Vec::new() });
                Ok(Some(self.pending_stand_in_handle()))
            }
            Some("ENDBLK") => {
                self.pending_insert = None;
                self.pending_insert_xdata = None;
                self.pending_polyline = None;
                self.pending_polyline_xdata = None;
                let pb = self.pending_block.take().ok_or("entmake ENDBLK without a BLOCK")?;
                self.define_pending_block(pb)?;
                Ok(Some(self.pending_stand_in_handle()))
            }
            Some("INSERT") => {
                if self.pending_polyline.take().is_some() {
                    self.pending_polyline_xdata = None;
                    return Err("entmake INSERT: the previous POLYLINE was not closed with SEQEND".into());
                }
                let xdata = extract_xdata_apps(elist);
                let with_attribs = elist.iter().any(|(c, v)| *c == 66 && dxf_to_i64(v).unwrap_or(0) != 0);
                if !with_attribs {
                    if self.pending_insert.take().is_some() {
                        self.pending_insert_xdata = None;
                        return Err("entmake INSERT: the previous INSERT was not closed with SEQEND".into());
                    }
                    if self.pending_block.is_some() {
                        let layer = self.current_layer();
                        let e = dxf_to_entity(elist, &layer, self.current_color)?;
                        return self.place_made_entity(e, xdata).map(Some);
                    }
                    return Ok(None);
                }
                self.pending_insert = None;
                self.pending_insert_xdata = None;
                self.pending_space = made_records::space(elist)?;
                let layer = self.current_layer();
                match dxf_to_entity(elist, &layer, self.current_color)? {
                    EntityType::Insert(ins) => {
                        self.pending_insert = Some(*ins);
                        self.pending_insert_xdata = xdata;
                    }
                    _ => return Err("entmake INSERT failed".into()),
                }
                Ok(Some(self.pending_stand_in_handle()))
            }
            Some("ATTRIB") => {
                let layer = self.current_layer();
                let ins = self
                    .pending_insert
                    .as_mut()
                    .ok_or("entmake ATTRIB needs an INSERT (66 . 1) before it")?;
                let mut a = ocs_plugin_api::host::codec::entities::AttributeEntity::new(
                    str_of(2).unwrap_or_default(),
                    str_of(1).unwrap_or_default(),
                );
                a.common.layer = layer;
                a.height = 2.5;
                apply_elist_to_attrib(&mut a, elist);
                if let Some(apps) = extract_xdata_apps(elist) {
                    apply_xdata_apps(&mut a.common, &apps);
                }
                ins.attributes.push(a);
                Ok(Some(self.pending_stand_in_handle()))
            }
            Some("POLYLINE") => {
                if self.pending_insert.take().is_some() {
                    self.pending_insert_xdata = None;
                    return Err("entmake POLYLINE: the previous INSERT was not closed with SEQEND".into());
                }
                if self.pending_polyline.take().is_some() {
                    self.pending_polyline_xdata = None;
                    return Err("entmake POLYLINE: the previous POLYLINE was not closed with SEQEND".into());
                }
                self.pending_space = made_records::space(elist)?;
                let layer = self.current_layer();
                let pending = dxf_entities::PendingPolyline::start(elist, &layer, self.current_color)?;
                self.pending_polyline = Some(pending);
                self.pending_polyline_xdata = extract_xdata_apps(elist);
                Ok(Some(self.pending_stand_in_handle()))
            }
            Some("VERTEX") => {
                let pl = self
                    .pending_polyline
                    .as_mut()
                    .ok_or("entmake VERTEX needs a POLYLINE before it")?;
                pl.push_vertex(elist)?;
                Ok(Some(self.pending_stand_in_handle()))
            }
            Some("SEQEND") => {
                if let Some(pl) = self.pending_polyline.take() {
                    let xdata = self.pending_polyline_xdata.take();
                    let entity = pl.finish()?;
                    return self.place_made_entity(entity, xdata).map(Some);
                }
                let ins = self
                    .pending_insert
                    .take()
                    .ok_or("entmake SEQEND without an open INSERT (66 . 1) or POLYLINE")?;
                let xdata = self.pending_insert_xdata.take();
                self.place_made_entity(EntityType::Insert(Box::new(ins)), xdata).map(Some)
            }
            _ => {
                if self.pending_insert.take().is_some() {
                    self.pending_insert_xdata = None;
                    return Err("entmake: an INSERT (66 . 1) must end with ATTRIB entities and SEQEND".into());
                }
                if self.pending_polyline.take().is_some() {
                    self.pending_polyline_xdata = None;
                    return Err("entmake: a POLYLINE must end with VERTEX entities and SEQEND".into());
                }
                if self.pending_block.is_some() && !matches!(obj_type, Some("DICTIONARY") | Some("XRECORD") | Some("DICTIONARYVAR")) {
                    let layer = self.current_layer();
                    let e = dxf_to_entity(elist, &layer, self.current_color)?;
                    return self.place_made_entity(e, extract_xdata_apps(elist)).map(Some);
                }
                Ok(None)
            }
        }
    }

    fn make_from_list(&mut self, elist: &[(i16, DxfValue)]) -> Result<u64, String> {
        let obj_type = elist
            .iter()
            .find(|(c, _)| *c == 0)
            .and_then(|(_, v)| match v {
                DxfValue::Str(s) => Some(s.to_ascii_uppercase()),
                _ => None,
            });
        if matches!(obj_type.as_deref(), Some("DICTIONARY") | Some("XRECORD") | Some("DICTIONARYVAR")) {
            let handle = lisp_cad::activex::DICT_OBJ_PREFIX | self.next_dict_obj_seq;
            self.next_dict_obj_seq += 1;
            let mut record = Vec::with_capacity(elist.len() + 2);
            record.push((-1, DxfValue::Handle(handle)));
            for (c, v) in elist {
                if *c != -1 && *c != 5 {
                    record.push((*c, v.clone()));
                }
            }
            record.push((5, DxfValue::Handle(handle)));
            self.dict_objects.insert(handle, record);
            if obj_type.as_deref() == Some("DICTIONARY") {
                self.dictionaries.entry(handle).or_default();
            }
            return Ok(handle);
        }

        if obj_type.as_deref() == Some("GROUP") {
            // An unnamed group of the 340 members; `dictadd` on the group
            // dictionary names it (#5221).
            self.flush_host_writes_now();
            let members: Vec<ocs_plugin_api::host::Handle> = elist
                .iter()
                .filter_map(|(code, value)| match (code, value) {
                    (340, DxfValue::Handle(h)) => Some(ocs_plugin_api::host::Handle::new(*h)),
                    _ => None,
                })
                .collect();
            let made = with_host(|h| {
                block_objects::table_op_synced(
                    h,
                    ocs_plugin_api::host::TableOperation::GroupCreate { name: "*".into(), members },
                )
            })
            .map_err(|e| e.to_string())??;
            self.invalidate_ent_next_cache();
            return Ok(made.value());
        }
        if obj_type.as_deref() == Some("LAYER") {
            self.flush_host_writes_now();
            return make_layer_record(elist);
        }
        if obj_type.as_deref() == Some("DIMSTYLE") {
            self.flush_host_writes_now();
            return make_dimstyle_record(elist);
        }
        if let Some(table) = obj_type.as_deref().filter(|table| made_records::is_table(table)) {
            self.flush_host_writes_now();
            return made_records::make(table, elist);
        }
        if let Some(why) = refused_reference(elist, obj_type.as_deref()) {
            return Err(why);
        }
        if let Some(block) = self.block_target.clone() {
            let layer = self.current_layer();
            let mut entity = dxf_to_entity(elist, &layer, self.current_color)?;
            if let Some(apps) = extract_xdata_apps(elist) {
                apply_xdata_apps(entity.common_mut(), &apps);
            }
            return block_objects::add_member(&block, entity);
        }
        if let Some(done) = self.make_sequence_member(elist, obj_type.as_deref())? {
            return Ok(done);
        }
        let has_explicit_layer = elist
            .iter()
            .any(|(c, v)| *c == 8 && matches!(v, DxfValue::Str(s) if !s.trim().is_empty()));
        let default_layer = if has_explicit_layer {
            String::new()
        } else {
            self.current_layer()
        };
        let mut entity = dxf_to_entity(elist, &default_layer, self.current_color)?;
        if let Some(space) = made_records::space(elist)? {
            entity.common_mut().owner_handle = space;
        }
        let xdata_apps = elist.iter().find(|(code, _)| *code == -3).and_then(|(_, val)| {
            if let DxfValue::XData(apps) = val {
                Some(apps.clone())
            } else {
                None
            }
        });
        self.commit_entity(entity, xdata_apps)
    }

    /// ENDBLK: define the block from the entities made since BLOCK.
    fn define_pending_block(&mut self, pb: PendingBlock) -> Result<(), String> {
        if pb.entities.is_empty() {
            return Err(format!("entmake BLOCK \"{}\": a block needs at least one entity", pb.name));
        }
        if active_interactive().is_some() {
            return Err("entmake BLOCK is not available inside an interactive command".into());
        }
        let PendingBlock { name, base_point, entities } = pb;
        let created = with_host(|h| {
            let mut handles = Vec::with_capacity(entities.len());
            let mut refused = false;
            for entity in entities {
                let xdata_recs: Vec<_> = entity.common().extended_data.records().iter().cloned().collect();
                let layer = entity.common().layer.clone();
                if !layer.is_empty() && layer != "0" && !h.document().layers.contains(&layer) {
                    let _ = h.add_layer(LayerConfig { name: layer, ..Default::default() });
                }
                let handle = h.add_entity(entity);
                if handle.is_null() {
                    refused = true;
                    break;
                }
                for rec in xdata_recs {
                    let _ = h.write_record(handle, rec);
                }
                handles.push(handle);
            }
            let r = if refused {
                Err("the drawing did not take one of its entities".to_string())
            } else {
                h.table_operation(ocs_plugin_api::host::TableOperation::BlockCreate {
                    name: name.clone(),
                    entities: handles.clone(),
                    base_point,
                    erase_originals: false,
                    description: None,
                })
            };
            // The temporary copies are removed here, success or not, so the result does not
            // depend on how a host build treats `erase_originals`.
            for hd in handles {
                h.remove_entity(hd);
            }
            h.set_dirty();
            h.bump_geometry();
            r
        })
        .map_err(|e| e.to_string())?;
        created.map_err(|e| format!("entmake BLOCK \"{name}\": {e}"))?;
        self.made_block_name = Some(name);
        Ok(())
    }
}

/// A symbol table record as `tblsearch` lists it, the layout blocks included.
fn table_record(table: &str, symbol: &str) -> Option<Vec<(i16, DxfValue)>> {
    let tbl_upper = table.to_ascii_uppercase();
    crate::context::with_host(|h| {
        let doc = h.document();
        match tbl_upper.as_str() {
            "LAYER" => doc.layers.get(symbol).map(layer_to_dxf),
            "LTYPE" => doc.line_types.get(symbol).map(ltype_to_dxf),
            "STYLE" => doc.text_styles.get(symbol).map(style_to_dxf),
            "BLOCK" => doc.block_records.get(symbol).map(|b| block_objects::block_to_dxf(doc, b)),
            "DIMSTYLE" => doc.dim_styles.get(symbol).map(|d| dimstyle_to_dxf(doc, d)),
            "APPID" => doc.app_ids.get(symbol).map(appid_to_dxf),
            "VIEW" => doc.views.get(symbol).map(view_to_dxf),
            "VPORT" => doc.vports.get(symbol).map(vport_to_dxf),
            "UCS" => doc.ucss.get(symbol).map(ucs_to_dxf),
            _ => None,
        }
    }).unwrap_or(None)
}

impl OpenCadRustBridge {
    /// `entmod` of a record `tblobjname` gave: layers and text styles change
    /// through the host's table operations, a new group 2 renames.
    /// A list without the name (group 2), or a change the host refuses
    /// (renaming layer 0), gives nil, as in the reference.
    fn mod_table_record(&mut self, handle: u64, table: &str, name: &str, elist: &[(i16, DxfValue)]) -> Result<(), String> {
        if !elist.iter().any(|(c, _)| *c == 2) {
            return Err(lisp_cad::bridge::ENTMOD_REFUSED.to_owned());
        }
        self.change_table_record(handle, table, name, elist)
            .map_err(|_| lisp_cad::bridge::ENTMOD_REFUSED.to_owned())
    }

    fn change_table_record(&mut self, handle: u64, table: &str, name: &str, elist: &[(i16, DxfValue)]) -> Result<(), String> {
        use ocs_plugin_api::host::TableOperation;
        let current = with_document(|doc| match table {
            "LAYER" => doc.layers.get(name).map(|l| l.name.clone()),
            "STYLE" => doc.text_styles.get(name).map(|s| s.name.clone()),
            _ => None,
        })
        .ok()
        .flatten()
        .ok_or_else(|| format!("entmod of a {table} record is not supported"))?;
        let new_name = elist.iter().find_map(|(c, v)| match (c, v) {
            (2, DxfValue::Str(s)) if !s.trim().is_empty() && s.trim() != current => Some(s.trim().to_owned()),
            _ => None,
        });
        if let Some(to) = &new_name {
            table_op(if table == "LAYER" {
                TableOperation::LayerRename { from: current.clone(), to: to.clone() }
            } else {
                TableOperation::StyleRename {
                    kind: ocs_plugin_api::host::TableStyleKind::Text,
                    from: current.clone(),
                    to: to.clone(),
                }
            })?;
            if table == "LAYER" {
                if let Ok(mut batch) = self.write_batch.lock() {
                    batch.clear_known_layers();
                }
            }
            let key = (table.to_owned(), to.to_ascii_uppercase());
            self.table_obj_handles.remove(&(table.to_owned(), name.to_owned()));
            self.table_obj_handles.insert(key.clone(), handle);
            self.table_obj_lookup.insert(handle, key);
        }
        let target = new_name.unwrap_or(current);
        if table == "LAYER" {
            let mut config = layer_config_from_dxf(elist);
            config.name = target;
            let unchanged = ocs_plugin_api::host::LayerConfig { name: config.name.clone(), ..Default::default() };
            if config != unchanged {
                table_op(TableOperation::LayerModify { config })?;
            }
        } else {
            let real = |code: i16| {
                elist.iter().find_map(|(c, v)| match v {
                    DxfValue::Real(r) if *c == code => Some(*r),
                    DxfValue::Int(n) if *c == code => Some(*n as f64),
                    _ => None,
                })
            };
            let generation = elist.iter().find_map(|(c, v)| match v {
                DxfValue::Int(n) if *c == 71 => Some(*n),
                _ => None,
            });
            let config = ocs_plugin_api::host::TextStyleConfig {
                name: target,
                height: real(40),
                width_factor: real(41),
                oblique_angle: real(50),
                backward: generation.map(|g| g & 2 != 0),
                upside_down: generation.map(|g| g & 4 != 0),
                ..Default::default()
            };
            let unchanged = ocs_plugin_api::host::TextStyleConfig { name: config.name.clone(), ..Default::default() };
            if config != unchanged {
                table_op(TableOperation::TextStyleModify { config })?;
            }
        }
        Ok(())
    }
}

/// `*Model_Space` and the `*Paper_Space` blocks, which `tblsearch` and
/// `tblnext` do not list.
fn is_layout_block(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    upper.starts_with("*MODEL_SPACE") || upper.starts_with("*PAPER_SPACE")
}

/// The handle and record class of a symbol table entry.
fn table_record_handle(doc: &CadDocument, table: &str, name: &str) -> Option<(u64, &'static str)> {
    Some(match table {
        "LAYER" => (doc.layers.get(name)?.handle.value(), "AcDbLayerTableRecord"),
        "LTYPE" => (doc.line_types.get(name)?.handle.value(), "AcDbLinetypeTableRecord"),
        "STYLE" => (doc.text_styles.get(name)?.handle.value(), "AcDbTextStyleTableRecord"),
        "DIMSTYLE" => (doc.dim_styles.get(name)?.handle.value(), "AcDbDimStyleTableRecord"),
        "APPID" => (doc.app_ids.get(name)?.handle.value(), "AcDbRegAppTableRecord"),
        "VIEW" => (doc.views.get(name)?.handle.value(), "AcDbViewTableRecord"),
        "VPORT" => (doc.vports.get(name)?.handle.value(), "AcDbViewportTableRecord"),
        "UCS" => (doc.ucss.get(name)?.handle.value(), "AcDbUCSTableRecord"),
        _ => return None,
    })
}

/// Handle space for entities that exist only inside an unfinished BLOCK or INSERT sequence.
const PENDING_MAKE_PREFIX: u64 = lisp_cad::handle_space::PENDING_MAKE;

/// Show a dialog and hand its events to `callback` until it closes.
fn run_dialog_loop(
    def: ocs_plugin_api::dialog::DialogDef,
    callback: &mut dyn FnMut(&str) -> Result<String, String>,
) -> Result<String, String> {
    let bridge = if let Some(b) = crate::context::active_interactive() {
        b
    } else {
        crate::context::ensure_interactive_dialog(&def.title, def.clone())?
    };

    let response = bridge.show_dialog_interactive(def, |event| {
        let evt_json = match serde_json::to_string(&event) {
            Ok(s) => s,
            Err(_) => return ocs_plugin_api::dialog::DialogActionResponse::None,
        };
        match callback(&evt_json) {
            Ok(resp_json) => {
                serde_json::from_str(&resp_json).unwrap_or(ocs_plugin_api::dialog::DialogActionResponse::None)
            }
            Err(err) => {
                eprintln!("[opencad_lisp] Dialog callback error: {err}");
                *LAST_LISP_ERROR
                    .get_or_init(|| Mutex::new(None))
                    .lock()
                    .unwrap() = Some(err.clone());
                crate::ide::server::broadcast_to_ide(
                    &crate::ide::protocol::PluginToIde::ConsoleOutput {
                        text: format!("; error: {err}\n"),
                        is_error: true,
                    },
                );
                ocs_plugin_api::dialog::DialogActionResponse::None
            }
        }
    });

    serde_json::to_string(&response)
        .map_err(|e| format!("Failed to serialize dialog response: {e}"))
}

impl CadBridge for OpenCadRustBridge {
    fn ldata_put(&mut self, dict: &str, key: &str, val: &str) -> Result<(), String> {
        let found = self.ldata.iter_mut().find(|(d, k, _)| d.eq_ignore_ascii_case(dict) && k.eq_ignore_ascii_case(key));
        match found {
            Some(entry) => entry.2 = val.to_string(),
            None => self.ldata.push((dict.to_string(), key.to_string(), val.to_string())),
        }
        Ok(())
    }

    fn ldata_get(&self, dict: &str, key: &str) -> Option<String> {
        self.ldata
            .iter()
            .find(|(d, k, _)| d.eq_ignore_ascii_case(dict) && k.eq_ignore_ascii_case(key))
            .map(|(_, _, v)| v.clone())
    }

    fn ldata_list(&self, dict: &str) -> Vec<(String, String)> {
        self.ldata
            .iter()
            .filter(|(d, _, _)| d.eq_ignore_ascii_case(dict))
            .map(|(_, k, v)| (k.clone(), v.clone()))
            .collect()
    }

    fn ldata_delete(&mut self, dict: &str, key: &str) -> Result<(), String> {
        self.ldata.retain(|(d, k, _)| !(d.eq_ignore_ascii_case(dict) && k.eq_ignore_ascii_case(key)));
        Ok(())
    }

    fn execute_command(&mut self, cmd: &str) -> Result<(), String> {
        let tokens: Vec<String> = cmd.split_whitespace().map(|s| s.to_string()).collect();
        self.execute_command_args(&tokens)
    }

    fn execute_command_args(&mut self, args: &[String]) -> Result<(), String> {
        self.flush_host_dirty_now();
        self.invalidate_ent_next_cache();
        let Some((mut norm_args, prev_active)) = self.normalize_and_track_command(args) else {
            self.executed_commands.push(args.join(" "));
            return Ok(());
        };

        let cmd_line = norm_args.join(" ");
        self.executed_commands.push(cmd_line.clone());

        let is_layer_cmd = norm_args[0]
            .trim()
            .trim_start_matches(|c| c == '_' || c == '.')
            .eq_ignore_ascii_case("-LAYER")
            || norm_args[0]
                .trim()
                .trim_start_matches(|c| c == '_' || c == '.')
                .eq_ignore_ascii_case("LAYER");
        if is_layer_cmd {
            self.update_layer_sysvar_from_tokens(&norm_args, 1);
        } else if prev_active.as_deref() == Some("-LAYER") {
            self.update_layer_sysvar_from_tokens(&norm_args, 0);
        }

        if let Some(bridge) = active_interactive() {
            if norm_args.iter().any(|t| is_pause_token(t)) {
                // A pause needs the user, and the stream has no prompt of its
                // own: the program runs the command from where it stands.
                if let Some(state) = self.stream_state.take().filter(|_| !starts_stream(&norm_args[0])) {
                    norm_args.splice(0..0, stream_so_far(&state));
                }
            } else {
                let token_strs: Vec<&str> = norm_args.iter().map(|s| s.as_str()).collect();
                if self.process_stream_tokens(&token_strs) {
                    return Ok(());
                }
            }
            // The command runs now, on the drawing as the routine left it,
            // and the routine goes on after it (#5215). Inside a dialog it
            // still waits for the routine to end.
            if !self.leave_input() {
                dispatch_command_tokens_to_host(&norm_args, |cmd| bridge.queue_command(cmd.to_string()));
                return Ok(());
            }
        }

        // DTEXT takes its text from the keyboard, not from the routine: with no
        // text given, the routine goes on when the user has typed it (#6266).
        let types_text = norm_args[0]
            .trim()
            .trim_start_matches(|c| c == '_' || c == '.')
            .eq_ignore_ascii_case("DTEXT");
        let pauses = types_text || norm_args.iter().any(|t| is_pause_token(t));
        let res = with_host(|host| {
            if norm_args.len() > 1 {
                let first_norm = norm_args[0]
                    .trim()
                    .trim_start_matches(|c| c == '_' || c == '.')
                    .to_uppercase();
                if matches!(
                    first_norm.as_str(),
                    "MOVE" | "3DMOVE" | "COPY" | "ROTATE" | "SCALE" | "STRETCH" | "MIRROR" | "ERASE"
                ) {
                    let _ = host.set_selection(&[]);
                }
            }
            dispatch_command_tokens_to_host(&norm_args, |cmd| {
                let _ = host.execute_command(cmd);
            });
            Ok(())
        });
        // A pause waits for the user: the routine goes on once it is
        // answered, as `LSPRESUME` (#5218).
        if pauses && crate::context::get_worker_tx().is_some() {
            let ticket = NEXT_OUTPUT_TICKET.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let waits = with_host(|host| {
                host.execute_command(&format!("_AFTERPAUSE {RESUME_COMMAND} {ticket}"))
            })
            .unwrap_or(false);
            if waits {
                wait_for_resume(ticket);
                self.invalidate_ent_next_cache();
            }
        }

        match res {
            Ok(r) => r,
            Err(_) => Ok(()),
        }
    }

    fn register_command(&mut self, name: &str, _description: &str) -> Result<(), String> {
        let tab_id = crate::context::get_active_tab_id();
        {
            let mut cmds = get_registered_commands().lock().unwrap_or_else(|e| e.into_inner());
            cmds.entry(tab_id)
                .or_default()
                .insert(name.to_uppercase(), name.to_string());
        }
        // Let the host offer the command in the command line's autocomplete.
        let _ = with_host(|h| h.register_command_name(name));
        Ok(())
    }

    fn unregister_command(&mut self, name: &str) -> Result<(), String> {
        let tab_id = crate::context::get_active_tab_id();
        let mut cmds = get_registered_commands().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tab_cmds) = cmds.get_mut(&tab_id) {
            tab_cmds.remove(&name.to_uppercase());
        }
        // The command line must stop offering it.
        let _ = with_host(|h| h.unregister_command_name(name));
        Ok(())
    }

    fn table_make(
        &mut self,
        point: [f64; 3],
        rows: usize,
        cols: usize,
        row_height: f64,
        col_width: f64,
    ) -> Result<u64, String> {
        let mut table = with_document(|doc| crate::table_ops::make(doc, point, rows, cols, row_height, col_width))?;
        table.common.layer = self.current_layer();
        if let Some(color) = self.current_color {
            table.common.color = color;
        }
        self.place_made_entity(EntityType::Table(Box::new(table)), None)
    }

    fn table_edit(&mut self, handle: u64, edit: &lisp_cad::bridge::TableEdit) -> Result<(), String> {
        // In a batched evaluation the edited table waits in the write batch,
        // like an entmod: storing it on every cell edit made the next read
        // fetch the whole drawing again, so filling a table took minutes.
        if self.defer_host_dirty && active_interactive().is_none() {
            let h = Handle::new(handle);
            let buffered = match self.write_batch.lock().unwrap().lookup(h) {
                BatchLookup::Updated(EntityType::Table(table)) => Some((**table).clone()),
                BatchLookup::Deleted => return Err(format!("{handle:X} is not a table")),
                _ => None,
            };
            let mut table = match buffered {
                Some(table) => table,
                None => self.find_table(handle)?,
            };
            with_document(|doc| crate::table_ops::edit(doc, &mut table, edit))??;
            let need_flush = self.write_batch.lock().unwrap().queue_update(h, EntityType::Table(Box::new(table)));
            self.host_geometry_dirty
                .store(true, std::sync::atomic::Ordering::Relaxed);
            if need_flush {
                self.flush_host_writes_now();
            }
            return Ok(());
        }
        let mut table = self.find_table(handle)?;
        with_document(|doc| crate::table_ops::edit(doc, &mut table, edit))??;
        self.store_entity(EntityType::Table(Box::new(table)))
    }

    fn hatch_edit(&mut self, handle: u64, edit: &lisp_cad::bridge::HatchEdit) -> Result<(), String> {
        let mut hatch = self.find_hatch(handle)?;
        let mut objects = Vec::new();
        if let lisp_cad::bridge::HatchEdit::Loop { objects: handles, .. } = edit {
            for object in handles {
                let found = self.find_entity(*object, |ent| Some(ent.clone()))?;
                objects.push(found.ok_or_else(|| format!("{object:X} is not in the drawing"))?);
            }
        }
        hatch_loops::edit(&mut hatch, edit, &objects)?;
        self.store_entity(EntityType::Hatch(Box::new(hatch)))
    }

    fn hatch_copy(&mut self, handle: u64, mirror: Option<([f64; 3], [f64; 3])>) -> Result<u64, String> {
        let mut hatch = hatch_loops::copy(&self.find_hatch(handle)?);
        if let Some((p1, p2)) = mirror {
            hatch_loops::mirror(&mut hatch, p1, p2);
        }
        self.place_made_entity(EntityType::Hatch(Box::new(hatch)), None)
    }

    fn hatch_area(&self, handle: u64) -> Result<f64, String> {
        self.find_hatch(handle)?
            .area()
            .ok_or_else(|| "the area of this hatch is not known".to_string())
    }

    fn table_get(&self, handle: u64, query: lisp_cad::bridge::TableQuery) -> Result<DxfValue, String> {
        let table = self.find_table(handle)?;
        with_document(|doc| crate::table_ops::get(doc, &table, query))?
    }

    fn table_hit_test(&self, handle: u64, point: [f64; 3]) -> Result<Option<(usize, usize)>, String> {
        let table = self.find_table(handle)?;
        Ok(crate::table_ops::hit_test(&table, Vector3::new(point[0], point[1], point[2])))
    }

    fn vp_layer_color(
        &mut self,
        layers: &str,
        color: lisp_cad::bridge::VpColor,
        layout: Option<&str>,
        except: &[u64],
    ) -> Result<(), String> {
        let color = match color {
            lisp_cad::bridge::VpColor::Index(i) => ocs_plugin_api::host::codec::types::Color::Index(i),
            lisp_cad::bridge::VpColor::Rgb([r, g, b]) => ocs_plugin_api::host::codec::types::Color::Rgb { r, g, b },
        };
        let operation = ocs_plugin_api::host::TableOperation::LayerViewportColor {
            layers: layers.to_owned(),
            layout: layout.map(str::to_owned),
            viewports: Vec::new(),
            except: except.iter().map(|h| Handle::new(*h)).collect(),
            color,
        };
        with_host(|h| block_objects::table_op_synced(h, operation))
            .map_err(|e| e.to_string())?
            .map(|_| ())
    }

    fn drawing_property(&self, name: &str) -> Option<String> {
        with_host(|h| {
            let info = &h.document().summary_info;
            let value = match name {
                "TITLE" => &info.title,
                "SUBJECT" => &info.subject,
                "AUTHOR" => &info.author,
                "KEYWORDS" => &info.keywords,
                "COMMENTS" => &info.comments,
                "LASTSAVEDBY" => &info.last_saved_by,
                "REVISIONNUMBER" => &info.revision_number,
                "HYPERLINKBASE" => &info.hyperlink_base,
                _ => return None,
            };
            Some(value.clone())
        })
        .ok()
        .flatten()
    }

    fn custom_properties(&self) -> Vec<(String, String)> {
        with_host(|h| h.document().summary_info.custom_properties.clone()).unwrap_or_default()
    }

    fn set_custom_property(&mut self, name: &str, value: &str) -> Result<(), String> {
        let operation = ocs_plugin_api::host::TableOperation::CustomPropertiesSet {
            properties: vec![(name.to_owned(), value.to_owned())],
        };
        with_host(|h| block_objects::table_op_synced(h, operation))
            .map_err(|e| e.to_string())?
            .map(|_| ())
    }

    fn set_drawing_properties(
        &mut self,
        standard: &[(String, String)],
        custom: Option<Vec<(String, String)>>,
    ) -> Result<(), String> {
        let (mut title, mut subject, mut author, mut keywords) = (None, None, None, None);
        let (mut comments, mut revision_number, mut hyperlink_base) = (None, None, None);
        for (name, value) in standard {
            let field = match name.as_str() {
                "TITLE" => &mut title,
                "SUBJECT" => &mut subject,
                "AUTHOR" => &mut author,
                "KEYWORDS" => &mut keywords,
                "COMMENTS" => &mut comments,
                "REVISIONNUMBER" => &mut revision_number,
                "HYPERLINKBASE" => &mut hyperlink_base,
                other => return Err(format!("{other} is not a drawing property that can be set")),
            };
            *field = Some(value.clone());
        }
        let operation = ocs_plugin_api::host::TableOperation::DrawingPropertiesSet {
            title,
            subject,
            author,
            keywords,
            comments,
            revision_number,
            hyperlink_base,
            custom,
        };
        with_host(|h| block_objects::table_op_synced(h, operation))
            .map_err(|e| e.to_string())?
            .map(|_| ())
    }

    fn block_props(&self, name: &str) -> Option<lisp_cad::bridge::BlockProps> {
        with_host(|h| {
            h.document().block_records.get(name).map(|r| lisp_cad::bridge::BlockProps {
                units: Some(r.units),
                description: Some(r.description.clone()),
                explodable: Some(r.explodable),
                scale_uniformly: Some(r.scale_uniformly),
            })
        })
        .ok()
        .flatten()
    }

    fn entity_extents(&self, handle: u64) -> Option<Result<([f64; 3], [f64; 3]), String>> {
        self.flush_host_writes_now();
        if let Some(active) = active_interactive() {
            if let Ok(guard) = active.doc_snapshot.lock() {
                if let Some(doc) = guard.as_ref() {
                    let measure = |ent: &EntityType| {
                        with_host(|h| h.entity_bounds(ent))
                            .map_err(|e| e.to_string())?
                    };
                    return extents::of_handle_with_measurer(doc, handle, Some(&measure));
                }
            }
        }
        with_host(|host| {
            let doc = host.document();
            let measure = |ent: &EntityType| host.entity_bounds(ent);
            extents::of_handle_with_measurer(doc, handle, Some(&measure))
        })
        .ok()
        .flatten()
    }

    fn text_box(&self, records: &[(i16, DxfValue)]) -> Option<([f64; 3], [f64; 3])> {
        let value = records
            .iter()
            .find(|(c, _)| *c == 1)
            .and_then(|(_, v)| match v {
                DxfValue::Str(s) => Some(s.as_str()),
                _ => None,
            })
            .unwrap_or("");
        if value.is_empty() {
            return Some(([0.0; 3], [0.0; 3]));
        }
        let dxf_num = |code: i16| {
            records.iter().find(|(c, _)| *c == code).and_then(|(_, v)| match v {
                DxfValue::Real(r) => Some(*r),
                DxfValue::Int(n) => Some(*n as f64),
                _ => None,
            })
        };
        let dxf_int = |code: i16| {
            records.iter().find(|(c, _)| *c == code).and_then(|(_, v)| match v {
                DxfValue::Int(n) => Some(*n),
                DxfValue::Real(r) => Some(*r as i64),
                _ => None,
            })
        };
        let explicit_style = records.iter().find(|(c, _)| *c == 7).and_then(|(_, v)| match v {
            DxfValue::Str(s) if !s.is_empty() => Some(s.as_str()),
            _ => None,
        });
        let explicit_height = dxf_num(40).filter(|h| *h > 0.0);
        let explicit_width = dxf_num(41).filter(|w| *w > 0.0);
        let explicit_oblique = dxf_num(51);
        let generation_flags = dxf_int(71).unwrap_or(0) as i16;
        let default_style = match self.get_var("TEXTSTYLE") {
            Ok(DxfValue::Str(s)) if !s.is_empty() => s,
            _ => "Standard".to_string(),
        };
        let default_height = match self.get_var("TEXTSIZE") {
            Ok(DxfValue::Real(r)) if r > 0.0 => r,
            Ok(DxfValue::Int(n)) if n > 0 => n as f64,
            _ => 2.5,
        };
        let style_name = explicit_style.unwrap_or(default_style.as_str()).to_string();
        let (style_height, style_width, style_oblique) = with_document(|doc| {
            doc.text_styles
                .get(&style_name)
                .map(|s| {
                    (
                        (s.height > 0.0).then_some(s.height),
                        (s.width_factor > 0.0).then_some(s.width_factor),
                        Some(s.oblique_angle),
                    )
                })
                .unwrap_or((None, None, None))
        })
        .unwrap_or((None, None, None));
        let mut text = ocs_plugin_api::host::codec::entities::Text::with_value(
            value,
            ocs_plugin_api::host::codec::types::Vector3::ZERO,
        );
        text.style = style_name;
        text.height = explicit_height.or(style_height).unwrap_or(default_height);
        text.width_factor = explicit_width.or(style_width).unwrap_or(1.0);
        text.oblique_angle = explicit_oblique.or(style_oblique).unwrap_or(0.0);
        text.generation_flags = generation_flags;
        text.rotation = 0.0;
        text.horizontal_alignment =
            ocs_plugin_api::host::codec::entities::TextHorizontalAlignment::Left;
        text.vertical_alignment =
            ocs_plugin_api::host::codec::entities::TextVerticalAlignment::Baseline;
        text.alignment_point = None;
        text.normal = ocs_plugin_api::host::codec::types::Vector3::UNIT_Z;
        with_host(|host| match host.entity_bounds(&EntityType::Text(Box::new(text))) {
            Ok(Some((min, max))) => Some(([min[0], min[1], 0.0], [max[0], max[1], 0.0])),
            Ok(None) => Some(([0.0; 3], [0.0; 3])),
            Err(_) => None,
        })
        .ok()
        .flatten()
    }

    fn block_members(&self, name: &str) -> Option<Vec<u64>> {
        self.flush_host_writes_now();
        with_document(|doc| doc.block_records.get(name).map(|b| block_objects::members(doc, b)))
            .ok()
            .flatten()
    }

    fn block_record(&self, name: &str) -> Option<u64> {
        with_document(|doc| block_objects::record_handle(doc, name))
            .ok()
            .flatten()
    }

    fn block_record_name(&self, record: u64) -> Option<String> {
        with_document(|doc| {
            doc.block_records
                .iter()
                .find(|r| r.handle.value() == record)
                .map(|r| r.name.clone())
        })
        .ok()
        .flatten()
    }

    fn block_is_dynamic(&self, name: &str) -> bool {
        with_document(|doc| dynamic_blocks::is_dynamic(doc, name)).unwrap_or(false)
    }

    fn dynamic_properties(
        &self,
        definition: &str,
        insert: u64,
    ) -> Result<Vec<lisp_cad::bridge::DynamicProperty>, String> {
        self.flush_host_writes_now();
        with_document(|doc| dynamic_blocks::properties(doc, definition, insert))?
    }

    fn set_visibility_state(
        &mut self,
        insert: u64,
        parameter: u64,
        state: &str,
    ) -> Result<(), String> {
        self.flush_host_writes_now();
        let shown = dynamic_blocks::set_visibility_state(insert, parameter, state)?;
        // An edit of the insert that still waits for the host must not bring the old block back.
        if let Some(&at) = self.deferred_entmods_index.get(&Handle::new(insert)) {
            if let Some((_, EntityType::Insert(edited), _)) = self.deferred_entmods.get_mut(at) {
                dynamic_blocks::show(edited, &shown);
            }
        }
        Ok(())
    }

    fn surface(&self, handle: u64) -> Option<lisp_cad::activex_surface::Surface> {
        use ocs_plugin_api::host::codec::classes::aec::civil::TinOperation;
        use ocs_plugin_api::host::codec::entities::ExtendedEntityData;
        self.flush_host_writes_now();
        with_document(|doc| {
            let EntityType::Extended(entity) = doc.get_entity(Handle::new(handle))? else { return None };
            let ExtendedEntityData::Civil(data) = &entity.data else { return None };
            let tin = data.tin_surface().or_else(|| data.tin_snapshot())?;
            let volume_factors = data.tin_definitions().and_then(|(list, _)| {
                list.into_iter().find_map(|d| match d.operation {
                    TinOperation::TinVolume { cut_factor, fill_factor } => Some((cut_factor, fill_factor)),
                    _ => None,
                })
            });
            Some(lisp_cad::activex_surface::Surface {
                name: data.surface_name().unwrap_or_default(),
                triangles: tin.visible_triangles().map(|t| t.map(|p| [p.x, p.y, p.z])).collect(),
                volume_factors,
            })
        })
        .ok()
        .flatten()
    }

    fn extension_dictionary(&self, owner: u64) -> Option<u64> {
        self.flush_host_writes_now();
        with_document(|doc| dynamic_blocks::extension_dictionary(doc, owner))
            .ok()
            .flatten()
    }

    fn block_make(&mut self, name: &str, base_point: [f64; 3]) -> Result<(), String> {
        block_objects::make_block(name, base_point)
    }

    fn block_delete(&mut self, name: &str) -> Result<(), String> {
        self.flush_host_writes_now();
        block_objects::delete_block(name)
    }

    fn block_target(&mut self, name: Option<&str>) {
        self.block_target = name.map(str::to_owned);
    }

    fn set_block_props(&mut self, name: &str, props: lisp_cad::bridge::BlockProps) -> Result<(), String> {
        use ocs_plugin_api::host::TableOperation;
        let lisp_cad::bridge::BlockProps { units, description, explodable, scale_uniformly } = props;
        let mut operations = Vec::new();
        if let Some(units) = units {
            operations.push(TableOperation::BlockUnitsSet { name: name.to_owned(), units });
        }
        if description.is_some() || explodable.is_some() || scale_uniformly.is_some() {
            operations.push(TableOperation::BlockModify {
                name: name.to_owned(),
                description,
                explodable,
                scale_uniformly,
            });
        }
        for operation in operations {
            with_host(|h| block_objects::table_op_synced(h, operation)).map_err(|e| e.to_string())??;
        }
        Ok(())
    }

    fn plot_media_names(&self, device: &str) -> Result<Vec<String>, String> {
        with_host(|h| h.plot_media_names(device)).map_err(|e| e.to_string())?
    }

    fn layout_object(&self, layout: &str) -> Option<Vec<(i16, DxfValue)>> {
        use ocs_plugin_api::host::document::objects::ObjectType;
        with_document(|doc| {
            let handle = doc.objects.iter().find_map(|(handle, object)| match object {
                ObjectType::Layout(l) if l.name.eq_ignore_ascii_case(layout) => Some(handle.value()),
                _ => None,
            })?;
            dynamic_blocks::object_to_dxf(doc, handle)
        })
        .ok()
        .flatten()
    }

    fn set_layout_plot(&mut self, layout: &str, groups: &[(i16, DxfValue)]) -> Result<(), String> {
        let (mut texts, mut reals, mut ints) = (Vec::new(), Vec::new(), Vec::new());
        for (code, value) in groups {
            match (code, value) {
                (1 | 2 | 4 | 6 | 7, DxfValue::Str(text)) => texts.push((*code, text.clone())),
                (40..=49 | 140..=149, DxfValue::Real(r)) => reals.push((*code, *r)),
                (40..=49 | 140..=149, DxfValue::Int(n)) => reals.push((*code, *n as f64)),
                (70..=77, DxfValue::Int(n)) => {
                    let n = i16::try_from(*n).map_err(|_| format!("group {code} is out of range: {n}"))?;
                    ints.push((*code, n));
                }
                // The object's name, owner, subclass and reactor groups.
                (-1 | 0 | 5 | 100 | 102 | 330 | 360, _) => {}
                _ => return Err(format!("group {code} is not a page setup group")),
            }
        }
        self.flush_host_writes_now();
        table_op(ocs_plugin_api::host::TableOperation::LayoutSetPlotSettings {
            name: layout.to_owned(),
            texts,
            reals,
            ints,
        })
    }

    fn layout_names(&self) -> Vec<String> {
        use ocs_plugin_api::host::document::objects::ObjectType;
        with_host(|h| {
            // During a command step the cached document is the one from before the step;
            // ask the host for its live copy so layouts made in this step are listed.
            let live;
            let doc = if active_interactive().is_some() {
                live = block_objects::host_document(h);
                &live
            } else {
                h.document()
            };
            let mut layouts: Vec<(i16, String)> = doc
                .objects
                .values()
                .filter_map(|object| match object {
                    ObjectType::Layout(l) if !l.name.eq_ignore_ascii_case("Model") => {
                        Some((l.tab_order, l.name.clone()))
                    }
                    _ => None,
                })
                .collect();
            layouts.sort();
            layouts.into_iter().map(|(_, name)| name).collect()
        })
        .unwrap_or_default()
    }

    fn reg_app(&mut self, name: &str) -> Result<bool, String> {
        if self.tbl_search("APPID", name).is_some() {
            return Ok(false);
        }
        self.registered_apps.push(name.to_owned());
        Ok(true)
    }

    fn ent_get(&self, handle: u64, app_list: Option<&[String]>) -> Result<Vec<(i16, DxfValue)>, String> {
        if handle == lisp_cad::activex::DICT_ROOT_HANDLE || self.dictionaries.contains_key(&handle) {
            let mut out = vec![
                (-1, DxfValue::Handle(handle)),
                (0, DxfValue::Str("DICTIONARY".into())),
                (5, DxfValue::Handle(handle)),
            ];
            if let Some(meta) = self.dict_objects.get(&handle) {
                if let Some((_, owner)) = meta.iter().find(|(c, _)| *c == 330) {
                    out.push((330, owner.clone()));
                }
            }
            out.push((100, DxfValue::Str("AcDbDictionary".into())));
            if let Some(entries) = self.dictionaries.get(&handle) {
                for (k, v) in entries {
                    out.push((3, DxfValue::Str(k.clone())));
                    out.push((350, DxfValue::Handle(*v)));
                }
            }
            return Ok(out);
        }

        if let Some((tbl, sym)) = self.table_obj_lookup.get(&handle).cloned() {
            if tbl.eq_ignore_ascii_case("BLOCK") {
                self.flush_host_writes_now();
            }
            let mut rec = table_record(&tbl, &sym)
                .ok_or_else(|| format!("Table object handle {:X} not found", handle))?;
            let record = with_document(|doc| table_record_handle(doc, &tbl, &sym)).ok().flatten();
            if let (Some((real, class)), Some(kind)) = (record, rec.first().cloned()) {
                let mut out = vec![
                    (-1, DxfValue::Handle(handle)),
                    kind,
                    (5, DxfValue::Handle(real)),
                    (100, DxfValue::Str("AcDbSymbolTableRecord".into())),
                    (100, DxfValue::Str(class.into())),
                ];
                out.extend(rec.into_iter().skip(1));
                if tbl == "LAYER" {
                    let extra = with_document(|doc| {
                        doc.layers.get(&sym).map(|l| (l.is_plottable, l.line_weight.value()))
                    })
                    .ok()
                    .flatten();
                    if let Some((plot, weight)) = extra {
                        out.push((290, DxfValue::Int(i64::from(plot))));
                        out.push((370, DxfValue::Int(weight as i64)));
                    }
                }
                return Ok(out);
            }
            if !rec.iter().any(|(c, _)| *c == -1) {
                rec.insert(0, (-1, DxfValue::Handle(handle)));
            }
            if !rec.iter().any(|(c, _)| *c == 5) {
                rec.push((5, DxfValue::Handle(handle)));
            }
            if tbl == "BLOCK" {
                let owner = with_document(|doc| block_objects::record_handle(doc, &sym)).ok().flatten();
                rec.extend(owner.map(|h| (330, DxfValue::Handle(h))));
                rec.push((8, DxfValue::Str("0".into())));
            }
            return Ok(rec);
        }

        if let Some(obj) = self.dict_objects.get(&handle) {
            return Ok(obj.clone());
        }

        let h = Handle::new(handle);
        let mut result = None;

        if let Some(bridge) = active_interactive() {
            if let Some((owner, child)) = dxf_entities::decode_polyline_child(handle) {
                if let Some(dxf) = bridge
                    .query_entity(owner.value(), |ent| {
                        dxf_entities::polyline_child_from_entity(owner, ent, child, handle)
                    })
                    .flatten()
                {
                    return Ok(dxf);
                }
            }
            if let Ok(guard) = bridge.doc_snapshot.lock() {
                if let Some(dxf) = guard
                    .as_ref()
                    .and_then(|doc| insert_child_to_dxf(doc, handle, app_list, None))
                {
                    return Ok(dxf);
                }
            }
            // query_entity holds the snapshot lock while it reads, so the layouts come first.
            let layouts = bridge
                .doc_snapshot
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(entity_header::Layouts::of))
                .unwrap_or_default();
            result = bridge.query_entity(handle, |ent| {
                let mut dxf = entity_to_dxf_with_xdata(ent, h, app_list, None);
                entity_header::add(&mut dxf, ent, &layouts);
                dxf
            });
            if let Some(dxf) = result {
                return Ok(dxf);
            }
            return with_document(|doc| dynamic_blocks::object_to_dxf(doc, handle))
                .ok()
                .flatten()
                .ok_or_else(|| format!("Entity <{:X}> not found in snapshot", handle));
        }

        if result.is_none() {
            let (buffered_ent, needs_flush, has_pending) = {
                let batch = self.write_batch.lock().unwrap_or_else(|e| e.into_inner());
                match batch.lookup(h) {
                    BatchLookup::Deleted => {
                        return Err(format!("Entity handle {} not found", handle));
                    }
                    BatchLookup::Updated(_) if app_list.is_some() => (None, true, false),
                    BatchLookup::Updated(ent) => (Some(ent.clone()), false, false),
                    BatchLookup::NotBuffered => (None, false, batch.has_pending_writes()),
                }
            };
            if let Some(ent) = buffered_ent {
                let mut dxf = entity_to_dxf(&ent);
                let _ = with_host(|host| {
                    entity_header::add_for_doc(&mut dxf, &ent, host.document());
                });
                return Ok(dxf);
            }
            if needs_flush {
                self.flush_host_writes_now();
            }
            let mut retry_after_flush = false;
            let _ = with_host(|host| {
                let doc = host.document();
                let direct_ent = doc.get_entity(h);
                // If writes are buffered and `h` is not a plain top-level entity (e.g., a
                // nested ATTRIB / SEQEND whose parent INSERT may be buffered), flush first
                // so `insert_child_to_dxf` sees the latest INSERT state.
                let is_plain_direct = direct_ent.is_some_and(|e| {
                    !matches!(e, EntityType::AttributeEntity(_) | EntityType::Seqend(_))
                });
                if has_pending && !is_plain_direct {
                    retry_after_flush = true;
                    return;
                }
                if is_plain_direct {
                    let ent = direct_ent.unwrap();
                    let mut dxf = entity_to_dxf_with_xdata(ent, h, app_list, Some(host));
                    entity_header::add_for_doc(&mut dxf, ent, doc);
                    result = Some(dxf);
                } else if let Some(dxf) = insert_child_to_dxf(doc, handle, app_list, Some(host))
                    .or_else(|| dxf_entities::polyline_child_to_dxf(doc, handle))
                {
                    result = Some(dxf);
                } else if let Some(ent) = direct_ent {
                    let mut dxf = entity_to_dxf_with_xdata(ent, h, app_list, Some(host));
                    entity_header::add_for_doc(&mut dxf, ent, doc);
                    result = Some(dxf);
                } else {
                    result = dynamic_blocks::object_to_dxf(doc, handle);
                }
            });
            if retry_after_flush {
                self.flush_host_writes_now();
                let _ = with_host(|host| {
                    let doc = host.document();
                    let direct_ent = doc.get_entity(h);
                    let is_plain_direct = direct_ent.is_some_and(|e| {
                        !matches!(e, EntityType::AttributeEntity(_) | EntityType::Seqend(_))
                    });
                    if is_plain_direct {
                        let ent = direct_ent.unwrap();
                        let mut dxf = entity_to_dxf_with_xdata(ent, h, app_list, Some(host));
                        entity_header::add_for_doc(&mut dxf, ent, doc);
                        result = Some(dxf);
                    } else if let Some(dxf) = insert_child_to_dxf(doc, handle, app_list, Some(host))
                        .or_else(|| dxf_entities::polyline_child_to_dxf(doc, handle))
                    {
                        result = Some(dxf);
                    } else if let Some(ent) = direct_ent {
                        let mut dxf = entity_to_dxf_with_xdata(ent, h, app_list, Some(host));
                        entity_header::add_for_doc(&mut dxf, ent, doc);
                        result = Some(dxf);
                    } else {
                        result = dynamic_blocks::object_to_dxf(doc, handle);
                    }
                });
            }
        }

        result.ok_or_else(|| format!("Entity handle {} not found", handle))
    }

    fn ent_mod(&mut self, elist: &[(i16, DxfValue)]) -> Result<(), String> {
        let structural_type = elist
            .iter()
            .find(|(c, _)| *c == 0)
            .and_then(|(_, v)| match v {
                DxfValue::Str(s) => Some(s.as_str()),
                _ => None,
            })
            .is_none_or(|t| {
                t.eq_ignore_ascii_case("INSERT")
                    || t.eq_ignore_ascii_case("POLYLINE")
                    || t.eq_ignore_ascii_case("ATTRIB")
                    || t.eq_ignore_ascii_case("VERTEX")
                    || t.eq_ignore_ascii_case("SEQEND")
            });
        if structural_type {
            self.invalidate_ent_next_cache();
        }
        let handle_val = elist
            .iter()
            .find(|(code, _)| *code == -1)
            .or_else(|| elist.iter().find(|(code, _)| *code == 5))
            .and_then(|(_, val)| match val {
                DxfValue::Handle(h) => Some(*h),
                DxfValue::Str(s) => u64::from_str_radix(s.trim(), 16).ok(),
                DxfValue::Int(n) => Some(*n as u64),
                _ => None,
            })
            .ok_or_else(|| "No entity handle specified in entmod list".to_string())?;
        if let Some((table, name)) = self.table_obj_lookup.get(&handle_val).cloned() {
            // A layer lock or rename must see the entity edits queued before it.
            self.flush_host_writes_now();
            return self.mod_table_record(handle_val, &table, &name, elist);
        }
        let elist_etype = elist.iter().find(|(c, _)| *c == 0).and_then(|(_, v)| match v {
            DxfValue::Str(s) => Some(s.as_str()),
            _ => None,
        });
        let maybe_layout = elist_etype.is_none_or(|s| s.eq_ignore_ascii_case("LAYOUT"));
        if maybe_layout {
            if let Some(layout) = layout_named_by(handle_val) {
                // A LAYOUT object: its page setup groups go to the host.
                let groups = lisp_cad::plot_settings_part(elist).to_vec();
                return self.set_layout_plot(&layout, &groups);
            }
        }
        let mut handle = Handle::new(handle_val);
        let mut attrib_idx: Option<usize> = None;
        let mut poly_vertex_idx: Option<usize> = None;

        let maybe_insert_child = elist_etype.is_none_or(|s| {
            s.eq_ignore_ascii_case("ATTRIB") || s.eq_ignore_ascii_case("SEQEND")
        });
        if !self.dict_objects.contains_key(&handle_val) {
            // A VERTEX/SEQEND of a heavy POLYLINE is edited through its owner polyline.
            if let Some((owner, child)) = dxf_entities::decode_polyline_child(handle_val) {
                match child {
                    dxf_entities::PolylineChild::Seqend => return Ok(()),
                    dxf_entities::PolylineChild::Vertex(idx) => {
                        handle = owner;
                        poly_vertex_idx = Some(idx);
                    }
                }
            } else if maybe_insert_child {
                if let Some((owner, idx, is_seqend)) = insert_child_owner(handle_val) {
                    // An ATTRIB inside an INSERT is edited through its owner (see apply_elist_to_entity).
                    if is_seqend {
                        return Ok(());
                    }
                    handle = owner;
                    attrib_idx = idx;
                }
            }
        }

        if self.dict_objects.contains_key(&handle_val) {
            let existing_owner = self
                .dict_objects
                .get(&handle_val)
                .and_then(|r| r.iter().find(|(c, _)| *c == 330).cloned());
            let mut updated = elist.to_vec();
            if !updated.iter().any(|(c, _)| *c == -1) {
                updated.insert(0, (-1, DxfValue::Handle(handle_val)));
            }
            if !updated.iter().any(|(c, _)| *c == 5) {
                updated.push((5, DxfValue::Handle(handle_val)));
            }
            if !updated.iter().any(|(c, _)| *c == 330) {
                if let Some(owner) = existing_owner {
                    updated.push(owner);
                }
            }
            let is_xrecord = updated.iter().any(|(c, v)| {
                *c == 0 && matches!(v, DxfValue::Str(s) if s.eq_ignore_ascii_case("XRECORD"))
            });
            self.dict_objects.insert(handle_val, updated.clone());
            if is_xrecord {
                if let Some((parent_h, key)) = self.dict_parents.get(&handle_val).cloned() {
                    let path = self.dict_path_for(parent_h);
                    let path_refs: Vec<&str> = path.iter().map(|s| s.as_str()).collect();
                    let entries = dxf_to_xrecord_entries(&updated);
                    let _ = with_host(|h| {
                        let _ = h.update_xrecord(&path_refs, &key, entries);
                    });
                }
            }
            return Ok(());
        }

        let xdata_apps = extract_xdata_apps(elist);

        if let Some(active) = active_interactive() {
            let mut is_pending = false;
            let mut target_ent = active.coordinator.find_pending_entity(handle).map(|e| {
                is_pending = true;
                e
            });
            if target_ent.is_none() {
                if let Ok(guard) = active.doc_snapshot.lock() {
                    if let Some(ref doc) = *guard {
                        target_ent = doc.get_entity(handle).cloned();
                    }
                }
            }
            if let Some(mut ent) = target_ent {
                if active.query_layer_locked(&ent.common().layer) {
                    return Err(lisp_cad::bridge::ENTMOD_REFUSED.to_owned());
                }
                if let Some(i) = poly_vertex_idx {
                    dxf_entities::poly_vertex_apply(&mut ent, i, elist);
                } else {
                    apply_elist_to_entity(&mut ent, elist, xdata_apps.as_deref(), attrib_idx);
                }
                if is_pending {
                    active.coordinator.update_pending_entity(handle, ent.clone());
                }
                if let Ok(mut guard) = active.doc_snapshot.lock() {
                    if let Some(ref mut doc) = *guard {
                        if let Some(slot) = doc.get_entity_mut(handle) {
                            *slot = ent.clone();
                        }
                    }
                }
                if !is_pending {
                    if active.coordinator.is_gr_read_active() {
                        active.coordinator.mark_gr_modified(handle);
                    }
                    // An ATTRIB edit goes to the host as the attribute itself (see the direct path below).
                    let (qh, qent) = match attrib_for_host(Some(&ent), attrib_idx, handle, handle_val, &[], None) {
                        Some(attr) => (Handle::new(handle_val), attr),
                        None => (handle, ent),
                    };
                    if let Some(&idx) = self.deferred_entmods_index.get(&qh) {
                        if let Some(slot) = self.deferred_entmods.get_mut(idx) {
                            *slot = (qh, qent, xdata_apps);
                        }
                    } else {
                        let idx = self.deferred_entmods.len();
                        self.deferred_entmods.push((qh, qent, xdata_apps));
                        self.deferred_entmods_index.insert(qh, idx);
                    }
                }
            }
            return Ok(());
        }

        let defer = self.defer_host_dirty;
        if defer && attrib_idx.is_none() && poly_vertex_idx.is_none() && xdata_apps.is_none() {
            let target_layer = elist.iter().find(|(c, _)| *c == 8).and_then(|(_, v)| match v {
                DxfValue::Str(s) if !s.trim().is_empty() => Some(s.as_str()),
                _ => None,
            });
            let buffered_action = {
                let mut batch = self.write_batch.lock().unwrap_or_else(|e| e.into_inner());
                match batch.lookup(handle) {
                    BatchLookup::Deleted => Some(true),
                    BatchLookup::Updated(ent)
                        if target_layer.is_none_or(|l| l.eq_ignore_ascii_case(&ent.common().layer)) =>
                    {
                        batch.edit_if_buffered(handle, |e| {
                            apply_elist_to_entity(e, elist, None, None);
                        });
                        Some(true)
                    }
                    // Layer change on an already-buffered entity falls through to the direct
                    // path so locked/novel target layers are enforced authoritatively.
                    BatchLookup::Updated(_) => Some(false),
                    BatchLookup::NotBuffered => None,
                }
            };
            if let Some(handled) = buffered_action {
                if handled {
                    return Ok(());
                }
            } else {
                let existing = with_host(|h| {
                    let Some(ent) = h.document().get_entity(handle) else {
                        return Ok(None);
                    };
                    if h.document()
                        .layers
                        .get(&ent.common().layer)
                        .is_some_and(|l| l.is_locked())
                    {
                        return Err(true);
                    }
                    // Moving onto a locked or not-yet-registered layer rides the direct path
                    // so subsequent lock checks and `tblsearch` see the host's truth.
                    if let Some(new_layer) = target_layer {
                        if !new_layer.eq_ignore_ascii_case(&ent.common().layer) {
                            match h.document().layers.get(new_layer) {
                                Some(l) if !l.is_locked() => {}
                                _ => return Err(false),
                            }
                        }
                    }
                    Ok(Some(ent.clone()))
                })
                .map_err(|e| e.to_string())?;
                match existing {
                    Ok(Some(mut ent)) => {
                        apply_elist_to_entity(&mut ent, elist, None, None);
                        let need_flush = self.write_batch.lock().unwrap_or_else(|e| e.into_inner()).queue_update(handle, ent);
                        self.host_geometry_dirty
                            .store(true, std::sync::atomic::Ordering::Relaxed);
                        if need_flush {
                            self.flush_host_writes_now();
                        }
                        return Ok(());
                    }
                    Ok(None) => return Ok(()),
                    Err(true) => return Err(lisp_cad::bridge::ENTMOD_REFUSED.to_owned()),
                    Err(false) => {}
                }
            }
        }

        if defer {
            self.flush_host_writes_now();
        }
        let mut touched = false;
        let mut refused = false;
        let res = with_host(|h| {
            let existing = h.document().get_entity(handle).cloned();
            if existing.as_ref().is_some_and(|ent| {
                h.document()
                    .layers
                    .get(&ent.common().layer)
                    .is_some_and(|l| l.is_locked())
            }) {
                refused = true;
                return;
            }
            let xdata_handle = if attrib_idx.is_some() {
                Handle::new(handle_val)
            } else {
                handle
            };
            if let Some(apps) = &xdata_apps {
                for (app_name, records) in apps {
                    if records.is_empty() {
                        let _ = h.remove_record(xdata_handle, app_name);
                    } else {
                        let rec = dxf_to_xdata_record(app_name, records);
                        let _ = h.write_record(xdata_handle, rec);
                    }
                }
            }

            if let Some(mut ent) = existing {
                if let Some(i) = poly_vertex_idx {
                    dxf_entities::poly_vertex_apply(&mut ent, i, elist);
                } else {
                    apply_elist_to_entity(&mut ent, elist, xdata_apps.as_deref(), attrib_idx);
                }
                h.update_entity(ent);
                if defer {
                    touched = true;
                } else {
                    h.set_dirty();
                    h.bump_geometry();
                }
            }
            // The host stores an attribute edit through the attribute itself (its own handle, owned by
            // the INSERT): an INSERT whose nested copy changed is not enough, so send the attribute too.
            if let Some(attr) = attrib_for_host(
                h.document().get_entity(handle),
                attrib_idx,
                handle,
                handle_val,
                elist,
                xdata_apps.as_deref(),
            ) {
                if h.update_entity(attr) {
                    if defer {
                        touched = true;
                    } else {
                        h.set_dirty();
                        h.bump_geometry();
                    }
                }
            }
        })
        .map_err(|e| e.to_string());
        if refused {
            return Err(lisp_cad::bridge::ENTMOD_REFUSED.to_owned());
        }
        if touched {
            self.host_geometry_dirty
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
        res
    }

    fn ent_make(&mut self, elist: &[(i16, DxfValue)]) -> Result<u64, String> {
        let is_simple_canvas_make = self.block_target.is_none()
            && self.pending_block.is_none()
            && self.pending_insert.is_none()
            && self.pending_polyline.is_none()
            && elist
                .iter()
                .find(|(c, _)| *c == 0)
                .and_then(|(_, v)| match v {
                    DxfValue::Str(s) => Some(s.as_str()),
                    _ => None,
                })
                .is_some_and(|t| {
                    !t.eq_ignore_ascii_case("BLOCK")
                        && !t.eq_ignore_ascii_case("ENDBLK")
                        && !t.eq_ignore_ascii_case("INSERT")
                        && !t.eq_ignore_ascii_case("ATTRIB")
                        && !t.eq_ignore_ascii_case("POLYLINE")
                        && !t.eq_ignore_ascii_case("VERTEX")
                        && !t.eq_ignore_ascii_case("SEQEND")
                });
        let made = self.make_from_list(elist);
        match &made {
            Ok(hv) if *hv != 0 && is_simple_canvas_make => {
                let hv = *hv;
                let mut updated = false;
                if let Ok(mut guard) = self.ent_next_cache.lock() {
                    if let Some(cache) = guard.as_mut() {
                        if let Some(cur_key) = Self::current_ent_next_key() {
                            if cache.key.doc_ptr == cur_key.doc_ptr
                                && cache.key.doc_blocks_len == cur_key.doc_blocks_len
                                && cache.key.epoch == cur_key.epoch
                            {
                                if !cache.index.contains_key(&hv) {
                                    cache.index.insert(hv, cache.handles.len());
                                    cache.handles.push(hv);
                                }
                                cache.last_main_handle = Some(hv);
                                cache.key = cur_key;
                                updated = true;
                            }
                        }
                    }
                }
                if !updated {
                    self.invalidate_ent_next_cache();
                }
            }
            Ok(_) => {
                self.invalidate_ent_next_cache();
            }
            Err(_) => {
                // As in the reference, a list that fails inside a BLOCK, INSERT, or POLYLINE
                // sequence drops that sequence: its ENDBLK / SEQEND then gives nil.
                self.cancel_ent_make();
            }
        }
        made
    }

    fn cancel_ent_make(&mut self) {
        self.pending_block = None;
        self.pending_insert = None;
        self.pending_insert_xdata = None;
        self.pending_polyline = None;
        self.pending_polyline_xdata = None;
        self.invalidate_ent_next_cache();
    }

    fn take_made_block_name(&mut self) -> Option<String> {
        self.made_block_name.take()
    }

    fn ent_del(&mut self, handle: u64) -> Result<(), String> {
        self.invalidate_ent_next_cache();
        if self.dict_objects.remove(&handle).is_some() {
            if let Some((parent_h, key)) = self.dict_parents.remove(&handle) {
                let path = self.dict_path_for(parent_h);
                let path_refs: Vec<&str> = path.iter().map(|s| s.as_str()).collect();
                let _ = with_host(|h| {
                    let _ = h.delete_xrecord(&path_refs, &key);
                });
            }
            self.dictionaries.remove(&handle);
            for entries in self.dictionaries.values_mut() {
                entries.retain(|(_, h)| *h != handle);
            }
            return Ok(());
        }

        let is_pending_make = (handle & 0xFF00_0000_0000_0000) == PENDING_MAKE_PREFIX;
        let is_seqend_child = (handle & 0xFF00_0000_0000_0000) == SEQEND_HANDLE_PREFIX;
        let is_attrib_child = (handle & 0xFF00_0000_0000_0000) == ATTRIB_HANDLE_PREFIX;
        if self.table_obj_lookup.contains_key(&handle)
            || lisp_cad::activex::is_synthetic_vla_handle(handle)
            || dxf_entities::decode_polyline_child(handle).is_some()
            || insert_child_owner(handle).is_some()
            || is_pending_make
            || is_seqend_child
            || is_attrib_child
        {
            return Err(format!("Cannot delete non-entity handle {:X}", handle));
        }

        let h = Handle::new(handle);
        if let Some(active) = active_interactive() {
            let layer = active.query_entity(handle, |ent| ent.common().layer.clone());
            if layer.as_deref().is_some_and(|l| active.query_layer_locked(l)) {
                return Ok(());
            }
            let removed_pending = active.coordinator.remove_pending_entity(h);
            active.coordinator.unmark_gr_modified(h);
            if let Ok(mut guard) = active.doc_snapshot.lock() {
                if let Some(ref mut doc) = *guard {
                    doc.remove_entity(h);
                }
            }
            if let Some(pos) = self.deferred_entmods_index.remove(&h) {
                if pos + 1 == self.deferred_entmods.len() {
                    self.deferred_entmods.pop();
                } else {
                    self.deferred_entmods.remove(pos);
                    for (i, (mh, _, _)) in self.deferred_entmods.iter().enumerate().skip(pos) {
                        self.deferred_entmods_index.insert(*mh, i);
                    }
                }
            }
            if !removed_pending && self.deferred_entdels_set.insert(h) {
                self.deferred_entdels.push(h);
            }
            return Ok(());
        }
        let defer = self.defer_host_dirty;
        if defer {
            let is_locked = with_host(|host| {
                host.document().get_entity(h).is_some_and(|ent| {
                    host.document()
                        .layers
                        .get(&ent.common().layer)
                        .is_some_and(|l| l.is_locked())
                })
            })
            .unwrap_or(false);
            if is_locked {
                return Ok(());
            }
            let need_flush = self.write_batch.lock().unwrap_or_else(|e| e.into_inner()).queue_delete(h);
            self.host_geometry_dirty
                .store(true, std::sync::atomic::Ordering::Relaxed);
            if need_flush {
                self.flush_host_writes_now();
            }
            return Ok(());
        }
        let res = with_host(|host| {
            let is_locked = host.document().get_entity(h).is_some_and(|ent| {
                host.document()
                    .layers
                    .get(&ent.common().layer)
                    .is_some_and(|l| l.is_locked())
            });
            if is_locked {
                return;
            }
            host.remove_entity(h);
            host.set_dirty();
            host.bump_geometry();
        })
        .map_err(|e| e.to_string());
        res
    }

    fn ent_next(&self, handle: Option<u64>) -> Option<u64> {
        self.flush_host_writes_now();
        if let Some(prev) = handle {
            if let Some((table, name)) = self.table_obj_lookup.get(&prev) {
                if table != "BLOCK" {
                    return None;
                }
                return with_document(|doc| block_objects::first_member(doc, name)).ok().flatten();
            }
        }
        let key = Self::current_ent_next_key();
        if let Some(key) = key {
            let mut guard = self.ent_next_cache.lock().unwrap_or_else(|e| e.into_inner());
            let cache = match guard.as_ref() {
                Some(c) if c.key == key => c,
                _ => {
                    *guard = Some(Self::build_ent_next_cache(key));
                    guard.as_ref().unwrap()
                }
            };
            match handle {
                None => return cache.handles.first().copied(),
                Some(prev) => {
                    if let Some(&pos) = cache.index.get(&prev) {
                        return cache.handles.get(pos + 1).copied();
                    }
                }
            }
        }
        if let Some(prev) = handle {
            if let Ok(Some(next)) = with_document(|doc| block_objects::next_member(doc, prev)) {
                return next;
            }
        }
        None
    }

    fn ent_last(&self) -> Option<u64> {
        self.flush_host_writes_now();
        if let Some(bridge) = active_interactive() {
            if let Ok(list) = bridge.coordinator.pending_entities.lock() {
                if let Some(ent) = list.last() {
                    return Some(ent.common().handle.value());
                }
            }
        }
        if let Some(key) = Self::current_ent_next_key() {
            if let Ok(guard) = self.ent_next_cache.lock() {
                if let Some(cache) = guard.as_ref() {
                    if cache.key == key {
                        return cache.last_main_handle;
                    }
                }
            }
        }
        let mut last = None;
        let _ = with_host(|h| {
            let doc = h.document();
            let layouts: std::collections::HashSet<u64> = doc
                .block_records
                .iter()
                .filter(|r| r.is_layout())
                .map(|r| r.handle.value())
                .collect();
            for ent in doc.entities() {
                let owner = ent.common().owner_handle.value();
                if owner == 0 || layouts.contains(&owner) {
                    last = Some(ent.common().handle.value());
                }
            }
        });
        last
    }

    fn ss_get(
        &mut self,
        mode: &str,
        points: Option<&[[f64; 3]]>,
        filter: Option<&[(i16, DxfValue)]>,
    ) -> Result<Option<u64>, String> {
        let parsed_mode = parse_ssget_mode(mode);
        let single_select = parsed_mode.single_select;
        let allow_duplicates = parsed_mode.allow_duplicates;
        let reject_locked = parsed_mode.reject_locked;
        let point_only = parsed_mode.point_only;
        let _pickbox_select = parsed_mode.pickbox_select;

        let is_prev = parsed_mode.primary == "P";
        let is_last = parsed_mode.primary == "L";
        let is_implied = parsed_mode.primary == "I";
        let is_all_x = parsed_mode.primary == "X";
        let is_all_a = parsed_mode.primary == "A";
        let is_all = is_all_x || is_all_a;
        let is_spatial = matches!(parsed_mode.primary.as_str(), "W" | "C" | "BOX" | "WP" | "CP" | "F")
            || (parsed_mode.primary.is_empty() && points.is_some_and(|pts| !pts.is_empty()));
        let is_interactive = (points.is_none() || points.unwrap().is_empty())
            && !is_prev
            && !is_last
            && !is_implied
            && !is_all;
        if is_interactive {
            self.flush_host_dirty_now();
        } else {
            self.flush_host_writes_now();
        }

        let xdata_apps: Vec<String> = if let Some(filt) = filter {
            filt.iter()
                .filter_map(|(c, v)| {
                    if *c == -3 {
                        if let DxfValue::XData(apps) = v {
                            Some(apps.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>())
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                })
                .flatten()
                .collect()
        } else {
            Vec::new()
        };
        let app_list = if xdata_apps.is_empty() { None } else { Some(xdata_apps.as_slice()) };

        let mut candidates: Vec<(u64, Vec<(i16, DxfValue)>)> = Vec::new();

        if is_prev {
            for handle in &self.previous_selection {
                if let Ok(elist) = self.ent_get(*handle, app_list) {
                    candidates.push((*handle, elist));
                }
            }
        } else if is_last {
            if let Some(h) = self.ent_last() {
                if let Ok(elist) = self.ent_get(h, app_list) {
                    candidates.push((h, elist));
                }
            }
        } else if let Some(selected) = self.deferred_selection.as_ref().filter(|_| is_implied) {
            for handle in selected {
                if let Ok(elist) = self.ent_get(*handle, app_list) {
                    candidates.push((*handle, elist));
                }
            }
        } else if is_implied {
            let _ = with_host(|host| {
                let layouts = entity_header::Layouts::of(host.document());
                for h in host.selection() {
                    if let Some(ent) = host.document().get_entity(h) {
                        let mut elist = entity_list(ent, &layouts);
                        if let Some(apps) = app_list {
                            add_filter_xdata(&mut elist, host, ent, apps);
                        }
                        candidates.push((h.value(), elist));
                    }
                }
            });
        } else if is_interactive {
            flush_lisp_output();
            let mut preselected = Vec::new();
            let _ = with_host(|host| {
                let layouts = entity_header::Layouts::of(host.document());
                for h in host.selection() {
                    if let Some(ent) = host.document().get_entity(h) {
                        let mut elist = entity_list(ent, &layouts);
                        if let Some(apps) = app_list {
                            add_filter_xdata(&mut elist, host, ent, apps);
                        }
                        preselected.push((h.value(), elist));
                    }
                }
            });

            if !preselected.is_empty() {
                candidates = preselected;
            } else {
                let bridge = if let Some(b) = active_interactive() {
                    b.set_mode_flags(reject_locked, single_select, point_only);
                    Some(b)
                } else {
                    let base_h = with_host(|h| h.document().next_handle()).unwrap_or(100);
                    let doc = with_host(|h| Some(h.document().clone())).unwrap_or(None);
                    let (b, cmd_box) = LispInteractiveBridge::new("Select objects: ".to_string(), InteractionMode::Selection, base_h, doc);
                    b.set_mode_flags(reject_locked, single_select, point_only);
                    let has_host = if let Some(tx) = crate::context::get_worker_tx() {
                        tx.send(WorkerMsg::InteractiveStarted(cmd_box)).is_ok()
                    } else {
                        false
                    };
                    if has_host {
                        set_active_interactive(Some(b.clone()));
                        Some(b)
                    } else {
                        None
                    }
                };

                if let Some(b) = bridge {
                    b.set_mode_flags(reject_locked, single_select, point_only);
                    let picked_handles = b.get_selection(Some("Select objects: ")).unwrap_or_default();
                    b.set_mode_flags(false, false, false);
                    b.check_cancelled()?;
                    for h in picked_handles {
                        if let Ok(elist) = self.ent_get(h, app_list) {
                            candidates.push((h, elist));
                        } else {
                            candidates.push((h, vec![
                                (0, DxfValue::Str("LINE".into())),
                                (5, DxfValue::Str(format!("{:X}", h))),
                                (8, DxfValue::Str("0".into())),
                            ]));
                        }
                    }
                } else {
                    // Headless fallback: no interactive host listening, read document entities
                    let _ = with_host(|host| {
                        let layouts = entity_header::Layouts::of(host.document());
                        for ent in canvas_entities(host.document()) {
                            let mut elist = entity_list(ent, &layouts);
                            if let Some(apps) = app_list {
                                add_filter_xdata(&mut elist, host, ent, apps);
                            }
                            candidates.push((ent.common().handle.value(), elist));
                        }
                    });
                }
            }
        } else {
            let layouts = with_host(|host| entity_header::Layouts::of(host.document())).unwrap_or_default();
            if let Some(bridge) = active_interactive() {
                if let Ok(list) = bridge.coordinator.pending_entities.lock() {
                    // Newest first, as in the reference (see below).
                    for ent in list.iter().rev() {
                        let mut elist = entity_list(ent, &layouts);
                        if let Some(apps) = app_list {
                            add_filter_xdata_from_entity(&mut elist, ent, apps);
                        }
                        candidates.push((ent.common().handle.value(), elist));
                    }
                }
            }
            let made_in_command = candidates.len();
            let reach = points.and_then(points_box);
            // The whole filter is tried first on the type, layer and layout alone: an entity it
            // surely rejects never gets its DXF list built, which is the slow part on a large
            // drawing. A filter that cannot reject early keeps every entity for the exact test.
            let early_filter = filter.filter(|f| !f.is_empty());
            let mut keepalive = KeepaliveThrottle::new();
            let mut scanned = 0usize;
            let mut skipped_any = false;
            let mut seen: std::collections::HashSet<u64> = candidates.iter().map(|(h, _)| *h).collect();
            let need_full_dxf =
                early_filter.is_some() || points.is_some_and(|p| !p.is_empty());
            let _ = with_host(|host| {
                let mut early_cache: std::collections::HashMap<(&str, &str, u64), bool> =
                    std::collections::HashMap::new();
                for ent in canvas_entities(host.document()) {
                    scanned += 1;
                    if scanned % 256 == 0 {
                        keepalive.tick_in_host();
                    }
                    if let Some(f) = early_filter {
                        // The answer depends only on the type, the layer and the layout (its
                        // owner block), and a drawing has few of those: work it out once each.
                        let reject = match quick_type_name(ent) {
                            Some(name) => *early_cache
                                .entry((name, ent.common().layer.as_str(), ent.common().owner_handle.value()))
                                .or_insert_with(|| filter_rejects_early(ent, &layouts, f)),
                            None => false,
                        };
                        if reject {
                            // Counted as scanned, as when its list was built and then rejected.
                            skipped_any = true;
                            seen.insert(ent.common().handle.value());
                            continue;
                        }
                    }
                    // Window, crossing, polygon and fence picks only keep entities that reach the
                    // box of the given points: skip the rest before building their DXF list,
                    // which is the slow part on a large drawing.
                    if let (Some(r), Some(b)) = (reach, exact_box(ent)) {
                        if !boxes_meet(r, b) {
                            continue;
                        }
                    }
                    // An entity made in this command can be both pending and in the document.
                    if !seen.insert(ent.common().handle.value()) {
                        continue;
                    }
                    if !need_full_dxf {
                        let tab = layouts
                            .place(ent.common().owner_handle.value())
                            .map(|(_, name)| name)
                            .unwrap_or("Model");
                        candidates.push((
                            ent.common().handle.value(),
                            vec![
                                (8, DxfValue::Str(ent.common().layer.clone())),
                                (410, DxfValue::Str(tab.to_string())),
                            ],
                        ));
                        continue;
                    }
                    let mut elist = entity_list(ent, &layouts);
                    if let Some(apps) = app_list {
                        add_filter_xdata(&mut elist, host, ent, apps);
                    }
                    candidates.push((ent.common().handle.value(), elist));
                }
            });
            // The reference lists "X", window, crossing, polygon and fence selections
            // newest entity first; routines that number or process in order rely on it.
            candidates[made_in_command..].reverse();

            if candidates.is_empty() && !skipped_any && (points.is_none() || points.unwrap().is_empty()) {
                let _ = with_host(|host| {
                    for h in host.selection() {
                        if let Some(ent) = host.document().get_entity(h) {
                            let mut elist = entity_list(ent, &layouts);
                            if let Some(apps) = app_list {
                                add_filter_xdata(&mut elist, host, ent, apps);
                            }
                            candidates.push((h.value(), elist));
                        }
                    }
                });
            }
        }

        let active_tab = match self.get_var("CTAB") {
            Ok(DxfValue::Str(s)) if !s.trim().is_empty() => s,
            _ => "Model".to_string(),
        };
        let filter_layout = is_all_a || is_spatial || is_last || is_prev || is_implied;
        let exclude_frozen = is_all_a || is_spatial || is_last || is_prev || is_implied;
        let exclude_off = is_spatial || is_last || is_prev || is_implied;
        let (hidden_layers, locked_layers): (
            std::collections::HashSet<String>,
            std::collections::HashSet<String>,
        ) = if exclude_frozen || exclude_off || reject_locked {
            with_document(|doc| {
                let mut hidden = std::collections::HashSet::new();
                let mut locked = std::collections::HashSet::new();
                for l in doc.layers.iter() {
                    if (exclude_frozen && l.is_frozen()) || (exclude_off && l.is_off()) {
                        hidden.insert(l.name.to_ascii_uppercase());
                    }
                    if reject_locked && l.is_locked() {
                        locked.insert(l.name.to_ascii_uppercase());
                    }
                }
                (hidden, locked)
            })
            .unwrap_or_default()
        } else {
            (std::collections::HashSet::new(), std::collections::HashSet::new())
        };

        let filter_valid = filter.is_none_or(lisp_cad::is_dxf_filter_valid);
        let mut matches = Vec::new();
        // The handles already in `matches`: a list search per candidate is quadratic on a large selection.
        let mut matched: std::collections::HashSet<u64> = std::collections::HashSet::new();
        for (handle, elist) in candidates {
            if !filter_valid {
                break;
            }
            if filter_layout {
                let ent_tab = elist
                    .iter()
                    .find(|(c, _)| *c == 410)
                    .and_then(|(_, v)| match v {
                        DxfValue::Str(s) => Some(s.as_str()),
                        _ => None,
                    })
                    .unwrap_or("Model");
                if !ent_tab.eq_ignore_ascii_case(&active_tab) {
                    continue;
                }
            }
            if !hidden_layers.is_empty() || !locked_layers.is_empty() {
                let layer_name = elist
                    .iter()
                    .find(|(c, _)| *c == 8)
                    .and_then(|(_, v)| match v {
                        DxfValue::Str(s) => Some(s.as_str()),
                        _ => None,
                    })
                    .unwrap_or("0");
                let upper = layer_name.to_ascii_uppercase();
                if hidden_layers.contains(&upper) || locked_layers.contains(&upper) {
                    continue;
                }
            }

            // 2. Spatial check
            if !is_interactive || (points.is_some() && !points.unwrap().is_empty()) {
                let check_mode = if parsed_mode.primary.is_empty() {
                    mode
                } else {
                    &parsed_mode.primary
                };
                if !lisp_cad::check_spatial_entity(check_mode, points, &elist) {
                    continue;
                }
            }

            // 3. DXF Filter check (pre-validated once above)
            if let Some(filt) = filter {
                if !lisp_cad::eval_dxf_filter_unchecked(&elist, filt) {
                    continue;
                }
            }

            if allow_duplicates || matched.insert(handle) {
                matches.push(handle);
            }

            if single_select {
                break;
            }
        }

        if matches.is_empty() {
            return Ok(None);
        }

        self.previous_selection = matches.clone();
        let ss_handle = self.next_ss_handle;
        self.next_ss_handle += 1;
        self.selection_sets.insert(ss_handle, matches);
        Ok(Some(ss_handle))
    }

    fn ss_length(&self, ss_handle: u64) -> usize {
        self.selection_sets.get(&ss_handle).map(|s| s.len()).unwrap_or(0)
    }

    fn ss_name(&self, ss_handle: u64, index: usize) -> Option<u64> {
        self.selection_sets.get(&ss_handle).and_then(|s| s.get(index).copied())
    }

    fn ss_add(&mut self, ename: u64, ss_handle: Option<u64>) -> Result<u64, String> {
        match ss_handle {
            Some(h) => {
                let set = self.selection_sets.entry(h).or_default();
                if ename != 0 && !set.contains(&ename) {
                    set.push(ename);
                }
                Ok(h)
            }
            None => {
                let new_h = self.next_ss_handle;
                self.next_ss_handle += 1;
                let initial = if ename == 0 { Vec::new() } else { vec![ename] };
                self.selection_sets.insert(new_h, initial);
                Ok(new_h)
            }
        }
    }

    fn ss_del(&mut self, ename: u64, ss_handle: u64) -> Result<(), String> {
        if let Some(set) = self.selection_sets.get_mut(&ss_handle) {
            set.retain(|&h| h != ename);
        }
        Ok(())
    }

    fn ss_memb(&self, ename: u64, ss_handle: u64) -> bool {
        self.selection_sets.get(&ss_handle).map(|s| s.contains(&ename)).unwrap_or(false)
    }

    fn get_point_ex(
        &mut self,
        base_pt: Option<[f64; 3]>,
        prompt: &str,
    ) -> Result<lisp_cad::bridge::GetInput<[f64; 3]>, String> {
        let rb = base_pt.map(|from| RubberBandSpec::Line { from, color: None });
        self.prompt_point_with_initget(prompt, rb)
    }

    fn get_corner_ex(
        &mut self,
        base_pt: [f64; 3],
        prompt: &str,
    ) -> Result<lisp_cad::bridge::GetInput<[f64; 3]>, String> {
        let rb = Some(RubberBandSpec::Rectangle {
            corner: base_pt,
            color: None,
        });
        self.prompt_point_with_initget(prompt, rb)
    }

    fn get_dist_ex(
        &mut self,
        base_pt: Option<[f64; 3]>,
        prompt: &str,
    ) -> Result<lisp_cad::bridge::GetInput<f64>, String> {
        use crate::interactive::PointOrTextResult;
        use lisp_cad::bridge::GetInput;

        self.flush_host_dirty_now();
        let (bits, keywords) = self.init_get_state.take().unwrap_or((0, String::new()));
        let kws = parse_initget_keywords(&keywords);
        flush_lisp_output();
        let p_init = if prompt.is_empty() {
            if base_pt.is_some() {
                "Specify second point: "
            } else {
                "Specify first point: "
            }
        } else {
            prompt
        };
        let number = Some(ocs_plugin_api::host::NumberKind::Real);
        let bridge = self.get_or_start_interactive(p_init, InteractionMode::PointWithText { number })?;

        let p1 = if let Some(pt) = base_pt {
            pt
        } else {
            let p1_prompt = if prompt.is_empty() {
                "Specify first point: "
            } else {
                prompt
            };
            loop {
                match bridge.get_point_or_text_with_rubber_band(Some(p1_prompt), None, number) {
                    PointOrTextResult::Point(pt) => {
                        self.sysvars.insert("LASTPOINT".into(), DxfValue::Point(pt));
                        break pt;
                    }
                    PointOrTextResult::Enter => {
                        if bits & 1 != 0 {
                            emit_interactive_output("Requires numeric distance, two points, or option keyword.");
                            continue;
                        }
                        return Ok(GetInput::None);
                    }
                    PointOrTextResult::Text(s) => {
                        let trimmed = s.trim();
                        if trimmed.is_empty() {
                            if bits & 1 != 0 {
                                emit_interactive_output("Requires numeric distance, two points, or option keyword.");
                                continue;
                            }
                            return Ok(GetInput::None);
                        }
                        if let Some(kw) = match_initget_keyword(&kws, trimmed) {
                            return Ok(GetInput::Keyword(kw));
                        }
                        if let Some(pt) = parse_coord_text(trimmed) {
                            self.sysvars.insert("LASTPOINT".into(), DxfValue::Point(pt));
                            break pt;
                        }
                        if let Some(d) = parse_lisp_real(trimmed) {
                            match validate_initget_f64(bits, d) {
                                Ok(v) => return Ok(GetInput::Value(v)),
                                Err(msg) => {
                                    emit_interactive_output(msg);
                                    continue;
                                }
                            }
                        }
                        if bits & 128 != 0 {
                            return Ok(GetInput::Keyword(s));
                        }
                        emit_interactive_output("Requires numeric distance, two points, or option keyword.");
                    }
                    PointOrTextResult::Cancelled => {
                        bridge.check_cancelled()?;
                        return Ok(GetInput::None);
                    }
                }
            }
        };

        let p2_prompt = if !prompt.is_empty() && base_pt.is_some() {
            prompt
        } else {
            "Specify second point: "
        };
        let rb = RubberBandSpec::Line { from: p1, color: None };
        loop {
            match bridge.get_point_or_text_with_rubber_band(Some(p2_prompt), Some(rb.clone()), number) {
                PointOrTextResult::Point(pt2) => {
                    self.sysvars.insert("LASTPOINT".into(), DxfValue::Point(pt2));
                    let dx = pt2[0] - p1[0];
                    let dy = pt2[1] - p1[1];
                    let dz = if bits & 64 != 0 { 0.0 } else { pt2[2] - p1[2] };
                    let d = (dx * dx + dy * dy + dz * dz).sqrt();
                    match validate_initget_f64(bits, d) {
                        Ok(v) => return Ok(GetInput::Value(v)),
                        Err(msg) => {
                            emit_interactive_output(msg);
                            continue;
                        }
                    }
                }
                PointOrTextResult::Enter => {
                    if bits & 1 != 0 {
                        emit_interactive_output("Requires numeric distance, second point, or option keyword.");
                        continue;
                    }
                    return Ok(GetInput::None);
                }
                PointOrTextResult::Text(s) => {
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        if bits & 1 != 0 {
                            emit_interactive_output("Requires numeric distance, second point, or option keyword.");
                            continue;
                        }
                        return Ok(GetInput::None);
                    }
                    if let Some(kw) = match_initget_keyword(&kws, trimmed) {
                        return Ok(GetInput::Keyword(kw));
                    }
                    if let Some(pt2) = parse_coord_text(trimmed) {
                        self.sysvars.insert("LASTPOINT".into(), DxfValue::Point(pt2));
                        let dx = pt2[0] - p1[0];
                        let dy = pt2[1] - p1[1];
                        let dz = if bits & 64 != 0 { 0.0 } else { pt2[2] - p1[2] };
                        let d = (dx * dx + dy * dy + dz * dz).sqrt();
                        match validate_initget_f64(bits, d) {
                            Ok(v) => return Ok(GetInput::Value(v)),
                            Err(msg) => {
                                emit_interactive_output(msg);
                                continue;
                            }
                        }
                    }
                    if let Some(d) = parse_lisp_real(trimmed) {
                        match validate_initget_f64(bits, d) {
                            Ok(v) => return Ok(GetInput::Value(v)),
                            Err(msg) => {
                                emit_interactive_output(msg);
                                continue;
                            }
                        }
                    }
                    if bits & 128 != 0 {
                        return Ok(GetInput::Keyword(s));
                    }
                    emit_interactive_output("Requires numeric distance, second point, or option keyword.");
                }
                PointOrTextResult::Cancelled => {
                    bridge.check_cancelled()?;
                    return Ok(GetInput::None);
                }
            }
        }
    }

    fn get_angle_ex(
        &mut self,
        base_pt: Option<[f64; 3]>,
        prompt: &str,
        orient: bool,
    ) -> Result<lisp_cad::bridge::GetInput<f64>, String> {
        use crate::interactive::PointOrTextResult;
        use lisp_cad::bridge::GetInput;

        self.flush_host_dirty_now();
        let (bits, keywords) = self.init_get_state.take().unwrap_or((0, String::new()));
        let kws = parse_initget_keywords(&keywords);
        flush_lisp_output();

        let aunits = match self.get_var("AUNITS") {
            Ok(DxfValue::Int(n)) => n,
            Ok(DxfValue::Real(r)) => r as i64,
            _ => 0,
        };
        let angbase = match self.get_var("ANGBASE") {
            Ok(DxfValue::Real(r)) if r.is_finite() => r,
            Ok(DxfValue::Int(n)) => n as f64,
            _ => 0.0,
        };
        let angdir = match self.get_var("ANGDIR") {
            Ok(DxfValue::Int(n)) => n,
            Ok(DxfValue::Real(r)) => r as i64,
            _ => 0,
        };
        let adjust_point_angle = |raw: f64| -> f64 {
            if orient {
                raw.rem_euclid(std::f64::consts::TAU)
            } else if angdir != 0 {
                (angbase - raw).rem_euclid(std::f64::consts::TAU)
            } else {
                (raw - angbase).rem_euclid(std::f64::consts::TAU)
            }
        };
        let adjust_typed_angle = |rad: f64| -> f64 {
            if orient {
                let world = if angdir != 0 { angbase - rad } else { angbase + rad };
                world.rem_euclid(std::f64::consts::TAU)
            } else {
                rad
            }
        };

        let p_init = if prompt.is_empty() {
            if base_pt.is_some() {
                "Specify second point: "
            } else {
                "Specify angle or first point: "
            }
        } else {
            prompt
        };
        let number = Some(ocs_plugin_api::host::NumberKind::Real);
        let bridge = self.get_or_start_interactive(p_init, InteractionMode::PointWithText { number })?;

        let p1 = if let Some(pt) = base_pt {
            pt
        } else {
            loop {
                match bridge.get_point_or_text_with_rubber_band(Some(p_init), None, number) {
                    PointOrTextResult::Point(pt) => {
                        self.sysvars.insert("LASTPOINT".into(), DxfValue::Point(pt));
                        break pt;
                    }
                    PointOrTextResult::Enter => {
                        if bits & 1 != 0 {
                            emit_interactive_output("Requires valid numeric angle, two points, or option keyword.");
                            continue;
                        }
                        return Ok(GetInput::None);
                    }
                    PointOrTextResult::Text(s) => {
                        let trimmed = s.trim();
                        if trimmed.is_empty() {
                            if bits & 1 != 0 {
                                emit_interactive_output("Requires valid numeric angle, two points, or option keyword.");
                                continue;
                            }
                            return Ok(GetInput::None);
                        }
                        if let Some(kw) = match_initget_keyword(&kws, trimmed) {
                            return Ok(GetInput::Keyword(kw));
                        }
                        if let Some(pt) = parse_coord_text(trimmed) {
                            self.sysvars.insert("LASTPOINT".into(), DxfValue::Point(pt));
                            break pt;
                        }
                        if let Some(rad) = parse_angle_input(trimmed, aunits) {
                            let ang = adjust_typed_angle(rad);
                            match validate_initget_f64(bits, ang) {
                                Ok(v) => return Ok(GetInput::Value(v)),
                                Err(msg) => {
                                    emit_interactive_output(msg);
                                    continue;
                                }
                            }
                        }
                        if bits & 128 != 0 {
                            return Ok(GetInput::Keyword(s));
                        }
                        emit_interactive_output("Requires valid numeric angle, two points, or option keyword.");
                    }
                    PointOrTextResult::Cancelled => {
                        bridge.check_cancelled()?;
                        return Ok(GetInput::None);
                    }
                }
            }
        };

        let p2_prompt = if !prompt.is_empty() && base_pt.is_some() {
            prompt
        } else {
            "Specify second point: "
        };
        let rb = RubberBandSpec::Line { from: p1, color: None };
        loop {
            match bridge.get_point_or_text_with_rubber_band(Some(p2_prompt), Some(rb.clone()), number) {
                PointOrTextResult::Point(pt2) => {
                    self.sysvars.insert("LASTPOINT".into(), DxfValue::Point(pt2));
                    let raw = (pt2[1] - p1[1]).atan2(pt2[0] - p1[0]);
                    let ang = adjust_point_angle(raw);
                    match validate_initget_f64(bits, ang) {
                        Ok(v) => return Ok(GetInput::Value(v)),
                        Err(msg) => {
                            emit_interactive_output(msg);
                            continue;
                        }
                    }
                }
                PointOrTextResult::Enter => {
                    if bits & 1 != 0 {
                        emit_interactive_output("Requires valid numeric angle, second point, or option keyword.");
                        continue;
                    }
                    return Ok(GetInput::None);
                }
                PointOrTextResult::Text(s) => {
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        if bits & 1 != 0 {
                            emit_interactive_output("Requires valid numeric angle, second point, or option keyword.");
                            continue;
                        }
                        return Ok(GetInput::None);
                    }
                    if let Some(kw) = match_initget_keyword(&kws, trimmed) {
                        return Ok(GetInput::Keyword(kw));
                    }
                    if let Some(pt2) = parse_coord_text(trimmed) {
                        self.sysvars.insert("LASTPOINT".into(), DxfValue::Point(pt2));
                        let raw = (pt2[1] - p1[1]).atan2(pt2[0] - p1[0]);
                        let ang = adjust_point_angle(raw);
                        match validate_initget_f64(bits, ang) {
                            Ok(v) => return Ok(GetInput::Value(v)),
                            Err(msg) => {
                                emit_interactive_output(msg);
                                continue;
                            }
                        }
                    }
                    if let Some(rad) = parse_angle_input(trimmed, aunits) {
                        let ang = adjust_typed_angle(rad);
                        match validate_initget_f64(bits, ang) {
                            Ok(v) => return Ok(GetInput::Value(v)),
                            Err(msg) => {
                                emit_interactive_output(msg);
                                continue;
                            }
                        }
                    }
                    if bits & 128 != 0 {
                        return Ok(GetInput::Keyword(s));
                    }
                    emit_interactive_output("Requires valid numeric angle, second point, or option keyword.");
                }
                PointOrTextResult::Cancelled => {
                    bridge.check_cancelled()?;
                    return Ok(GetInput::None);
                }
            }
        }
    }

    fn get_int_ex(&mut self, prompt: &str) -> Result<lisp_cad::bridge::GetInput<i64>, String> {
        use lisp_cad::bridge::GetInput;
        self.flush_host_dirty_now();
        let (bits, keywords) = self.init_get_state.take().unwrap_or((0, String::new()));
        let kws = parse_initget_keywords(&keywords);
        let mode = if !kws.is_empty() || (bits & 128 != 0) {
            crate::interactive::InteractionMode::Text { free_text: false }
        } else {
            crate::interactive::InteractionMode::Number(ocs_plugin_api::host::NumberKind::Integer)
        };
        loop {
            let Some(text) = prompt_command_line_text(prompt, "Enter integer:", mode)? else {
                return Ok(GetInput::None);
            };
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                if let Some(kw) = match_initget_keyword(&kws, trimmed) {
                    return Ok(GetInput::Keyword(kw));
                }
            }
            match check_initget_int(bits, &text) {
                Ok(Some(v)) => return Ok(GetInput::Value(v)),
                Ok(None) => return Ok(GetInput::None),
                Err(msg) => {
                    if !trimmed.is_empty() && (bits & 128 != 0) {
                        return Ok(GetInput::Keyword(text));
                    }
                    emit_interactive_output(msg);
                }
            }
        }
    }

    fn get_real_ex(&mut self, prompt: &str) -> Result<lisp_cad::bridge::GetInput<f64>, String> {
        use lisp_cad::bridge::GetInput;
        self.flush_host_dirty_now();
        let (bits, keywords) = self.init_get_state.take().unwrap_or((0, String::new()));
        let kws = parse_initget_keywords(&keywords);
        let mode = if !kws.is_empty() || (bits & 128 != 0) {
            crate::interactive::InteractionMode::Text { free_text: false }
        } else {
            crate::interactive::InteractionMode::Number(ocs_plugin_api::host::NumberKind::Real)
        };
        loop {
            let Some(text) = prompt_command_line_text(prompt, "Enter number:", mode)? else {
                return Ok(GetInput::None);
            };
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                if let Some(kw) = match_initget_keyword(&kws, trimmed) {
                    return Ok(GetInput::Keyword(kw));
                }
            }
            match check_initget_real(bits, &text) {
                Ok(Some(v)) => return Ok(GetInput::Value(v)),
                Ok(None) => return Ok(GetInput::None),
                Err(msg) => {
                    if !trimmed.is_empty() && (bits & 128 != 0) {
                        return Ok(GetInput::Keyword(text));
                    }
                    emit_interactive_output(msg);
                }
            }
        }
    }

    fn get_point(&mut self, base_pt: Option<[f64; 3]>, prompt: &str) -> Result<Option<[f64; 3]>, String> {
        self.flush_host_dirty_now();
        self.init_get_state = None;
        flush_lisp_output();
        let bridge = if let Some(b) = active_interactive() {
            b
        } else {
            let Some(tx) = crate::context::get_worker_tx() else {
                return Err("Interactive input is unavailable in headless/background context".to_string());
            };
            let base_h = with_host(|h| h.document().next_handle()).unwrap_or(100);
            let doc = with_host(|h| Some(h.document().clone())).unwrap_or(None);
            let (b, cmd_box) = LispInteractiveBridge::new(prompt.to_string(), InteractionMode::Point, base_h, doc);
            tx.send(WorkerMsg::InteractiveStarted(cmd_box))
                .map_err(|_| "Interactive host channel closed".to_string())?;
            set_active_interactive(Some(b.clone()));
            b
        };

        let rb = base_pt.map(|from| RubberBandSpec::Line { from, color: None });
        let p = if prompt.is_empty() { None } else { Some(prompt) };
        if let Some(prompt_str) = p {
            bridge.coordinator.set_prompt(prompt_str.to_string());
        }
        let res = bridge.get_point_with_rubber_band(p, rb);
        bridge.check_cancelled()?;
        if let Some(pt) = res {
            self.sysvars.insert("LASTPOINT".into(), DxfValue::Point(pt));
        }
        Ok(res)
    }

    fn get_dist(&mut self, base_pt: Option<[f64; 3]>, prompt: &str) -> Result<Option<f64>, String> {
        self.flush_host_dirty_now();
        let (bits, _) = self.init_get_state.take().unwrap_or((0, String::new()));
        flush_lisp_output();
        let bridge = if let Some(b) = active_interactive() {
            b
        } else {
            let Some(tx) = crate::context::get_worker_tx() else {
                return Err("Interactive input is unavailable in headless/background context".to_string());
            };
            let base_h = with_host(|h| h.document().next_handle()).unwrap_or(100);
            let doc = with_host(|h| Some(h.document().clone())).unwrap_or(None);
            let p_init = if prompt.is_empty() {
                if base_pt.is_some() { "Specify second point: " } else { "Specify first point: " }
            } else {
                prompt
            };
            let (b, cmd_box) = LispInteractiveBridge::new(p_init.to_string(), InteractionMode::Point, base_h, doc);
            tx.send(WorkerMsg::InteractiveStarted(cmd_box))
                .map_err(|_| "Interactive host channel closed".to_string())?;
            set_active_interactive(Some(b.clone()));
            b
        };

        // Each step takes a point, typed coordinates, or a typed distance,
        // which is the answer; Enter answers nil unless `initget` bit 1.
        let last = self.sysvars.get("LASTPOINT").and_then(|v| match v {
            DxfValue::Point(p) => Some(*p),
            _ => None,
        });
        let step = |step_prompt: &str, from: Option<[f64; 3]>| -> Result<Result<[f64; 3], Option<f64>>, String> {
            loop {
                let rb = from.map(|from| RubberBandSpec::Line { from, color: None });
                let got = bridge.get_point_or_text(step_prompt, rb);
                bridge.check_cancelled()?;
                let text = match got {
                    Some(crate::interactive::PointOrText::Point(pt)) => return Ok(Ok(pt)),
                    Some(crate::interactive::PointOrText::Text(text)) => text,
                    None => return Ok(Err(None)),
                };
                if let Some(pt) = parse_lisp_real(&text).is_none().then(|| parse_point_token(&text, from.or(last))).flatten() {
                    return Ok(Ok(pt));
                }
                match check_initget_real(bits, &text) {
                    Ok(d) => return Ok(Err(d)),
                    Err(msg) => emit_interactive_output(msg),
                }
            }
        };

        let p1 = match base_pt {
            Some(pt) => pt,
            None => {
                let p1_prompt = if prompt.is_empty() { "Specify first point: " } else { prompt };
                match step(p1_prompt, None)? {
                    Ok(pt) => pt,
                    Err(answer) => return Ok(answer),
                }
            }
        };
        let p2_prompt = if prompt.is_empty() { "Specify second point: " } else { prompt };
        let pt2 = match step(p2_prompt, Some(p1))? {
            Ok(pt) => pt,
            Err(answer) => return Ok(answer),
        };
        self.sysvars.insert("LASTPOINT".into(), DxfValue::Point(pt2));
        let (dx, dy, dz) = (pt2[0] - p1[0], pt2[1] - p1[1], pt2[2] - p1[2]);
        Ok(Some((dx * dx + dy * dy + dz * dz).sqrt()))
    }

    fn get_string(&mut self, has_spaces: bool, prompt: &str) -> Result<Option<String>, String> {
        self.flush_host_dirty_now();
        self.init_get_state = None;
        let Some(text) = prompt_command_line_text(
            prompt,
            "Enter string:",
            crate::interactive::InteractionMode::Text { free_text: true },
        )?
        else {
            return Ok(None);
        };
        Ok(Some(truncate_getstring(&text, has_spaces)))
    }

    fn get_int(&mut self, prompt: &str) -> Result<Option<i64>, String> {
        self.flush_host_dirty_now();
        let (bits, _) = self.init_get_state.take().unwrap_or((0, String::new()));
        loop {
            let Some(text) = prompt_command_line_text(
                prompt,
                "Enter integer:",
                crate::interactive::InteractionMode::Number(
                    ocs_plugin_api::host::NumberKind::Integer,
                ),
            )?
            else {
                return Ok(None);
            };
            match check_initget_int(bits, &text) {
                Ok(v) => return Ok(v),
                Err(msg) => emit_interactive_output(msg),
            }
        }
    }

    fn get_real(&mut self, prompt: &str) -> Result<Option<f64>, String> {
        self.flush_host_dirty_now();
        let (bits, _) = self.init_get_state.take().unwrap_or((0, String::new()));
        loop {
            let Some(text) = prompt_command_line_text(
                prompt,
                "Enter number:",
                crate::interactive::InteractionMode::Number(ocs_plugin_api::host::NumberKind::Real),
            )?
            else {
                return Ok(None);
            };
            match check_initget_real(bits, &text) {
                Ok(v) => return Ok(v),
                Err(msg) => emit_interactive_output(msg),
            }
        }
    }

    fn get_kword(&mut self, prompt: &str) -> Result<Option<String>, String> {
        self.flush_host_dirty_now();
        let (bits, keywords) = self.init_get_state.take().unwrap_or((0, String::new()));
        let kws = parse_initget_keywords(&keywords);
        let listing = kws.iter().map(|k| k.name.as_str()).collect::<Vec<_>>().join("/");
        let kword_prompt = if listing.is_empty() || prompt.contains('[') {
            prompt.trim().to_string()
        } else {
            let base = prompt.trim().trim_end_matches(':').trim_end();
            if base.is_empty() {
                format!("Enter keyword [{listing}]:")
            } else {
                format!("{base} [{listing}]:")
            }
        };
        loop {
            let Some(text) = prompt_command_line_text(
                &kword_prompt,
                "Enter keyword:",
                crate::interactive::InteractionMode::Text { free_text: false },
            )?
            else {
                return Ok(None);
            };
            match check_initget_kword(bits, &kws, &listing, &text) {
                Ok(v) => return Ok(v),
                Err(msg) => emit_interactive_output(&msg),
            }
        }
    }

    fn init_get(&mut self, bits: i32, keywords: &str) {
        self.init_get_state = Some((bits, keywords.to_string()));
    }

    fn init_dia(&mut self, use_dialog: bool) {
        self.init_dia_flag = use_dialog;
    }

    fn get_var(&self, name: &str) -> Result<DxfValue, String> {
        let key = name.trim().to_ascii_uppercase();
        if key.is_empty() {
            return Err("Empty system variable name".to_string());
        }
        if key == "ROAMABLEROOTPREFIX" {
            // Routines keep their own files (dialogs, settings) in its Support folder.
            let _ = std::fs::create_dir_all(crate::paths::ocs_config_dir().join("Support"));
        }
        if key == "MILLISECS" {
            // Milliseconds on a running clock; routines time a span by the
            // difference of two reads.
            static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
            let elapsed = START.get_or_init(std::time::Instant::now).elapsed().as_millis();
            return Ok(DxfValue::Int((elapsed % i32::MAX as u128) as i64));
        }
        if let "DATE" | "CDATE" = key.as_str() {
            let now = crate::clock::local_time().ok_or("The local time is not available")?;
            return Ok(DxfValue::Real(if key == "DATE" { now.date() } else { now.cdate() }));
        }

        // 1. If in an interactive session, read from the cached document snapshot (avoids IPC deadlock)
        if let Some(active) = active_interactive() {
            if let Ok(snap) = active.coordinator.doc_snapshot.lock() {
                if let Some(ref doc) = *snap {
                    if let Some(val) = read_header_var(doc, &key) {
                        return Ok(val);
                    }
                }
            }
            if let Some((_, val)) = self.deferred_setvars.iter().rev().find(|(k, _)| k == &key) {
                return Ok(val.clone());
            }
            // Not in the header: ask the host. A host that serves the step (hosted
            // interactive event) answers with the live value; an older host answers
            // None and the session table below is used as before.
            let known = self.sysvars.get(&key);
            if let Ok(Some(v)) =
                with_host(|h| h.system_variable(&key).map(|sv| typed_host_value(sv, known)))
            {
                return Ok(in_radians(&key, v));
            }
            return self
                .sysvars
                .get(&key)
                .cloned()
                .ok_or_else(|| format!("Unknown system variable: {}", key));
        }

        // 2. When not interactive, query the live CAD host if connected to a real OpenCAD Studio instance
        let known = self.sysvars.get(&key);
        if let Ok(Some(host_val)) = with_host(|h| {
            // The drawing's own dimension variables are in its header, with
            // what `setvar` gave them.
            let in_header = key.starts_with("DIM") && h.system_variable("CLAYER").is_some();
            if let Some(v) = in_header.then(|| read_header_var(h.document(), &key)).flatten() {
                return Some(v);
            }
            if let Some(sv) = h.system_variable(&key) {
                return Some(typed_host_value(sv, known));
            }
            // Only read from h.document() if the host is a live IPC host (responds to CLAYER system_variable)
            if h.system_variable("CLAYER").is_some() {
                if let Some(v) = read_header_var(h.document(), &key) {
                    return Some(v);
                }
            }
            None
        }) {
            return Ok(in_radians(&key, host_val));
        }

        // 3. Fall back to local/session system variable table
        self.sysvars
            .get(&key)
            .cloned()
            .ok_or_else(|| format!("Unknown system variable: {}", key))
    }

    fn set_var(&mut self, name: &str, val: DxfValue) -> Result<(), String> {
        let key = name.trim().to_ascii_uppercase();
        if key.is_empty() {
            return Err("Empty system variable name".to_string());
        }

        if let "SCREENSIZE" | "VIEWSIZE" | "VIEWCTR" | "ROAMABLEROOTPREFIX" | "LOCALROOTPREFIX"
        | "MYDOCUMENTSPREFIX" = key.as_str()
        {
            return Err(format!("{key} is read-only"));
        }

        let current = self.get_var(&key).ok();
        if setvar_rules::refused(&key, current.as_ref(), &val) {
            return Err(lisp_cad::bridge::SETVAR_REJECTED.to_string());
        }
        if let Some((table, name)) = setvar_rules::named_table(&key, &val) {
            // Only a drawing that answers can say the name is missing.
            let exists = with_host(|h| {
                let doc = h.document();
                match table {
                    "LAYER" => doc.layers.get(&name).is_some(),
                    "LTYPE" => doc.line_types.get(&name).is_some(),
                    "DIMSTYLE" => doc.dim_styles.get(&name).is_some(),
                    _ => doc.text_styles.get(&name).is_some(),
                }
            });
            if matches!(exists, Ok(false)) {
                return Err(lisp_cad::bridge::SETVAR_REJECTED.to_string());
            }
        }

        // Special handling for CECOLOR: sync self.current_color and forward to host
        if key == "CECOLOR" {
            let raw_str = dxf_to_str(&val);
            if let Some((col_opt, canonical)) = parse_cecolor_str(&raw_str) {
                self.current_color = col_opt;
                let canonical_val = DxfValue::Str(canonical);
                if let Some(active) = active_interactive() {
                    if let Ok(mut snap) = active.coordinator.doc_snapshot.lock() {
                        if let Some(ref mut doc) = *snap {
                            if let Some(c) = col_opt {
                                doc.header.current_entity_color = c;
                            }
                        }
                    }
                    self.deferred_setvars.push((key.clone(), canonical_val.clone()));
                } else {
                    let _ = with_host(|h| {
                        let _ = apply_host_sysvar(h, &key, &canonical_val);
                    });
                }
                self.sysvars.insert(key, canonical_val);
                return Ok(());
            } else {
                return Err(lisp_cad::bridge::SETVAR_REJECTED.to_string());
            }
        }

        // Coerce value against known default type if present
        let coerced_val = match self.sysvars.get(&key) {
            Some(DxfValue::Int(_)) => {
                if let Some(i) = dxf_to_i64(&val) {
                    DxfValue::Int(i)
                } else if let Some(b) = dxf_to_bool(&val) {
                    DxfValue::Int(i64::from(b))
                } else {
                    val.clone()
                }
            }
            Some(DxfValue::Real(_)) => {
                if let Some(r) = dxf_to_f64(&val) {
                    DxfValue::Real(r)
                } else {
                    val.clone()
                }
            }
            Some(DxfValue::Str(_)) => match &val {
                DxfValue::Str(s) => DxfValue::Str(s.clone()),
                DxfValue::Int(n) => DxfValue::Str(n.to_string()),
                DxfValue::Real(r) => DxfValue::Str(r.to_string()),
                other => other.clone(),
            },
            _ => val.clone(),
        };

        if let "CELWEIGHT" | "CETRANSPARENCY" = key.as_str() {
            valid_number_var(&key, &coerced_val).map_err(|_| lisp_cad::bridge::SETVAR_REJECTED.to_string())?;
        }
        if key == "CTABLESTYLE" {
            let name = dxf_to_str(&coerced_val);
            if !with_document(|doc| crate::table_ops::style_named(doc, name.trim()).is_some())? {
                return Err(format!("Table style '{name}' not found"));
            }
        }

        // 1. If in an interactive session, update the snapshot and queue host sync for when the interactive command finishes
        if let Some(active) = active_interactive() {
            let mut updated_val = coerced_val.clone();
            if let Ok(mut snap) = active.coordinator.doc_snapshot.lock() {
                if let Some(ref mut doc) = *snap {
                    if let Some(updated) = write_header_var(doc, &key, &coerced_val) {
                        updated_val = updated;
                    }
                }
            }
            self.deferred_setvars.push((key.clone(), updated_val.clone()));
            self.sysvars.insert(key, updated_val);
            return Ok(());
        }

        // 2. Update the live host document / system variables when available
        let mut final_val = coerced_val.clone();
        if let Ok(res) = with_host(|h| apply_host_sysvar(h, &key, &coerced_val)) {
            match res {
                Ok(v) => final_val = v,
                Err(e) => return Err(e),
            }
        }

        self.sysvars.insert(key, final_val);
        Ok(())
    }

    fn alert(&mut self, message: &str) {
        // A load without a window cancels the box at once: the text goes to the command line.
        if !matches!(self.msg_box(message, Some("OpenCAD Studio"), 0), Ok(1)) {
            let msg = message.to_string();
            let _ = with_host(|h| {
                h.push_info(&msg);
            });
        }
    }

    fn msg_box(
        &mut self,
        prompt: &str,
        title: Option<&str>,
        buttons: i32,
    ) -> Result<i32, String> {
        use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogRow};

        let title_str = title.unwrap_or("OpenCAD Studio");
        let (submit_lbl, cancel_lbl) = match buttons & 0xF {
            0 => ("OK", ""),
            1 => ("OK", "Cancel"),
            4 => ("Yes", "No"),
            5 => ("Retry", "Cancel"),
            _ => ("OK", "Cancel"),
        };

        let mut def = DialogDef::new(title_str);
        def.submit_label = submit_lbl.to_string();
        def.cancel_label = cancel_lbl.to_string();
        def.width = Some(360.0);
        def.rows.push(DialogRow::single(DialogControl::InfoText {
            text: prompt.to_string(),
            align_h: None,
        }));

        self.flush_host_dirty_now();
        let bridge = if let Some(b) = crate::context::active_interactive() {
            b
        } else {
            crate::context::ensure_interactive_dialog(title_str, def.clone())?
        };

        let resp = bridge.show_dialog(def);
        match (buttons & 0xF, resp) {
            (4, DialogResponse::Submitted(_)) => Ok(6), // IDYES
            (4, DialogResponse::Cancelled) => Ok(7),    // IDNO
            (1, DialogResponse::Submitted(_)) => Ok(1), // IDOK
            (1, DialogResponse::Cancelled) => Ok(2),    // IDCANCEL
            (5, DialogResponse::Submitted(_)) => Ok(4), // IDRETRY
            (5, DialogResponse::Cancelled) => Ok(2),    // IDCANCEL
            (_, DialogResponse::Submitted(_)) => Ok(1), // IDOK
            (_, DialogResponse::Cancelled) => Ok(2),    // IDCANCEL
        }
    }

    fn aci_rgb(&self, index: u8) -> Option<[u8; 3]> {
        let (r, g, b) = ocs_plugin_api::host::codec::types::Color::from_index(i16::from(index)).rgb()?;
        Some([r, g, b])
    }

    fn nearest_aci(&self, rgb: [u8; 3]) -> Option<u8> {
        let index = ocs_plugin_api::host::codec::types::Color::from_rgb(rgb[0], rgb[1], rgb[2]).approximate_index();
        u8::try_from(index).ok()
    }

    fn show_dialog(&mut self, dialog_json: &str) -> Result<String, String> {
        self.flush_host_dirty_now();
        let def: ocs_plugin_api::dialog::DialogDef = serde_json::from_str(dialog_json)
            .map_err(|e| format!("Invalid dialog definition JSON: {e}"))?;

        let bridge = if let Some(b) = crate::context::active_interactive() {
            b
        } else {
            crate::context::ensure_interactive_dialog(&def.title, def.clone())?
        };

        let response = bridge.show_dialog(def);
        serde_json::to_string(&response)
            .map_err(|e| format!("Failed to serialize dialog response: {e}"))
    }

    fn show_dialog_interactive(
        &mut self,
        dialog_json: &str,
        callback: &mut dyn FnMut(&str) -> Result<String, String>,
    ) -> Result<String, String> {
        self.flush_host_dirty_now();
        let def = serde_json::from_str(dialog_json).map_err(|e| format!("Invalid dialog definition JSON: {e}"))?;
        run_dialog_loop(def, callback)
    }

    fn begin_dialog(&mut self, dialog_json: &str) -> Result<Option<lisp_cad::bridge::DialogLoop>, String> {
        self.flush_host_dirty_now();
        let def = serde_json::from_str(dialog_json).map_err(|e| format!("Invalid dialog definition JSON: {e}"))?;
        Ok(Some(Box::new(move |callback| run_dialog_loop(def, callback))))
    }

    fn dialog_count(&self) -> u64 {
        crate::interactive::dialogs_shown()
    }

    fn register_panel(&mut self, panel_json: &str) -> Result<bool, String> {
        let def: ocs_plugin_api::dialog::PanelDef = serde_json::from_str(panel_json)
            .map_err(|e| format!("Invalid panel definition JSON: {e}"))?;
        seed_panel_defaults(&def.id, &def.controls);
        let res = crate::context::with_host(|h| h.register_panel(def)).unwrap_or(false);
        Ok(res)
    }

    fn update_panel(&mut self, panel_id: &str, values_json: &str) -> Result<bool, String> {
        let values: std::collections::HashMap<String, ocs_plugin_api::dialog::DialogValue> =
            serde_json::from_str(values_json)
                .map_err(|e| format!("Invalid panel values JSON: {e}"))?;
        {
            let mut map = get_panel_values().lock().unwrap_or_else(|e| e.into_inner());
            let pid = panel_id.to_lowercase();
            for (k, v) in &values {
                map.insert((pid.clone(), k.to_lowercase()), v.clone());
            }
        }
        if let Some(bridge) = active_interactive() {
            bridge.add_pending_panel_update(panel_id.to_string(), values.clone());
        }
        let res = crate::context::with_host(|h| h.update_panel(panel_id, values)).unwrap_or(false);
        Ok(res)
    }

    fn toggle_panel(&mut self, panel_id: &str, show: Option<bool>) -> Result<bool, String> {
        let res = crate::context::with_host(|h| h.toggle_panel(panel_id, show)).unwrap_or(false);
        Ok(res)
    }

    fn get_panel_value(&self, panel_id: &str, control_id: &str) -> Option<String> {
        let key = (panel_id.to_lowercase(), control_id.to_lowercase());
        let map = get_panel_values().lock().unwrap_or_else(|e| e.into_inner());
        map.get(&key).and_then(|v| serde_json::to_string(v).ok())
    }

    fn start_undo_mark(&mut self) -> Result<(), String> {
        if self.undo_mark_depth == 0 {
            if self.deferred_end_undo_group {
                self.deferred_end_undo_group = false;
            } else {
                self.flush_host_writes_now();
                let _ = crate::context::with_host(|h| {
                    h.begin_undo_group("OpenCAD LISP");
                });
            }
        }
        self.undo_mark_depth += 1;
        self.sync_undoctl_group_bit();
        Ok(())
    }

    fn end_undo_mark(&mut self) -> Result<(), String> {
        if self.undo_mark_depth == 0 {
            return Ok(());
        }
        self.undo_mark_depth -= 1;
        self.sync_undoctl_group_bit();
        if self.undo_mark_depth == 0 {
            if active_interactive().is_some() {
                self.deferred_end_undo_group = true;
            } else {
                self.flush_host_writes_now();
                let _ = crate::context::with_host(|h| {
                    h.end_undo_group();
                });
            }
        }
        Ok(())
    }

    fn ent_sel(&mut self, prompt: Option<&str>) -> Result<Option<(u64, [f64; 3])>, String> {
        match self.ent_sel_ex(prompt)? {
            lisp_cad::bridge::GetInput::Value(v) => Ok(Some(v)),
            _ => Ok(None),
        }
    }

    fn ent_sel_ex(
        &mut self,
        prompt: Option<&str>,
    ) -> Result<lisp_cad::bridge::GetInput<(u64, [f64; 3])>, String> {
        use crate::interactive::EntityPickResult;
        use lisp_cad::bridge::GetInput;

        self.flush_host_dirty_now();
        flush_lisp_output();
        let (bits, keywords) = self.init_get_state.take().unwrap_or((0, String::new()));
        let parsed_kws = parse_initget_keywords(&keywords);
        // The other bits have no meaning here: Enter ends the pick, also after `(initget 1)`.
        let allow_arbitrary = (bits & 128) != 0;
        let allow_text = !parsed_kws.is_empty() || allow_arbitrary;

        let p_str = prompt.filter(|s| !s.is_empty()).unwrap_or("Select object: ");
        let initial_mode = if allow_text {
            InteractionMode::EntityPickWithText
        } else {
            InteractionMode::EntityPick
        };
        let bridge = if let Some(b) = active_interactive() {
            Some(b)
        } else {
            let base_h = with_host(|h| h.document().next_handle()).unwrap_or(100);
            let doc = with_host(|h| Some(h.document().clone())).unwrap_or(None);
            let (b, cmd_box) = LispInteractiveBridge::new(
                p_str.to_string(),
                initial_mode,
                base_h,
                doc,
            );
            let has_host = if let Some(tx) = crate::context::get_worker_tx() {
                tx.send(WorkerMsg::InteractiveStarted(cmd_box)).is_ok()
            } else {
                false
            };
            if has_host {
                set_active_interactive(Some(b.clone()));
                Some(b)
            } else {
                None
            }
        };

        if let Some(b) = bridge {
            loop {
                let res = b.get_entity_or_text(Some(p_str), allow_text);
                b.check_cancelled()?;
                match res {
                    EntityPickResult::Picked(h, pt) => {
                        self.sysvars.insert("LASTPOINT".into(), DxfValue::Point(pt));
                        return Ok(GetInput::Value((h, pt)));
                    }
                    EntityPickResult::Text(text) => {
                        if let Some(kw) = match_initget_keyword(&parsed_kws, &text) {
                            return Ok(GetInput::Keyword(kw));
                        }
                        if allow_arbitrary {
                            return Ok(GetInput::Keyword(text));
                        }
                        emit_interactive_output("Invalid option keyword.");
                    }
                    EntityPickResult::Enter => {
                        // Standard CAD ERRNO 52: user pressed Enter without selecting an entity.
                        self.sysvars.insert("ERRNO".into(), DxfValue::Int(52));
                        return Ok(GetInput::None);
                    }
                    EntityPickResult::Cancelled => {
                        self.sysvars.insert("ERRNO".into(), DxfValue::Int(52));
                        return Ok(GetInput::None);
                    }
                }
            }
        }

        if let Some(h) = self.ent_last() {
            Ok(GetInput::Value((h, [0.0, 0.0, 0.0])))
        } else {
            Ok(GetInput::None)
        }
    }

    fn nent_sel(
        &mut self,
        prompt: Option<&str>,
        pt: Option<[f64; 3]>,
    ) -> Result<Option<lisp_cad::bridge::NentSelResult>, String> {
        use lisp_cad::bridge::NentSelResult;

        if let Some(pick_pt_ucs) = pt {
            self.flush_host_writes_now();
            const PICK_TOL: f64 = 2.0;
            // `nentselp` accepts a UCS point; transform to WCS for entity hit-testing.
            let ucs_org = match self.get_var("UCSORG") {
                Ok(DxfValue::Point(p)) => p,
                _ => [0.0, 0.0, 0.0],
            };
            let ucs_x = match self.get_var("UCSXDIR") {
                Ok(DxfValue::Point(p)) => p,
                _ => [1.0, 0.0, 0.0],
            };
            let ucs_y = match self.get_var("UCSYDIR") {
                Ok(DxfValue::Point(p)) => p,
                _ => [0.0, 1.0, 0.0],
            };
            let pick_pt = ucs_point_to_world(pick_pt_ucs, ucs_org, ucs_x, ucs_y);
            let active_tab = match self.get_var("CTAB") {
                Ok(DxfValue::Str(s)) if !s.trim().is_empty() => s,
                _ => "Model".to_string(),
            };
            let best = with_document(|doc| {
                let layouts = entity_header::Layouts::of(doc);
                let hidden_layers: std::collections::HashSet<String> = doc
                    .layers
                    .iter()
                    .filter(|l| l.is_frozen() || l.is_off())
                    .map(|l| l.name.to_ascii_uppercase())
                    .collect();
                let mut best: Option<(f64, NentSelResult)> = None;
                for ent in canvas_entities(doc) {
                    if !hidden_layers.is_empty()
                        && hidden_layers.contains(&ent.common().layer.to_ascii_uppercase())
                    {
                        continue;
                    }
                    let sg = entity_header::space_groups(ent, &layouts);
                    let ent_tab = sg
                        .iter()
                        .find(|(c, _)| *c == 410)
                        .and_then(|(_, v)| match v {
                            DxfValue::Str(s) => Some(s.as_str()),
                            _ => None,
                        })
                        .unwrap_or("Model");
                    if !ent_tab.eq_ignore_ascii_case(&active_tab) {
                        continue;
                    }
                    let h = ent.common().handle.value();
                    if let EntityType::Insert(ins) = ent {
                        if let Some((d, mut res)) = hit_test_insert(doc, h, ins, pick_pt, mat4_identity(), &[], 0) {
                            if d <= PICK_TOL && d < best.as_ref().map_or(f64::INFINITY, |(bd, _)| *bd) {
                                res.pick_pt = pick_pt_ucs;
                                best = Some((d, res));
                            }
                        }
                    } else {
                        let d = crate::interactive::distance_to_entity(ent, pick_pt);
                        if d <= PICK_TOL && d < best.as_ref().map_or(f64::INFINITY, |(bd, _)| *bd) {
                            best = Some((
                                d,
                                NentSelResult {
                                    handle: h,
                                    pick_pt: pick_pt_ucs,
                                    matrix: None,
                                    containers: Vec::new(),
                                },
                            ));
                        }
                    }
                }
                best.map(|(_, res)| res)
            })
            .ok()
            .flatten();
            return Ok(best);
        }

        let Some((handle, pick_pt)) = self.ent_sel(prompt)? else {
            return Ok(None);
        };
        let nested = with_document(|doc| {
            let Some(EntityType::Insert(ins)) = doc.get_entity(Handle::new(handle)) else {
                return None;
            };
            hit_test_insert(doc, handle, ins, pick_pt, mat4_identity(), &[], 0).map(|(_, res)| res)
        })
        .ok()
        .flatten();
        Ok(Some(nested.unwrap_or(NentSelResult {
            handle,
            pick_pt,
            matrix: None,
            containers: Vec::new(),
        })))
    }

    fn osnap_fast(
        &self,
        query_pt: [f64; 3],
        mode_str: &str,
    ) -> Option<Result<Option<[f64; 3]>, String>> {
        self.flush_host_writes_now();
        let max_dist_sq: Option<f64> = {
            let aperture = match self.get_var("APERTURE") {
                Ok(DxfValue::Real(r)) if r > 0.0 => r,
                Ok(DxfValue::Int(n)) if n > 0 => n as f64,
                _ => 10.0,
            };
            let viewsize = match self.get_var("VIEWSIZE") {
                Ok(DxfValue::Real(r)) if r > 0.0 => r,
                Ok(DxfValue::Int(n)) if n > 0 => n as f64,
                _ => 0.0,
            };
            let screen_h = match self.get_var("SCREENSIZE") {
                Ok(DxfValue::Point(p)) if p[1] > 0.0 => p[1],
                _ => 0.0,
            };
            if viewsize > 0.0 && screen_h > 0.0 {
                let d = aperture * (viewsize / screen_h);
                Some(d * d)
            } else {
                None
            }
        };

        let mut scanner = match lisp_cad::OsnapScanner::new(query_pt, mode_str, max_dist_sq) {
            Ok(s) => s,
            Err(early) => return Some(Ok(early)),
        };

        let active_tab = match self.get_var("CTAB") {
            Ok(DxfValue::Str(s)) if !s.trim().is_empty() => s,
            _ => "Model".to_string(),
        };
        let cull_box = if scanner.can_box_cull() {
            scanner.max_dist().map(|r| {
                (
                    [query_pt[0] - r, query_pt[1] - r],
                    [query_pt[0] + r, query_pt[1] + r],
                )
            })
        } else {
            None
        };

        let _ = with_document(|doc| {
            let layouts = entity_header::Layouts::of(doc);
            let hidden_layers: std::collections::HashSet<String> = doc
                .layers
                .iter()
                .filter(|l| l.is_frozen() || l.is_off())
                .map(|l| l.name.to_ascii_uppercase())
                .collect();
            let mut seen_pending: std::collections::HashSet<u64> = std::collections::HashSet::new();
            let mut visit_ent = |ent: &EntityType| {
                if !hidden_layers.is_empty()
                    && hidden_layers.contains(&ent.common().layer.to_ascii_uppercase())
                {
                    return;
                }
                let ent_tab = layouts
                    .place(ent.common().owner_handle.value())
                    .map(|(_, name)| name)
                    .unwrap_or("Model");
                if !ent_tab.eq_ignore_ascii_case(&active_tab) {
                    return;
                }
                if let (Some(cull), Some(eb)) = (cull_box, exact_box(ent)) {
                    if !boxes_meet(cull, eb) {
                        return;
                    }
                }
                let elist = entity_list(ent, &layouts);
                scanner.visit_records(&elist);
            };
            if let Some(bridge) = active_interactive() {
                if let Ok(list) = bridge.coordinator.pending_entities.lock() {
                    for ent in list.iter() {
                        seen_pending.insert(ent.common().handle.value());
                        visit_ent(ent);
                    }
                }
            }
            for ent in canvas_entities(doc) {
                if !seen_pending.is_empty() && seen_pending.contains(&ent.common().handle.value()) {
                    continue;
                }
                visit_ent(ent);
            }
        });

        Some(Ok(scanner.finish()))
    }

    fn active_vports(&self) -> Option<Vec<([f64; 2], [f64; 2])>> {
        self.flush_host_writes_now();
        with_document(|doc| {
            doc.vports
                .iter()
                .filter(|vp| vp.name.eq_ignore_ascii_case("*ACTIVE"))
                .map(|vp| {
                    let ll = [vp.lower_left.x, vp.lower_left.y];
                    let ur = [vp.upper_right.x, vp.upper_right.y];
                    if (ur[0] - ll[0]).abs() < 1e-9 || (ur[1] - ll[1]).abs() < 1e-9 {
                        ([0.0, 0.0], [1.0, 1.0])
                    } else {
                        (ll, ur)
                    }
                })
                .collect()
        })
        .ok()
    }

    fn tbl_search(&self, table: &str, symbol: &str) -> Option<Vec<(i16, DxfValue)>> {
        self.flush_host_writes_now();
        if table.eq_ignore_ascii_case("BLOCK") && is_layout_block(symbol) {
            return None;
        }
        table_record(table, symbol).or_else(|| {
            let mut registered = self.registered_apps.iter().filter(|_| table.eq_ignore_ascii_case("APPID"));
            registered.find(|n| n.eq_ignore_ascii_case(symbol)).map(|n| appid_record(n))
        })
    }

    fn load_linetype(&mut self, name: &str, file: &str) -> Result<(), String> {
        made_records::load_linetype(name, file)
    }

    fn tbl_search_setnext(&mut self, table: &str, symbol: &str, set_next: bool) -> Option<Vec<(i16, DxfValue)>> {
        let found = self.tbl_search(table, symbol);
        if set_next && found.is_some() {
            let tbl_upper = table.to_ascii_uppercase();
            let sym = symbol.to_string();
            let registered = &self.registered_apps;
            let pos = crate::context::with_host(|h| {
                let doc = h.document();
                match tbl_upper.as_str() {
                    "LAYER" => doc.layers.iter().position(|x| x.name.eq_ignore_ascii_case(&sym)),
                    "LTYPE" => doc
                        .line_types
                        .iter()
                        .filter(|lt| !lt.name.eq_ignore_ascii_case("ByBlock") && !lt.name.eq_ignore_ascii_case("ByLayer"))
                        .position(|x| x.name.eq_ignore_ascii_case(&sym)),
                    "STYLE" => doc.text_styles.iter().position(|x| x.name.eq_ignore_ascii_case(&sym)),
                    "BLOCK" => doc
                        .block_records
                        .iter()
                        .filter(|b| !is_layout_block(&b.name))
                        .position(|x| x.name.eq_ignore_ascii_case(&sym)),
                    "DIMSTYLE" => doc.dim_styles.iter().position(|x| x.name.eq_ignore_ascii_case(&sym)),
                    "APPID" => {
                        let pending = registered.iter().filter(|n| !doc.app_ids.contains(n));
                        doc.app_ids
                            .iter()
                            .map(|a| a.name.as_str())
                            .chain(pending.map(|s| s.as_str()))
                            .position(|n| n.eq_ignore_ascii_case(&sym))
                    }
                    "VIEW" => doc.views.iter().position(|x| x.name.eq_ignore_ascii_case(&sym)),
                    "VPORT" => doc.vports.iter().position(|x| x.name.eq_ignore_ascii_case(&sym)),
                    "UCS" => doc.ucss.iter().position(|x| x.name.eq_ignore_ascii_case(&sym)),
                    _ => None,
                }
            })
            .ok()
            .flatten();
            if let Some(idx) = pos {
                self.table_cursors.insert(tbl_upper, idx + 1);
            }
        }
        found
    }

    fn tbl_next(&mut self, table: &str, rewind: bool) -> Option<Vec<(i16, DxfValue)>> {
        self.flush_host_writes_now();
        let tbl_upper = table.to_ascii_uppercase();
        let cursor = self.table_cursors.entry(tbl_upper.clone()).or_insert(0);
        if rewind {
            *cursor = 0;
        }
        let at = *cursor;
        let registered = &self.registered_apps;
        let all_entries = crate::context::with_host(|h| {
            let doc = h.document();
            let entries: Vec<Vec<(i16, DxfValue)>> = match tbl_upper.as_str() {
                "LAYER" => doc.layers.iter().map(layer_to_dxf).collect(),
                "LTYPE" => doc
                    .line_types
                    .iter()
                    .filter(|lt| !lt.name.eq_ignore_ascii_case("ByBlock") && !lt.name.eq_ignore_ascii_case("ByLayer"))
                    .map(ltype_to_dxf)
                    .collect(),
                "STYLE" => doc.text_styles.iter().map(style_to_dxf).collect(),
                // Only the one at the cursor: a record lists the members of its block.
                "BLOCK" => return doc.block_records.iter().filter(|b| !is_layout_block(&b.name)).nth(at).map(|b| block_objects::block_to_dxf(doc, b)).into_iter().collect(),
                "DIMSTYLE" => doc.dim_styles.iter().map(|d| dimstyle_to_dxf(doc, d)).collect(),
                "APPID" => {
                    let pending = registered.iter().filter(|n| !doc.app_ids.contains(n));
                    doc.app_ids.iter().map(appid_to_dxf).chain(pending.map(|n| appid_record(n))).collect()
                }
                "VIEW" => doc.views.iter().map(view_to_dxf).collect(),
                "VPORT" => doc.vports.iter().map(vport_to_dxf).collect(),
                "UCS" => doc.ucss.iter().map(ucs_to_dxf).collect(),
                _ => Vec::new(),
            };
            entries
        }).unwrap_or_default();

        let index = if tbl_upper == "BLOCK" { 0 } else { at };
        if index < all_entries.len() {
            let item = all_entries[index].clone();
            *cursor += 1;
            Some(item)
        } else {
            None
        }
    }

    fn ss_set_first(&mut self, handles: &[u64]) -> Result<(), String> {
        self.flush_host_writes_now();
        let host_handles: Vec<Handle> = handles.iter().copied().map(Handle::new).collect();
        if !handles.is_empty() {
            self.previous_selection = handles.to_vec();
        }
        // The host serves no selection to an interactive step, and drops the one there is
        // when the command ends.
        if active_interactive().is_some() {
            self.deferred_selection = Some(handles.to_vec());
            return Ok(());
        }
        let _ = crate::context::with_host(|h| {
            let _ = h.set_selection(&host_handles);
        });
        Ok(())
    }

    fn ss_get_first(&mut self) -> Result<Option<u64>, String> {
        self.flush_host_writes_now();
        let mut handles: Vec<u64> = Vec::new();
        if let Some(selected) = &self.deferred_selection {
            handles = selected.clone();
        } else {
            let _ = crate::context::with_host(|h| {
                handles = h.selection().into_iter().map(|hdl| hdl.value()).collect();
            });
        }
        if handles.is_empty() {
            return Ok(None);
        }
        let ss_id = self.next_ss_handle;
        self.next_ss_handle += 1;
        self.selection_sets.insert(ss_id, handles);
        Ok(Some(ss_id))
    }

    fn effective_block_name(&self, insert: u64) -> Option<String> {
        self.flush_host_writes_now();
        with_document(|doc| {
            let handle = Handle::new(insert);
            let Some(EntityType::Insert(ins)) = doc.get_entity(handle) else {
                return None;
            };
            let block = doc.block_records.get(&ins.block_name)?.handle;
            // Without dynamic data the document answers with the inserted block itself.
            let definition = doc
                .dynamic_definition_for_insert(handle)
                .filter(|d| *d != block)
                .or_else(|| {
                    let tag = doc.object_xdata(block)?.get_record("AcDbBlockRepBTag")?;
                    tag.values.iter().find_map(|v| match v {
                        XDataValue::Handle(h) => Some(*h),
                        _ => None,
                    })
                })?;
            doc.block_records
                .iter()
                .find(|r| r.handle == definition)
                .map(|r| r.name.clone())
        })
        .unwrap_or(None)
    }

    fn document_name(&self) -> String {
        let full = self.document_full_name();
        if full.is_empty() {
            "Drawing1.dwg".to_string()
        } else {
            Path::new(&full)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("Drawing1.dwg")
                .to_string()
        }
    }

    fn document_full_name(&self) -> String {
        crate::context::with_host(|h| {
            let tid = h.tab_id();
            h.document_path(tid)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
        .unwrap_or_default()
    }

    fn add_layer_entry(&mut self, name: &str) -> Result<(), String> {
        let _ = crate::context::with_host(|h| {
            if !layer_in_host(h, name) {
                let config = LayerConfig { name: name.to_string(), ..Default::default() };
                if active_interactive().is_some() {
                    let _ = block_objects::table_op_synced(h, ocs_plugin_api::host::TableOperation::LayerCreate { config });
                } else {
                    let _ = h.add_layer(config);
                }
            }
        });
        Ok(())
    }

    fn modify_layer_entry(
        &mut self,
        name: &str,
        color: Option<i16>,
        frozen: Option<bool>,
        locked: Option<bool>,
        off: Option<bool>,
    ) -> Result<(), String> {
        if locked.is_some() {
            self.flush_host_writes_now();
        }
        let _ = crate::context::with_host(|h| {
            if layer_in_host(h, name) {
                let cfg = LayerConfig {
                    name: name.to_string(),
                    color: color.map(|c| {
                        ocs_plugin_api::host::codec::types::Color::from_index(c.abs())
                    }),
                    off,
                    frozen,
                    locked,
                    ..Default::default()
                };
                if active_interactive().is_some() {
                    let _ = block_objects::table_op_synced(h, ocs_plugin_api::host::TableOperation::LayerModify { config: cfg });
                } else {
                    let _ = h.modify_layer(cfg);
                }
            }
        });
        Ok(())
    }

    fn layer_props(&self, name: &str) -> Option<lisp_cad::bridge::LayerProps> {
        with_host(|h| {
            h.document().layers.get(name).map(|layer| lisp_cad::bridge::LayerProps {
                plottable: Some(layer.is_plottable),
                description: Some(layer.description.clone()),
                linetype: Some(layer.line_type.clone()),
                lineweight: Some(layer.line_weight.value()),
            })
        })
        .ok()
        .flatten()
    }

    fn set_layer_props(&mut self, name: &str, props: lisp_cad::bridge::LayerProps) -> Result<(), String> {
        table_op(ocs_plugin_api::host::TableOperation::LayerModify {
            config: LayerConfig {
                name: name.to_string(),
                plottable: props.plottable,
                description: props.description,
                linetype: props.linetype,
                lineweight: props
                    .lineweight
                    .map(ocs_plugin_api::host::codec::types::LineWeight::from_value),
                ..Default::default()
            },
        })
    }

    fn rename_layer(&mut self, from: &str, to: &str) -> Result<(), String> {
        self.flush_host_writes_now();
        if let Ok(mut batch) = self.write_batch.lock() {
            batch.clear_known_layers();
        }
        table_op(ocs_plugin_api::host::TableOperation::LayerRename { from: from.into(), to: to.into() })
    }

    fn rename_layout(&mut self, from: &str, to: &str) -> Result<(), String> {
        table_op(ocs_plugin_api::host::TableOperation::LayoutRename { from: from.into(), to: to.into() })
    }

    fn set_layout_order(&mut self, names: &[String]) -> Result<(), String> {
        table_op(ocs_plugin_api::host::TableOperation::LayoutSetTabOrder { names: names.to_vec() })
    }

    fn add_layout(&mut self, name: &str) -> Result<(), String> {
        table_op(ocs_plugin_api::host::TableOperation::LayoutCreate { name: name.into() })
    }

    fn layout_block_name(&self, layout: &str) -> Option<String> {
        with_document(|doc| layout_copy::block_name(doc, layout)).ok().flatten()
    }

    fn copy_page_setup(&mut self, from: &str, to: &str) -> Result<(), String> {
        table_op(with_document(|doc| layout_copy::page_setup(doc, from, to))??)
    }

    fn copy_entity_to_layout_block(&mut self, handle: u64, block: &str) -> Result<u64, String> {
        self.invalidate_ent_next_cache();
        self.flush_host_writes_now();
        match with_document(|doc| layout_copy::copy(doc, handle, block))?? {
            layout_copy::Copy::Existing(h) => Ok(h),
            layout_copy::Copy::Add(entity) => self.commit_entity(*entity, None),
        }
    }

    fn copy_entity_to_block(&mut self, handle: u64, block: &str) -> Result<u64, String> {
        self.invalidate_ent_next_cache();
        self.flush_host_writes_now();
        let target_h = Handle::new(handle);
        let mut entity = self
            .deferred_entmods
            .iter()
            .rev()
            .find(|(h, _, _)| *h == target_h)
            .map(|(_, e, _)| e.clone())
            .or_else(|| {
                active_interactive().and_then(|active| {
                    active
                        .coordinator
                        .pending_entities
                        .lock()
                        .ok()
                        .and_then(|list| list.iter().rev().find(|e| e.common().handle == target_h).cloned())
                })
            })
            .or_else(|| with_document(|doc| doc.get_entity(target_h).cloned()).ok().flatten())
            .ok_or_else(|| format!("Entity handle {:X} not found", handle))?;
        entity.common_mut().handle = Handle::NULL;
        entity.common_mut().owner_handle = Handle::NULL;
        if let EntityType::Insert(insert) = &mut entity {
            for attribute in &mut insert.attributes {
                attribute.common.handle = Handle::NULL;
                attribute.common.owner_handle = Handle::NULL;
            }
            insert.seqend_handle = None;
        }
        block_objects::add_member(block, entity)
    }

    fn explode_insert(&mut self, handle: u64) -> Result<Vec<u64>, String> {
        self.invalidate_ent_next_cache();
        self.flush_host_writes_now();
        let target_h = Handle::new(handle);
        let insert_entity = self
            .deferred_entmods
            .iter()
            .rev()
            .find(|(h, _, _)| *h == target_h)
            .map(|(_, e, _)| e.clone())
            .or_else(|| {
                active_interactive().and_then(|active| {
                    active
                        .coordinator
                        .pending_entities
                        .lock()
                        .ok()
                        .and_then(|list| {
                            list.iter()
                                .rev()
                                .find(|e| e.common().handle == target_h)
                                .cloned()
                        })
                })
            })
            .or_else(|| with_document(|doc| doc.get_entity(target_h).cloned()).ok().flatten())
            .ok_or_else(|| format!("Entity handle {:X} not found", handle))?;

        let EntityType::Insert(insert) = insert_entity else {
            return Err(format!("Entity handle {:X} is not an INSERT", handle));
        };
        if insert.is_minsert() {
            return Err("Cannot explode an array insert (MINSERT)".into());
        }
        let owner_handle = insert.common.owner_handle;

        let pieces = with_document(|doc| {
            let Some(br) = doc.block_records.get(&insert.block_name) else {
                return Err(format!("Block '{}' not found", insert.block_name));
            };
            if !br.explodable {
                return Err(format!("Block '{}' cannot be exploded", insert.block_name));
            }
            if br.flags.is_xref
                || br.flags.is_xref_overlay
                || br.flags.is_external
                || !br.xref_path.is_empty()
            {
                return Err(format!(
                    "External reference '{}' cannot be exploded",
                    insert.block_name
                ));
            }
            Ok(insert.explode_from_document(doc))
        })??;

        let mut created = Vec::with_capacity(pieces.len());
        for mut piece in pieces {
            piece.common_mut().handle = Handle::NULL;
            piece.common_mut().owner_handle = owner_handle;
            if let EntityType::Insert(nested) = &mut piece {
                for attribute in &mut nested.attributes {
                    attribute.common.handle = Handle::NULL;
                    attribute.common.owner_handle = Handle::NULL;
                }
                nested.seqend_handle = None;
            }
            let new_h = self.commit_entity(piece, None)?;
            created.push(new_h);
        }
        Ok(created)
    }

    fn group_names(&self) -> Vec<String> {
        with_document(|doc| {
            let mut groups: Vec<_> = doc
                .objects
                .values()
                .filter_map(|o| match o {
                    ocs_plugin_api::host::document::objects::ObjectType::Group(g) => {
                        Some((g.handle.value(), g.name.clone()))
                    }
                    _ => None,
                })
                .collect();
            groups.sort();
            groups.into_iter().map(|(_, name)| name).collect()
        })
        .unwrap_or_default()
    }

    fn group_members(&self, name: &str) -> Option<Vec<u64>> {
        self.flush_host_writes_now();
        with_document(|doc| {
            doc.objects.values().find_map(|o| match o {
                ocs_plugin_api::host::document::objects::ObjectType::Group(g)
                    if g.name.eq_ignore_ascii_case(name) =>
                {
                    Some(g.entities.iter().map(|h| h.value()).collect())
                }
                _ => None,
            })
        })
        .ok()
        .flatten()
    }

    fn add_group(&mut self, name: &str) -> Result<(), String> {
        table_op(ocs_plugin_api::host::TableOperation::GroupCreate { name: name.to_owned(), members: Vec::new() })
    }

    fn append_to_group(&mut self, name: &str, handles: &[u64]) -> Result<(), String> {
        // Objects made at an input are not in the drawing until the routine
        // gives it back (#5215).
        self.leave_input();
        self.flush_host_writes_now();
        let members = handles.iter().map(|h| ocs_plugin_api::host::Handle::new(*h)).collect();
        table_op(ocs_plugin_api::host::TableOperation::GroupAppend { name: name.to_owned(), members })
    }

    fn remove_from_group(&mut self, name: &str, handles: &[u64]) -> Result<(), String> {
        self.flush_host_writes_now();
        let members = handles.iter().map(|h| ocs_plugin_api::host::Handle::new(*h)).collect();
        table_op(ocs_plugin_api::host::TableOperation::GroupRemove { name: name.to_owned(), members })
    }

    fn delete_group(&mut self, name: &str) -> Result<(), String> {
        table_op(ocs_plugin_api::host::TableOperation::GroupDelete { name: name.to_owned() })
    }

    fn save_document_as(&mut self, path: &str) -> Result<(), String> {
        self.flush_host_dirty_now();
        table_op(ocs_plugin_api::host::TableOperation::DrawingSaveAs { path: path.to_owned() })
    }

    fn redraw(&mut self, ename: Option<u64>, _mode: Option<i32>) -> Result<(), String> {
        if ename.is_none() {
            if let Some(bridge) = active_interactive() {
                bridge.clear_gr_vectors();
            }
        }
        self.flush_host_writes_now();
        if self
            .host_geometry_dirty
            .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            let _ = crate::context::with_host(|h| {
                h.set_dirty();
                h.bump_geometry();
            });
        } else {
            let _ = crate::context::with_host(|h| {
                h.bump_geometry();
            });
        }
        Ok(())
    }

    fn gr_draw(&mut self, from: [f64; 3], to: [f64; 3], color: i32, highlight: i32) -> Result<(), String> {
        if let Some(bridge) = active_interactive() {
            let rgba = gr_vector_rgba(color, highlight);
            bridge.push_gr_vector(ocs_plugin_api::host::PreviewWire::line(from, to, Some(rgba)));
        }
        Ok(())
    }

    fn gr_read(&mut self, track: bool, _all_keys: i32, _cur_type: i32) -> Result<Option<lisp_cad::GrReadEvent>, String> {
        self.flush_host_dirty_now();
        if let Some(bridge) = active_interactive() {
            let event = bridge.gr_read(track);
            bridge.check_cancelled()?;
            return Ok(event);
        }
        // Only start an interactive session when a GUI host worker channel is active;
        // in headless mode return None cleanly so scripts never block indefinitely.
        if let Some(tx) = crate::context::get_worker_tx() {
            let base_h = with_host(|h| h.document().next_handle()).unwrap_or(100);
            let doc = with_host(|h| Some(h.document().clone())).unwrap_or(None);
            let (bridge, cmd_box) = LispInteractiveBridge::new(
                String::new(),
                InteractionMode::Point,
                base_h,
                doc,
            );
            if tx.send(WorkerMsg::InteractiveStarted(cmd_box)).is_ok() {
                set_active_interactive(Some(bridge.clone()));
                let event = bridge.gr_read(track);
                bridge.check_cancelled()?;
                return Ok(event);
            }
        }
        Ok(None)
    }

    fn get_filed(
        &mut self,
        title: &str,
        default: &str,
        ext: &str,
        flags: i32,
    ) -> Result<Option<String>, String> {
        // The plugin library is built without the IDE's GUI feature, so the
        // dialog must not depend on it, or `getfiled` is nil in every routine
        // (#5223).
        #[cfg(not(test))]
        {
            if active_interactive().is_some() || crate::context::get_worker_tx().is_some() {
                let mut dlg = rfd::FileDialog::new();
                if !title.is_empty() {
                    dlg = dlg.set_title(title);
                }
                if !default.is_empty() {
                    let p = Path::new(default);
                    if p.is_dir() {
                        dlg = dlg.set_directory(p);
                    } else {
                        if let Some(parent) = p.parent().filter(|par| !par.as_os_str().is_empty()) {
                            dlg = dlg.set_directory(parent);
                        }
                        if let Some(fname) = p.file_name().and_then(|n| n.to_str()) {
                            dlg = dlg.set_file_name(fname);
                        }
                    }
                }
                if !ext.is_empty() {
                    let exts: Vec<&str> = ext
                        .split(';')
                        .map(|s| s.trim().trim_start_matches('.'))
                        .filter(|s| !s.is_empty() && *s != "*")
                        .collect();
                    if !exts.is_empty() {
                        dlg = dlg.add_filter(ext, &exts);
                    }
                }
                self.flush_host_dirty_now();
                let sender = crate::context::get_global_sender();
                let picked = while_choosing_a_file(KEEPALIVE_INTERVAL, sender, || {
                    if (flags & 1) != 0 { dlg.save_file() } else { dlg.pick_file() }
                });
                return Ok(picked.map(|p| p.to_string_lossy().into_owned()));
            }
        }
        let _ = (title, default, ext, flags);
        Ok(None)
    }

    fn registry_read(&self, key: &str, val_name: Option<&str>) -> Option<DxfValue> {
        if let Some(path) = registry_disk_path() {
            let disk = lisp_cad::registry::RegistryStore::load_from_file(&path);
            return disk.read(key, val_name);
        }
        self.registry.read(key, val_name)
    }

    fn registry_write(
        &mut self,
        key: &str,
        val_name: Option<&str>,
        val_data: Option<DxfValue>,
    ) -> Result<(), String> {
        if let Some(path) = registry_disk_path() {
            let mut disk = lisp_cad::registry::RegistryStore::load_from_file(&path);
            disk.write(key, val_name, val_data)?;
            let _ = disk.save_to_file(&path);
            self.registry = disk;
            return Ok(());
        }
        self.registry.write(key, val_name, val_data)
    }

    fn registry_delete(&mut self, key: &str, val_name: Option<&str>) -> bool {
        if let Some(path) = registry_disk_path() {
            let mut disk = lisp_cad::registry::RegistryStore::load_from_file(&path);
            let deleted = disk.delete(key, val_name);
            if deleted {
                let _ = disk.save_to_file(&path);
            }
            self.registry = disk;
            return deleted;
        }
        self.registry.delete(key, val_name)
    }

    fn registry_descendents(&self, key: &str, list_values: bool) -> Option<Vec<String>> {
        if let Some(path) = registry_disk_path() {
            let disk = lisp_cad::registry::RegistryStore::load_from_file(&path);
            return disk.descendents(key, list_values);
        }
        self.registry.descendents(key, list_values)
    }

    fn tbl_obj_name(&mut self, table: &str, symbol: &str) -> Option<u64> {
        self.flush_host_writes_now();
        let exists = table_record(table, symbol).is_some()
            || (table.eq_ignore_ascii_case("APPID")
                && self.registered_apps.iter().any(|n| n.eq_ignore_ascii_case(symbol)));
        if !exists {
            return None;
        }
        let key = (table.to_ascii_uppercase(), symbol.to_ascii_uppercase());
        if let Some(&h) = self.table_obj_handles.get(&key) {
            return Some(h);
        }
        let h = lisp_cad::activex::TABLE_OBJ_PREFIX | self.next_table_obj_seq;
        self.next_table_obj_seq += 1;
        self.table_obj_handles.insert(key.clone(), h);
        self.table_obj_lookup.insert(h, key);
        Some(h)
    }

    fn dict_search(
        &mut self,
        dict_handle: u64,
        key: &str,
        set_next: bool,
    ) -> Option<Vec<(i16, DxfValue)>> {
        self.hydrate_host_dict(dict_handle);
        let entries = self.dict_entries(dict_handle)?;
        let idx = entries
            .iter()
            .position(|(k, _)| k.eq_ignore_ascii_case(key))?;
        let obj_h = entries[idx].1;
        if set_next {
            self.dict_cursors.insert(dict_handle, idx + 1);
        }
        self.ent_get(obj_h, None).ok()
    }

    fn dict_add(
        &mut self,
        dict_handle: u64,
        key: &str,
        new_obj: u64,
    ) -> Result<Option<u64>, String> {
        // A group (one `entmakex` made) put in the group dictionary takes
        // the key as its name (#5221).
        self.flush_host_writes_now();
        let group = with_document(|doc| {
            let name = match doc.objects.get(&ocs_plugin_api::host::Handle::new(new_obj)) {
                Some(ocs_plugin_api::host::document::objects::ObjectType::Group(group)) => {
                    Some(group.name.clone())
                }
                _ => None,
            };
            (doc.header.acad_group_dict_handle.value() == dict_handle)
                .then_some(name)
                .flatten()
        })
        .ok()
        .flatten();
        if let Some(current) = group {
            if current.eq_ignore_ascii_case(key) {
                return Ok(Some(new_obj));
            }
            if self.group_names().iter().any(|name| name.eq_ignore_ascii_case(key)) {
                return Ok(None);
            }
            table_op(ocs_plugin_api::host::TableOperation::GroupRename {
                name: current,
                new_name: key.to_owned(),
            })?;
            return Ok(Some(new_obj));
        }
        if dict_handle != lisp_cad::activex::DICT_ROOT_HANDLE
            && !self.dictionaries.contains_key(&dict_handle)
        {
            return Err(format!("Handle {:X} is not a dictionary", dict_handle));
        }
        if !self.dict_objects.contains_key(&new_obj) && !self.dictionaries.contains_key(&new_obj) {
            return Err(format!("Object handle {:X} not found", new_obj));
        }
        self.hydrate_host_dict(dict_handle);
        let entries = self.dictionaries.entry(dict_handle).or_default();
        if entries.iter().any(|(k, _)| k.eq_ignore_ascii_case(key)) {
            return Ok(None);
        }
        entries.push((key.to_string(), new_obj));
        self.dict_parents
            .insert(new_obj, (dict_handle, key.to_string()));
        let mut xrecord_snapshot = None;
        if let Some(obj_recs) = self.dict_objects.get_mut(&new_obj) {
            if let Some(slot) = obj_recs.iter_mut().find(|(c, _)| *c == 330) {
                slot.1 = DxfValue::Handle(dict_handle);
            } else {
                obj_recs.push((330, DxfValue::Handle(dict_handle)));
            }
            let is_xrecord = obj_recs.iter().any(|(c, v)| {
                *c == 0 && matches!(v, DxfValue::Str(s) if s.eq_ignore_ascii_case("XRECORD"))
            });
            if is_xrecord {
                xrecord_snapshot = Some(obj_recs.clone());
            }
        }
        if let Some(recs) = xrecord_snapshot {
            let path = self.dict_path_for(dict_handle);
            let path_refs: Vec<&str> = path.iter().map(|s| s.as_str()).collect();
            let xr_entries = dxf_to_xrecord_entries(&recs);
            let _ = with_host(|h| {
                let _ = h.create_xrecord(&path_refs, key, xr_entries);
            });
        }
        Ok(Some(new_obj))
    }

    fn dict_next(
        &mut self,
        dict_handle: u64,
        rewind: bool,
    ) -> Option<Vec<(i16, DxfValue)>> {
        self.hydrate_host_dict(dict_handle);
        let entries = self.dict_entries(dict_handle);
        let cursor = self.dict_cursors.entry(dict_handle).or_insert(0);
        if rewind {
            *cursor = 0;
        }
        let next_obj = entries.and_then(|entries| entries.get(*cursor).map(|(_, h)| *h));
        if let Some(obj_h) = next_obj {
            *cursor += 1;
            self.ent_get(obj_h, None).ok()
        } else {
            None
        }
    }

    fn dict_remove(&mut self, dict_handle: u64, key: &str) -> Option<u64> {
        self.hydrate_host_dict(dict_handle);
        let idx = self
            .dictionaries
            .get(&dict_handle)?
            .iter()
            .position(|(k, _)| k.eq_ignore_ascii_case(key))?;
        let (actual_key, removed_h) = self.dictionaries.get_mut(&dict_handle)?.remove(idx);
        if let Some(cursor) = self.dict_cursors.get_mut(&dict_handle) {
            if idx < *cursor {
                *cursor -= 1;
            }
        }
        self.dict_parents.remove(&removed_h);
        if let Some(recs) = self.dict_objects.get_mut(&removed_h) {
            recs.retain(|(c, _)| *c != 330);
        }
        let path = self.dict_path_for(dict_handle);
        let path_refs: Vec<&str> = path.iter().map(|s| s.as_str()).collect();
        let _ = with_host(|h| {
            let _ = h.delete_xrecord(&path_refs, &actual_key);
        });
        Some(removed_h)
    }

    fn dict_rename(
        &mut self,
        dict_handle: u64,
        old_key: &str,
        new_key: &str,
    ) -> Option<String> {
        self.hydrate_host_dict(dict_handle);
        let entries = self.dictionaries.get_mut(&dict_handle)?;
        let idx = entries
            .iter()
            .position(|(k, _)| k.eq_ignore_ascii_case(old_key))?;
        if entries
            .iter()
            .enumerate()
            .any(|(i, (k, _))| i != idx && k.eq_ignore_ascii_case(new_key))
        {
            return None;
        }
        let prev_key = std::mem::replace(&mut entries[idx].0, new_key.to_string());
        let obj_h = entries[idx].1;
        self.dict_parents
            .insert(obj_h, (dict_handle, new_key.to_string()));
        if let Some(recs) = self.dict_objects.get(&obj_h).cloned() {
            let is_xrecord = recs.iter().any(|(c, v)| {
                *c == 0 && matches!(v, DxfValue::Str(s) if s.eq_ignore_ascii_case("XRECORD"))
            });
            if is_xrecord {
                let path = self.dict_path_for(dict_handle);
                let path_refs: Vec<&str> = path.iter().map(|s| s.as_str()).collect();
                let xr_entries = dxf_to_xrecord_entries(&recs);
                let _ = with_host(|h| {
                    if !prev_key.eq_ignore_ascii_case(new_key)
                        && h.create_xrecord(&path_refs, new_key, xr_entries).is_ok()
                    {
                        let _ = h.delete_xrecord(&path_refs, &prev_key);
                    }
                });
            }
        }
        Some(new_key.to_string())
    }
}

fn registry_disk_path() -> Option<PathBuf> {
    #[cfg(test)]
    {
        let custom = std::env::var("OCS_LISP_PLUGIN_DIR").ok()?;
        let trimmed = custom.trim();
        if trimmed.is_empty() {
            return None;
        }
        Some(PathBuf::from(trimmed).join("lisp_registry.json"))
    }
    #[cfg(not(test))]
    {
        Some(crate::paths::plugin_data_file("lisp_registry.json"))
    }
}

fn dxf_to_xrecord_entries(records: &[(i16, DxfValue)]) -> Vec<XRecordEntry> {
    let mut entries = Vec::new();
    for (code, val) in records {
        if matches!(*code, -1 | 0 | 5 | 100 | 330) {
            continue;
        }
        let xr_val = match val {
            DxfValue::Str(s) => XRecordValue::String(s.clone()),
            DxfValue::Real(r) => XRecordValue::Double(*r),
            DxfValue::Int(n) => match *code {
                60..=79 | 170..=179 | 270..=289 => XRecordValue::Int16(*n as i16),
                160..=169 => XRecordValue::Int64(*n),
                _ => {
                    if let Ok(v) = i32::try_from(*n) {
                        XRecordValue::Int32(v)
                    } else {
                        XRecordValue::Int64(*n)
                    }
                }
            },
            DxfValue::Point(p) => XRecordValue::Point3D(p[0], p[1], p[2]),
            DxfValue::Handle(h) => XRecordValue::Handle(Handle::new(*h)),
            DxfValue::XData(_) => continue,
        };
        entries.push(XRecordEntry::new(i32::from(*code), xr_val));
    }
    entries
}

fn xrecord_entries_to_dxf(handle: u64, owner: u64, entries: &[XRecordEntry]) -> Vec<(i16, DxfValue)> {
    let mut out = vec![
        (-1, DxfValue::Handle(handle)),
        (0, DxfValue::Str("XRECORD".into())),
        (5, DxfValue::Handle(handle)),
        (330, DxfValue::Handle(owner)),
        (100, DxfValue::Str("AcDbXrecord".into())),
    ];
    for entry in entries {
        let val = match &entry.value {
            XRecordValue::String(s) => DxfValue::Str(s.clone()),
            XRecordValue::Double(r) => DxfValue::Real(*r),
            XRecordValue::Int16(n) => DxfValue::Int(*n as i64),
            XRecordValue::Int32(n) => DxfValue::Int(*n as i64),
            XRecordValue::Int64(n) => DxfValue::Int(*n),
            XRecordValue::Byte(b) => DxfValue::Int(*b as i64),
            XRecordValue::Bool(b) => DxfValue::Int(if *b { 1 } else { 0 }),
            XRecordValue::Handle(h) => DxfValue::Handle(h.value()),
            XRecordValue::Point3D(x, y, z) => DxfValue::Point([*x, *y, *z]),
            XRecordValue::Chunk(bytes) => {
                DxfValue::Str(bytes.iter().map(|b| format!("{:02X}", b)).collect())
            }
        };
        out.push((entry.code as i16, val));
    }
    out
}

/// Colour of a grdraw/grvecs vector. A negative colour is the reference CAD's "highlighted" vector:
/// drawn in a bright selection blue instead of its ACI colour.
fn gr_vector_rgba(color: i32, highlight: i32) -> [f32; 4] {
    if color < 0 || highlight != 0 {
        [0.35, 0.65, 1.0, 1.0]
    } else {
        aci_to_rgba(color)
    }
}

#[cfg(test)]
pub(crate) fn gr_vector_rgba_for_test(color: i32, highlight: i32) -> [f32; 4] {
    gr_vector_rgba(color, highlight)
}

fn aci_to_rgba(aci: i32) -> [f32; 4] {
    match aci.abs() % 256 {
        1 => [1.0, 0.0, 0.0, 1.0],
        2 => [1.0, 1.0, 0.0, 1.0],
        3 => [0.0, 1.0, 0.0, 1.0],
        4 => [0.0, 1.0, 1.0, 1.0],
        5 => [0.0, 0.0, 1.0, 1.0],
        6 => [1.0, 0.0, 1.0, 1.0],
        8 => [0.5, 0.5, 0.5, 1.0],
        9 => [0.75, 0.75, 0.75, 1.0],
        _ => [1.0, 1.0, 1.0, 1.0],
    }
}

/// Why an entity list would make a broken entity, as the reference refuses it: a
/// LINE, CIRCLE, ARC or TEXT without the groups it needs, a layer name that cannot
/// be a name, a colour outside 0..=256, or a linetype, text style or block (of an
/// INSERT) the drawing does not have.
fn refused_reference(elist: &[(i16, DxfValue)], obj_type: Option<&str>) -> Option<String> {
    let needs: &[i16] = match obj_type {
        Some("LINE") => &[10, 11],
        Some("CIRCLE") => &[10, 40],
        Some("ARC") => &[10, 40, 50, 51],
        Some("TEXT") => &[10, 40, 1],
        _ => &[],
    };
    if let Some(code) = needs.iter().find(|n| !elist.iter().any(|(c, _)| c == *n)) {
        return Some(format!("{} needs group {code}", obj_type.unwrap_or_default()));
    }
    let text = |code: i16| {
        elist.iter().find(|(c, _)| *c == code).and_then(|(_, v)| match v {
            DxfValue::Str(s) => Some(s.as_str()),
            _ => None,
        })
    };
    if let Some(layer) = text(8) {
        if layer.trim().is_empty() || layer.chars().any(|c| "<>/\\\":;?*|,=`".contains(c)) {
            return Some(format!("bad layer name \"{layer}\""));
        }
    }
    if let Some((_, value)) = elist.iter().find(|(c, _)| *c == 62) {
        let color = match value {
            DxfValue::Int(n) => *n,
            DxfValue::Real(r) => *r as i64,
            _ => -1,
        };
        if !(0..=256).contains(&color) {
            return Some(format!("bad color {color}"));
        }
    }
    let linetype = text(6)
        .filter(|n| !n.eq_ignore_ascii_case("BYLAYER") && !n.eq_ignore_ascii_case("BYBLOCK"));
    let style = text(7);
    let block = if obj_type == Some("INSERT") { text(2) } else { None };
    let dimstyle = if matches!(
        obj_type,
        Some("DIMENSION" | "ARC_DIMENSION" | "LARGE_RADIAL_DIMENSION" | "LEADER" | "TOLERANCE")
    ) {
        text(3)
    } else {
        None
    };
    if linetype.is_none() && style.is_none() && block.is_none() && dimstyle.is_none() {
        return None;
    }
    crate::context::with_host(|h| {
        let doc = h.document();
        if let Some(name) = linetype.filter(|n| !doc.line_types.contains(n)) {
            return Some(format!("no linetype \"{name}\""));
        }
        if let Some(name) = style.filter(|n| !doc.text_styles.contains(n)) {
            return Some(format!("no text style \"{name}\""));
        }
        if let Some(name) = dimstyle.filter(|n| {
            !doc.dim_styles
                .iter()
                .any(|s| s.name.eq_ignore_ascii_case(n.trim()))
        }) {
            return Some(format!("no dimension style \"{name}\""));
        }
        let upper = block.map(str::to_ascii_uppercase).unwrap_or_default();
        if let Some(name) = block.filter(|n| {
            upper == "*MODEL_SPACE" || upper.starts_with("*PAPER_SPACE") || !doc.block_records.contains(n)
        }) {
            return Some(format!("no block \"{name}\" to insert"));
        }
        None
    })
    .ok()
    .flatten()
}

/// `(entmake '((0 . "LAYER") (2 . name) (70 . flags) (62 . color) (6 . ltype) ...))`:
/// a new layer table record. 70: 1 frozen, 4 locked; 62 < 0 = off;
/// 420 true colour; 370 lineweight; 290 plot flag.
fn make_layer_record(elist: &[(i16, DxfValue)]) -> Result<u64, String> {
    let name = elist
        .iter()
        .find_map(|(c, v)| match (c, v) {
            (2, DxfValue::Str(s)) if !s.trim().is_empty() => Some(s.trim().to_owned()),
            _ => None,
        })
        .ok_or_else(|| "entmake LAYER needs a name (group 2)".to_string())?;
    let mut config = layer_config_from_dxf(elist);
    config.name = name;
    with_host(|h| block_objects::table_op_synced(h, ocs_plugin_api::host::TableOperation::LayerCreate { config }))
        .map_err(|e| e.to_string())?
        .map(|h| h.value())
}

/// How a DIMSTYLE group code is stored in the host's style.
#[derive(Clone, Copy)]
enum DimField {
    Real(&'static str),
    Int(&'static str),
    Flag(&'static str),
    Text(&'static str),
}

/// The style field behind a DIMSTYLE group code (the codes `tblsearch` lists,
/// plus the newer ones the reference also takes).
fn dimstyle_field(code: i16) -> Option<DimField> {
    use DimField::*;
    Some(match code {
        3 => Text("dimpost"),
        4 => Text("dimapost"),
        5 => Text("dimblk_name"),
        6 => Text("dimblk1_name"),
        7 => Text("dimblk2_name"),
        40 => Real("dimscale"),
        41 => Real("dimasz"),
        42 => Real("dimexo"),
        43 => Real("dimdli"),
        44 => Real("dimexe"),
        45 => Real("dimrnd"),
        46 => Real("dimdle"),
        47 => Real("dimtp"),
        48 => Real("dimtm"),
        140 => Real("dimtxt"),
        141 => Real("dimcen"),
        142 => Real("dimtsz"),
        143 => Real("dimaltf"),
        144 => Real("dimlfac"),
        145 => Real("dimtvp"),
        146 => Real("dimtfac"),
        147 => Real("dimgap"),
        148 => Real("dimaltrnd"),
        71 => Flag("dimtol"),
        72 => Flag("dimlim"),
        73 => Flag("dimtih"),
        74 => Flag("dimtoh"),
        75 => Flag("dimse1"),
        76 => Flag("dimse2"),
        77 => Int("dimtad"),
        78 => Int("dimzin"),
        79 => Int("dimazin"),
        170 => Flag("dimalt"),
        171 => Int("dimaltd"),
        172 => Flag("dimtofl"),
        173 => Flag("dimsah"),
        174 => Flag("dimtix"),
        175 => Flag("dimsoxd"),
        176 => Int("dimclrd"),
        177 => Int("dimclre"),
        178 => Int("dimclrt"),
        179 => Int("dimadec"),
        271 => Int("dimdec"),
        272 => Int("dimtdec"),
        273 => Int("dimaltu"),
        274 => Int("dimalttd"),
        275 => Int("dimaunit"),
        276 => Int("dimfrac"),
        277 => Int("dimlunit"),
        278 => Int("dimdsep"),
        279 => Int("dimtmove"),
        280 => Int("dimjust"),
        281 => Flag("dimsd1"),
        282 => Flag("dimsd2"),
        283 => Int("dimtolj"),
        284 => Int("dimtzin"),
        285 => Int("dimaltz"),
        286 => Int("dimalttz"),
        288 => Flag("dimupt"),
        289 => Int("dimatfit"),
        371 => Int("dimlwd"),
        372 => Int("dimlwe"),
        _ => return None,
    })
}

/// The host's style fields a DIMSTYLE group list sets, as the JSON object
/// `TableOperation::DimStyleCreate` takes. Group 340 (text style handle)
/// becomes the style's name; codes the style does not keep are skipped.
fn dimstyle_properties(
    elist: &[(i16, DxfValue)],
    text_style_name: impl Fn(u64) -> Option<String>,
) -> serde_json::Map<String, serde_json::Value> {
    let mut props = serde_json::Map::new();
    for (code, value) in elist {
        let number = match value {
            DxfValue::Real(r) => Some(*r),
            DxfValue::Int(n) => Some(*n as f64),
            _ => None,
        };
        let entry = match (dimstyle_field(*code), value) {
            (Some(DimField::Real(f)), _) => number.map(|n| (f, serde_json::Value::from(n))),
            (Some(DimField::Int(f)), _) => number.map(|n| (f, serde_json::Value::from(n as i64))),
            (Some(DimField::Flag(f)), _) => number.map(|n| (f, serde_json::Value::Bool(n != 0.0))),
            (Some(DimField::Text(f)), DxfValue::Str(s)) => Some((f, serde_json::Value::from(s.clone()))),
            (None, DxfValue::Handle(h)) if *code == 340 => {
                text_style_name(*h).map(|n| ("dimtxsty", serde_json::Value::from(n)))
            }
            _ => None,
        };
        if let Some((field, json)) = entry {
            props.insert(field.to_owned(), json);
        }
    }
    props
}

/// `(entmake '((0 . "DIMSTYLE") (2 . name) (140 . text height) ...))`: a new
/// dimension style made by the host. Groups left out keep a new style's
/// defaults; a name already in use gives nil.
fn make_dimstyle_record(elist: &[(i16, DxfValue)]) -> Result<u64, String> {
    let name = elist
        .iter()
        .find_map(|(c, v)| match (c, v) {
            (2, DxfValue::Str(s)) if !s.trim().is_empty() => Some(s.trim().to_owned()),
            _ => None,
        })
        .ok_or_else(|| "entmake DIMSTYLE needs a name (group 2)".to_string())?;
    with_host(|h| {
        let props = {
            let doc = h.document();
            dimstyle_properties(elist, |handle| {
                doc.text_styles.iter().find(|s| s.handle.value() == handle).map(|s| s.name.clone())
            })
        };
        h.table_operation(ocs_plugin_api::host::TableOperation::DimStyleCreate {
            name,
            copy_from: None,
            properties: serde_json::Value::Object(props).to_string(),
        })
    })
    .map_err(|e| e.to_string())?
    .map(|h| h.value())
}

/// The layer settings a LAYER group list gives: flags, colour (negative =
/// off), true colour, linetype, lineweight and plotting. The name is left empty.
fn layer_config_from_dxf(elist: &[(i16, DxfValue)]) -> ocs_plugin_api::host::LayerConfig {
    use ocs_plugin_api::host::codec::types::Color;
    let int = |code: i16| {
        elist.iter().find(|(c, _)| *c == code).and_then(|(_, v)| match v {
            DxfValue::Int(n) => Some(*n),
            DxfValue::Real(r) => Some(*r as i64),
            _ => None,
        })
    };
    let mut config = ocs_plugin_api::host::LayerConfig::default();
    if let Some(flags) = int(70) {
        config.frozen = Some(flags & 1 != 0);
        config.locked = Some(flags & 4 != 0);
    }
    if let Some(c) = int(62) {
        let index = c.unsigned_abs().clamp(1, 255) as u8;
        config.color = Some(Color::Index(index));
        config.off = Some(c < 0);
    }
    if let Some(rgb) = int(420) {
        config.color = Some(Color::Rgb {
            r: ((rgb >> 16) & 0xFF) as u8,
            g: ((rgb >> 8) & 0xFF) as u8,
            b: (rgb & 0xFF) as u8,
        });
    }
    if let Some((_, DxfValue::Str(lt))) = elist.iter().find(|(c, _)| *c == 6) {
        config.linetype = Some(lt.clone());
    }
    if let Some(lw) = int(370) {
        config.lineweight = Some(ocs_plugin_api::host::codec::types::LineWeight::from_value(lw as i16));
    }
    if let Some(plot) = int(290) {
        config.plottable = Some(plot != 0);
    }
    config
}

/// Whether the host's drawing has the layer. During a command step `document()` is the
/// command's own copy, which can be older than the host.
fn layer_in_host(h: &mut dyn ocs_plugin_api::host::HostApi, name: &str) -> bool {
    if active_interactive().is_some() {
        block_objects::host_document(h).layers.contains(name)
    } else {
        h.document().layers.contains(name)
    }
}

/// One symbol table operation in the host, its refusal as the error text.
/// The name of the layout whose LAYOUT object `handle` is.
fn layout_named_by(handle: u64) -> Option<String> {
    use ocs_plugin_api::host::document::objects::ObjectType;
    with_document(|doc| match doc.objects.get(&Handle::new(handle)) {
        Some(ObjectType::Layout(l)) => Some(l.name.clone()),
        _ => None,
    })
    .ok()
    .flatten()
}

fn table_op(operation: ocs_plugin_api::host::TableOperation) -> Result<(), String> {
    with_host(|h| block_objects::table_op_synced(h, operation))
        .map_err(|e| e.to_string())?
        .map(|_| ())
}

fn layer_to_dxf(layer: &ocs_plugin_api::host::codec::tables::Layer) -> Vec<(i16, DxfValue)> {
    let col_idx = match layer.color {
        ocs_plugin_api::host::codec::types::Color::Index(idx) => idx as i64,
        ocs_plugin_api::host::codec::types::Color::ByLayer => 256,
        ocs_plugin_api::host::codec::types::Color::ByBlock => 0,
        _ => 7,
    };
    let flags = (if layer.flags.frozen { 1 } else { 0 }) | (if layer.flags.locked { 4 } else { 0 });
    let col_final = if layer.flags.off { -col_idx.abs() } else { col_idx.abs() };
    vec![
        (0, DxfValue::Str("LAYER".into())),
        (2, DxfValue::Str(layer.name.clone())),
        (70, DxfValue::Int(flags)),
        (62, DxfValue::Int(col_final)),
        (6, DxfValue::Str(layer.line_type.clone())),
    ]
}

fn ltype_to_dxf(lt: &ocs_plugin_api::host::codec::tables::LineType) -> Vec<(i16, DxfValue)> {
    vec![
        (0, DxfValue::Str("LTYPE".into())),
        (2, DxfValue::Str(lt.name.clone())),
        (70, DxfValue::Int(0)),
        (3, DxfValue::Str(lt.description.clone())),
        (72, DxfValue::Int(65)),
        (73, DxfValue::Int(0)),
        (40, DxfValue::Real(lt.pattern_length)),
    ]
}

fn style_to_dxf(st: &ocs_plugin_api::host::codec::tables::TextStyle) -> Vec<(i16, DxfValue)> {
    vec![
        (0, DxfValue::Str("STYLE".into())),
        (2, DxfValue::Str(st.name.clone())),
        (70, DxfValue::Int(if st.is_vertical { 4 } else { 0 })),
        (40, DxfValue::Real(st.height)),
        (41, DxfValue::Real(st.width_factor)),
        (50, DxfValue::Real(st.oblique_angle)),
        (71, DxfValue::Int(i64::from(st.flags.backward) * 2 + i64::from(st.flags.upside_down) * 4)),
        (42, DxfValue::Real(st.last_height)),
        (3, DxfValue::Str(st.font_file.clone())),
        (4, DxfValue::Str(st.big_font_file.clone())),
    ]
}

/// A dimension style as `tblsearch` lists it: every variable, in the
/// reference's order, the text style by its entity name.
fn dimstyle_to_dxf(doc: &CadDocument, ds: &ocs_plugin_api::host::codec::tables::DimStyle) -> Vec<(i16, DxfValue)> {
    let s = |t: &str| DxfValue::Str(t.to_string());
    let r = DxfValue::Real;
    let i = |n: i16| DxfValue::Int(i64::from(n));
    let b = |v: bool| DxfValue::Int(i64::from(v));
    let mut text_style = ds.dimtxsty_handle;
    if text_style.is_null() {
        if let Some(st) = doc.text_styles.get(&ds.dimtxsty) {
            text_style = st.handle;
        }
    }
    let mut list = vec![
        (0, s("DIMSTYLE")),
        (2, s(&ds.name)),
        (70, DxfValue::Int(0)),
        (3, s(&ds.dimpost)),
        (4, s(&ds.dimapost)),
        (5, s(&ds.dimblk_name)),
        (6, s(&ds.dimblk1_name)),
        (7, s(&ds.dimblk2_name)),
        (40, r(ds.dimscale)),
        (41, r(ds.dimasz)),
        (42, r(ds.dimexo)),
        (43, r(ds.dimdli)),
        (44, r(ds.dimexe)),
        (45, r(ds.dimrnd)),
        (46, r(ds.dimdle)),
        (47, r(ds.dimtp)),
        (48, r(ds.dimtm)),
        (140, r(ds.dimtxt)),
        (141, r(ds.dimcen)),
        (142, r(ds.dimtsz)),
        (143, r(ds.dimaltf)),
        (144, r(ds.dimlfac)),
        (145, r(ds.dimtvp)),
        (146, r(ds.dimtfac)),
        (147, r(ds.dimgap)),
        (71, b(ds.dimtol)),
        (72, b(ds.dimlim)),
        (73, b(ds.dimtih)),
        (74, b(ds.dimtoh)),
        (75, b(ds.dimse1)),
        (76, b(ds.dimse2)),
        (77, i(ds.dimtad)),
        (78, i(ds.dimzin)),
        (170, b(ds.dimalt)),
        (171, i(ds.dimaltd)),
        (172, b(ds.dimtofl)),
        (173, b(ds.dimsah)),
        (174, b(ds.dimtix)),
        (175, b(ds.dimsoxd)),
        (176, i(ds.dimclrd)),
        (177, i(ds.dimclre)),
        (178, i(ds.dimclrt)),
        (270, i(ds.dimunit)),
        (271, i(ds.dimdec)),
        (272, i(ds.dimtdec)),
        (273, i(ds.dimaltu)),
        (274, i(ds.dimalttd)),
    ];
    if !text_style.is_null() {
        list.push((340, DxfValue::Handle(text_style.value())));
    }
    list.extend([
        (275, i(ds.dimaunit)),
        (280, i(ds.dimjust)),
        (281, b(ds.dimsd1)),
        (282, b(ds.dimsd2)),
        (283, i(ds.dimtolj)),
        (284, i(ds.dimtzin)),
        (285, i(ds.dimaltz)),
        (286, i(ds.dimalttz)),
        // The old DIMFIT, from DIMATFIT and DIMTMOVE.
        (287, i(match ds.dimtmove {
            1 => 4,
            2 => 5,
            _ => ds.dimatfit,
        })),
        (288, b(ds.dimupt)),
    ]);
    list
}

fn appid_to_dxf(app: &ocs_plugin_api::host::codec::tables::AppId) -> Vec<(i16, DxfValue)> {
    appid_record(&app.name)
}

fn appid_record(name: &str) -> Vec<(i16, DxfValue)> {
    vec![
        (0, DxfValue::Str("APPID".into())),
        (2, DxfValue::Str(name.to_owned())),
        (70, DxfValue::Int(0)),
    ]
}

fn view_to_dxf(view: &ocs_plugin_api::host::codec::tables::View) -> Vec<(i16, DxfValue)> {
    vec![
        (0, DxfValue::Str("VIEW".into())),
        (2, DxfValue::Str(view.name.clone())),
        (70, DxfValue::Int(0)),
        (40, DxfValue::Real(view.height)),
        (10, DxfValue::Point([view.center.x, view.center.y, view.center.z])),
        (41, DxfValue::Real(view.width)),
    ]
}

fn vport_to_dxf(vp: &ocs_plugin_api::host::codec::tables::VPort) -> Vec<(i16, DxfValue)> {
    vec![
        (0, DxfValue::Str("VPORT".into())),
        (2, DxfValue::Str(vp.name.clone())),
        (70, DxfValue::Int(0)),
        (10, DxfValue::Point([vp.lower_left.x, vp.lower_left.y, 0.0])),
        (11, DxfValue::Point([vp.upper_right.x, vp.upper_right.y, 0.0])),
    ]
}

fn ucs_to_dxf(ucs: &ocs_plugin_api::host::codec::tables::Ucs) -> Vec<(i16, DxfValue)> {
    vec![
        (0, DxfValue::Str("UCS".into())),
        (2, DxfValue::Str(ucs.name.clone())),
        (70, DxfValue::Int(0)),
        (10, DxfValue::Point([ucs.origin.x, ucs.origin.y, ucs.origin.z])),
        (11, DxfValue::Point([ucs.x_axis.x, ucs.x_axis.y, ucs.x_axis.z])),
        (12, DxfValue::Point([ucs.y_axis.x, ucs.y_axis.y, ucs.y_axis.z])),
    ]
}

fn current_dimstyle_from_host() -> Option<String> {
    with_document(|doc| {
        let name = doc.header.current_dimstyle_name.trim();
        if name.is_empty() {
            None
        } else {
            Some(name.to_string())
        }
    })
    .ok()
    .flatten()
}

/// Convert DXF records `&[(i16, DxfValue)]` to an OpenCAD Studio `EntityType`
fn dxf_to_entity(
    elist: &[(i16, DxfValue)],
    default_layer: &str,
    default_color: Option<ocs_plugin_api::host::codec::types::Color>,
) -> Result<EntityType, String> {
    let mut ent = dxf_to_entity_shape(elist, default_layer, default_color)?;
    apply_header_groups(&mut ent, elist);
    Ok(ent)
}

/// The linetype (6), linetype scale (48) and lineweight (370) of an entity list,
/// All common DXF header properties (layer, linetype, color, true color,
/// lineweight, linetype scale, visibility, transparency) for entmake and entmod.
fn apply_header_groups(ent: &mut EntityType, elist: &[(i16, DxfValue)]) {
    apply_common_dxf_groups(ent.common_mut(), elist);
}

fn dxf_to_entity_shape(
    elist: &[(i16, DxfValue)],
    default_layer: &str,
    default_color: Option<ocs_plugin_api::host::codec::types::Color>,
) -> Result<EntityType, String> {
    let mut etype = "";
    let mut layer = default_layer.to_string();
    let mut color: Option<i16> = None;
    let mut p10: Option<[f64; 3]> = None;
    let mut p11: Option<[f64; 3]> = None;
    let mut p12: Option<[f64; 3]> = None;
    let mut p13: Option<[f64; 3]> = None;
    let mut radius = 0.0;
    let mut start_ang = 0.0f64;
    let mut end_ang = 0.0f64;
    let mut block_name = String::new();
    let mut scale_x = 1.0f64;
    let mut scale_y = 1.0f64;
    let mut scale_z = 1.0f64;
    let mut rotation_rad = 0.0f64;
    let mut poly_flags = 0i64;
    let mut elevation = 0.0f64;
    let mut lw_points: Vec<[f64; 2]> = Vec::new();
    let mut lw_bulges: Vec<f64> = Vec::new();
    let mut lw_start_widths: Vec<f64> = Vec::new();
    let mut lw_end_widths: Vec<f64> = Vec::new();

    for (code, val) in elist {
        match *code {
            0 => {
                if let DxfValue::Str(s) = val {
                    etype = s.as_str();
                }
            }
            2 => {
                if let DxfValue::Str(s) = val {
                    block_name = s.clone();
                }
            }
            8 => {
                if let DxfValue::Str(s) = val {
                    layer = s.clone();
                }
            }
            62 => {
                if let Some(n) = dxf_to_i64(val) {
                    color = Some(n as i16);
                }
            }
            10 => {
                if let DxfValue::Point(pt) = val {
                    if p10.is_none() {
                        p10 = Some(*pt);
                    }
                    lw_points.push([pt[0], pt[1]]);
                    lw_bulges.push(0.0);
                    lw_start_widths.push(0.0);
                    lw_end_widths.push(0.0);
                }
            }
            11 => {
                if let DxfValue::Point(pt) = val {
                    p11 = Some(*pt);
                }
            }
            12 => {
                if let DxfValue::Point(pt) = val {
                    p12 = Some(*pt);
                }
            }
            13 => {
                if let DxfValue::Point(pt) = val {
                    p13 = Some(*pt);
                }
            }
            38 => {
                if let Some(r) = dxf_to_f64(val) {
                    elevation = r;
                }
            }
            40 => {
                if let Some(r) = dxf_to_f64(val) {
                    radius = r;
                    if let Some(last) = lw_start_widths.last_mut() {
                        *last = r;
                    }
                }
            }
            41 => {
                if let Some(r) = dxf_to_f64(val) {
                    scale_x = r;
                    if let Some(last) = lw_end_widths.last_mut() {
                        *last = r;
                    }
                }
            }
            42 => {
                if let Some(r) = dxf_to_f64(val) {
                    scale_y = r;
                    if let Some(last) = lw_bulges.last_mut() {
                        *last = r;
                    }
                }
            }
            43 => {
                if let Some(r) = dxf_to_f64(val) {
                    scale_z = r;
                }
            }
            50 => {
                if let Some(r) = dxf_to_f64(val) {
                    start_ang = r;
                    rotation_rad = r;
                }
            }
            51 => {
                if let Some(r) = dxf_to_f64(val) {
                    end_ang = r;
                }
            }
            70 => {
                if let Some(n) = dxf_to_i64(val) {
                    poly_flags = n;
                }
            }
            _ => {}
        }
    }

    let ent_color = color
        .map(|c| {
            if c == 256 {
                ocs_plugin_api::host::codec::types::Color::ByLayer
            } else if c == 0 {
                ocs_plugin_api::host::codec::types::Color::ByBlock
            } else {
                ocs_plugin_api::host::codec::types::Color::from_index(c.abs())
            }
        })
        .or(default_color);

    let thickness39 = elist
        .iter()
        .rev()
        .find_map(|(c, v)| if *c == 39 { dxf_to_f64(v) } else { None });

    if etype.eq_ignore_ascii_case("LINE") {
        let start = p10.unwrap_or([0.0, 0.0, 0.0]);
        let end = p11.unwrap_or([0.0, 0.0, 0.0]);
        let mut line = Line::from_coords(start[0], start[1], start[2], end[0], end[1], end[2]);
        if let Some(t) = thickness39 {
            line.thickness = t;
        }
        if let Some(norm) = normalize_dxf_normal(elist) {
            line.normal = norm;
        }
        line.common.layer = layer;
        if let Some(col) = ent_color {
            line.common.color = col;
        }
        Ok(EntityType::Line(line))
    } else if etype.eq_ignore_ascii_case("CIRCLE") {
        let center = p10.unwrap_or([0.0, 0.0, 0.0]);
        let mut circle = Circle::from_coords(center[0], center[1], center[2], radius);
        if let Some(t) = thickness39 {
            circle.thickness = t;
        }
        if let Some(norm) = normalize_dxf_normal(elist) {
            circle.normal = norm;
        }
        circle.common.layer = layer;
        if let Some(col) = ent_color {
            circle.common.color = col;
        }
        Ok(EntityType::Circle(circle))
    } else if etype.eq_ignore_ascii_case("POINT") {
        let pt = p10.unwrap_or([0.0, 0.0, 0.0]);
        let mut point = Point::from_coords(pt[0], pt[1], pt[2]);
        point.x_axis_angle = rotation_rad;
        if let Some(t) = thickness39 {
            point.thickness = t;
        }
        if let Some(n) = elist.iter().find_map(|(c, v)| match v {
            DxfValue::Point(p) if *c == 210 => Some(*p),
            _ => None,
        }) {
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            if len > 1e-12 && len.is_finite() {
                point.normal = Vector3::new(n[0] / len, n[1] / len, n[2] / len);
            }
        }
        point.common.layer = layer;
        if let Some(col) = ent_color {
            point.common.color = col;
        }
        Ok(EntityType::Point(point))
    } else if etype.eq_ignore_ascii_case("ARC") {
        let center = p10.unwrap_or([0.0, 0.0, 0.0]);
        let mut arc = CadArc::from_center_radius_angles(
            Vector3::new(center[0], center[1], center[2]),
            radius,
            start_ang,
            end_ang,
        );
        if let Some(t) = thickness39 {
            arc.thickness = t;
        }
        if let Some(norm) = normalize_dxf_normal(elist) {
            arc.normal = norm;
        }
        arc.common.layer = layer;
        if let Some(col) = ent_color {
            arc.common.color = col;
        }
        Ok(EntityType::Arc(arc))
    } else if etype.eq_ignore_ascii_case("LWPOLYLINE") {
        let mut poly = LwPolyline::new();
        poly.is_closed = (poly_flags & 1) != 0;
        poly.elevation = elevation;
        if let Some(t) = thickness39 {
            poly.thickness = t;
        }
        for (i, pt) in lw_points.iter().enumerate() {
            let mut v = LwVertex::new(Vector2::new(pt[0], pt[1]));
            if let Some(&sw) = lw_start_widths.get(i) {
                v.start_width = sw;
            }
            if let Some(&ew) = lw_end_widths.get(i) {
                v.end_width = ew;
            }
            if let Some(&b) = lw_bulges.get(i) {
                v.bulge = b;
            }
            poly.vertices.push(v);
        }
        polyline_width::apply(&mut poly, elist, true);
        if let Some(norm) = normalize_dxf_normal(elist) {
            poly.normal = norm;
        }
        poly.common.layer = layer;
        if let Some(col) = ent_color {
            poly.common.color = col;
        }
        Ok(EntityType::LwPolyline(poly))
    } else if etype.eq_ignore_ascii_case("TEXT") {
        let mut text = CadText::new();
        apply_elist_to_text(&mut text, elist);
        text.height = if radius > 0.0 { radius } else { 2.5 };
        text.common.layer = layer;
        if let Some(col) = ent_color {
            text.common.color = col;
        }
        Ok(EntityType::Text(Box::new(text)))
    } else if etype.eq_ignore_ascii_case("MTEXT") {
        let mut mtext = MText::default();
        apply_elist_to_mtext(&mut mtext, elist);
        mtext.height = if radius > 0.0 { radius } else { 2.5 };
        mtext.common.layer = layer;
        if let Some(col) = ent_color {
            mtext.common.color = col;
        }
        Ok(EntityType::MText(Box::new(mtext)))
    } else if etype.eq_ignore_ascii_case("ATTDEF") {
        let mut attdef = attdef_from_elist(elist)?;
        attdef.common_mut().layer = layer;
        if let Some(col) = ent_color {
            attdef.common_mut().color = col;
        }
        Ok(attdef)
    } else if etype.eq_ignore_ascii_case("SOLID") {
        let c0 = p10.unwrap_or([0.0, 0.0, 0.0]);
        let c1 = p11.unwrap_or(c0);
        let c2 = p12.unwrap_or(c1);
        let c3 = p13.unwrap_or(c2);
        let mut solid = Solid::new(
            Vector3::new(c0[0], c0[1], c0[2]),
            Vector3::new(c1[0], c1[1], c1[2]),
            Vector3::new(c2[0], c2[1], c2[2]),
            Vector3::new(c3[0], c3[1], c3[2]),
        );
        dxf_entities::solid_apply(&mut solid, elist);
        solid.common.layer = layer;
        if let Some(col) = ent_color {
            solid.common.color = col;
        }
        Ok(EntityType::Solid(Box::new(solid)))
    } else if etype.eq_ignore_ascii_case("INSERT") {
        let pt = p10.unwrap_or([0.0, 0.0, 0.0]);
        let mut insert = Insert::new(&block_name, Vector3::new(pt[0], pt[1], pt[2]));
        insert.set_x_scale(scale_x);
        insert.set_y_scale(scale_y);
        insert.set_z_scale(scale_z);
        insert.rotation = rotation_rad;
        if let Some(norm) = normalize_dxf_normal(elist) {
            insert.normal = norm;
        }
        for (c, v) in elist {
            match *c {
                70 => {
                    if let DxfValue::Int(n) = v {
                        insert.column_count = (*n).clamp(1, u16::MAX as i64) as u16;
                    }
                }
                71 => {
                    if let DxfValue::Int(n) = v {
                        insert.row_count = (*n).clamp(1, u16::MAX as i64) as u16;
                    }
                }
                44 => {
                    if let Some(s) = match v {
                        DxfValue::Real(r) => Some(*r),
                        DxfValue::Int(i) => Some(*i as f64),
                        _ => None,
                    } {
                        insert.column_spacing = s;
                    }
                }
                45 => {
                    if let Some(s) = match v {
                        DxfValue::Real(r) => Some(*r),
                        DxfValue::Int(i) => Some(*i as f64),
                        _ => None,
                    } {
                        insert.row_spacing = s;
                    }
                }
                _ => {}
            }
        }
        insert.common.layer = layer;
        if let Some(col) = ent_color {
            insert.common.color = col;
        }
        Ok(EntityType::Insert(Box::new(insert)))
    } else if etype.eq_ignore_ascii_case("DIMENSION") {
        let mut dim = dimension_from_elist(elist)?;
        if !elist.iter().any(|(c, _)| *c == 3) {
            if let Some(ds) = current_dimstyle_from_host() {
                dim.base_mut().style_name = ds;
            }
        }
        let common = &mut dim.base_mut().common;
        common.layer = layer;
        if let Some(col) = ent_color {
            common.color = col;
        }
        Ok(EntityType::Dimension(Box::new(dim)))
    } else if etype.eq_ignore_ascii_case(arc_dimension::DXF_NAME) {
        let mut dim = CadDimension::Arc(arc_dimension::from_elist(elist)?);
        apply_elist_to_dimension(&mut dim, elist);
        if !elist.iter().any(|(c, _)| *c == 3) {
            if let Some(ds) = current_dimstyle_from_host() {
                dim.base_mut().style_name = ds;
            }
        }
        let common = &mut dim.base_mut().common;
        common.layer = layer;
        if let Some(col) = ent_color {
            common.color = col;
        }
        Ok(EntityType::Dimension(Box::new(dim)))
    } else if etype.eq_ignore_ascii_case("SPLINE") {
        let mut spline = spline::from_elist(elist)?;
        spline.common.layer = layer;
        if let Some(col) = ent_color {
            spline.common.color = col;
        }
        Ok(EntityType::Spline(Box::new(spline)))
    } else if etype.eq_ignore_ascii_case("ELLIPSE") {
        let mut e = ellipse::from_elist(elist)?;
        e.common.layer = layer;
        if let Some(col) = ent_color {
            e.common.color = col;
        }
        Ok(EntityType::Ellipse(Box::new(e)))
    } else if etype.eq_ignore_ascii_case("WIPEOUT") {
        let mut wipeout = wipeout::from_elist(elist)?;
        wipeout.common.layer = layer;
        if let Some(col) = ent_color {
            wipeout.common.color = col;
        }
        Ok(EntityType::Wipeout(Box::new(wipeout)))
    } else if etype.eq_ignore_ascii_case("HATCH") {
        let mut hatch = hatch::from_elist(elist)?;
        hatch.common.layer = layer;
        if let Some(col) = ent_color {
            hatch.common.color = col;
        }
        Ok(EntityType::Hatch(Box::new(hatch)))
    } else if etype.eq_ignore_ascii_case("RAY") {
        let mut ray = dxf_entities::ray_from_elist(elist)?;
        ray.common.layer = layer;
        if let Some(col) = ent_color {
            ray.common.color = col;
        }
        Ok(EntityType::Ray(ray))
    } else if etype.eq_ignore_ascii_case("XLINE") {
        let mut xline = dxf_entities::xline_from_elist(elist)?;
        xline.common.layer = layer;
        if let Some(col) = ent_color {
            xline.common.color = col;
        }
        Ok(EntityType::XLine(xline))
    } else if etype.eq_ignore_ascii_case("3DFACE") {
        let mut face = dxf_entities::face3d_from_elist(elist)?;
        face.common.layer = layer;
        if let Some(col) = ent_color {
            face.common.color = col;
        }
        Ok(EntityType::Face3D(Box::new(face)))
    } else if etype.eq_ignore_ascii_case("LEADER") {
        let ds = current_dimstyle_from_host().unwrap_or_else(|| "Standard".into());
        let mut leader = dxf_entities::leader_from_elist(elist, &ds)?;
        leader.common.layer = layer;
        if let Some(col) = ent_color {
            leader.common.color = col;
        }
        Ok(EntityType::Leader(Box::new(leader)))
    } else if etype.eq_ignore_ascii_case("TOLERANCE") {
        let ds = current_dimstyle_from_host().unwrap_or_else(|| "Standard".into());
        let mut tol = dxf_entities::tolerance_from_elist(elist, &ds)?;
        tol.common.layer = layer;
        if let Some(col) = ent_color {
            tol.common.color = col;
        }
        Ok(EntityType::Tolerance(Box::new(tol)))
    } else if etype.eq_ignore_ascii_case("MULTILEADER") {
        let mut ml = mleader::from_elist(elist)?;
        ml.common.layer = layer;
        if let Some(col) = ent_color {
            ml.common.color = col;
        }
        Ok(EntityType::MultiLeader(Box::new(ml)))
    } else if etype.eq_ignore_ascii_case("LARGE_RADIAL_DIMENSION") {
        let mut dim = large_radial_dimension_from_elist(elist)?;
        if !elist.iter().any(|(c, _)| *c == 3) {
            if let Some(ds) = current_dimstyle_from_host() {
                dim.base_mut().style_name = ds;
            }
        }
        let common = &mut dim.base_mut().common;
        common.layer = layer;
        if let Some(col) = ent_color {
            common.color = col;
        }
        Ok(EntityType::Dimension(Box::new(dim)))
    } else {
        Err(format!("Unsupported entmake entity type: {}", etype))
    }
}

/// DXF group 0 name of a dimension: "DIMENSION" for every kind except the arc-length and
/// large-radial ones, which have their own entity names.
fn dimension_dxf_name(d: &CadDimension) -> &'static str {
    match d {
        CadDimension::Arc(_) => "ARC_DIMENSION",
        CadDimension::LargeRadial(_) => "LARGE_RADIAL_DIMENSION",
        _ => "DIMENSION",
    }
}

/// Handle space for the SEQEND that closes an INSERT's attribute chain when the
/// drawing did not carry a handle for it (the DXF reader never does).
const SEQEND_HANDLE_PREFIX: u64 = lisp_cad::handle_space::INSERT_SEQEND;

fn insert_seqend_handle(ins: &Insert) -> u64 {
    ins.seqend_handle
        .map(|h| h.value())
        .filter(|v| *v != 0)
        .unwrap_or(SEQEND_HANDLE_PREFIX | ins.common.handle.value())
}

/// Append the ATTRIB groups to `list` (which already holds 5/8/62).
fn fill_attrib_dxf(
    list: &mut Vec<(i16, DxfValue)>,
    a: &ocs_plugin_api::host::codec::entities::AttributeEntity,
    owner: Option<u64>,
) {
    let tau = std::f64::consts::TAU;
    list.insert(0, (0, DxfValue::Str("ATTRIB".into())));
    list.push((10, DxfValue::Point([a.insertion_point.x, a.insertion_point.y, a.insertion_point.z])));
    list.push((40, DxfValue::Real(a.height)));
    list.push((
        1,
        mtext_attribute::own_value(&a.value, &a.single_line_value, &a.embedded_mtext),
    ));
    list.push((2, DxfValue::Str(a.tag.clone())));
    list.push((50, DxfValue::Real(a.rotation.rem_euclid(tau))));
    list.push((7, DxfValue::Str(a.text_style.clone())));
    list.push((41, DxfValue::Real(a.width_factor)));
    list.push((51, DxfValue::Real(a.oblique_angle)));
    list.push((72, DxfValue::Int(a.horizontal_alignment.to_value() as i64)));
    list.push((11, DxfValue::Point([a.alignment_point.x, a.alignment_point.y, a.alignment_point.z])));
    if a.thickness.abs() > 1e-12 {
        list.push((39, DxfValue::Real(a.thickness)));
    }
    list.push((71, DxfValue::Int(a.text_generation_flags as i64)));
    list.push((73, DxfValue::Int(a.field_length as i64)));
    list.push((74, DxfValue::Int(a.vertical_alignment.to_value() as i64)));
    list.push((70, DxfValue::Int(a.flags.to_bits() as i64)));
    list.push((280, DxfValue::Int(a.lock_position as i64)));
    list.push((210, DxfValue::Point([a.normal.x, a.normal.y, a.normal.z])));
    if let Some(o) = owner {
        list.push((330, DxfValue::Handle(o)));
    }
    mtext_attribute::push_groups(
        list,
        &a.embedded_mtext,
        ocs_plugin_api::host::codec::entities::MTextFlag::MultiLine,
        a.horizontal_alignment,
        a.alignment_point,
    );
}

/// Which child of an INSERT's attribute chain a handle names.
enum InsertChild {
    Attrib(usize),
    Seqend,
}

/// The attribute chain of one INSERT: the handles entnext walks and entget/entmod accept.
struct AttribChain {
    insert: Handle,
    /// One handle per nested attribute, in order.
    attribs: Vec<u64>,
    seqend: u64,
    /// Flat ATTRIB entities of the document that stand for the nested attributes.
    flat: Vec<u64>,
}

/// The 2D box around the points of a spatial ssget (two or more points), or `None`.
fn points_box(pts: &[[f64; 3]]) -> Option<([f64; 2], [f64; 2])> {
    if pts.len() < 2 {
        return None;
    }
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in pts {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    Some((lo, hi))
}

/// A 2D box that surely holds the whole entity, for the types whose box is exact or larger
/// (a polyline only without bulges, since its box ignores the arcs); `None` for the rest.
fn exact_box(ent: &EntityType) -> Option<([f64; 2], [f64; 2])> {
    let ok = match ent {
        EntityType::Line(_) | EntityType::Arc(_) | EntityType::Circle(_) | EntityType::Point(_) | EntityType::Spline(_) => true,
        EntityType::LwPolyline(p) => p.vertices.iter().all(|v| v.bulge == 0.0),
        _ => false,
    };
    if !ok {
        return None;
    }
    let b = ent.as_entity().bounding_box();
    let v = [b.min.x, b.min.y, b.max.x, b.max.y];
    if v.iter().any(|x| !x.is_finite()) {
        return None;
    }
    Some(([v[0], v[1]], [v[2], v[3]]))
}

/// True when two boxes overlap or touch, with a small tolerance.
fn boxes_meet(a: ([f64; 2], [f64; 2]), b: ([f64; 2], [f64; 2])) -> bool {
    (0..2).all(|k| {
        let tol = 1e-9 * (1.0 + a.0[k].abs().max(a.1[k].abs()).max(b.0[k].abs()).max(b.1[k].abs()));
        b.1[k] >= a.0[k] - tol && b.0[k] <= a.1[k] + tol
    })
}

/// Entities that belong to model space or a paper-space layout. `Document::entities()` also
/// returns the geometry stored inside block definitions, which a drawing scan (ssget "X",
/// entnext, entlast) must not see. An entity with no owner (handle 0) counts as drawn.
fn canvas_entities(doc: &CadDocument) -> Vec<&EntityType> {
    let layouts: std::collections::HashSet<u64> = doc
        .block_records
        .iter()
        .filter(|r| r.is_layout())
        .map(|r| r.handle.value())
        .collect();
    doc.entities()
        .filter(|e| {
            let o = e.common().owner_handle.value();
            o == 0 || layouts.contains(&o)
        })
        .collect()
}

/// Handle space for nested attributes the host never gave a handle. It lies outside the ranges of
/// the non-entity objects (`is_synthetic_vla_handle`), so the attributes work as entities.
const ATTRIB_HANDLE_PREFIX: u64 = lisp_cad::handle_space::ATTRIB_CHILD;

/// Chains of every INSERT that carries attributes. The host document can hold an INSERT whose
/// nested attributes have handle 0 while the document also lists a flat ATTRIB (owner = model
/// space) right after it. That flat entity supplies the handle entget/entnext show for the nested
/// attribute, but the nested attribute is where an edit has to land.
fn attrib_chains(doc: &CadDocument) -> Vec<AttribChain> {
    let all: Vec<&EntityType> = doc.entities().collect();
    let mut out = Vec::new();
    for (i, ent) in all.iter().enumerate() {
        let EntityType::Insert(ins) = ent else { continue };
        if ins.attributes.is_empty() {
            continue;
        }
        let run: Vec<&ocs_plugin_api::host::codec::entities::AttributeEntity> = all[i + 1..]
            .iter()
            .map_while(|e| match e {
                EntityType::AttributeEntity(a) => Some(a.as_ref()),
                _ => None,
            })
            .collect();
        let mut used = vec![false; run.len()];
        let mut attribs = Vec::with_capacity(ins.attributes.len());
        for (k, a) in ins.attributes.iter().enumerate() {
            let own = a.common.handle.value();
            if own != 0 {
                attribs.push(own);
                continue;
            }
            let pick = (0..run.len())
                .find(|&j| !used[j] && run[j].tag.eq_ignore_ascii_case(&a.tag))
                .or_else(|| (k < run.len() && !used[k]).then_some(k));
            match pick {
                Some(j) => {
                    used[j] = true;
                    attribs.push(run[j].common.handle.value());
                }
                None => attribs.push(ATTRIB_HANDLE_PREFIX | (ins.common.handle.value() << 8) | k as u64),
            }
        }
        out.push(AttribChain {
            insert: ins.common.handle,
            seqend: insert_seqend_handle(ins),
            flat: run.iter().map(|a| a.common.handle.value()).collect(),
            attribs,
        });
    }
    out
}

/// Find the INSERT that owns `handle` as one of its attributes or as its SEQEND.
fn find_insert_child(doc: &CadDocument, handle: u64) -> Option<(&Insert, InsertChild)> {
    if handle == 0 {
        return None;
    }
    // Only an ATTRIB or a SEQEND can be a child: any other entity skips the
    // walk over the whole drawing, which entget and entmod would otherwise
    // pay on every call.
    if doc
        .get_entity(Handle::new(handle))
        .is_some_and(|e| !matches!(e, EntityType::AttributeEntity(_) | EntityType::Seqend(_)))
    {
        return None;
    }
    for chain in attrib_chains(doc) {
        let child = if chain.seqend == handle {
            Some(InsertChild::Seqend)
        } else {
            chain.attribs.iter().position(|h| *h == handle).map(InsertChild::Attrib)
        };
        if let Some(child) = child {
            if let Some(EntityType::Insert(ins)) = doc.get_entity(chain.insert) {
                return Some((ins, child));
            }
        }
    }
    None
}

/// entget of an ATTRIB / SEQEND that lives inside an INSERT (not a document entity itself).
fn insert_child_to_dxf(
    doc: &CadDocument,
    handle: u64,
    app_list: Option<&[String]>,
    host_opt: Option<&dyn HostApi>,
) -> Option<Vec<(i16, DxfValue)>> {
    let (ins, child) = find_insert_child(doc, handle)?;
    let owner = ins.common.handle.value();
    let mut list = vec![
        (5, DxfValue::Handle(handle)),
        (8, DxfValue::Str(ins.common.layer.clone())),
    ];
    match child {
        InsertChild::Attrib(i) => {
            let a = &ins.attributes[i];
            list[1] = (8, DxfValue::Str(a.common.layer.clone()));
            push_common_dxf_groups(&mut list, &a.common);
            fill_attrib_dxf(&mut list, a, Some(owner));
            append_xdata_dxf(&mut list, &a.common, Handle::new(handle), app_list, host_opt);
        }
        InsertChild::Seqend => {
            list.insert(0, (0, DxfValue::Str("SEQEND".into())));
            list.push((330, DxfValue::Handle(owner)));
        }
    }
    Some(list)
}

/// The INSERT that owns an ATTRIB / SEQEND handle, the attribute index, and whether it is the SEQEND.
fn insert_child_owner(handle: u64) -> Option<(Handle, Option<usize>, bool)> {
    let pick = |doc: &CadDocument| {
        find_insert_child(doc, handle).map(|(ins, c)| match c {
            InsertChild::Attrib(i) => (ins.common.handle, Some(i), false),
            InsertChild::Seqend => (ins.common.handle, None, true),
        })
    };
    if let Some(bridge) = active_interactive() {
        if let Ok(guard) = bridge.doc_snapshot.lock() {
            if let Some(doc) = guard.as_ref() {
                return pick(doc);
            }
        }
        return None;
    }
    with_host(|h| pick(h.document())).ok().flatten()
}

/// Convert an `EntityType` back to DXF records
/// Read the drawing: the snapshot while a command waits for picks, else the host's.
fn with_document<R: Send>(f: impl FnOnce(&CadDocument) -> R + Send) -> Result<R, String> {
    if let Some(active) = active_interactive() {
        if let Ok(guard) = active.doc_snapshot.lock() {
            if let Some(doc) = guard.as_ref() {
                return Ok(f(doc));
            }
        }
    }
    with_host(|host| f(host.document())).map_err(|e| e.to_string())
}

/// The list entget gives: `entity_to_dxf` with the entity name, owner, layout and subclass groups.
/// The xdata an ssget filter asks about (`-3` names, wildcards allowed), added to
/// an entity list so the filter can test it.
fn add_filter_xdata(elist: &mut Vec<(i16, DxfValue)>, host: &dyn HostApi, ent: &EntityType, apps: &[String]) {
    append_xdata_dxf(elist, ent.common(), ent.common().handle, Some(apps), Some(host));
}

fn add_filter_xdata_from_entity(elist: &mut Vec<(i16, DxfValue)>, ent: &EntityType, apps: &[String]) {
    append_xdata_dxf(elist, ent.common(), ent.common().handle, Some(apps), None);
}

/// How many entity lists `entity_list` built on this thread (tests only).
#[cfg(test)]
thread_local! {
    static ENTITY_LISTS_BUILT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Tests only: turns the early filter off on this thread, to compare with the exact path.
#[cfg(test)]
thread_local! {
    static EARLY_FILTER_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The DXF name `entity_to_dxf` gives the entity as its one group 0, for the types whose list
/// also has exactly one layer group (8) and no paper-space or layout group of its own; `None` for
/// the rest (attributes and block ends, whose lists carry other groups of those codes).
fn quick_type_name(ent: &EntityType) -> Option<&'static str> {
    Some(match ent {
        EntityType::Line(_) => "LINE",
        EntityType::Circle(_) => "CIRCLE",
        EntityType::Point(_) => "POINT",
        EntityType::Arc(_) => "ARC",
        EntityType::LwPolyline(_) => "LWPOLYLINE",
        EntityType::Text(_) => "TEXT",
        EntityType::MText(_) => "MTEXT",
        EntityType::Solid(_) => "SOLID",
        EntityType::Insert(_) => "INSERT",
        EntityType::Spline(_) => "SPLINE",
        EntityType::Ellipse(_) => "ELLIPSE",
        EntityType::Hatch(_) => "HATCH",
        EntityType::Ray(_) => "RAY",
        EntityType::XLine(_) => "XLINE",
        EntityType::Face3D(_) => "3DFACE",
        EntityType::Leader(_) => "LEADER",
        EntityType::Polyline2D(_) | EntityType::Polyline3D(_) => "POLYLINE",
        EntityType::Wipeout(_) => "WIPEOUT",
        EntityType::MultiLeader(_) => "MULTILEADER",
        EntityType::Viewport(_) => "VIEWPORT",
        _ => return None,
    })
}

/// Whether the filter surely rejects `ent`, decided from the groups that need no DXF list: the
/// type (0), the layer (8), paper space (67) and the layout (410). Any other group counts as
/// unknown, so the entity is kept for the exact filter unless the whole filter is False
/// whatever those other groups hold. It never rejects what `eval_dxf_filter` would accept.
fn filter_rejects_early(
    ent: &EntityType,
    layouts: &entity_header::Layouts,
    filter: &[(i16, DxfValue)],
) -> bool {
    #[cfg(test)]
    if EARLY_FILTER_OFF.with(|c| c.get()) {
        return false;
    }
    let Some(name) = quick_type_name(ent) else {
        return false;
    };
    let mut known = vec![
        (0, DxfValue::Str(name.to_string())),
        (8, DxfValue::Str(ent.common().layer.clone())),
    ];
    known.extend(entity_header::space_groups(ent, layouts));
    lisp_cad::eval_dxf_filter_known(&known, &[0, 8, 67, 410], filter) == Some(false)
}

fn entity_list(ent: &EntityType, layouts: &entity_header::Layouts) -> Vec<(i16, DxfValue)> {
    #[cfg(test)]
    ENTITY_LISTS_BUILT.with(|c| c.set(c.get() + 1));
    let mut list = entity_to_dxf(ent);
    entity_header::add(&mut list, ent, layouts);
    list
}

fn entity_to_dxf(ent: &EntityType) -> Vec<(i16, DxfValue)> {
    let mut list = Vec::new();
    list.push((5, DxfValue::Handle(ent.common().handle.value())));
    list.push((8, DxfValue::Str(ent.common().layer.clone())));
    // As in the reference, header groups at their default value are left out.
    push_common_dxf_groups(&mut list, ent.common());

    match ent {
        EntityType::Line(l) => {
            list.insert(0, (0, DxfValue::Str("LINE".into())));
            list.push((10, DxfValue::Point([l.start.x, l.start.y, l.start.z])));
            list.push((11, DxfValue::Point([l.end.x, l.end.y, l.end.z])));
            if l.thickness.abs() > 1e-12 {
                list.push((39, DxfValue::Real(l.thickness)));
            }
            list.push((210, DxfValue::Point([l.normal.x, l.normal.y, l.normal.z])));
        }
        EntityType::Circle(c) => {
            list.insert(0, (0, DxfValue::Str("CIRCLE".into())));
            list.push((10, DxfValue::Point([c.center.x, c.center.y, c.center.z])));
            list.push((40, DxfValue::Real(c.radius)));
            if c.thickness.abs() > 1e-12 {
                list.push((39, DxfValue::Real(c.thickness)));
            }
            list.push((210, DxfValue::Point([c.normal.x, c.normal.y, c.normal.z])));
        }
        EntityType::Point(p) => {
            let tau = std::f64::consts::TAU;
            list.insert(0, (0, DxfValue::Str("POINT".into())));
            list.push((10, DxfValue::Point([p.location.x, p.location.y, p.location.z])));
            if p.thickness.abs() > 1e-12 {
                list.push((39, DxfValue::Real(p.thickness)));
            }
            list.push((210, DxfValue::Point([p.normal.x, p.normal.y, p.normal.z])));
            list.push((50, DxfValue::Real(p.x_axis_angle.rem_euclid(tau))));
        }
        EntityType::Arc(a) => {
            let tau = std::f64::consts::TAU;
            list.insert(0, (0, DxfValue::Str("ARC".into())));
            list.push((10, DxfValue::Point([a.center.x, a.center.y, a.center.z])));
            list.push((40, DxfValue::Real(a.radius)));
            if a.thickness.abs() > 1e-12 {
                list.push((39, DxfValue::Real(a.thickness)));
            }
            list.push((210, DxfValue::Point([a.normal.x, a.normal.y, a.normal.z])));
            list.push((50, DxfValue::Real(a.start_angle.rem_euclid(tau))));
            list.push((51, DxfValue::Real(a.end_angle.rem_euclid(tau))));
        }
        EntityType::LwPolyline(p) => {
            list.insert(0, (0, DxfValue::Str("LWPOLYLINE".into())));
            list.push((90, DxfValue::Int(p.vertices.len() as i64)));
            list.push((70, DxfValue::Int(if p.is_closed { 1 } else { 0 })));
            if let Some(w) = polyline_width::constant(p) {
                list.push((43, DxfValue::Real(w)));
            }
            list.push((38, DxfValue::Real(p.elevation)));
            list.push((39, DxfValue::Real(p.thickness)));
            for (v, (start, end)) in p.vertices.iter().zip(polyline_width::widths(p)) {
                list.push((10, DxfValue::Point([v.location.x, v.location.y, 0.0])));
                list.push((40, DxfValue::Real(start)));
                list.push((41, DxfValue::Real(end)));
                list.push((42, DxfValue::Real(v.bulge)));
            }
            list.push((210, DxfValue::Point([p.normal.x, p.normal.y, p.normal.z])));
        }
        EntityType::Text(t) => {
            let tau = std::f64::consts::TAU;
            list.insert(0, (0, DxfValue::Str("TEXT".into())));
            list.push((1, DxfValue::Str(t.value.clone())));
            list.push((10, DxfValue::Point([t.insertion_point.x, t.insertion_point.y, t.insertion_point.z])));
            list.push((40, DxfValue::Real(t.height)));
            list.push((50, DxfValue::Real(t.rotation.rem_euclid(tau))));
            list.push((41, DxfValue::Real(t.width_factor)));
            list.push((51, DxfValue::Real(t.oblique_angle)));
            list.push((7, DxfValue::Str(t.style.clone())));
            list.push((71, DxfValue::Int(t.generation_flags as i64)));
            list.push((72, DxfValue::Int(t.horizontal_alignment as i64)));
            let at = t.alignment_point.unwrap_or(Vector3::new(0.0, 0.0, 0.0));
            list.push((11, DxfValue::Point([at.x, at.y, at.z])));
            if t.thickness.abs() > 1e-12 {
                list.push((39, DxfValue::Real(t.thickness)));
            }
            list.push((210, DxfValue::Point([t.normal.x, t.normal.y, t.normal.z])));
            list.push((73, DxfValue::Int(t.vertical_alignment as i64)));
        }
        EntityType::MText(mt) => {
            list.insert(0, (0, DxfValue::Str("MTEXT".into())));
            list.push((1, DxfValue::Str(mt.value.clone())));
            list.push((10, DxfValue::Point([mt.insertion_point.x, mt.insertion_point.y, mt.insertion_point.z])));
            list.push((40, DxfValue::Real(mt.height)));
            list.push((41, DxfValue::Real(mt.rectangle_width)));
            list.push((71, DxfValue::Int(mt.attachment_point as i64)));
            list.push((72, DxfValue::Int(mt.drawing_direction as i64)));
            list.push((73, DxfValue::Int(mt.line_spacing_style as i64)));
            list.push((44, DxfValue::Real(mt.line_spacing_factor)));
            list.push((7, DxfValue::Str(mt.style.clone())));
            list.extend(mtext_direction::groups(mt));
            mtext_mask::push_groups(mt, &mut list);
        }
        EntityType::Solid(s) => {
            list.insert(0, (0, DxfValue::Str("SOLID".into())));
            list.push((10, DxfValue::Point([s.first_corner.x, s.first_corner.y, s.first_corner.z])));
            list.push((11, DxfValue::Point([s.second_corner.x, s.second_corner.y, s.second_corner.z])));
            list.push((12, DxfValue::Point([s.third_corner.x, s.third_corner.y, s.third_corner.z])));
            list.push((13, DxfValue::Point([s.fourth_corner.x, s.fourth_corner.y, s.fourth_corner.z])));
            if s.thickness.abs() > 1e-12 {
                list.push((39, DxfValue::Real(s.thickness)));
            }
            list.push((210, DxfValue::Point([s.normal.x, s.normal.y, s.normal.z])));
        }
        EntityType::AttributeDefinition(a) => {
            list.insert(0, (0, DxfValue::Str("ATTDEF".into())));
            list.extend([
                (
                    10,
                    DxfValue::Point([
                        a.insertion_point.x,
                        a.insertion_point.y,
                        a.insertion_point.z,
                    ]),
                ),
                (40, DxfValue::Real(a.height)),
                (
                    1,
                    mtext_attribute::own_value(
                        &a.default_value,
                        &a.single_line_value,
                        &a.embedded_mtext,
                    ),
                ),
                (
                    50,
                    DxfValue::Real(a.rotation.rem_euclid(std::f64::consts::TAU)),
                ),
                (41, DxfValue::Real(a.width_factor)),
                (51, DxfValue::Real(a.oblique_angle)),
                (7, DxfValue::Str(a.text_style.clone())),
                (71, DxfValue::Int(a.text_generation_flags as i64)),
                (72, DxfValue::Int(a.horizontal_alignment.to_value() as i64)),
                (
                    11,
                    DxfValue::Point([
                        a.alignment_point.x,
                        a.alignment_point.y,
                        a.alignment_point.z,
                    ]),
                ),
                (210, DxfValue::Point([a.normal.x, a.normal.y, a.normal.z])),
                (3, DxfValue::Str(a.prompt.clone())),
                (2, DxfValue::Str(a.tag.clone())),
                (70, DxfValue::Int(a.flags.to_bits() as i64)),
                (73, DxfValue::Int(a.field_length as i64)),
                (74, DxfValue::Int(a.vertical_alignment.to_value() as i64)),
                (280, DxfValue::Int(a.lock_position as i64)),
            ]);
            mtext_attribute::push_groups(
                &mut list,
                &a.embedded_mtext,
                ocs_plugin_api::host::codec::entities::MTextFlag::ConstantMultiLine,
                a.horizontal_alignment,
                a.alignment_point,
            );
        }
        EntityType::Insert(ins) => {
            let tau = std::f64::consts::TAU;
            list.insert(0, (0, DxfValue::Str("INSERT".into())));
            if !ins.attributes.is_empty() {
                list.push((66, DxfValue::Int(1)));
            }
            list.push((2, DxfValue::Str(ins.block_name.clone())));
            list.push((10, DxfValue::Point([ins.insert_point.x, ins.insert_point.y, ins.insert_point.z])));
            list.push((41, DxfValue::Real(ins.x_scale())));
            list.push((42, DxfValue::Real(ins.y_scale())));
            list.push((43, DxfValue::Real(ins.z_scale())));
            list.push((50, DxfValue::Real(ins.rotation.rem_euclid(tau))));
            list.push((210, DxfValue::Point([ins.normal.x, ins.normal.y, ins.normal.z])));
        }
        EntityType::Dimension(d) => {
            list.insert(0, (0, DxfValue::Str(dimension_dxf_name(d).into())));
            let base = d.base();
            let dim_text = base
                .user_text
                .as_ref()
                .filter(|s| !s.is_empty())
                .unwrap_or(&base.text)
                .clone();
            list.push((1, DxfValue::Str(dim_text)));
            if !base.block_name.is_empty() {
                list.push((2, DxfValue::Str(base.block_name.clone())));
            }
            list.push((3, DxfValue::Str(base.style_name.clone())));
            list.push((11, DxfValue::Point([base.text_middle_point.x, base.text_middle_point.y, base.text_middle_point.z])));
            let (dim_type_code, def_pt) = match d.as_ref() {
                CadDimension::Linear(dim) => {
                    list.push((13, DxfValue::Point([dim.first_point.x, dim.first_point.y, dim.first_point.z])));
                    list.push((14, DxfValue::Point([dim.second_point.x, dim.second_point.y, dim.second_point.z])));
                    list.push((50, DxfValue::Real(dim.rotation)));
                    list.push((52, DxfValue::Real(dim.ext_line_rotation)));
                    (0, dim.definition_point)
                }
                CadDimension::Aligned(dim) => {
                    list.push((13, DxfValue::Point([dim.first_point.x, dim.first_point.y, dim.first_point.z])));
                    list.push((14, DxfValue::Point([dim.second_point.x, dim.second_point.y, dim.second_point.z])));
                    list.push((52, DxfValue::Real(dim.ext_line_rotation)));
                    (1, dim.definition_point)
                }
                CadDimension::Angular2Ln(dim) => {
                    list.push((13, DxfValue::Point([dim.first_point.x, dim.first_point.y, dim.first_point.z])));
                    list.push((14, DxfValue::Point([dim.second_point.x, dim.second_point.y, dim.second_point.z])));
                    list.push((15, DxfValue::Point([dim.angle_vertex.x, dim.angle_vertex.y, dim.angle_vertex.z])));
                    list.push((16, DxfValue::Point([dim.dimension_arc.x, dim.dimension_arc.y, dim.dimension_arc.z])));
                    (2, dim.definition_point)
                }
                CadDimension::Diameter(dim) => {
                    list.push((15, DxfValue::Point([dim.angle_vertex.x, dim.angle_vertex.y, dim.angle_vertex.z])));
                    list.push((40, DxfValue::Real(dim.leader_length)));
                    (3, dim.definition_point)
                }
                CadDimension::Radius(dim) => {
                    list.push((15, DxfValue::Point([dim.angle_vertex.x, dim.angle_vertex.y, dim.angle_vertex.z])));
                    list.push((40, DxfValue::Real(dim.leader_length)));
                    (4, dim.definition_point)
                }
                CadDimension::Angular3Pt(dim) => {
                    list.push((13, DxfValue::Point([dim.first_point.x, dim.first_point.y, dim.first_point.z])));
                    list.push((14, DxfValue::Point([dim.second_point.x, dim.second_point.y, dim.second_point.z])));
                    list.push((15, DxfValue::Point([dim.angle_vertex.x, dim.angle_vertex.y, dim.angle_vertex.z])));
                    (5, dim.definition_point)
                }
                CadDimension::Ordinate(dim) => {
                    list.push((13, DxfValue::Point([dim.feature_location.x, dim.feature_location.y, dim.feature_location.z])));
                    list.push((14, DxfValue::Point([dim.leader_endpoint.x, dim.leader_endpoint.y, dim.leader_endpoint.z])));
                    let x_flag = if dim.is_ordinate_type_x { 64 } else { 0 };
                    (6 + x_flag, dim.definition_point)
                }
                CadDimension::Arc(dim) => {
                    let moved_text = if base.text_user_positioned { 128 } else { 0 };
                    let resolved_def_pt =
                        if dim.definition_point == Vector3::ZERO && base.definition_point != Vector3::ZERO {
                            base.definition_point
                        } else {
                            dim.definition_point
                        };
                    // Emit common groups (10, 42, 53, 70) BEFORE (15) + arc_part so
                    // `arc_dimension::from_elist` sees common (70) first and arc (40/41/70/71/16/17) after (15).
                    list.push((10, DxfValue::Point([resolved_def_pt.x, resolved_def_pt.y, resolved_def_pt.z])));
                    list.push((42, DxfValue::Real(dimension_dxf_measurement(d))));
                    list.push((53, DxfValue::Real(base.text_rotation)));
                    list.push((70, DxfValue::Int(8 + moved_text)));
                    list.push((13, DxfValue::Point([dim.first_extension_point.x, dim.first_extension_point.y, dim.first_extension_point.z])));
                    list.push((14, DxfValue::Point([dim.second_extension_point.x, dim.second_extension_point.y, dim.second_extension_point.z])));
                    list.push((15, DxfValue::Point([dim.center_point.x, dim.center_point.y, dim.center_point.z])));
                    arc_dimension::push_arc_part(&mut list, dim);
                    (8, dim.definition_point)
                }
                CadDimension::LargeRadial(dim) => {
                    list.push((13, DxfValue::Point([dim.chord_point.x, dim.chord_point.y, dim.chord_point.z])));
                    list.push((14, DxfValue::Point([dim.override_center.x, dim.override_center.y, dim.override_center.z])));
                    list.push((15, DxfValue::Point([dim.jog_point.x, dim.jog_point.y, dim.jog_point.z])));
                    list.push((40, DxfValue::Real(dim.jog_angle)));
                    (9, dim.definition_point)
                }
            };
            if !matches!(d.as_ref(), CadDimension::Arc(_)) {
                let resolved_def_pt = if def_pt == Vector3::ZERO && base.definition_point != Vector3::ZERO {
                    base.definition_point
                } else {
                    def_pt
                };
                list.push((10, DxfValue::Point([resolved_def_pt.x, resolved_def_pt.y, resolved_def_pt.z])));
                list.push((42, DxfValue::Real(dimension_dxf_measurement(d))));
                list.push((53, DxfValue::Real(base.text_rotation)));
                let moved_text = if base.text_user_positioned { 128 } else { 0 };
                list.push((70, DxfValue::Int(dim_type_code + moved_text)));
            }
        }
        EntityType::AttributeEntity(a) => {
            let owner = a.common.owner_handle;
            fill_attrib_dxf(&mut list, a, if owner.value() != 0 { Some(owner.value()) } else { None });
        }
        EntityType::Seqend(sq) => {
            list.insert(0, (0, DxfValue::Str("SEQEND".into())));
            if sq.common.owner_handle.value() != 0 {
                list.push((330, DxfValue::Handle(sq.common.owner_handle.value())));
            }
        }
        EntityType::Table(t) => {
            list.insert(0, (0, DxfValue::Str("ACAD_TABLE".into())));
            list.push((10, DxfValue::Point([t.insertion_point.x, t.insertion_point.y, t.insertion_point.z])));
            list.push((91, DxfValue::Int(t.rows.len() as i64)));
            list.push((92, DxfValue::Int(t.columns.len() as i64)));
        }
        EntityType::Spline(e) => {
            list.insert(0, (0, DxfValue::Str("SPLINE".into())));
            spline::push_groups(e, &mut list);
        }
        EntityType::Ellipse(e) => {
            list.insert(0, (0, DxfValue::Str("ELLIPSE".into())));
            ellipse::push_groups(e, &mut list);
        }
        EntityType::MultiLeader(e) => {
            list.insert(0, (0, DxfValue::Str("MULTILEADER".into())));
            mleader::push_groups(e, &mut list);
        }
        EntityType::Wipeout(e) => {
            list.insert(0, (0, DxfValue::Str("WIPEOUT".into())));
            wipeout::push_groups(e, &mut list);
        }
        EntityType::Hatch(e) => {
            list.insert(0, (0, DxfValue::Str("HATCH".into())));
            hatch::push_groups(e, &mut list);
        }
        EntityType::Ray(e) => {
            list.insert(0, (0, DxfValue::Str("RAY".into())));
            dxf_entities::ray_push_groups(e, &mut list);
        }
        EntityType::XLine(e) => {
            list.insert(0, (0, DxfValue::Str("XLINE".into())));
            dxf_entities::xline_push_groups(e, &mut list);
        }
        EntityType::Face3D(e) => {
            list.insert(0, (0, DxfValue::Str("3DFACE".into())));
            dxf_entities::face3d_push_groups(e, &mut list);
        }
        EntityType::Leader(e) => {
            list.insert(0, (0, DxfValue::Str("LEADER".into())));
            dxf_entities::leader_push_groups(e, &mut list);
        }
        EntityType::Tolerance(e) => {
            list.insert(0, (0, DxfValue::Str("TOLERANCE".into())));
            dxf_entities::tolerance_push_groups(e, &mut list);
        }
        EntityType::Polyline2D(e) => {
            list.insert(0, (0, DxfValue::Str("POLYLINE".into())));
            dxf_entities::poly2d_push_groups(e, &mut list);
        }
        EntityType::Polyline3D(e) => {
            list.insert(0, (0, DxfValue::Str("POLYLINE".into())));
            dxf_entities::poly3d_push_groups(e, &mut list);
        }
        EntityType::Viewport(e) => {
            list.insert(0, (0, DxfValue::Str("VIEWPORT".into())));
            dxf_entities::viewport_push_groups(e, &mut list);
        }
        EntityType::BlockEnd(_) => {
            list.insert(0, (0, DxfValue::Str("ENDBLK".into())));
        }
        EntityType::Extended(e) => {
            list.insert(0, (0, DxfValue::Str(e.class_name().into())));
        }
        _ => {
            list.insert(0, (0, DxfValue::Str("UNKNOWN".into())));
        }
    }
    list
}

/// Check if a command is registered in the OpenCAD LISP environment for a specific drawing tab
pub fn has_lisp_command_for_tab(tab_id: u64, name: &str) -> bool {
    let upper = name.to_uppercase();
    get_registered_commands()
        .lock()
        .unwrap()
        .get(&tab_id)
        .is_some_and(|cmds| cmds.contains_key(&upper))
}

/// Check if a command is registered in the active drawing tab's OpenCAD LISP environment
pub fn has_lisp_command(name: &str) -> bool {
    has_lisp_command_for_tab(crate::context::get_active_tab_id(), name)
}

static INITIALIZED_TABS: OnceLock<Mutex<std::collections::HashSet<u64>>> = OnceLock::new();

fn get_initialized_tabs() -> &'static Mutex<std::collections::HashSet<u64>> {
    INITIALIZED_TABS.get_or_init(|| Mutex::new(std::collections::HashSet::new()))
}

/// Ensure that a drawing tab has had `scripts/` and Startup Scripts (`opencad_lisp_startup.json`)
/// auto-loaded into its isolated environment at least once.
pub fn ensure_tab_initialized(host: &mut dyn HostApi) {
    let tab_id = host.tab_id();
    crate::context::set_thread_tab_id(Some(tab_id));
    if tab_id == 0 {
        return;
    }
    crate::context::set_active_tab_id(tab_id);
    let already_init = get_initialized_tabs().lock().unwrap_or_else(|e| e.into_inner()).contains(&tab_id);
    if !already_init {
        let _ = auto_load_lisp_scripts(host);
    }
    crate::customization::sync(host);
}

/// Ensure that a drawing tab has had startup scripts auto-loaded headlessly at
/// most once, without discarding any user definitions already loaded on `tab_id`.
pub fn ensure_tab_initialized_headless(tab_id: u64) -> usize {
    if tab_id == 0 {
        return 0;
    }
    let newly_inserted = get_initialized_tabs().lock().unwrap_or_else(|e| e.into_inner()).insert(tab_id);
    if newly_inserted {
        crate::context::set_thread_tab_id(Some(tab_id));
        let loaded = auto_load_lisp_scripts_headless();
        crate::customization::sync_headless();
        crate::context::set_thread_tab_id(None);
        loaded
    } else {
        0
    }
}

/// Clean up and drop the isolated OpenCAD LISP environment and commands for a closed drawing tab
pub fn clean_tab_state(tab_id: u64) {
    get_initialized_tabs().lock().unwrap_or_else(|e| e.into_inner()).remove(&tab_id);
    get_registered_commands().lock().unwrap_or_else(|e| e.into_inner()).remove(&tab_id);
    let _ = take_deferred_edits(|e| e.tab_id == tab_id);
    crate::customization::forget(tab_id);
    crate::interactive::clear_selection_for_tab(tab_id);
    // Defer bridge + ActiveX scope removal to the worker's `CloseTab` task so any
    // previously queued tasks on `tab_id` run and drop before `drop_scope` executes.
    if get_task_tx().send(LispTask::CloseTab { tab_id }).is_err() {
        remove_tab_bridge(tab_id);
    }
}

/// Evaluate an OpenCAD LISP expression directly in the pure Rust environment
pub fn eval_lisp_expr(expr: &str, host: &mut dyn HostApi) -> bool {
    let tab_id = host.tab_id();
    crate::context::set_thread_tab_id(Some(tab_id));
    if tab_id != 0 {
        crate::context::set_active_tab_id(tab_id);
    }
    DEBUG_PAUSED_DURING_TASK.store(false, std::sync::atomic::Ordering::SeqCst);
    if let Some(sender) = host.plugin_request_sender().map(Arc::from) {
        crate::context::set_global_sender(Some(sender));
    }

    let (tx, rx) = std::sync::mpsc::channel();
    let (worker_tx, worker_rx) = std::sync::mpsc::channel();
    let task = LispTask::WithTab {
        tab_id,
        task: Box::new(LispTask::Eval {
            code: expr.to_string(),
            resp: tx,
            worker_tx,
        }),
    };
    let _ = get_task_tx().send(task);
    drive_eval(worker_rx, rx, host)
}

/// The channels a dispatch drives a routine through: `Command` for a `c:`
/// command, `Eval` for an expression with its result.
enum RoutineDriver {
    Command(std::sync::mpsc::Receiver<WorkerMsg>),
    Eval(
        std::sync::mpsc::Receiver<WorkerMsg>,
        std::sync::mpsc::Receiver<Result<Option<String>, String>>,
    ),
}

/// The driver of the routine that went on to an input of its own: kept so the
/// routine can come back to a dispatch when it runs a command (#5215).
static INPUT_DRIVER: Mutex<Option<RoutineDriver>> = Mutex::new(None);

/// Routines waiting for `LSPRESUME <ticket>`: the driver to go on with, and
/// what wakes the routine.
static WAITING_ROUTINES: Mutex<Vec<(u64, RoutineDriver, std::sync::mpsc::Sender<()>)>> =
    Mutex::new(Vec::new());

/// Internal command a routine waiting on the host is driven on with.
pub const RESUME_COMMAND: &str = "LSPRESUME";

/// Drive a routine through `driver` until it ends, starts an input, or waits.
fn drive_routine(driver: RoutineDriver, host: &mut dyn HostApi) -> bool {
    match driver {
        RoutineDriver::Command(worker_rx) => drive_command(worker_rx, host),
        RoutineDriver::Eval(worker_rx, rx) => drive_eval(worker_rx, rx, host),
    }
}

/// A routine waits for `ticket`: keep `driver` for it.
fn park_driver(ticket: u64, driver: RoutineDriver) {
    let mut waiting = WAITING_ROUTINES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(slot) = waiting.iter_mut().find(|(t, _, _)| *t == ticket) {
        slot.1 = driver;
    }
}

/// `LSPRESUME <ticket>`: wake the routine and drive it on with `host`.
pub fn resume_routine(ticket: u64, host: &mut dyn HostApi) -> bool {
    let entry = {
        let mut waiting = WAITING_ROUTINES.lock().unwrap_or_else(|e| e.into_inner());
        waiting
            .iter()
            .position(|(t, _, _)| *t == ticket)
            .map(|i| waiting.remove(i))
    };
    let Some((_, driver, wake)) = entry else {
        return true;
    };
    if let Some(sender) = host.plugin_request_sender().map(Arc::from) {
        crate::context::set_global_sender(Some(sender));
    }
    let _ = wake.send(());
    drive_routine(driver, host)
}

/// On the worker: wait until `LSPRESUME <ticket>` wakes the routine. The
/// dispatch loop files the driver it goes on with when it reads
/// `WorkerMsg::Suspended`.
fn wait_for_resume(ticket: u64) {
    let (wake, woken) = std::sync::mpsc::channel();
    // A placeholder until the dispatch loop files its own channels.
    let driver = RoutineDriver::Command(std::sync::mpsc::channel().1);
    WAITING_ROUTINES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((ticket, driver, wake));
    if let Some(tx) = crate::context::get_worker_tx() {
        let _ = tx.send(WorkerMsg::Suspended(ticket));
    }
    // ponytail: waits as long as the user does; a drawing closed meanwhile leaves the worker here.
    let _ = woken.recv();
}

fn drive_eval(
    worker_rx: std::sync::mpsc::Receiver<WorkerMsg>,
    rx: std::sync::mpsc::Receiver<Result<Option<String>, String>>,
    host: &mut dyn HostApi,
) -> bool {
    let mut keepalive = KeepaliveThrottle::new();
    loop {
        // Block on the worker channel (wakes at once on a host call) instead of polling with sleeps:
        // each host call used to wait for the next 1 ms poll, which made every entget/entmod cost ~1.5 ms.
        keepalive.tick();
        match worker_rx.recv_timeout(Duration::from_millis(1)) {
            Ok(WorkerMsg::HostCall(mut task)) => {
                let _hc = crate::context::HostCallGuard::enter();
                task(host);
            }
            Ok(WorkerMsg::InteractiveStarted(cmd)) => {
                host.start_interactive(cmd);
                *INPUT_DRIVER.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some(RoutineDriver::Eval(worker_rx, rx));
                return true;
            }
            Ok(WorkerMsg::Suspended(ticket)) => {
                park_driver(ticket, RoutineDriver::Eval(worker_rx, rx));
                return true;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                std::thread::sleep(Duration::from_millis(1));
            }
            _ => {}
        }
        match rx.try_recv() {
            Ok(Ok(Some(val))) => {
                host.push_output(&val);
                return true;
            }
            Ok(Ok(None)) => return true,
            Ok(Err(err)) => {
                push_cad_error_and_notify_ide(host, "OpenCAD LISP Error", &err);
                return false;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => return false,
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }
}

/// Evaluate OpenCAD LISP code returning the formatted result or error string.
/// Used by OCIDE (`RunScript`, `DebugScript`, `ReplEval`) and `py_runtime::execute_lisp_named`.
pub fn eval_lisp_str_headless(code: &str) -> Result<Option<String>, String> {
    eval_lisp_str_headless_tracked(code, false).0
}

/// Evaluate OpenCAD LISP code without attaching source spans to the top-level parsed expressions.
/// Used for synthetic command invocations like `(c:mycmd)` during debugging so they do not
/// trigger `(1, 1)` breakpoints while still stepping into the function's spanned body.
pub fn eval_lisp_str_unspanned_headless(code: &str) -> Result<Option<String>, String> {
    eval_lisp_str_headless_tracked(code, true).0
}

/// Evaluate OpenCAD LISP code and also report whether the worker itself emitted `DebugEvent::Finished`.
pub fn eval_lisp_str_headless_tracked(code: &str, unspanned: bool) -> (Result<Option<String>, String>, bool) {
    let tab_id = crate::context::get_active_tab_id();
    let (tx, rx) = std::sync::mpsc::channel();
    let (worker_tx, worker_rx) = std::sync::mpsc::channel();
    let finished_emitted = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let task = LispTask::WithTab {
        tab_id,
        task: Box::new(LispTask::EvalTracked {
            code: code.to_string(),
            unspanned,
            resp: tx,
            worker_tx,
            finished_emitted: Arc::clone(&finished_emitted),
        }),
    };
    send_task(task);

    let mut fallback_host = crate::context::DebugHost::new(crate::context::get_global_sender());

    let mut keepalive = KeepaliveThrottle::new();
    loop {
        // Block on the worker channel (wakes at once on a host call) instead of polling with sleeps:
        // each host call used to wait for the next 1 ms poll, which made every entget/entmod cost ~1.5 ms.
        keepalive.tick();
        match worker_rx.recv_timeout(Duration::from_millis(1)) {
            Ok(WorkerMsg::HostCall(mut task)) => {
                let _hc = crate::context::HostCallGuard::enter();
                if with_host(|h| task(h)).is_err() {
                    task(&mut fallback_host);
                }
            }
            Ok(WorkerMsg::InteractiveStarted(cmd)) => {
                if with_host(|h| h.start_interactive(cmd)).is_err() {
                    // Cannot start interactive if no host available
                }
                return (
                    Ok(None),
                    finished_emitted.load(std::sync::atomic::Ordering::SeqCst),
                );
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                std::thread::sleep(Duration::from_millis(1));
            }
            _ => {}
        }
        match rx.try_recv() {
            Ok(res) => {
                return (
                    res,
                    finished_emitted.load(std::sync::atomic::Ordering::SeqCst),
                );
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                return (
                    Err("OpenCAD LISP worker disconnected".to_string()),
                    finished_emitted.load(std::sync::atomic::Ordering::SeqCst),
                );
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }
}

/// Folders `findfile` and `load_dialog` look in after the drawing's folder:
/// the Support folder routines write their own files to, then the scripts folder.
fn search_folders() -> [PathBuf; 2] {
    [crate::paths::ocs_config_dir().join("Support"), scripts_dir()]
}

/// Returns the directory for user scripts, checking OCS_SCRIPTS_DIR, settings.json, or default.
pub fn scripts_dir() -> PathBuf {
    if let Ok(p) = std::env::var("OCS_SCRIPTS_DIR") {
        let trimmed = p.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let ocs_dir = crate::paths::ocs_config_dir();
    let settings_file = ocs_dir.join("settings.json");
    if let Ok(content) = std::fs::read_to_string(&settings_file) {
        if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
            if let Some(dir) = json
                .get("settings")
                .and_then(|s| s.get("python_ide_scripts_dir"))
                .and_then(|d| d.as_str())
            {
                let trimmed = dir.trim();
                if !trimmed.is_empty() {
                    return PathBuf::from(trimmed);
                }
            }
        }
    }
    ocs_dir.join("scripts")
}

/// Ensure the user scripts directory exists on disk.
pub fn ensure_scripts_dir() -> std::io::Result<PathBuf> {
    let dir = scripts_dir();
    if !dir.exists() {
        std::fs::create_dir_all(&dir)?;
    }
    Ok(dir)
}

/// List all available OpenCAD LISP scripts in the scripts directory.
pub fn list_lisp_scripts() -> Vec<String> {
    let Ok(dir) = ensure_scripts_dir() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut scripts = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                if ext.eq_ignore_ascii_case("lsp") || ext.eq_ignore_ascii_case("lisp") {
                    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                        scripts.push(stem.to_string());
                    }
                }
            }
        }
    }
    scripts.sort();
    scripts
}

/// Return sorted list of registered OpenCAD LISP `c:NAME` commands for a specific drawing tab.
pub fn get_registered_lisp_commands_for_tab(tab_id: u64) -> Vec<String> {
    let mut list: Vec<String> = get_registered_commands()
        .lock()
        .unwrap()
        .get(&tab_id)
        .map(|cmds| cmds.keys().cloned().collect())
        .unwrap_or_default();
    list.sort();
    list
}

/// Return sorted list of registered OpenCAD LISP `c:NAME` commands in the active drawing tab.
pub fn get_registered_lisp_commands() -> Vec<String> {
    get_registered_lisp_commands_for_tab(crate::context::get_active_tab_id())
}

static LOADED_LISP_SCRIPTS: std::sync::LazyLock<Mutex<HashMap<String, String>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

static PENDING_IDE_SCRIPTS: std::sync::LazyLock<Mutex<Vec<(u64, String)>>> =
    std::sync::LazyLock::new(|| Mutex::new(Vec::new()));

fn cache_script_keys(map: &mut HashMap<String, String>, title: &str, code: &str) {
    map.insert(title.to_string(), code.to_string());
    let norm_title = title.replace('\\', "/");
    map.insert(norm_title.clone(), code.to_string());
    map.insert(norm_title.to_lowercase(), code.to_string());

    let path = Path::new(title);
    if let Some(file_name) = path.file_name().and_then(|f| f.to_str()) {
        map.insert(file_name.to_string(), code.to_string());
        map.insert(file_name.to_lowercase(), code.to_string());
        map.insert(file_name.to_uppercase(), code.to_string());
    }
    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
        map.insert(stem.to_string(), code.to_string());
        map.insert(stem.to_lowercase(), code.to_string());
        map.insert(stem.to_uppercase(), code.to_string());

        for prefix in &["c-", "c_", "C-", "C_"] {
            if let Some(stripped) = stem.strip_prefix(prefix) {
                map.insert(stripped.to_string(), code.to_string());
                map.insert(stripped.to_lowercase(), code.to_string());
                map.insert(stripped.to_uppercase(), code.to_string());
            }
        }
    }

    let lower = code.to_ascii_lowercase();
    let mut search_from = 0;
    while let Some(pos) = lower[search_from..].find("defun") {
        let abs = search_from + pos + 5;
        let rest = &lower[abs..];
        let trimmed = rest.trim_start();
        if let Some(after_c) = trimmed.strip_prefix("c:") {
            let cmd_name: String = after_c
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != '(' && *c != ')' && *c != ';')
                .collect();
            if !cmd_name.is_empty() {
                map.insert(cmd_name.clone(), code.to_string());
                map.insert(cmd_name.to_uppercase(), code.to_string());
            }
        }
        search_from = abs;
    }
}

/// Store script code loaded or executed from OCIDE into in-memory cache.
pub fn store_loaded_script(title: &str, code: &str) {
    {
        let mut map = LOADED_LISP_SCRIPTS.lock().unwrap_or_else(|e| e.into_inner());
        cache_script_keys(&mut map, title, code);
    }
    let current_tab = crate::context::get_active_tab_id();
    PENDING_IDE_SCRIPTS
        .lock()
        .unwrap()
        .push((current_tab, code.to_string()));
}

/// Replay any scripts loaded from OCIDE if the active drawing tab in OCS differs
/// from the tab ID that was active when OCIDE ran `eval_lisp_str_headless`.
pub fn sync_pending_ide_scripts_for_tab(host: &mut dyn HostApi) {
    let tab_id = host.tab_id();
    crate::context::set_thread_tab_id(Some(tab_id));
    if tab_id != 0 {
        crate::context::set_active_tab_id(tab_id);
    }
    let pending: Vec<(u64, String)> = {
        let mut queue = PENDING_IDE_SCRIPTS.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *queue)
    };
    for (loaded_tab, code) in pending {
        if loaded_tab != tab_id {
            let _ = eval_lisp_expr(&code, host);
        }
    }
}

/// Retrieve in-memory script code if previously loaded from OCIDE.
pub fn get_loaded_script(name: &str) -> Option<String> {
    let map = LOADED_LISP_SCRIPTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = map.get(name) {
        return Some(c.clone());
    }
    let lower = name.to_lowercase();
    if let Some(c) = map.get(&lower) {
        return Some(c.clone());
    }
    let upper = name.to_uppercase();
    if let Some(c) = map.get(&upper) {
        return Some(c.clone());
    }
    let norm = name.replace('\\', "/");
    if let Some(c) = map.get(&norm) {
        return Some(c.clone());
    }
    if let Some(stem) = Path::new(name).file_stem().and_then(|s| s.to_str()) {
        if let Some(c) = map.get(&stem.to_lowercase()) {
            return Some(c.clone());
        }
        for prefix in &["c-", "c_", "C-", "C_"] {
            if let Some(stripped) = stem.strip_prefix(prefix) {
                if let Some(c) = map.get(&stripped.to_lowercase()) {
                    return Some(c.clone());
                }
            }
        }
    }
    None
}

/// One `initget` keyword: its name and how many leading characters must be typed.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct InitGetKeyword {
    pub name: String,
    pub min_len: usize,
}

/// Parse an `initget` keyword string ("Yes No", "LTYPE,LT", "Oui Non _Yes No").
/// Leading uppercase letters give the shortest accepted abbreviation; with no lowercase
/// letters or no uppercase letters the whole word is required. In the comma form the part
/// after the comma is the abbreviation. Everything from the first `_`-prefixed entry on is
/// the list of global names and is not offered here.
pub(crate) fn parse_initget_keywords(spec: &str) -> Vec<InitGetKeyword> {
    spec.split_whitespace()
        .take_while(|t| !t.starts_with('_'))
        .filter_map(|t| {
            if let Some((name, abbr)) = t.split_once(',') {
                if name.is_empty() {
                    return None;
                }
                let full = name.chars().count();
                let min_len = if abbr.is_empty() { full } else { abbr.chars().count().min(full) };
                return Some(InitGetKeyword { name: name.to_string(), min_len });
            }
            let upper = t.chars().take_while(|c| c.is_uppercase()).count();
            let min_len = if upper == 0 || upper == t.chars().count() { t.chars().count() } else { upper };
            Some(InitGetKeyword { name: t.to_string(), min_len })
        })
        .collect()
}

/// How a point step reads a bare number: as a distance along the cursor
/// (`None`), unless `initget` lets it be the answer, through a keyword that is
/// a number ("2") or through any text (bit 128).
pub(crate) fn point_step_number(
    bits: i32,
    kws: &[InitGetKeyword],
) -> Option<ocs_plugin_api::host::NumberKind> {
    let numeric = |k: &InitGetKeyword| {
        let digits = k.name.chars().take_while(|c| c.is_ascii_digit()).count();
        digits > 0 && digits >= k.min_len
    };
    (bits & 128 != 0 || kws.iter().any(numeric)).then_some(ocs_plugin_api::host::NumberKind::Real)
}

/// Match typed text to a keyword: case-insensitive, accepts an abbreviation of at least `min_len`.
pub(crate) fn match_initget_keyword(kws: &[InitGetKeyword], input: &str) -> Option<String> {
    let typed = input.trim().to_lowercase();
    if typed.is_empty() {
        return None;
    }
    let n = typed.chars().count();
    kws.iter()
        .find(|k| n >= k.min_len && k.name.to_lowercase().starts_with(&typed))
        .map(|k| k.name.clone())
}

/// OpenCAD LISP integer input: optional sign and digits only.
pub(crate) fn parse_lisp_int(text: &str) -> Option<i64> {
    let t = text.trim();
    let digits = t.strip_prefix(['+', '-']).unwrap_or(t);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    t.parse().ok()
}

/// OpenCAD LISP real input: decimal number, optional sign/exponent, no inf/nan.
pub(crate) fn parse_lisp_real(text: &str) -> Option<f64> {
    let t = text.trim();
    if t.is_empty() || !t.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Truncate `getstring` input at the first space when `has_spaces` (`cr`) is false.
pub(crate) fn truncate_getstring(text: &str, has_spaces: bool) -> String {
    if has_spaces {
        text.to_string()
    } else {
        text.split(' ').next().unwrap_or("").to_string()
    }
}

fn check_initget_number<T: Copy>(
    bits: i32,
    text: &str,
    parse: impl FnOnce(&str) -> Option<T>,
    is_zero: impl FnOnce(T) -> bool,
    is_neg: impl FnOnce(T) -> bool,
    requires_msg: &'static str,
) -> Result<Option<T>, &'static str> {
    if text.trim().is_empty() {
        if bits & 1 != 0 {
            return Err(requires_msg);
        }
        return Ok(None);
    }
    let Some(v) = parse(text) else {
        return Err(requires_msg);
    };
    let zero = is_zero(v);
    let neg = is_neg(v);
    if (bits & 2 != 0) && (bits & 4 != 0) && (zero || neg) {
        return Err("Value must be positive and nonzero.");
    }
    if (bits & 2 != 0) && zero {
        return Err("Value must be nonzero.");
    }
    if (bits & 4 != 0) && neg {
        return Err("Value must be nonnegative.");
    }
    Ok(Some(v))
}

/// Validate a parsed `f64` against `initget` bits 2 (NoZero) and 4 (NoNegative).
pub(crate) fn validate_initget_f64(bits: i32, v: f64) -> Result<f64, &'static str> {
    let zero = v == 0.0;
    let neg = v < 0.0;
    if (bits & 2 != 0) && (bits & 4 != 0) && (zero || neg) {
        return Err("Value must be positive and nonzero.");
    }
    if (bits & 2 != 0) && zero {
        return Err("Value must be nonzero.");
    }
    if (bits & 4 != 0) && neg {
        return Err("Value must be nonnegative.");
    }
    Ok(v)
}

/// Parse a coordinate tuple like `10,20` or `10,20,5` from typed text.
pub(crate) fn parse_coord_text(text: &str) -> Option<[f64; 3]> {
    let parts: Vec<&str> = text.trim().split(',').collect();
    if parts.len() != 2 && parts.len() != 3 {
        return None;
    }
    let x = parse_lisp_real(parts[0])?;
    let y = parse_lisp_real(parts[1])?;
    let z = if parts.len() == 3 {
        parse_lisp_real(parts[2])?
    } else {
        0.0
    };
    Some([x, y, z])
}

/// Parse a typed angle string into radians according to `AUNITS`
/// (0 = decimal degrees, 1 = DMS, 2 = grads, 3 = radians, 4 = surveyor).
pub(crate) fn parse_angle_input(text: &str, aunits: i64) -> Option<f64> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    // Explicit unit suffixes override AUNITS (e.g. `1.5r`, `100g`, `45d30'15"`)
    if let Some(num) = t.strip_suffix(['r', 'R']) {
        return parse_lisp_real(num);
    }
    if let Some(num) = t.strip_suffix(['g', 'G']) {
        return parse_lisp_real(num).map(|g| g * std::f64::consts::PI / 200.0);
    }
    if t.contains(['d', 'D']) {
        let lower = t.to_ascii_lowercase();
        let (deg_s, rest) = lower.split_once('d')?;
        let deg = parse_lisp_real(deg_s)?;
        let sign = if deg < 0.0 { -1.0 } else { 1.0 };
        let (min, sec) = if let Some((m_s, s_rest)) = rest.split_once('\'') {
            let m = if m_s.is_empty() { 0.0 } else { parse_lisp_real(m_s)? };
            let s_clean = s_rest.trim_end_matches('"');
            let s = if s_clean.is_empty() { 0.0 } else { parse_lisp_real(s_clean)? };
            (m, s)
        } else {
            (0.0, 0.0)
        };
        return Some((deg.abs() + min / 60.0 + sec / 3600.0) * sign * std::f64::consts::PI / 180.0);
    }
    let v = parse_lisp_real(t)?;
    match aunits {
        2 => Some(v * std::f64::consts::PI / 200.0), // grads
        3 => Some(v),                                 // radians
        _ => Some(v.to_radians()),                    // degrees (default)
    }
}

fn mat4_identity() -> [[f64; 4]; 4] {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn mat4_mul(a: [[f64; 4]; 4], b: [[f64; 4]; 4]) -> [[f64; 4]; 4] {
    let mut out = [[0.0; 4]; 4];
    for i in 0..4 {
        for j in 0..4 {
            out[i][j] = a[i][0] * b[0][j]
                + a[i][1] * b[1][j]
                + a[i][2] * b[2][j]
                + a[i][3] * b[3][j];
        }
    }
    out
}

fn mat4_transform_pt(m: [[f64; 4]; 4], p: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2] + m[0][3],
        m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2] + m[1][3],
        m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2] + m[2][3],
    ]
}

/// Invert a 3D affine 4×4 matrix (`[R t; 0 1]`). Returns `None` if singular.
fn mat4_invert_affine(m: [[f64; 4]; 4]) -> Option<[[f64; 4]; 4]> {
    let a = m[0][0]; let b = m[0][1]; let c = m[0][2];
    let d = m[1][0]; let e = m[1][1]; let f = m[1][2];
    let g = m[2][0]; let h = m[2][1]; let i = m[2][2];

    let c00 = e * i - f * h;
    let c01 = -(d * i - f * g);
    let c02 = d * h - e * g;
    let c10 = -(b * i - c * h);
    let c11 = a * i - c * g;
    let c12 = -(a * h - b * g);
    let c20 = b * f - c * e;
    let c21 = -(a * f - c * d);
    let c22 = a * e - b * d;

    let det = a * c00 + b * c01 + c * c02;
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }
    let inv_det = 1.0 / det;
    let r = [
        [c00 * inv_det, c10 * inv_det, c20 * inv_det],
        [c01 * inv_det, c11 * inv_det, c21 * inv_det],
        [c02 * inv_det, c12 * inv_det, c22 * inv_det],
    ];
    let tx = m[0][3];
    let ty = m[1][3];
    let tz = m[2][3];
    Some([
        [r[0][0], r[0][1], r[0][2], -(r[0][0] * tx + r[0][1] * ty + r[0][2] * tz)],
        [r[1][0], r[1][1], r[1][2], -(r[1][0] * tx + r[1][1] * ty + r[1][2] * tz)],
        [r[2][0], r[2][1], r[2][2], -(r[2][0] * tx + r[2][1] * ty + r[2][2] * tz)],
        [0.0, 0.0, 0.0, 1.0],
    ])
}

fn insert_transform_matrix(
    ins: &ocs_plugin_api::host::codec::entities::Insert,
    base_pt: [f64; 3],
) -> [[f64; 4]; 4] {
    let c = ins.rotation.cos();
    let s = ins.rotation.sin();
    let sx = ins.x_scale();
    let sy = ins.y_scale();
    let sz = ins.z_scale();
    let r00 = c * sx;
    let r01 = -s * sy;
    let r10 = s * sx;
    let r11 = c * sy;
    let tx = ins.insert_point.x - (r00 * base_pt[0] + r01 * base_pt[1]);
    let ty = ins.insert_point.y - (r10 * base_pt[0] + r11 * base_pt[1]);
    let tz = ins.insert_point.z - sz * base_pt[2];
    [
        [r00, r01, 0.0, tx],
        [r10, r11, 0.0, ty],
        [0.0, 0.0, sz, tz],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// A point of the UCS with this origin and these axes, in the world.
fn ucs_point_to_world(p: [f64; 3], origin: [f64; 3], x: [f64; 3], y: [f64; 3]) -> [f64; 3] {
    let z = [
        x[1] * y[2] - x[2] * y[1],
        x[2] * y[0] - x[0] * y[2],
        x[0] * y[1] - x[1] * y[0],
    ];
    std::array::from_fn(|i| origin[i] + p[0] * x[i] + p[1] * y[i] + p[2] * z[i])
}

fn hit_test_insert(
    doc: &ocs_plugin_api::host::Document,
    ins_handle: u64,
    ins: &ocs_plugin_api::host::codec::entities::Insert,
    pick_pt: [f64; 3],
    parent_mat: [[f64; 4]; 4],
    outer_containers: &[u64],
    depth: usize,
) -> Option<(f64, lisp_cad::bridge::NentSelResult)> {
    use lisp_cad::bridge::NentSelResult;

    if depth >= 16 {
        return None;
    }

    let mut best: Option<(f64, NentSelResult)> = None;

    // 1. Check ATTRIBs attached directly to this INSERT (at top level, return 2-element result).
    if depth == 0 && !ins.attributes.is_empty() {
        for attr in &ins.attributes {
            let h = attr.common.handle.value();
            if h == 0 {
                continue;
            }
            let d = ((pick_pt[0] - attr.insertion_point.x).powi(2)
                + (pick_pt[1] - attr.insertion_point.y).powi(2))
            .sqrt();
            if d < best.as_ref().map_or(f64::INFINITY, |(bd, _)| *bd) {
                best = Some((
                    d,
                    NentSelResult {
                        handle: h,
                        pick_pt,
                        matrix: None,
                        containers: Vec::new(),
                    },
                ));
            }
        }
    }

    // 2. Inspect block-definition members transformed by this INSERT.
    let Some(block_rec) = doc.block_records.get(&ins.block_name) else {
        return best;
    };
    let bp = block_objects::base_point(doc, block_rec);
    let base_pt = [bp.x, bp.y, bp.z];
    let local_mat = insert_transform_matrix(ins, base_pt);
    let world_mat = mat4_mul(parent_mat, local_mat);
    let Some(inv_mat) = mat4_invert_affine(world_mat) else {
        return best;
    };
    let local_pick = mat4_transform_pt(inv_mat, pick_pt);
    let scale_x = (world_mat[0][0].hypot(world_mat[1][0])).max(1e-9);
    let scale_y = (world_mat[0][1].hypot(world_mat[1][1])).max(1e-9);
    let avg_scale = 0.5 * (scale_x + scale_y);

    // Containers list is innermost-first per standard CAD LISP.
    let mut containers = Vec::with_capacity(outer_containers.len() + 1);
    containers.push(ins_handle);
    containers.extend_from_slice(outer_containers);

    for member_h in block_objects::members(doc, block_rec) {
        let Some(member) = doc.get_entity(Handle::new(member_h)) else {
            continue;
        };
        if let EntityType::Insert(nested_ins) = member {
            if let Some((d, res)) = hit_test_insert(
                doc,
                member_h,
                nested_ins,
                pick_pt,
                world_mat,
                &containers,
                depth + 1,
            ) {
                if d < best.as_ref().map_or(f64::INFINITY, |(bd, _)| *bd) {
                    best = Some((d, res));
                }
            }
        } else {
            let local_d = crate::interactive::distance_to_entity(member, local_pick);
            let world_d = local_d * avg_scale;
            if world_d < best.as_ref().map_or(f64::INFINITY, |(bd, _)| *bd) {
                best = Some((
                    world_d,
                    NentSelResult {
                        handle: member_h,
                        pick_pt,
                        matrix: Some(world_mat),
                        containers: containers.clone(),
                    },
                ));
            }
        }
    }

    best
}

/// Validate `getint` text against `initget` bits (1 = NoNull, 2 = NoZero, 4 = NoNegative).
pub(crate) fn check_initget_int(bits: i32, text: &str) -> Result<Option<i64>, &'static str> {
    check_initget_number(bits, text, parse_lisp_int, |v| v == 0, |v| v < 0, "Requires an integer value.")
}

/// Validate `getreal` text against `initget` bits (1 = NoNull, 2 = NoZero, 4 = NoNegative).
pub(crate) fn check_initget_real(bits: i32, text: &str) -> Result<Option<f64>, &'static str> {
    check_initget_number(bits, text, parse_lisp_real, |v| v == 0.0, |v| v < 0.0, "Requires a numeric value.")
}

/// Validate `getkword` text against `initget` bits and parsed keywords.
pub(crate) fn check_initget_kword(
    bits: i32,
    kws: &[InitGetKeyword],
    listing: &str,
    text: &str,
) -> Result<Option<String>, String> {
    if text.trim().is_empty() {
        if (bits & 1 != 0) && !kws.is_empty() {
            return Err(format!("Invalid option keyword. Options: {listing}"));
        }
        return Ok(None);
    }
    if let Some(k) = match_initget_keyword(kws, text) {
        return Ok(Some(k));
    }
    if listing.is_empty() {
        Err("Invalid option keyword.".into())
    } else {
        Err(format!("Invalid option keyword. Options: {listing}"))
    }
}

/// Ask for one line of text on the CAD command line, at a step of `mode`
/// (text, or a number the host reads). Esc is an error.
fn prompt_command_line_text(
    prompt: &str,
    fallback: &str,
    mode: crate::interactive::InteractionMode,
) -> Result<Option<String>, String> {
    let cleaned = prompt.trim();
    let prompt_text = if cleaned.is_empty() { fallback } else { cleaned };
    let bridge = if let Some(b) = active_interactive() {
        b
    } else {
        crate::context::ensure_interactive_with_mode(prompt_text, mode)?
    };
    let text = bridge.get_text_in(prompt_text, mode);
    bridge.check_cancelled()?;
    Ok(text)
}

/// Runs `S::STARTUP`, the function a routine defines to run once a drawing and
/// the files loaded with it are ready.
const RUN_S_STARTUP: &str = "(progn (if s::startup (s::startup)) (princ))";

fn run_s_startup_headless() {
    if let Err(e) = eval_lisp_str_unspanned_headless(RUN_S_STARTUP) {
        emit_interactive_output(&format!("S::STARTUP: {e}"));
    }
}

/// Automatically load all `.lsp` / `.lisp` files in `scripts/` and `scripts/autoload/` on startup.
pub fn auto_load_lisp_scripts(host: &mut dyn HostApi) -> usize {
    let Ok(dir) = ensure_scripts_dir() else {
        return 0;
    };
    let mut files_to_load = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if filename.starts_with('_') || filename.starts_with('.') {
                    continue;
                }
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                if ext.eq_ignore_ascii_case("lsp") || ext.eq_ignore_ascii_case("lisp") {
                    if let Ok(content) = read_lsp_text(&path) {
                        let lower = content.to_lowercase();
                        if lower.contains("defun c:") || lower.contains("defun") {
                            files_to_load.push(path);
                        }
                    }
                }
            }
        }
    }

    let autoload_dir = dir.join("autoload");
    if autoload_dir.is_dir() {
        if let Ok(entries) = std::fs::read_dir(&autoload_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if !filename.starts_with('_') && !filename.starts_with('.') {
                        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                        if ext.eq_ignore_ascii_case("lsp") || ext.eq_ignore_ascii_case("lisp") {
                            files_to_load.push(path);
                        }
                    }
                }
            }
        }
    }

    let tab_id = host.tab_id();
    crate::context::set_active_tab_id(tab_id);
    if tab_id != 0 {
        get_initialized_tabs().lock().unwrap_or_else(|e| e.into_inner()).insert(tab_id);
    }
    let before_count = get_registered_commands()
        .lock()
        .unwrap()
        .get(&tab_id)
        .map_or(0, |m| m.len());
    for path in files_to_load {
        let _ = load_lisp_file(&path.to_string_lossy(), host);
    }
    let _ = crate::appload::auto_load_startup_scripts(host);
    crate::customization::forget(tab_id);
    crate::customization::sync(host);
    let _ = eval_lisp_expr(RUN_S_STARTUP, host);
    let after_count = get_registered_commands()
        .lock()
        .unwrap()
        .get(&tab_id)
        .map_or(0, |m| m.len());
    after_count.saturating_sub(before_count)
}

/// Automatically load all `.lsp` / `.lisp` files in `scripts/`, `scripts/autoload/`, and Startup Scripts headlessly for the active tab.
pub fn auto_load_lisp_scripts_headless() -> usize {
    let tab_id = crate::context::get_active_tab_id();
    if tab_id != 0 {
        get_initialized_tabs().lock().unwrap_or_else(|e| e.into_inner()).insert(tab_id);
    }
    let Ok(dir) = ensure_scripts_dir() else {
        let loaded = crate::appload::auto_load_startup_scripts_headless();
        run_s_startup_headless();
        return loaded;
    };
    let mut files_to_load = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if filename.starts_with('_') || filename.starts_with('.') {
                    continue;
                }
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                if ext.eq_ignore_ascii_case("lsp") || ext.eq_ignore_ascii_case("lisp") {
                    if let Ok(content) = read_lsp_text(&path) {
                        let lower = content.to_lowercase();
                        if lower.contains("defun c:") || lower.contains("defun") {
                            files_to_load.push(path);
                        }
                    }
                }
            }
        }
    }

    let autoload_dir = dir.join("autoload");
    if autoload_dir.is_dir() {
        if let Ok(entries) = std::fs::read_dir(&autoload_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if !filename.starts_with('_') && !filename.starts_with('.') {
                        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                        if ext.eq_ignore_ascii_case("lsp") || ext.eq_ignore_ascii_case("lisp") {
                            files_to_load.push(path);
                        }
                    }
                }
            }
        }
    }

    let before_count = get_registered_commands()
        .lock()
        .unwrap()
        .get(&tab_id)
        .map_or(0, |m| m.len());
    for path in files_to_load {
        let _ = load_lisp_file_headless(&path);
    }
    let _ = crate::appload::auto_load_startup_scripts_headless();
    crate::customization::forget(tab_id);
    crate::customization::sync_headless();
    run_s_startup_headless();
    let after_count = get_registered_commands()
        .lock()
        .unwrap()
        .get(&tab_id)
        .map_or(0, |m| m.len());
    after_count.saturating_sub(before_count)
}

/// Load an OpenCAD LISP `.lsp` file into the active tab's environment without requiring a direct `HostApi` ref.
pub fn load_lisp_file_headless(path: &Path) -> Result<(), String> {
    load_headless(path, None)
}

/// As `load_lisp_file_headless`, for a file whose text was read already: that text runs.
pub(crate) fn load_lisp_text_headless(path: &Path, code: String) -> Result<(), String> {
    load_headless(path, Some(code))
}

fn load_headless(path: &Path, code: Option<String>) -> Result<(), String> {
    cache_script(path, code.as_deref());
    let tab_id = crate::context::get_active_tab_id();
    let (tx, rx) = std::sync::mpsc::channel();
    let (worker_tx, worker_rx) = std::sync::mpsc::channel();
    let task = LispTask::WithTab {
        tab_id,
        task: Box::new(LispTask::Load {
            path: path.to_path_buf(),
            code,
            resp: tx,
            worker_tx,
        }),
    };
    send_task(task);

    let mut fallback_host = crate::context::DebugHost::new(crate::context::get_global_sender());

    let mut keepalive = KeepaliveThrottle::new();
    loop {
        // Block on the worker channel (wakes at once on a host call) instead of polling with sleeps:
        // each host call used to wait for the next 1 ms poll, which made every entget/entmod cost ~1.5 ms.
        keepalive.tick();
        match worker_rx.recv_timeout(Duration::from_millis(1)) {
            Ok(WorkerMsg::HostCall(mut task)) => {
                let _hc = crate::context::HostCallGuard::enter();
                if with_host(|h| task(h)).is_err() {
                    task(&mut fallback_host);
                }
            }
            Ok(WorkerMsg::InteractiveStarted(cmd)) => {
                // Headless loads cannot run interactive UI prompts; drop the proxy to cancel
                // cleanly so the worker finishes and clears `ACTIVE_INTERACTIVE`.
                drop(cmd);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                std::thread::sleep(Duration::from_millis(1));
            }
            _ => {}
        }
        match rx.try_recv() {
            Ok(res) => return res,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                return Err("OpenCAD LISP worker disconnected".to_string());
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }
}

/// Decode `.lsp` bytes: UTF-8 (stripping an optional UTF-8 BOM) when valid, otherwise the system's ANSI code page (files saved as "ANSI" by Notepad and similar editors).
pub(crate) fn decode_lsp_bytes(bytes: &[u8]) -> String {
    lisp_core::builtins::io::decode_lsp_bytes(bytes)
}

/// Read a `.lsp` file as text, falling back to the system's ANSI code page when it is not valid UTF-8.
pub(crate) fn read_lsp_text(path: &Path) -> std::io::Result<String> {
    std::fs::read(path).map(|b| decode_lsp_bytes(&b))
}

fn find_script_in_dir(dir: &Path, filename: &str, has_lsp_ext: bool) -> Option<PathBuf> {
    let direct = dir.join(filename);
    if direct.is_file() {
        return Some(direct);
    }
    if !has_lsp_ext {
        let with_lsp = dir.join(format!("{filename}.lsp"));
        if with_lsp.is_file() {
            return Some(with_lsp);
        }
        let with_lisp = dir.join(format!("{filename}.lisp"));
        if with_lisp.is_file() {
            return Some(with_lisp);
        }
    }
    None
}

fn resolve_lisp_script_path_with_drawing(filename: &str, drawing_dir: Option<&Path>) -> Option<PathBuf> {
    // A leading `~` is the home folder (Startup Scripts, APPLOAD and `(load "~/x.lsp")`).
    let expanded;
    let filename = if filename.starts_with('~') {
        expanded = crate::paths::expand_home(filename)
            .to_string_lossy()
            .into_owned();
        expanded.as_str()
    } else {
        filename
    };
    let direct = Path::new(filename);
    if direct.is_file() {
        return Some(direct.to_path_buf());
    }
    let has_lsp_ext = filename.to_ascii_lowercase().ends_with(".lsp")
        || filename.to_ascii_lowercase().ends_with(".lisp");
    if !has_lsp_ext {
        let with_lsp = PathBuf::from(format!("{filename}.lsp"));
        if with_lsp.is_file() {
            return Some(with_lsp);
        }
        let with_lisp = PathBuf::from(format!("{filename}.lisp"));
        if with_lisp.is_file() {
            return Some(with_lisp);
        }
    }
    if direct.is_absolute() {
        return None;
    }
    if let Some(dir) = drawing_dir {
        if let Some(found) = find_script_in_dir(dir, filename, has_lsp_ext) {
            return Some(found);
        }
    }
    for dir in search_folders() {
        if let Some(found) = find_script_in_dir(&dir, filename, has_lsp_ext) {
            return Some(found);
        }
    }
    None
}

#[cfg(test)]
pub(crate) fn resolve_lisp_script_path_for_test(filename: &str) -> Option<PathBuf> {
    resolve_lisp_script_path_with_drawing(filename, None)
}

fn resolve_lisp_script_path_for_env(
    filename: &str,
    bridge: &Arc<Mutex<OpenCadRustBridge>>,
) -> Option<PathBuf> {
    let drawing_dir = bridge
        .lock()
        .ok()
        .and_then(|br| br.get_var("DWGPREFIX").ok())
        .and_then(|v| match v {
            DxfValue::Str(dir) if !dir.is_empty() => Some(PathBuf::from(dir)),
            _ => None,
        });
    resolve_lisp_script_path_with_drawing(filename, drawing_dir.as_deref())
}

/// Load an OpenCAD LISP `.lsp` file into the pure Rust environment
pub fn load_lisp_file(path_str: &str, host: &mut dyn HostApi) -> bool {
    let tab_id = host.tab_id();
    crate::context::set_thread_tab_id(Some(tab_id));
    if tab_id != 0 {
        crate::context::set_active_tab_id(tab_id);
    }
    let drawing_dir = host
        .system_variable("DWGPREFIX")
        .and_then(|sv| match sv {
            HostSettingValue::Text(s) if !s.is_empty() => Some(PathBuf::from(s)),
            _ => None,
        });
    let resolved = resolve_lisp_script_path_with_drawing(path_str, drawing_dir.as_deref())
        .unwrap_or_else(|| scripts_dir().join(path_str));

    // If the file is not in `scripts/` on disk, check if it was loaded in memory from OCIDE or APPLOAD
    if !resolved.is_file() {
        if let Some(in_mem_code) = get_loaded_script(path_str) {
            let ok = eval_lisp_expr(&in_mem_code, host);
            if ok {
                let stem = Path::new(path_str)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(path_str);
                let clean_stem = stem
                    .strip_prefix("c-")
                    .or_else(|| stem.strip_prefix("c_"))
                    .or_else(|| stem.strip_prefix("C-"))
                    .or_else(|| stem.strip_prefix("C_"))
                    .unwrap_or(stem);
                let lower_code = in_mem_code.to_ascii_lowercase();
                let call_pat = format!("(c:{}", clean_stem.to_ascii_lowercase());
                if has_lisp_command_for_tab(host.tab_id(), clean_stem)
                    && !lower_code.contains(&call_pat)
                {
                    return execute_lisp_command(clean_stem, &[], host);
                }
                host.push_info(&format!("Loaded OpenCAD LISP script from IDE: {path_str}"));
            }
            return ok;
        }
    }
    load_in_worker(&resolved, None, host)
}

/// Load the file at `path`, whose text was read already: that text runs, whatever the file holds by now.
pub(crate) fn load_lisp_text(path: &Path, code: String, host: &mut dyn HostApi) -> bool {
    let tab_id = host.tab_id();
    crate::context::set_thread_tab_id(Some(tab_id));
    if tab_id != 0 {
        crate::context::set_active_tab_id(tab_id);
    }
    load_in_worker(path, Some(code), host)
}

/// Keep the text of the script at `path` in memory: `code`, or what the file holds.
fn cache_script(path: &Path, code: Option<&str>) {
    let read = if code.is_none() { read_lsp_text(path).ok() } else { None };
    if let Some(content) = code.or(read.as_deref()) {
        let mut map = LOADED_LISP_SCRIPTS.lock().unwrap_or_else(|e| e.into_inner());
        cache_script_keys(&mut map, &path.to_string_lossy(), content);
    }
}

/// Have the worker run the file at `path`, or `code` as its text, in the drawing of `host`.
fn load_in_worker(path: &Path, code: Option<String>, host: &mut dyn HostApi) -> bool {
    let tab_id = host.tab_id();
    if code.is_some() || path.is_file() {
        cache_script(path, code.as_deref());
    }

    let (tx, rx) = std::sync::mpsc::channel();
    let (worker_tx, worker_rx) = std::sync::mpsc::channel();
    let task = LispTask::WithTab {
        tab_id,
        task: Box::new(LispTask::Load {
            path: path.to_path_buf(),
            code,
            resp: tx,
            worker_tx,
        }),
    };
    let _ = get_task_tx().send(task);

    let mut keepalive = KeepaliveThrottle::new();
    loop {
        // Block on the worker channel (wakes at once on a host call) instead of polling with sleeps:
        // each host call used to wait for the next 1 ms poll, which made every entget/entmod cost ~1.5 ms.
        keepalive.tick();
        match worker_rx.recv_timeout(Duration::from_millis(1)) {
            Ok(WorkerMsg::HostCall(mut task)) => {
                let _hc = crate::context::HostCallGuard::enter();
                task(host);
            }
            Ok(WorkerMsg::InteractiveStarted(cmd)) => {
                host.start_interactive(cmd);
                return true;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                std::thread::sleep(Duration::from_millis(1));
            }
            _ => {}
        }
        match rx.try_recv() {
            Ok(Ok(_)) => {
                host.push_info(&format!("Loaded OpenCAD LISP file: {}", path.display()));
                return true;
            }
            Ok(Err(err)) => {
                push_cad_error_and_notify_ide(
                    host,
                    &format!("OpenCAD LISP Load Error in {}", path.display()),
                    &err,
                );
                return false;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => return false,
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }
}

/// Execute a registered OpenCAD LISP command (like TARGET from c:target)
pub fn execute_lisp_command(cmd_name: &str, _args: &[String], host: &mut dyn HostApi) -> bool {
    let tab_id = host.tab_id();
    crate::context::set_thread_tab_id(Some(tab_id));
    if tab_id != 0 {
        crate::context::set_active_tab_id(tab_id);
    }
    let upper = cmd_name.to_uppercase();
    let lisp_call = format!("(c:{})", upper.to_lowercase());

    let (worker_tx, worker_rx) = std::sync::mpsc::channel();
    let (done_tx, done_rx) = std::sync::mpsc::channel();

    if let Some(sender) = host.plugin_request_sender().map(Arc::from) {
        crate::context::set_global_sender(Some(sender));
    }

    let task = LispTask::WithTab {
        tab_id,
        task: Box::new(LispTask::ExecuteCommand {
            lisp_call,
            worker_tx,
            done: done_tx,
        }),
    };
    let _ = get_task_tx().send(task);
    drop(done_rx);
    drive_command(worker_rx, host)
}

fn drive_command(worker_rx: std::sync::mpsc::Receiver<WorkerMsg>, host: &mut dyn HostApi) -> bool {
    while let Ok(msg) = worker_rx.recv() {
        match msg {
            WorkerMsg::HostCall(mut task) => {
                let _hc = crate::context::HostCallGuard::enter();
                task(host);
            }
            WorkerMsg::InteractiveStarted(cmd) => {
                host.start_interactive(cmd);
                *INPUT_DRIVER.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some(RoutineDriver::Command(worker_rx));
                return true;
            }
            WorkerMsg::Suspended(ticket) => {
                park_driver(ticket, RoutineDriver::Command(worker_rx));
                return true;
            }
            WorkerMsg::Finished(res) => {
                if let Err(e) = res {
                    push_cad_error_and_notify_ide(host, "OpenCAD LISP Error", &e);
                }
                return true;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entmake_dimstyle_groups_become_style_fields() {
        let elist = vec![
            (0, DxfValue::Str("DIMSTYLE".into())),
            (2, DxfValue::Str("WD-M".into())),
            (70, DxfValue::Int(0)),
            (3, DxfValue::Str("<> m".into())),
            (40, DxfValue::Real(1.0)),
            (140, DxfValue::Int(1)),
            (141, DxfValue::Real(0.05)),
            (77, DxfValue::Int(1)),
            (173, DxfValue::Int(1)),
            (175, DxfValue::Int(0)),
            (271, DxfValue::Int(2)),
            (340, DxfValue::Handle(0x11)),
            (999, DxfValue::Str("not a style group".into())),
        ];
        let props = dimstyle_properties(&elist, |h| (h == 0x11).then(|| "Mono".to_owned()));
        let json = serde_json::Value::Object(props);
        assert_eq!(json["dimpost"], "<> m");
        assert_eq!(json["dimscale"], 1.0);
        assert_eq!(json["dimtxt"], 1.0, "an integer height is still a real");
        assert_eq!(json["dimcen"], 0.05);
        assert_eq!(json["dimtad"], 1);
        assert_eq!(json["dimsah"], true);
        assert_eq!(json["dimsoxd"], false);
        assert_eq!(json["dimdec"], 2);
        assert_eq!(json["dimtxsty"], "Mono");
        assert_eq!(json.as_object().unwrap().len(), 9, "{json}");
        assert!(json.get("name").is_none() && json.get("handle").is_none());
    }

    #[test]
    fn object_reactors_fire_on_real_changes_only() {
        use lisp_cad::{create_cad_env, MockCadBridge};
        let mock = std::sync::Arc::new(std::sync::Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock.clone());
        let run = |code: &str, env: &mut std::rc::Rc<std::cell::RefCell<Env>>| eval_str(code, env).unwrap().to_string();
        run(
            r#"(progn
                (setq p (entmakex '((0 . "LINE") (8 . "0") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0))))
                (setq q (entmakex '((0 . "LINE") (8 . "0") (10 0.0 1.0 0.0) (11 1.0 1.0 0.0))))
                (defun layer (e l) (entmod (subst (cons 8 l) (assoc 8 (entget e)) (entget e))))
                (setq seen nil)
                ; The callback changes its own owner, as a routine that tags what it saw would.
                (defun note (o r args)
                  (setq seen (cons (vlr-current-reaction-name) seen))
                  (if (= (vlr-current-reaction-name) :vlr-modified) (layer (vlax-vla-object->ename o) "SEEN")))
                (vlr-object-reactor (list (vlax-ename->vla-object p)) nil '((:vlr-modified . note) (:vlr-erased . note))))"#,
            &mut env,
        );
        let handle = |name: &str, env: &mut std::rc::Rc<std::cell::RefCell<Env>>| match eval_str(name, env).unwrap() {
            Value::Ename(h) => h,
            other => panic!("{other}"),
        };
        let (p, q) = (handle("p", &mut env), handle("q", &mut env));
        let fingerprint = |h: u64| mock.lock().ok()?.ent_get(h, None).ok().map(|recs| format!("{recs:?}"));
        let mut prints = HashMap::new();
        let mut fire = |env: &mut std::rc::Rc<std::cell::RefCell<Env>>, modified: &[u64], deleted: &[u64], all: bool| {
            let changes = ObjectChanges { added: &[], modified, deleted, all };
            assert!(fire_object_events(env, &mut prints, &fingerprint, changes).is_empty());
        };
        fire(&mut env, &[p], &[], false);
        assert_eq!(run("(length seen)", &mut env), "1");
        // The change the callback made comes back as a change: it does not fire again.
        fire(&mut env, &[p], &[], false);
        fire(&mut env, &[], &[], true);
        fire(&mut env, &[q], &[], false);
        assert_eq!(run("(length seen)", &mut env), "1");
        run(r#"(layer p "USER")"#, &mut env);
        fire(&mut env, &[p, q], &[], false);
        assert_eq!(run("(list (length seen) (cdr (assoc 8 (entget p))))", &mut env), r#"(2 "SEEN")"#);
        fire(&mut env, &[], &[p], false);
        assert_eq!(run("(car seen)", &mut env), ":VLR-ERASED");
    }

    #[test]
    fn command_events_reach_command_reactors() {
        let bridge = std::sync::Arc::new(std::sync::Mutex::new(OpenCadRustBridge::new()));
        let mut env = lisp_cad::create_cad_env(bridge);
        eval_str(
            r#"(progn
                (setq seen nil)
                (defun note (r args) (setq seen (cons (cons (vlr-current-reaction-name) args) seen)))
                (vlr-command-reactor nil '((:vlr-commandWillStart . note) (:vlr-commandEnded . note)))
                (vlr-miscellaneous-reactor nil '((:vlr-pickfirstModified . note))))"#,
            &mut env,
        )
        .unwrap();
        assert!(lisp_cad::reactors::in_use());
        for (event, args) in crate::reactor_events::command_events(Some("LINE"), Some("MOVE")) {
            assert!(fire_reactor_event(&mut env, event, &[args]).is_empty());
        }
        assert!(fire_reactor_event(&mut env, ":VLR-PICKFIRSTMODIFIED", &[]).is_empty());
        assert_eq!(
            eval_str("(reverse seen)", &mut env).unwrap().to_string(),
            r#"((:VLR-COMMANDENDED "LINE") (:VLR-COMMANDWILLSTART "MOVE") (:VLR-PICKFIRSTMODIFIED))"#
        );
    }
    /// Routines hook themselves in with S::STARTUP (#6470).
    #[test]
    fn s_startup_runs_after_the_files_of_a_drawing() {
        run_s_startup_headless();
        let code = "(progn (setq s_startup_runs 0) (defun-q s::startup nil (setq s_startup_runs (1+ s_startup_runs))) (setq s::startup (append s::startup '((setq s_startup_runs (+ 10 s_startup_runs))))))";
        eval_lisp_str_headless(code).unwrap();
        run_s_startup_headless();
        let runs = eval_lisp_str_headless("s_startup_runs");
        eval_lisp_str_headless("(setq s::startup nil)").unwrap();
        assert_eq!(runs, Ok(Some("11".to_string())));
        run_s_startup_headless();
    }

    #[test]
    fn lisp_reactors_run_around_code() {
        let bridge = std::sync::Arc::new(std::sync::Mutex::new(OpenCadRustBridge::new()));
        let mut env = lisp_cad::create_cad_env(bridge);
        eval_str(
            r#"(progn
                (setq seen nil)
                (defun note (r args) (setq seen (cons (cons (vlr-current-reaction-name) args) seen)))
                (defun boom (r args) (/ 1 0))
                (vlr-lisp-reactor nil '((:vlr-lispWillStart . note) (:vlr-lispEnded . note) (:vlr-lispCancelled . note)))
                (vlr-lisp-reactor nil '((:vlr-lispWillStart . boom))))"#,
            &mut env,
        )
        .unwrap();
        let ok = with_lisp_reactors("(setq x 1)", &mut env, |env| eval_str("(setq x 1)", env));
        assert_eq!(ok.unwrap(), Value::Int(1));
        let failed = with_lisp_reactors("(/ 1 0)", &mut env, |env| eval_str("(/ 1 0)", env));
        assert!(failed.is_err());
        // The failing callback is reported but the code and the other callbacks still run.
        assert_eq!(
            eval_str("(reverse seen)", &mut env).unwrap().to_string(),
            r#"((:VLR-LISPWILLSTART "(setq x 1)") (:VLR-LISPENDED) (:VLR-LISPWILLSTART "(/ 1 0)") (:VLR-LISPCANCELLED))"#
        );
    }

    #[test]
    fn profile_folders_end_in_a_separator() {
        assert_eq!(folder_prefix(std::path::Path::new("C:\\Users\\me\\")), "C:\\Users\\me\\");
        assert!(folder_prefix(std::path::Path::new("/home/me")).ends_with(std::path::MAIN_SEPARATOR));
        let vars = default_sysvars();
        let text = |key: &str| match vars.get(key) {
            Some(DxfValue::Str(s)) => s.clone(),
            other => panic!("{key}: {other:?}"),
        };
        assert_eq!(text("ROAMABLEROOTPREFIX"), folder_prefix(&crate::paths::ocs_config_dir()));
        assert!(text("LOCALROOTPREFIX").ends_with(['\\', '/']));
        assert!(text("MYDOCUMENTSPREFIX").ends_with("Documents"));
    }

    #[test]
    fn test_decode_lsp_bytes_utf8_and_cp1252() {
        assert_eq!(decode_lsp_bytes("(princ \"\u{e9}\")".as_bytes()), "(princ \"\u{e9}\")");
        // UTF-8 BOM stripped cleanly so lexer does not treat BOM as a symbol
        assert_eq!(decode_lsp_bytes("\u{FEFF}(setq x 42)".as_bytes()), "(setq x 42)");
        // ANSI file: 0xE9 alone is invalid UTF-8
        assert_eq!(decode_lsp_bytes(b"(princ \"caf\xE9\")"), "(princ \"caf\u{e9}\")");
        assert_eq!(decode_lsp_bytes(b"\x80 \x96 \x99 \xFC \xA7"), "\u{20AC} \u{2013} \u{2122} \u{fc} \u{a7}");

        // Verify OpenCAD LISP (load ...) handles Windows-1252 files via host-aware LOAD override
        let tmp_path = std::env::temp_dir().join("ocad_test_cp1252_load.lsp");
        std::fs::write(&tmp_path, b"(setq _cp1252_loaded \"caf\xE9 90\xB0\")").unwrap();
        let bridge = std::sync::Arc::new(std::sync::Mutex::new(OpenCadRustBridge::new()));
        let env_rc = lisp_cad::create_cad_env(bridge.clone());
        register_cad_reflection_builtins(&mut env_rc.borrow_mut(), bridge);
        let mut env_mut = env_rc;
        let escaped = tmp_path.to_string_lossy().replace('\\', "/");
        let load_expr = format!("(load \"{}\")", escaped);
        lisp_core::eval_str(&load_expr, &mut env_mut).unwrap();
        assert_eq!(
            lisp_core::eval_str("_cp1252_loaded", &mut env_mut).unwrap(),
            Value::Str("caf\u{e9} 90\u{b0}".into())
        );
        let _ = std::fs::remove_file(&tmp_path);
    }

    #[test]
    fn test_entity_to_dxf_dimension_group0() {
        use ocs_plugin_api::host::codec::entities::{DimensionAligned, DimensionArc, DimensionLargeRadial, DimensionLinear};
        let a = Vector3::new(100.0, 100.0, 0.0);
        let b = Vector3::new(110.0, 100.0, 0.0);
        let group0 = |d: CadDimension| {
            let e = EntityType::Dimension(Box::new(d));
            entity_to_dxf(&e)[0].clone()
        };
        assert_eq!(group0(CadDimension::Aligned(DimensionAligned::new(a, b))), (0, DxfValue::Str("DIMENSION".into())));
        assert_eq!(group0(CadDimension::Linear(DimensionLinear::new(a, b))), (0, DxfValue::Str("DIMENSION".into())));
        assert_eq!(group0(CadDimension::Arc(DimensionArc::default())), (0, DxfValue::Str("ARC_DIMENSION".into())));
        assert_eq!(
            group0(CadDimension::LargeRadial(DimensionLargeRadial::default())),
            (0, DxfValue::Str("LARGE_RADIAL_DIMENSION".into()))
        );

        let mut lin = DimensionLinear::new(a, b);
        lin.definition_point = Vector3::new(110.0, 105.0, 0.0);
        lin.base.text_middle_point = Vector3::new(105.0, 105.0, 0.0);
        lin.base.text = "10.0".to_string();
        lin.base.style_name = "Standard".to_string();
        let dxf = entity_to_dxf(&EntityType::Dimension(Box::new(CadDimension::Linear(lin))));
        let get_group = |code: i16| dxf.iter().find(|(c, _)| *c == code).map(|(_, v)| v.clone());
        assert_eq!(get_group(0), Some(DxfValue::Str("DIMENSION".into())));
        assert_eq!(get_group(1), Some(DxfValue::Str("10.0".into())));
        assert_eq!(get_group(3), Some(DxfValue::Str("Standard".into())));
        assert_eq!(get_group(10), Some(DxfValue::Point([110.0, 105.0, 0.0])));
        assert_eq!(get_group(11), Some(DxfValue::Point([105.0, 105.0, 0.0])));
        assert_eq!(get_group(13), Some(DxfValue::Point([100.0, 100.0, 0.0])));
        assert_eq!(get_group(14), Some(DxfValue::Point([110.0, 100.0, 0.0])));
        assert_eq!(get_group(42), Some(DxfValue::Real(10.0)));
        assert_eq!(get_group(50), Some(DxfValue::Real(0.0)));
        assert_eq!(get_group(70), Some(DxfValue::Int(0)));

        // Spatial ssget bbox check: dimension at (100..110, 100..105) matches containing window and rejects distant window
        let bbox = lisp_cad::dxf::get_entity_bbox(&dxf);
        assert_eq!(bbox, Some([100.0, 100.0, 110.0, 105.0]));
        assert!(lisp_cad::dxf::check_spatial("W", Some(&[[90.0, 90.0, 0.0], [120.0, 120.0, 0.0]]), bbox));
        assert!(!lisp_cad::dxf::check_spatial("W", Some(&[[0.0, 0.0, 0.0], [20.0, 20.0, 0.0]]), bbox));
    }

    #[test]
    fn a_point_step_reads_a_number_as_the_answer_only_when_initget_allows_it() {
        use ocs_plugin_api::host::NumberKind::Real;
        let number = |bits, spec| point_step_number(bits, &parse_initget_keywords(spec));
        assert_eq!(number(0, ""), None);
        assert_eq!(number(1, "Exit 3P Undo"), None);
        assert_eq!(number(0, "1 2 Exit"), Some(Real));
        assert_eq!(number(128, ""), Some(Real));
    }

    /// Keywords and numbers typed at the point steps reach the routine.
    #[test]
    fn typed_answers_reach_the_routine_at_its_point_steps() {
        use ocs_plugin_api::host::{CommandStep, InteractiveCommand, InteractiveInputKind, NumberKind};
        let code = r#"
            (defun c:cmdtypedpoints (/ p c d a)
              (initget "Exit")
              (setq p (getpoint "\nPoint: "))
              (initget "Exit")
              (setq c (getcorner '(0 0 0) "\nCorner: "))
              (setq d (getdist "\nDistance: "))
              (setq a (getangle '(0 0 0) "\nAngle: "))
              (princ (strcat "\nTYPED=" p "|" c "|" (rtos d 2 2) "|" (rtos a 2 4)))
              (princ))
        "#;
        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval { code: code.to_string(), resp: tx, worker_tx });
        assert!(rx.recv().unwrap().is_ok());

        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::ExecuteCommand {
            lisp_call: "(c:cmdtypedpoints)".to_string(),
            worker_tx,
            done: done_tx,
        });
        let mut mock_host = crate::context::DebugHost::new(None);
        let mut cmd = loop {
            match worker_rx.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => task(&mut mock_host),
                WorkerMsg::Suspended(t) => panic!("unexpected suspend {t}"),
                WorkerMsg::InteractiveStarted(c) => break c,
                WorkerMsg::Finished(r) => panic!("Unexpected early finish: {:?}", r),
            }
        };
        let distance = InteractiveInputKind::PointOrText { number: None };
        let answer = InteractiveInputKind::PointOrText { number: Some(NumberKind::Real) };
        for (kind, typed) in [(distance, "Exit"), (distance, "exit"), (answer, "25")] {
            assert_eq!(cmd.input_kind(), kind, "{typed}");
            assert!(matches!(cmd.on_text_input(typed), CommandStep::NeedPoint), "{typed}");
        }
        assert_eq!(cmd.input_kind(), answer);
        match cmd.on_text_input("90") {
            CommandStep::Dispatch(d) => {
                let ticket = d.strip_prefix(FLUSH_OUTPUT_COMMAND).expect("flush").trim().to_string();
                flush_pending_command_output(&mut mock_host, &ticket);
            }
            CommandStep::Done => {}
            other => panic!("final: {}", step_name(&other)),
        }
        done_rx.recv().unwrap();
        let out = mock_host.captured_output.lock().unwrap().clone();
        assert!(out.iter().any(|l| l == "TYPED=Exit|Exit|25|1.5708"), "{out:?}");
    }

    #[test]
    fn test_initget_keyword_matching_and_number_parsing() {
        let kws = parse_initget_keywords("Yes No");
        assert_eq!(kws, vec![
            InitGetKeyword { name: "Yes".into(), min_len: 1 },
            InitGetKeyword { name: "No".into(), min_len: 1 },
        ]);
        assert_eq!(match_initget_keyword(&kws, "y"), Some("Yes".into()));
        assert_eq!(match_initget_keyword(&kws, " NO "), Some("No".into()));
        assert_eq!(match_initget_keyword(&kws, "maybe"), None);
        let kws = parse_initget_keywords("EXit Width LTYPE,LT _Exit Width Ltype");
        assert_eq!(kws.len(), 3); // the names after "_" are global names, not extra options
        assert_eq!(match_initget_keyword(&kws, "e"), None); // required prefix is "EX"
        assert_eq!(match_initget_keyword(&kws, "ex"), Some("EXit".into()));
        assert_eq!(match_initget_keyword(&kws, "wid"), Some("Width".into()));
        assert_eq!(match_initget_keyword(&kws, "l"), None); // comma form: "LT" is the abbreviation
        assert_eq!(match_initget_keyword(&kws, "lt"), Some("LTYPE".into()));
        assert_eq!(match_initget_keyword(&kws, "ltype"), Some("LTYPE".into()));
        assert_eq!(parse_lisp_int(" -12 "), Some(-12));
        assert_eq!(parse_lisp_int("1.5"), None);
        assert_eq!(parse_lisp_int("abc"), None);
        assert_eq!(parse_lisp_real("3.25"), Some(3.25));
        assert_eq!(parse_lisp_real("-1e2"), Some(-100.0));
        assert_eq!(parse_lisp_real("inf"), None);
        assert_eq!(parse_lisp_real(""), None);

        assert_eq!(truncate_getstring("hello world", false), "hello");
        assert_eq!(truncate_getstring("hello world", true), "hello world");
        assert_eq!(truncate_getstring("", false), "");

        assert_eq!(check_initget_int(0, ""), Ok(None));
        assert_eq!(check_initget_int(1, ""), Err("Requires an integer value."));
        assert_eq!(check_initget_int(2, "0"), Err("Value must be nonzero."));
        assert_eq!(check_initget_int(2, "-5"), Ok(Some(-5)));
        assert_eq!(check_initget_int(4, "-5"), Err("Value must be nonnegative."));
        assert_eq!(check_initget_int(4, "0"), Ok(Some(0)));
        assert_eq!(check_initget_int(6, "0"), Err("Value must be positive and nonzero."));
        assert_eq!(check_initget_int(6, "-5"), Err("Value must be positive and nonzero."));
        assert_eq!(check_initget_int(6, "5"), Ok(Some(5)));

        assert_eq!(check_initget_real(0, ""), Ok(None));
        assert_eq!(check_initget_real(1, ""), Err("Requires a numeric value."));
        assert_eq!(check_initget_real(2, "0.0"), Err("Value must be nonzero."));
        assert_eq!(check_initget_real(2, "-2.5"), Ok(Some(-2.5)));
        assert_eq!(check_initget_real(4, "-2.5"), Err("Value must be nonnegative."));
        assert_eq!(check_initget_real(4, "0.0"), Ok(Some(0.0)));
        assert_eq!(check_initget_real(6, "0.0"), Err("Value must be positive and nonzero."));
        assert_eq!(check_initget_real(6, "-2.5"), Err("Value must be positive and nonzero."));
        assert_eq!(check_initget_real(6, "2.5"), Ok(Some(2.5)));

        let yn = parse_initget_keywords("Yes No");
        assert_eq!(check_initget_kword(0, &yn, "Yes/No", ""), Ok(None));
        assert_eq!(
            check_initget_kword(1, &yn, "Yes/No", ""),
            Err("Invalid option keyword. Options: Yes/No".into())
        );
        assert_eq!(check_initget_kword(1, &yn, "Yes/No", "y"), Ok(Some("Yes".into())));
        assert_eq!(check_initget_kword(1, &[], "", ""), Ok(None));
    }

    #[test]
    fn ssget_filters_defaults_order_and_header_groups() {
        let mut host = crate::context::DebugHost::new(None);
        let code = r#"
          (regapp "SSAPP")
          (setq c1 (entmakex '((0 . "CIRCLE") (6 . "Continuous") (370 . 25) (48 . 2.0) (10 20.0 0.0 0.0) (40 . 2.0)))
                t1 (entmakex '((0 . "TEXT") (62 . 0) (10 0.0 20.0 0.0) (40 . 2.5) (1 . "Abc")))
                l1 (entmakex '((0 . "LINE") (62 . 1) (10 0.0 0.0 0.0) (11 10.0 0.0 0.0) (-3 ("SSAPP" (1000 . "Hi"))))))
          (defun n (f) (if (setq s (ssget "_X" f)) (sslength s) 0))
          (defun show (k v) (princ (strcat k "=" (vl-prin1-to-string v))) (terpri))
          (show "C1" (mapcar '(lambda (g) (cdr (assoc g (entget c1)))) '(6 62 370 48)))
          (show "T1" (cdr (assoc 62 (entget t1))))
          (show "DEFAULTS" (list (n '((62 . 256))) (n '((6 . "BYLAYER"))) (n '((62 . 0))) (n '((6 . "Continuous")))
                                 (n '((-4 . "<NOT") (62 . 256) (-4 . "NOT>"))) (n '((370 . -1))) (n '((48 . 1.0)))))
          (show "CASE" (list (n '((1 . "Abc"))) (n '((1 . "abc"))) (n '((1 . "~abc"))) (n '((0 . "text")))))
          (show "MALFORMED" (list (n '((-4 . "<NOT") (0 . "LINE") (0 . "TEXT") (-4 . "NOT>")))
                                  (n '((-4 . "<XOR") (0 . "LINE") (-4 . "XOR>")))
                                  (n '((-4 . "<OR") (0 . "LINE")))
                                  (n '((-4 . "<AND") (0 . "LINE") (-4 . "OR>")))))
          (setq a (ssget "_A"))
          (show "ORDER" (list (sslength a) (equal (ssname a 0) l1) (equal (ssname a 2) c1)))
          (show "INDEX" (list (equal (ssname a 1.9) t1) (ssname a -1)))
          (entmod (list (cons -1 l1) '(6 . "Continuous") '(370 . 50)))
          (show "MOD" (mapcar '(lambda (g) (cdr (assoc g (entget l1)))) '(6 370)))
        "#;
        assert!(eval_lisp_expr(code, &mut host));
        let out = host.captured_output.lock().unwrap().join("");
        for want in [
            r#"C1=("Continuous" nil 25 2.0)"#,
            "T1=0",
            "DEFAULTS=(1 2 1 1 2 2 2)",
            "CASE=(1 0 1 1)",
            "MALFORMED=(0 0 0 0)",
            "ORDER=(3 T T)",
            "INDEX=(T nil)",
            r#"MOD=("Continuous" 50)"#,
        ] {
            assert!(out.contains(want), "{want} not in {out}");
        }
    }

    #[test]
    fn test_vla_summary_info_custom_properties() {
        let mut host = crate::context::DebugHost::new(None);
        host.document_mut().summary_info.title = "Plan".into();
        host.document_mut().summary_info.custom_properties = vec![("Client".into(), "A".into())];
        host.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(1.0, 0.0, 0.0),
        )));
        let code = r#"
          (setq si (vla-get-SummaryInfo (vla-get-Document (vlax-ename->vla-object (entnext)))))
          (defun show (k v) (princ (strcat k "=" (vl-prin1-to-string v))) (terpri))
          (defun get (key / val)
            (if (vl-catch-all-error-p (vl-catch-all-apply 'vla-GetCustomByKey (list si key 'val))) "none" val))
          (show "TITLE" (list (vla-get-Title si) (vla-get-Author si) (vlax-get si 'Title)))
          (show "FOUND" (list (get "Client") (get "client ") (get "Street")))
          (vla-AddCustomInfo si "Street" "Main")
          (vla-SetCustomByKey si "client" "B")
          (show "AFTER" (list (vla-NumCustomInfo si) (get "Client") (get "Street")))
          (vla-GetCustomByIndex si 1 'k 'v)
          (show "SECOND" (list k v))
          (vla-SetCustomByIndex si 1 "Street" "Side")
          (vlax-invoke si 'AddCustomInfo "Nr" "7")
          (show "MORE" (list (get "Street") (get "Nr")))
          (defun fails (f a) (vl-catch-all-error-p (vl-catch-all-apply f (cons si a))))
          (show "FAILS" (list (fails 'vla-AddCustomInfo '("CLIENT" "x")) (fails 'vla-SetCustomByKey '("No" "x"))
                              (fails 'vla-GetCustomByIndex '(9 k v)) (fails 'vla-AddCustomInfo '(" " "x"))
                              (fails 'vla-SetCustomByIndex '(1 "client" "x"))
                              (fails 'vla-RemoveCustomByKey '("Gone")) (fails 'vla-put-LastSavedBy '("x"))))
          (show "AVAIL" (list (vlax-property-available-p si 'Title) (vlax-property-available-p si 'Title t)
                              (vlax-method-applicable-p si 'GetCustomByKey)
                              (vlax-method-applicable-p si 'RemoveCustomByKey)))
        "#;
        assert!(eval_lisp_expr(code, &mut host), "{:?}", host.captured_output.lock().unwrap());
        let out = host.captured_output.lock().unwrap().join("|");
        for want in [
            r#"TITLE=("Plan" "" "Plan")"#,
            r#"FOUND=("A" "A" "none")"#,
            r#"AFTER=(2 "B" "Main")"#,
            r#"SECOND=("Street" "Main")"#,
            r#"MORE=("Side" "7")"#,
            "FAILS=(T T T T T T T)",
            "AVAIL=(T T T T)",
        ] {
            assert!(out.contains(want), "missing {want}: {out}");
        }
        let props = &host.document().summary_info.custom_properties;
        let want = [("Client", "B"), ("Street", "Side"), ("Nr", "7")].map(|(k, v)| (k.to_string(), v.to_string()));
        assert_eq!(props.as_slice(), want.as_slice());
    }

    /// Routines write drawing properties (Cartus removes one by key) and set the
    /// units of the blocks they build (`vla-put-Units`).
    #[test]
    fn test_vla_drawing_and_block_properties_are_written() {
        let mut host = crate::context::DebugHost::new(None);
        host.document_mut().summary_info.custom_properties =
            vec![("Client".into(), "A".into()), ("Adresa".into(), "x".into())];
        {
            let doc = host.document_mut();
            let mut panel = ocs_plugin_api::host::codec::tables::BlockRecord::new("Panel");
            panel.handle = doc.allocate_handle();
            doc.block_records.add(panel).unwrap();
        }
        host.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(1.0, 0.0, 0.0),
        )));
        let code = r#"
          (setq doc (vla-get-Document (vlax-ename->vla-object (entnext))) si (vla-get-SummaryInfo doc))
          (defun show (k v) (princ (strcat k "=" (vl-prin1-to-string v))) (terpri))
          (defun fails (f a) (vl-catch-all-error-p (vl-catch-all-apply f a)))
          (vla-RemoveCustomByKey si "adresa")
          (vla-SetCustomByIndex si 0 "Customer" "B")
          (vla-AddCustomInfo si "Nr" "7")
          (vla-AddCustomInfo si "Tmp" "t")
          (vla-RemoveCustomByIndex si 2)
          (vla-put-Title si "Plan")
          (vlax-put si 'Comments "c")
          (show "SI" (list (vla-get-Title si) (vla-get-Comments si) (vla-NumCustomInfo si)))
          (setq b (vla-Item (vla-get-Blocks doc) "panel"))
          (defun block () (list (vla-get-Units b) (vla-get-Comments b) (vla-get-Explodable b) (vla-get-BlockScaling b)))
          (show "BLOCK" (block))
          (vla-put-Units b 6)
          (vla-put-Comments b "PV")
          (vla-put-Explodable b :vlax-false)
          (vla-put-BlockScaling b 1)
          (show "AFTER" (block))
          (show "BAD" (list (fails 'vla-put-Units (list b 25)) (fails 'vla-put-Units (list b 1.5))
                            (fails 'vla-put-BlockScaling (list b 2)) (fails 'vla-RemoveCustomByIndex (list si 5))
                            (fails 'vla-put-Title (list si 1))))
          (show "AVAIL" (list (vlax-property-available-p b 'Units t) (vlax-property-available-p b 'BlockScaling)
                              (vlax-method-applicable-p si 'RemoveCustomByIndex)))
        "#;
        assert!(eval_lisp_expr(code, &mut host), "{:?}", host.captured_output.lock().unwrap());
        let out = host.captured_output.lock().unwrap().join("|");
        for want in [
            r#"SI=("Plan" "c" 2)"#,
            r#"BLOCK=(0 "" :vlax-true 0)"#,
            r#"AFTER=(6 "PV" :vlax-false 1)"#,
            "BAD=(T T T T T)",
            "AVAIL=(T T T)",
        ] {
            assert!(out.contains(want), "missing {want}: {out}");
        }
        let props = &host.document().summary_info.custom_properties;
        let want = [("Customer", "B"), ("Nr", "7")].map(|(k, v)| (k.to_string(), v.to_string()));
        assert_eq!(props.as_slice(), want.as_slice());
        assert_eq!(host.document().block_records.get("Panel").unwrap().units, 6);
    }

    #[test]
    fn test_rust_lisp_sample_demo_eval_and_dispatch() {
        let sample_demo = r#"
            (defun draw-target (center radius / p1 p2 p3 p4)
              (entmake (list '(0 . "CIRCLE")
                             (cons 10 center)
                             (cons 40 radius)))
              (setq p1 (polar center 0.0 (* radius 1.25))
                    p2 (polar center pi (* radius 1.25))
                    p3 (polar center (/ pi 2.0) (* radius 1.25))
                    p4 (polar center (* pi 1.5) (* radius 1.25)))
              (entmake (list '(0 . "LINE")
                             (cons 10 p1)
                             (cons 11 p2)))
              (entmake (list '(0 . "LINE")
                             (cons 10 p3)
                             (cons 11 p4)))
            )

            (defun c:target (/ pt rad)
              (setq pt (getpoint "\nSpecify center point: ")
                    rad (getdist pt "\nSpecify target radius <25.0>: "))
              (draw-target pt rad)
            )
        "#;

        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: sample_demo.to_string(),
            resp: tx,
            worker_tx,
        });
        let res = rx.recv().unwrap();
        assert!(res.is_ok(), "sample_demo should parse and evaluate cleanly in Rust: {:?}", res);

        // Verify c:target auto-registered command in Rust
        assert!(has_lisp_command("TARGET"), "c:target should register TARGET command in Rust");

        // Now simulate interactive execution
        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let (done_tx, _) = std::sync::mpsc::channel();

        let _ = get_task_tx().send(LispTask::ExecuteCommand {
            lisp_call: "(c:target)".to_string(),
            worker_tx,
            done: done_tx,
        });

        let mut mock_host = crate::context::DebugHost::new(None);
        let mut cmd = loop {
            match worker_rx.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => {
                    task(&mut mock_host);
                }
                WorkerMsg::InteractiveStarted(c) => break c,
                other => panic!("Expected InteractiveStarted, got {:?}", match other {
                    WorkerMsg::HostCall(_) => "HostCall",
                    WorkerMsg::Finished(_) => "Finished",
                    _ => "Other",
                }),
            }
        };

        assert!(cmd.prompt().contains("center point"), "Prompt should contain 'center point', got: {:?}", cmd.prompt());

        // Step 1: Supply Point 1 (Center)
        let step1 = cmd.on_point([10.0, 20.0, 0.0]);
        assert!(matches!(step1, ocs_plugin_api::host::CommandStep::NeedPoint), "step1 should be NeedPoint, got {:?}", step1);
        assert!(cmd.prompt().contains("radius"), "Prompt should contain 'radius', got: {:?}", cmd.prompt());

        // Step 2: Supply Point 2 (Edge point for radius 25)
        let step2 = cmd.on_point([35.0, 20.0, 0.0]);
        match step2 {
            ocs_plugin_api::host::CommandStep::CommitManyAndEnd(entities) => {
                assert_eq!(entities.len(), 3, "Should create 1 circle and 2 lines");
                assert!(matches!(entities[0], EntityType::Circle(_)));
                assert!(matches!(entities[1], EntityType::Line(_)));
                assert!(matches!(entities[2], EntityType::Line(_)));
            }
            other => panic!("Expected CommitManyAndEnd(3), got {:?}", other),
        }
    }

    #[test]
    fn test_rust_lisp_pauseline_enter_mapping() {
        let code = r#"
            (defun c:testpauseline ()
                (command "_.LINE" '(10.0 10.0 0.0) PAUSE "")
            )
        "#;
        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: code.to_string(),
            resp: tx,
            worker_tx,
        });
        let res = rx.recv().unwrap();
        assert!(res.is_ok());

        assert!(has_lisp_command("TESTPAUSELINE"));

        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let (done_tx, _) = std::sync::mpsc::channel();

        let _ = get_task_tx().send(LispTask::ExecuteCommand {
            lisp_call: "(c:testpauseline)".to_string(),
            worker_tx,
            done: done_tx,
        });

        let mut host = crate::context::DebugHost::new(None);
        while let Ok(msg) = worker_rx.recv() {
            match msg {
                WorkerMsg::HostCall(mut task) => {
                    task(&mut host);
                }
                WorkerMsg::Suspended(_) => break,
                WorkerMsg::Finished(_) => break,
                WorkerMsg::InteractiveStarted(_) => break,
            }
        }

        let executed = bridge_for_tab(0).lock().unwrap().executed_commands.clone();
        let pauseline_cmd = executed.iter().find(|cmd| cmd.contains("testpauseline") || cmd.contains("_.LINE 10.0000,10.0000,0.0000"));
        assert!(pauseline_cmd.is_some(), "Should have recorded executed command: {:?}", executed);
        let cmd_str = pauseline_cmd.unwrap();
        assert!(cmd_str.ends_with("ENTER"), "Command must end with explicit ENTER token for OpenCADStudio to finish pause, got: {}", cmd_str);
    }

    #[test]
    fn a_streamed_command_reaches_the_program_where_it_stands() {
        use super::{starts_stream, stream_so_far, StreamState};
        let line = StreamState::Line { points: vec![[0.0; 3], [1.5, 2.0, 0.0]] };
        assert_eq!(stream_so_far(&line), ["_.LINE", "1.5,2,0"]);
        assert_eq!(stream_so_far(&StreamState::Circle { center: None }), ["_.CIRCLE"]);
        let corner = StreamState::Rectang { fillet: 2.0, first_corner: Some([1.0; 3]), awaiting_fillet: false };
        assert_eq!(stream_so_far(&corner), ["_.RECTANG", "_F", "2", "1,1,1"]);
        assert!(starts_stream("_.line") && !starts_stream("\\"));
    }

    #[test]
    fn test_rust_lisp_smartrect_getpoint_and_streamed_line() {
        let code = r#"
            (defun c:testsmartrect (/ pt1 x y w h p1 p2 p3 p4)
              (setq pt1 (getpoint "\nPick first corner: "))
              (setq x (car pt1)
                    y (cadr pt1)
                    w 40.0
                    h 25.0)
              (setq p1 (list x y 0.0)
                    p2 (list (+ x w) y 0.0)
                    p3 (list (+ x w) (+ y h) 0.0)
                    p4 (list x (+ y h) 0.0))
              (command "_.LINE" p1 p2 p3 p4 "C")
            )
        "#;
        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: code.to_string(),
            resp: tx,
            worker_tx,
        });
        let res = rx.recv().unwrap();
        assert!(res.is_ok());

        assert!(has_lisp_command("TESTSMARTRECT"));

        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let (done_tx, _) = std::sync::mpsc::channel();

        let _ = get_task_tx().send(LispTask::ExecuteCommand {
            lisp_call: "(c:testsmartrect)".to_string(),
            worker_tx,
            done: done_tx,
        });

        let mut mock_host = crate::context::DebugHost::new(None);
        let mut cmd = loop {
            match worker_rx.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => {
                    task(&mut mock_host);
                }
                WorkerMsg::Suspended(t) => panic!("unexpected suspend {t}"),
                WorkerMsg::InteractiveStarted(c) => break c,
                WorkerMsg::Finished(res) => panic!("Expected InteractiveStarted, got Finished({:?})", res),
            }
        };

        assert!(cmd.prompt().contains("Pick first corner"));

        // User supplies Corner 1 at (10, 20, 0)
        let step = cmd.on_point([10.0, 20.0, 0.0]);
        match step {
            ocs_plugin_api::host::CommandStep::CommitManyAndEnd(entities) => {
                assert_eq!(entities.len(), 4, "Should create 4 rectangle lines");
                for ent in &entities {
                    assert!(matches!(ent, EntityType::Line(_)));
                }
            }
            other => panic!("Expected CommitManyAndEnd(4), got {:?}", other),
        }
    }

    /// `@` counts from the last point given, as on the command line: within a
    /// command, and in the next one from where the last one ended (#6528).
    #[test]
    fn a_relative_point_counts_from_the_last_point_given() {
        let mut host = crate::context::DebugHost::new(None);
        let code = r#"
            (defun c:testrelative (/ p)
              (setq p (getpoint "\nCorner of the square: "))
              (command "_.RECTANG" p "@10,10")
              (command "_.CIRCLE" "@5,0" "@0,2")
              (command "_.POINT" "@")
              (command "_.LINE" "@1<0" "@3,4" "")
            )
        "#;
        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval { code: code.to_string(), resp: tx, worker_tx });
        assert!(rx.recv().unwrap().is_ok());
        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let (done, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::ExecuteCommand { lisp_call: "(c:testrelative)".to_string(), worker_tx, done });
        let mut cmd = loop {
            match worker_rx.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => task(&mut host),
                WorkerMsg::InteractiveStarted(c) => break c,
                WorkerMsg::Suspended(t) => panic!("unexpected suspend {t}"),
                WorkerMsg::Finished(res) => panic!("no prompt: {res:?}"),
            }
        };
        let ocs_plugin_api::host::CommandStep::CommitManyAndEnd(drawn) = cmd.on_point([5.0, 5.0, 0.0]) else {
            panic!("nothing was drawn");
        };
        let [EntityType::LwPolyline(square), EntityType::Circle(circle), EntityType::Point(point), EntityType::Line(line)] = &drawn[..] else {
            panic!("{drawn:?}");
        };
        let corners: Vec<_> = square.vertices.iter().map(|v| (v.location.x, v.location.y)).collect();
        assert_eq!(corners, [(5.0, 5.0), (15.0, 5.0), (15.0, 15.0), (5.0, 15.0)]);
        assert_eq!((circle.center.x, circle.center.y, circle.radius), (20.0, 15.0, 2.0));
        assert_eq!((point.location.x, point.location.y), (20.0, 17.0));
        assert_eq!((line.start.x, line.start.y, line.end.x, line.end.y), (21.0, 17.0, 24.0, 21.0));
    }

    #[test]
    fn entmod_changes_the_dimension_style_of_a_dimension() {
        use ocs_plugin_api::host::codec::tables::DimStyle;
        let mut host = crate::context::DebugHost::new(None);
        let _ = host.document_mut().dim_styles.add(DimStyle::new("Site"));
        host.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(1.0, 0.0, 0.0),
        )));
        // A dimension the drawing already holds, with a style of its own.
        let mut held = ocs_plugin_api::host::codec::entities::DimensionLinear::new(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(6.0, 0.0, 0.0),
        );
        held.definition_point = Vector3::new(6.0, 2.0, 0.0);
        held.base.definition_point = held.definition_point;
        held.base.style_name = "Standard".into();
        let held = host.add_entity(EntityType::Dimension(Box::new(CadDimension::Linear(held)))).value();
        let code = format!(r#"
          (setq h (handent "{held:X}"))
          (setq e (entget h))
          (entmod (subst (cons 3 "Site") (assoc 3 e) e))
          (setq held_style (cdr (assoc 3 (entget h))))
        "#);
        assert!(eval_lisp_expr(&code, &mut host), "{:?}", host.captured_output.lock().unwrap());
        assert!(
            host.document().get_entity(Handle::new(held)).is_some_and(|e| matches!(
                e, EntityType::Dimension(d) if d.base().style_name == "Site"
            )),
            "held dimension keeps its old style"
        );
        let code = r#"
          (defun show (k v) (princ (strcat k "=" (vl-prin1-to-string v))) (terpri))
          (setq ms (vla-get-ModelSpace (vla-get-Document (vlax-ename->vla-object (entnext)))))
          (setq a (vla-AddDimAligned ms (vlax-3d-point 0 0 0) (vlax-3d-point 3 4 0) (vlax-3d-point -4 3 0)))
          (setq e (entget (vlax-vla-object->ename a)))
          (show "BEFORE" (cdr (assoc 3 e)))
          (entmod (subst (cons 3 "Site") (assoc 3 e) e))
          (show "AFTER" (cdr (assoc 3 (entget (vlax-vla-object->ename a)))))
          (entmake '((0 . "DIMENSION") (8 . "Dims") (70 . 33) (10 0.0 2.0 0.0) (13 0.0 0.0 0.0) (14 5.0 0.0 0.0)))
          (setq e (entget (entlast)))
          (entmod (subst (cons 3 "Site") (assoc 3 e) e))
          (show "MADE" (cdr (assoc 3 (entget (entlast)))))
          (entmod (list (assoc -1 e) (cons 3 "Standard")))
          (show "SHORT" (cdr (assoc 3 (entget (entlast)))))
          (foreach l '(((70 . 4) (10 5.0 0.0 0.0) (15 0.0 0.0 0.0))
                       ((70 . 3) (10 5.0 0.0 0.0) (15 -5.0 0.0 0.0))
                       ((70 . 2) (10 3.0 3.0 0.0) (13 5.0 0.0 0.0) (14 0.0 5.0 0.0) (15 0.0 0.0 0.0) (16 3.0 3.0 0.0))
                       ((70 . 5) (10 3.0 3.0 0.0) (13 5.0 0.0 0.0) (14 0.0 5.0 0.0) (15 0.0 0.0 0.0))
                       ((70 . 6) (10 1.0 1.0 0.0) (13 1.0 1.0 0.0) (14 2.0 3.0 0.0)))
            (entmake (append '((0 . "DIMENSION") (8 . "Dims")) l))
            (setq e (entget (entlast)))
            (entmod (subst (cons 3 "Site") (assoc 3 e) e))
            (show (strcat "KIND" (itoa (cdr (assoc 70 l)))) (cdr (assoc 3 (entget (entlast))))))
        "#;
        assert!(eval_lisp_expr(code, &mut host), "{:?}", host.captured_output.lock().unwrap());
        let out = host.captured_output.lock().unwrap().join("|");
        for want in [
            r#"AFTER="Site""#,
            r#"MADE="Site""#,
            r#"SHORT="Standard""#,
            r#"KIND4="Site""#,
            r#"KIND3="Site""#,
            r#"KIND2="Site""#,
            r#"KIND5="Site""#,
            r#"KIND6="Site""#,
        ] {
            assert!(out.contains(want), "missing {want}: {out}");
        }
    }

    #[test]
    fn vla_text_height_of_a_dimension_is_its_own_text_height_override() {
        use ocs_plugin_api::host::codec::tables::DimStyle;
        let mut host = crate::context::DebugHost::new(None);
        let mut site = DimStyle::new("Site");
        site.dimtxt = 4.0;
        let _ = host.document_mut().dim_styles.add(site);
        host.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(1.0, 0.0, 0.0),
        )));
        let code = r#"
          (setq ms (vla-get-ModelSpace (vla-get-Document (vlax-ename->vla-object (entnext)))))
          (defun show (k v) (princ (strcat k "=" (vl-prin1-to-string v))) (terpri))
          (setq a (vla-AddDimAligned ms (vlax-3d-point 0 0 0) (vlax-3d-point 3 4 0) (vlax-3d-point -4 3 0)))
          (setq b (vla-AddDimAligned ms (vlax-3d-point 0 0 0) (vlax-3d-point 3 4 0) (vlax-3d-point -4 3 0)))
          (vla-put-StyleName b "Site")
          (show "DEFAULT" (list (vla-get-TextHeight a) (vla-get-TextHeight b)))
          (vla-put-TextHeight a 0.25)
          (show "SET" (list (vla-get-TextHeight a) (vla-get-TextHeight b)))
          (show "XDATA" (cdr (assoc -3 (entget (vlax-vla-object->ename a) '("ACAD")))))
          (vla-put-TextHeight a 0.5)
          (show "AGAIN" (vla-get-TextHeight a))
        "#;
        assert!(eval_lisp_expr(code, &mut host), "{:?}", host.captured_output.lock().unwrap());
        let out = host.captured_output.lock().unwrap().join("|");
        for want in [
            r#"DEFAULT=(0.18 4.0)"#,
            r#"SET=(0.25 4.0)"#,
            r#"AGAIN=0.5"#,
            r#"XDATA=(("ACAD" (1000 . "DSTYLE") (1002 . "{") (1070 . 140) (1040 . 0.25) (1002 . "}")))"#,
        ] {
            assert!(out.contains(want), "missing {want}: {out}");
        }
    }

    #[test]
    fn test_vla_and_entmake_dimensions() {
        use ocs_plugin_api::host::codec::tables::DimStyle;
        let mut host = crate::context::DebugHost::new(None);
        let _ = host.document_mut().dim_styles.add(DimStyle::new("Site"));
        host.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(1.0, 0.0, 0.0),
        )));
        let code = r#"
          (setq ms (vla-get-ModelSpace (vla-get-Document (vlax-ename->vla-object (entnext)))))
          (defun show (k v) (princ (strcat k "=" (vl-prin1-to-string v))) (terpri))
          (defun r (x) (rtos x 2 3))
          (defun rp (p) (mapcar 'r p))
          (defun dxf (c o) (cdr (assoc c (entget (vlax-vla-object->ename o)))))
          (setq a (vla-AddDimAligned ms (vlax-3d-point 0 0 0) (vlax-3d-point 3 4 0) (vlax-3d-point -4 3 0)))
          (show "ALIGNED" (list (vla-get-ObjectName a) (r (vla-get-Measurement a)) (rp (dxf 10 a)) (dxf 70 a)))
          (setq b (vla-AddDimRotated ms '(0 0 0) '(3 4 0) '(1 10 0) 0.0))
          (show "ROTATED" (list (vla-get-ObjectName b) (r (vla-get-Measurement b)) (rp (dxf 10 b)) (dxf 70 b)))
          (vla-put-Layer b "Dims")
          (vla-put-StyleName b "Site")
          (vla-put-TextOverride b "<> m")
          (vla-put-ExtLine2Point b (vlax-3d-point 7 4 0))
          (show "CHANGED" (list (vla-get-Layer b) (vla-get-StyleName b) (vla-get-TextOverride b) (r (vla-get-Measurement b))))
          (vla-Move b '(0 0 0) '(1 1 0))
          (show "MOVED" (list (rp (dxf 13 b)) (rp (dxf 14 b)) (rp (dxf 10 b)) (r (vla-get-Measurement b))))
          (setq c (vla-Copy b))
          (show "COPY" (list (vla-get-TextOverride c) (vla-get-StyleName c) (r (vla-get-Measurement c))))
          (vla-put-Rotation c (/ pi 2))
          (show "TURNED" (r (vla-get-Measurement c)))
          (defun fails (f l) (vl-catch-all-error-p (vl-catch-all-apply f l)))
          (show "FAILS" (list (fails 'vla-put-StyleName (list b "None")) (fails 'vla-put-Measurement (list b 1.0))
                              (fails 'vla-AddDimAligned (list ms '(0 0 0) '(1 0 0)))
                              (fails 'vla-put-Rotation (list a 1.0))))
          (show "AVAIL" (list (vlax-property-available-p a 'Measurement) (vlax-property-available-p a 'Measurement T)
                              (vlax-property-available-p a 'Rotation) (vlax-property-available-p b 'Rotation T)
                              (vlax-method-applicable-p ms 'AddDimAligned)))
          (entmake '((0 . "DIMENSION") (8 . "Dims") (70 . 33) (10 0.0 2.0 0.0) (13 0.0 0.0 0.0) (14 5.0 0.0 0.0) (1 . "five")))
          (setq e (entget (entlast)))
          (show "MADE" (list (cdr (assoc 0 e)) (cdr (assoc 1 e)) (r (cdr (assoc 42 e)))))
          (entmod (subst (cons 1 "") (assoc 1 e) e))
          (show "RESET" (cdr (assoc 1 (entget (entlast)))))
        "#;
        assert!(eval_lisp_expr(code, &mut host), "{:?}", host.captured_output.lock().unwrap());
        let out = host.captured_output.lock().unwrap().join("|");
        for want in [
            r#"ALIGNED=("AcDbAlignedDimension" "5" ("-1" "7" "0") 1)"#.to_string(),
            r#"ROTATED=("AcDbRotatedDimension" "3" ("3" "10" "0") 0)"#.to_string(),
            r#"CHANGED=("Dims" "Site" "<> m" "7")"#.to_string(),
            r#"MOVED=(("1" "1" "0") ("8" "5" "0") ("4" "11" "0") "7")"#.to_string(),
            r#"COPY=("<> m" "Site" "7")"#.to_string(),
            r#"TURNED="4""#.to_string(),
            "FAILS=(T T T T)".to_string(),
            "AVAIL=(T nil nil T T)".to_string(),
            r#"MADE=("DIMENSION" "five" "5")"#.to_string(),
            r#"RESET="""#.to_string(),
        ] {
            assert!(out.contains(&want), "missing {want}: {out}");
        }
        // A list that changes nothing keeps the dimension and its block.
        let mut dim = dimension_from_elist(&[
            (70, DxfValue::Int(0)),
            (10, DxfValue::Point([0.0, 2.0, 0.0])),
            (13, DxfValue::Point([0.0; 3])),
            (14, DxfValue::Point([5.0, 0.0, 0.0])),
        ])
        .unwrap();
        dim.base_mut().block_name = "*D1".into();
        dim.base_mut().text_middle_point = Vector3::new(2.5, 2.2, 0.0);
        let list = entity_to_dxf(&EntityType::Dimension(Box::new(dim.clone())));
        let before = dim.clone();
        apply_elist_to_dimension(&mut dim, &list);
        assert_eq!(dim, before);
        apply_elist_to_dimension(&mut dim, &[(1, DxfValue::Str("x".into()))]);
        assert_eq!(dim.base().block_name, "");
        assert_eq!(dim.base().text_middle_point, Vector3::ZERO);
        // A text with a place of its own moves with the list.
        dim.base_mut().text_user_positioned = true;
        apply_elist_to_dimension(&mut dim, &[(11, DxfValue::Point([3.0, 4.0, 0.0]))]);
        assert_eq!(dim.base().text_middle_point, Vector3::new(3.0, 4.0, 0.0));
    }

    #[test]
    fn test_rust_lisp_direct_eval_getpoint() {
        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let (resp_tx, _resp_rx) = std::sync::mpsc::channel();

        let _ = get_task_tx().send(LispTask::Eval {
            code: "(getpoint \"\\nClick a point: \")".to_string(),
            resp: resp_tx,
            worker_tx,
        });

        let mut mock_host = crate::context::DebugHost::new(None);
        let mut cmd = loop {
            match worker_rx.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => {
                    task(&mut mock_host);
                }
                WorkerMsg::Suspended(t) => panic!("unexpected suspend {t}"),
                WorkerMsg::InteractiveStarted(c) => break c,
                WorkerMsg::Finished(res) => panic!("Expected InteractiveStarted, got Finished({:?})", res),
            }
        };

        assert!(cmd.prompt().contains("Click a point"));

        // Provide point (50, 75, 0)
        let step = cmd.on_point([50.0, 75.0, 0.0]);
        assert!(command_ended(&step), "got {:?}", step);
    }

    /// The command ended: plainly, or by dispatching the flush of the text it left behind.
    fn command_ended(step: &ocs_plugin_api::host::CommandStep) -> bool {
        match step {
            ocs_plugin_api::host::CommandStep::Done => true,
            ocs_plugin_api::host::CommandStep::Dispatch(cmd) => cmd.starts_with(FLUSH_OUTPUT_COMMAND),
            _ => false,
        }
    }

    #[test]
    fn test_user_while_loop_with_princ() {
        let mut mock_host = crate::context::DebugHost::new(None);
        let handled = eval_lisp_expr(
            "(setq aaa 5) (while (> aaa 1) (princ \"test\") (setq aaa (- aaa 1)))",
            &mut mock_host,
        );
        assert!(handled);
        let outputs = mock_host.captured_output.lock().unwrap().clone();
        assert_eq!(outputs, vec!["test", "test", "test", "test", "1"]);
    }

    #[test]
    fn test_rust_lisp_princ_multiline_flushing() {
        let mut mock_host = crate::context::DebugHost::new(None);
        let handled = eval_lisp_expr(
            "(progn (princ \"Hello\\nWorld\\n\") (princ))",
            &mut mock_host,
        );
        assert!(handled);
        let outputs = mock_host.captured_output.lock().unwrap().clone();
        assert_eq!(outputs, vec!["Hello", "World"]);
    }

    #[test]
    fn test_eval_prints_nil_and_keeps_princ_silent() {
        let mut mock_host = crate::context::DebugHost::new(None);
        assert!(eval_lisp_expr("(eq \"test\" \"test\")", &mut mock_host));
        assert!(eval_lisp_expr("(eq \"test\" \"other\")", &mut mock_host));
        assert!(eval_lisp_expr("(princ)", &mut mock_host));
        let outputs = mock_host.captured_output.lock().unwrap().clone();
        assert_eq!(outputs, vec!["T", "nil"]);

        assert_eq!(
            eval_lisp_str_headless("(eq \"test\" \"test\")").unwrap().as_deref(),
            Some("T")
        );
        assert_eq!(
            eval_lisp_str_headless("(eq \"test\" \"other\")").unwrap().as_deref(),
            Some("nil")
        );
        assert_eq!(eval_lisp_str_headless("(princ)").unwrap(), None);
    }

    #[test]
    fn test_rust_lisp_radical_polygon_multi_command_streaming() {
        let code = r#"
            (defun c:testpoly (/ center cx cy radius sides v0_x v0_y i ang vx vy)
              (setq center (getpoint "\nPick polygon center: "))
              (setq cx (car center)
                    cy (cadr center)
                    radius 50.0
                    sides 8)
              (setq v0_x (+ cx (* radius (cos 0.0)))
                    v0_y (+ cy (* radius (sin 0.0))))
              (command "_.LINE" (list v0_x v0_y 0.0))
              (setq i 1)
              (while (< i sides)
                (setq ang (* 2.0 pi (/ (float i) (float sides))))
                (setq vx (+ cx (* radius (cos ang))))
                (setq vy (+ cy (* radius (sin ang))))
                (command (list vx vy 0.0))
                (setq i (1+ i))
              )
              (command "C")
            )
        "#;
        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: code.to_string(),
            resp: tx,
            worker_tx,
        });
        let res = rx.recv().unwrap();
        assert!(res.is_ok());

        assert!(has_lisp_command("TESTPOLY"));

        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let (done_tx, _) = std::sync::mpsc::channel();

        let _ = get_task_tx().send(LispTask::ExecuteCommand {
            lisp_call: "(c:testpoly)".to_string(),
            worker_tx,
            done: done_tx,
        });

        let mut mock_host = crate::context::DebugHost::new(None);
        let mut cmd = loop {
            match worker_rx.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => {
                    task(&mut mock_host);
                }
                WorkerMsg::Suspended(t) => panic!("unexpected suspend {t}"),
                WorkerMsg::InteractiveStarted(c) => break c,
                WorkerMsg::Finished(res) => panic!("Expected InteractiveStarted, got Finished({:?})", res),
            }
        };

        assert!(cmd.prompt().contains("Pick polygon center"));

        // User picks center point (100, 100, 0)
        let step = cmd.on_point([100.0, 100.0, 0.0]);
        match step {
            ocs_plugin_api::host::CommandStep::CommitManyAndEnd(entities) => {
                assert_eq!(entities.len(), 8, "Regular 8-gon must create 8 line entities, got {}", entities.len());
                for ent in &entities {
                    assert!(matches!(ent, EntityType::Line(_)));
                }
            }
            other => panic!("Expected CommitManyAndEnd(8), got {:?}", other),
        }
    }

    #[test]
    fn test_rust_lisp_shape_panel_state_and_get() {
        let code = r#"
            (oc-panel-register "shape_panel" "Shape Generator"
                (oc-choice "shape_color" "Color" '("Red" "Blue" "Green") "Red")
                (oc-checkbox "shape_draw_x" "Draw X Lines" nil)
                (oc-button "btn_draw" "Draw Circle" "(c:draw-shape)")
            )
        "#;
        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: code.to_string(),
            resp: tx,
            worker_tx,
        });
        let res = rx.recv().unwrap();
        assert!(res.is_ok(), "Panel registration failed: {:?}", res);

        // Check defaults
        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: r#"(list (oc-panel-get "shape_panel" "shape_color") (oc-panel-get "shape_panel" "shape_draw_x"))"#.to_string(),
            resp: tx,
            worker_tx,
        });
        let res = rx.recv().unwrap().unwrap();
        assert!(res.as_ref().unwrap().contains("Red"));
        assert!(res.as_ref().unwrap().contains("nil"));

        // Simulate host notification when user checks box and selects Green
        handle_panel_action("shape_panel", "shape_draw_x", "toggle", Some(&ocs_plugin_api::dialog::DialogValue::Bool(true)));
        handle_panel_action("shape_panel", "shape_color", "change", Some(&ocs_plugin_api::dialog::DialogValue::Choice { index: 2, text: "Green".to_string() }));

        // Check updated values
        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: r#"(list (oc-panel-get "shape_panel" "shape_color") (oc-panel-get "shape_panel" "shape_draw_x"))"#.to_string(),
            resp: tx,
            worker_tx,
        });
        let res = rx.recv().unwrap().unwrap();
        assert!(res.as_ref().unwrap().contains("Green"));
        assert!(res.as_ref().unwrap().contains("T"));
    }

    #[test]
    fn test_panel_command_execution() {
        let code = r#"
            (defun c:draw-shape () (princ "\nDRAW-SHAPE"))
            (defun c:shapepanel () (princ "\nSHAPEPANEL"))
        "#;
        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: code.to_string(),
            resp: tx,
            worker_tx,
        });
        let res = rx.recv().unwrap();
        assert!(res.is_ok());

        assert!(has_lisp_command("DRAW-SHAPE"));
        assert!(has_lisp_command("SHAPEPANEL"));

        // Execute (c:draw-shape)
        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: "(c:draw-shape)".to_string(),
            resp: tx,
            worker_tx,
        });
        let res = rx.recv().unwrap();
        assert!(res.is_ok(), "draw-shape default failed: {:?}", res);
    }

    #[test]
    fn test_rust_lisp_getvar_and_setvar() {
        let code = r#"
            (progn
                ;; 1. Read default variables (both string and symbol syntax)
                (setq initial_layer (getvar "CLAYER"))
                (setq initial_cmd (getvar 'CMDECHO))

                ;; 2. Set and get CLAYER, OSMODE, LTSCALE, CECOLOR, USERI1, USERR1, USERS1, LASTPOINT
                (setvar "CLAYER" "WALLS")
                (setvar 'OSMODE 35)
                (setvar "LTSCALE" 2.5)
                (setvar "CECOLOR" "RED")
                (setvar "USERI1" 42)
                (setvar "USERR1" 3.14)
                (setvar "USERS1" "hello")
                (setvar "LASTPOINT" '(10.0 20.0 30.0))

                ;; 3. Unknown variable returns nil
                (setq unk (getvar "DOES_NOT_EXIST_VAR"))

                ;; 4. Reset CLAYER back to "0" and CECOLOR back to "BYLAYER" after capturing
                (setq res (list
                    initial_layer
                    initial_cmd
                    (getvar "CLAYER")
                    (getvar 'osmode)
                    (getvar "LTSCALE")
                    (getvar "CECOLOR")
                    (getvar "USERI1")
                    (getvar "USERR1")
                    (getvar "USERS1")
                    (getvar "LASTPOINT")
                    unk
                ))
                (setvar "CLAYER" "0")
                (setvar "CECOLOR" "BYLAYER")
                res
            )
        "#;

        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: code.to_string(),
            resp: tx,
            worker_tx,
        });
        let res = rx.recv().unwrap().unwrap().unwrap();
        assert_eq!(
            res,
            r#"("0" 1 "WALLS" 35 2.5 "1" 42 3.14 "hello" (10.0 20.0 30.0) nil)"#
        );
    }

    /// What entmake and entmod say about a text's justification, style and shape
    /// is kept and given back.
    #[test]
    fn a_justified_text_is_made_and_changed() {
        let group = |list: &[(i16, DxfValue)], code: i16| {
            list.iter().find(|(c, _)| *c == code).map(|(_, v)| v.clone())
        };
        let made = vec![
            (0, DxfValue::Str("TEXT".into())),
            (1, DxfValue::Str("Centred".into())),
            (7, DxfValue::Str("ROMANS".into())),
            (10, DxfValue::Point([0.0, 0.0, 0.0])),
            (11, DxfValue::Point([50.0, 60.0, 0.0])),
            (40, DxfValue::Real(2.5)),
            (41, DxfValue::Real(0.8)),
            (51, DxfValue::Real(0.25)),
            (72, DxfValue::Int(1)),
            (73, DxfValue::Int(2)),
        ];
        let mut ent = dxf_to_entity(&made, "0", None).expect("a text");
        let list = entity_to_dxf(&ent);
        for code in [7, 11, 40, 41, 51, 72, 73] {
            assert_eq!(group(&list, code), group(&made, code), "group {code}");
        }

        // Moved by its alignment point, the text goes along.
        apply_elist_to_entity(&mut ent, &[(11, DxfValue::Point([51.0, 62.0, 0.0]))], None, None);
        let list = entity_to_dxf(&ent);
        assert_eq!(group(&list, 11), Some(DxfValue::Point([51.0, 62.0, 0.0])));
        assert_eq!(group(&list, 10), Some(DxfValue::Point([1.0, 2.0, 0.0])));

        // A left text stands at 10 alone.
        let left = [
            (72, DxfValue::Int(0)),
            (73, DxfValue::Int(0)),
            (10, DxfValue::Point([7.0, 8.0, 0.0])),
        ];
        apply_elist_to_entity(&mut ent, &left, None, None);
        let EntityType::Text(text) = &ent else { panic!("{ent:?}") };
        assert_eq!(text.alignment_point, None);
        assert_eq!((text.insertion_point.x, text.insertion_point.y), (7.0, 8.0));
    }

    #[test]
    fn an_mtext_keeps_its_width_and_attachment() {
        let made = vec![
            (0, DxfValue::Str("MTEXT".into())),
            (1, DxfValue::Str("Note".into())),
            (7, DxfValue::Str("ROMANS".into())),
            (10, DxfValue::Point([1.0, 2.0, 0.0])),
            (40, DxfValue::Real(2.5)),
            (41, DxfValue::Real(80.0)),
            (71, DxfValue::Int(5)),
        ];
        let list = entity_to_dxf(&dxf_to_entity(&made, "0", None).expect("an mtext"));
        for pair in &made[2..] {
            assert!(list.contains(pair), "{pair:?} in {list:?}");
        }
    }

    /// Start a command of `code` on `tab_id` and bring it to its first prompt.
    fn start_interactive(
        tab_id: u64,
        code: &str,
        call: &str,
        host: &mut crate::context::DebugHost,
    ) -> (Box<dyn ocs_plugin_api::host::InteractiveCommand>, std::sync::mpsc::Receiver<()>) {
        clean_tab_state(tab_id);
        eval_on_tab(tab_id, code);
        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::WithTab {
            tab_id,
            task: Box::new(LispTask::ExecuteCommand {
                lisp_call: call.to_string(),
                worker_tx,
                done: done_tx,
            }),
        });
        loop {
            match worker_rx.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => task(host),
                WorkerMsg::Suspended(t) => panic!("unexpected suspend {t}"),
                WorkerMsg::InteractiveStarted(c) => return (c, done_rx),
                WorkerMsg::Finished(r) => panic!("no prompt: {r:?}"),
            }
        }
    }

    pub(super) fn eval_on_tab(tab_id: u64, code: &str) -> Option<String> {
        let (resp, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::WithTab {
            tab_id,
            task: Box::new(LispTask::Eval { code: code.to_string(), resp, worker_tx }),
        });
        rx.recv().unwrap().unwrap()
    }

    /// What a command changes after a pick is in the drawing as soon as the
    /// command has ended, xdata included.
    #[test]
    fn edits_after_a_pick_are_made_when_the_command_ends() {
        let mut host = crate::context::DebugHost::new(None);
        let handle = host
            .document_mut()
            .add_entity(EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 9.0, 0.0, 0.0)))
            .unwrap();
        let code = r#"
            (defun c:recolour (/ sel e)
              (setq sel (entsel "\nPick: ") e (entget (car sel)))
              (entmod (subst '(8 . "PICKED") (assoc 8 e) e))
              (princ))
        "#;
        let (mut cmd, done) = start_interactive(9254, code, "(c:recolour)", &mut host);
        let step = cmd.on_object_pick(handle, [5.0, 0.0, 0.0]);
        done.recv().unwrap();
        let ocs_plugin_api::host::CommandStep::Dispatch(line) = step else {
            panic!("nothing is dispatched: {step:?}")
        };
        crate::context::set_thread_tab_id(Some(9254));
        for command in line.lines() {
            crate::dispatcher::dispatch_command(&mut host, command);
        }
        let layer = host.document().get_entity(handle).map(|e| e.common().layer.clone());
        assert_eq!(layer.as_deref(), Some("PICKED"));
        clean_tab_state(9254);
    }

    /// The script that makes a LINE with xdata, after a prompt when `prompt` is set, and reads
    /// the xdata back by entget and by an ssget filter. `then` runs last in the command.
    fn xdata_make_script(prompt: bool, then: &str) -> String {
        let pick = if prompt { "(setq p (getpoint \"\\nPoint: \"))" } else { "(setq p '(1.0 2.0 0.0))" };
        format!(
            r#"
            (defun c:mk (/ p)
              {pick}
              (regapp "XDAPP")
              (entmake (list '(0 . "LINE") (cons 10 p) '(11 5.0 5.0 0.0)
                             '(-3 ("XDAPP" (1000 . "tag") (1070 . 7)))))
              (setq got (cdr (assoc -3 (entget (entlast) '("XDAPP"))))
                    found (if (setq ss (ssget "_X" '((-3 ("XDAPP"))))) (sslength ss) 0))
              {then}
              (princ))
            "#
        )
    }

    /// A printed string value: what is inside its quotes, escapes undone.
    fn unquote(printed: &str) -> String {
        let inner = printed.strip_prefix('"').and_then(|p| p.strip_suffix('"')).unwrap_or(printed);
        inner.replace("\\\"", "\"")
    }

    /// What the script read back of the xdata of the LINE it made.
    fn assert_xdata_read(got: &str, found: &str) {
        assert_eq!(got, r#"(("XDAPP" (1000 . "tag") (1070 . 7)))"#, "entget with the application name");
        assert_eq!(found, "1", "ssget with a -3 filter");
    }

    fn assert_line_has_xdata(line: &EntityType) {
        let rec = line.common().extended_data.get_record("XDAPP").expect("xdata on the made LINE");
        assert_eq!(xdata_record_to_dxf(rec), vec![(1000, DxfValue::Str("tag".into())), (1070, DxfValue::Int(7))]);
    }

    fn read_script_results(tab: u64) -> (String, String) {
        let got = eval_on_tab(tab, "(vl-prin1-to-string got)").unwrap();
        let found = eval_on_tab(tab, "(vl-prin1-to-string found)").unwrap();
        (unquote(&got), unquote(&found))
    }

    /// An entity made after a pick carries its xdata to the host, as one made without a pick does.
    #[test]
    fn entmake_after_a_pick_keeps_its_xdata() {
        let mut host = crate::context::DebugHost::new(None);
        let (mut cmd, done) = start_interactive(9261, &xdata_make_script(true, ""), "(c:mk)", &mut host);
        let step = cmd.on_point([1.0, 2.0, 0.0]);
        done.recv().unwrap();
        let ocs_plugin_api::host::CommandStep::CommitAndEnd(line) = step else {
            panic!("the made LINE is not handed to the host: {step:?}")
        };
        assert_line_has_xdata(&line);
        let (got, found) = read_script_results(9261);
        assert_xdata_read(&got, &found);
        clean_tab_state(9261);
    }

    /// The same when a `(command ...)` follows: the host then takes the LINE with the edits
    /// parked for the end of the command, and the application name is listed with them.
    #[test]
    fn entmake_after_a_pick_before_a_command_keeps_its_xdata() {
        let mut host = crate::context::DebugHost::new(None);
        let code = xdata_make_script(true, "(command \"_.REGEN\")");
        let (mut cmd, done) = start_interactive(9263, &code, "(c:mk)", &mut host);
        let step = cmd.on_point([1.0, 2.0, 0.0]);
        done.recv().unwrap();
        let ocs_plugin_api::host::CommandStep::Dispatch(line) = step else {
            panic!("the command is dropped: {step:?}")
        };
        crate::context::set_thread_tab_id(Some(9263));
        for command in line.lines() {
            crate::dispatcher::dispatch_command(&mut host, command);
        }
        let (got, found) = read_script_results(9263);
        assert_xdata_read(&got, &found);
        let line = host.document().entities().find(|e| matches!(e, EntityType::Line(_))).expect("the LINE");
        assert_line_has_xdata(line);
        assert!(host.document().app_ids.contains("XDAPP"), "regapp'd name is in the APPID table");
        clean_tab_state(9263);
    }

    #[test]
    fn entmake_without_a_pick_keeps_its_xdata() {
        let mut host = crate::context::DebugHost::new(None);
        let code = format!(
            "{} (c:mk) (princ (strcat \"GOT=\" (vl-prin1-to-string got) \"\\nFOUND=\" (itoa found) \"\\n\"))",
            xdata_make_script(false, "")
        );
        assert!(eval_lisp_expr(&code, &mut host));
        let out = host.captured_output.lock().unwrap().join("\n");
        let got = out.lines().find_map(|l| l.strip_prefix("GOT=")).expect(&out).to_string();
        let found = out.lines().find_map(|l| l.strip_prefix("FOUND=")).expect(&out).to_string();
        assert_xdata_read(&got, &found);
        let line = host.document().entities().find(|e| matches!(e, EntityType::Line(_))).expect("the LINE");
        assert_line_has_xdata(line);
        assert!(host.document().app_ids.contains("XDAPP"), "regapp'd name is in the APPID table");
    }

    /// What a command adds after a pick is in the drawing before its own `(command ...)` runs.
    #[test]
    fn commands_after_an_entmake_after_a_pick_are_run() {
        let mut host = crate::context::DebugHost::new(None);
        let code = r#"
            (defun c:mark (/ p)
              (setq p (getpoint "\nPoint: "))
              (entmake (list '(0 . "CIRCLE") (cons 10 p) '(40 . 2.0)))
              (setq made (cdr (assoc 5 (entget (entlast)))))
              (command "_.MOVE" (entlast) "" "0,0" "5,0")
              (princ))
        "#;
        let (mut cmd, done) = start_interactive(9256, code, "(c:mark)", &mut host);
        let step = cmd.on_point([1.0, 2.0, 0.0]);
        done.recv().unwrap();
        let ocs_plugin_api::host::CommandStep::Dispatch(line) = step else {
            panic!("the command is dropped: {step:?}")
        };
        let mut lines = line.lines();
        crate::context::set_thread_tab_id(Some(9256));
        assert!(crate::dispatcher::dispatch_command(&mut host, lines.next().unwrap()));
        let made: Vec<_> = host
            .document()
            .entities()
            .filter(|e| matches!(e, EntityType::Circle(_)))
            .map(|e| format!("{:X}", e.common().handle.value()))
            .collect();
        assert_eq!(made.len(), 1);
        let rest: Vec<_> = lines.collect();
        assert!(rest[0].contains("_MOVE") || rest[0].contains("_.MOVE"), "{rest:?}");
        assert!(rest.join(" ").contains(&made[0]), "{made:?} in {rest:?}");
        assert_eq!(eval_on_tab(9256, "made"), Some(format!("{:?}", made[0])));
        clean_tab_state(9256);
    }

    /// Esc at a prompt runs the command's own `*error*`, and a script that asks
    /// on is not left waiting. Enter is still an answer.
    #[test]
    fn esc_at_a_prompt_calls_the_error_handler() {
        let mut host = crate::context::DebugHost::new(None);
        let code = r#"
            (setq said nil got nil)
            (defun c:asks (/ *error* old)
              (defun *error* (msg) (setq said (list msg old)))
              (setq old 7)
              (setq got (list (getpoint "\nPoint: ")))
              (princ))
            (defun c:asks_on ()
              (setq got (vl-catch-all-apply 'getpoint '("\nFirst: ")))
              (vl-catch-all-apply 'getpoint '("\nSecond: "))
              (setq said "through"))
        "#;
        let wait = std::time::Duration::from_secs(20);
        let (cmd, done) = start_interactive(9255, code, "(c:asks)", &mut host);
        drop(cmd);
        done.recv_timeout(wait).expect("the script ended");
        assert_eq!(
            eval_on_tab(9255, "(list said got)").as_deref(),
            Some(r#"(("Function cancelled" 7) nil)"#)
        );

        let (mut cmd, done) = start_interactive(9255, code, "(c:asks)", &mut host);
        let _ = cmd.on_enter();
        done.recv_timeout(wait).expect("the script ended");
        assert_eq!(eval_on_tab(9255, "(list said got)").as_deref(), Some("(nil (nil))"));

        let (cmd, done) = start_interactive(9255, code, "(c:asks_on)", &mut host);
        drop(cmd);
        done.recv_timeout(wait).expect("the script ended");
        assert_eq!(eval_on_tab(9255, "said").as_deref(), Some(r#""through""#));
        clean_tab_state(9255);
    }

    #[test]
    fn esc_at_a_prompt_is_not_reported_as_an_error() {
        let mut host = crate::context::DebugHost::new(None);
        let code = r#"(defun c:asks_bare () (getpoint "Point: ") (princ))"#;
        let (cmd, done) = start_interactive(9266, code, "(c:asks_bare)", &mut host);
        drop(cmd);
        done.recv_timeout(std::time::Duration::from_secs(20)).expect("the script ended");
        // Other tests leave their errors here too: only this function's name counts.
        let last = get_last_lisp_error().unwrap_or_default().to_uppercase();
        assert!(!last.contains("ASKS_BARE"), "{last}");
        clean_tab_state(9266);
    }

    #[test]
    fn layouts_are_listed_in_tab_order() {
        use ocs_plugin_api::host::document::objects::{Layout, ObjectType};
        let mut host = crate::context::DebugHost::new(None);
        let document = host.document_mut();
        document.objects.retain(|_, object| !matches!(object, ObjectType::Layout(_)));
        for (handle, name, tab_order) in [(0x9001, "Second", 2), (0x9002, "Model", 0), (0x9003, "First", 1)] {
            let mut layout = Layout::new(name);
            layout.handle = Handle::new(handle);
            layout.tab_order = tab_order;
            document.objects.insert(layout.handle, ObjectType::Layout(Box::new(layout)));
        }
        let code = r#"
            (vl-load-com)
            (setq n nil line (entmakex '((0 . "LINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0))))
            (setq all (vla-get-layouts (vla-get-document (vlax-ename->vla-object line))))
            (vlax-for x all (setq n (cons (vla-get-name x) n)))
            (list (layoutlist) (reverse n) (vla-get-count all) (vla-get-name (vla-item all "second")))
        "#;
        clean_tab_state(9257);
        let (resp, rx) = std::sync::mpsc::channel();
        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::WithTab {
            tab_id: 9257,
            task: Box::new(LispTask::Eval { code: code.to_string(), resp, worker_tx }),
        });
        while let Ok(WorkerMsg::HostCall(mut task)) = worker_rx.recv() {
            task(&mut host);
        }
        assert_eq!(
            rx.recv().unwrap().unwrap().as_deref(),
            Some(r#"(("First" "Second") ("Model" "First" "Second") 3 "Second")"#)
        );
    }

    #[test]
    fn date_stamps_are_in_local_time() {
        let mut host = crate::context::DebugHost::new(None);
        clean_tab_state(9260);
        let (resp, rx) = std::sync::mpsc::channel();
        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let code = r#"
            (list (substr (rtos (getvar "CDATE") 2 6) 1 11)
                  (menucmd "m=$(edtime,$(getvar,date),YYYYMODD.HH)")
                  (menucmd "M=$(edtime,0,YYYYMODD.HH)")
                  (fix (getvar "DATE")))
        "#;
        let _ = get_task_tx().send(LispTask::WithTab {
            tab_id: 9260,
            task: Box::new(LispTask::Eval { code: code.to_string(), resp, worker_tx }),
        });
        let stamp = || {
            let now = crate::clock::local_time().unwrap();
            let hour = format!("{:04}{:02}{:02}.{:02}", now.year, now.month, now.day, now.hour);
            format!("(\"{hour}\" \"{hour}\" \"{hour}\" {})", now.date() as i64)
        };
        let before = stamp();
        while let Ok(WorkerMsg::HostCall(mut task)) = worker_rx.recv() {
            task(&mut host);
        }
        let got = rx.recv().unwrap().unwrap().unwrap();
        // the hour may change while the test runs
        assert!(got == before || got == stamp(), "{got} {before}");
    }

    #[test]
    fn test_rust_lisp_expanded_entmake_and_entmod() {
        // 1. ARC
        let arc_dxf = vec![
            (0, DxfValue::Str("ARC".into())),
            (8, DxfValue::Str("ARCH_LAYER".into())),
            (10, DxfValue::Point([10.0, 20.0, 0.0])),
            (40, DxfValue::Real(15.0)),
            (50, DxfValue::Real(0.0)),
            (51, DxfValue::Real(90.0)),
        ];
        let arc_ent = dxf_to_entity(&arc_dxf, "0", None).expect("dxf_to_entity ARC");
        let arc_roundtrip = entity_to_dxf(&arc_ent);
        assert_eq!(arc_roundtrip[0], (0, DxfValue::Str("ARC".into())));
        assert_eq!(arc_roundtrip[1], (5, DxfValue::Handle(0)));
        assert_eq!(arc_roundtrip[2], (8, DxfValue::Str("ARCH_LAYER".into())));

        // 2. LWPOLYLINE
        let poly_dxf = vec![
            (0, DxfValue::Str("LWPOLYLINE".into())),
            (8, DxfValue::Str("POLY_LAYER".into())),
            (70, DxfValue::Int(1)), // closed
            (38, DxfValue::Real(5.0)),
            (10, DxfValue::Point([0.0, 0.0, 0.0])),
            (10, DxfValue::Point([100.0, 0.0, 0.0])),
            (10, DxfValue::Point([100.0, 50.0, 0.0])),
        ];
        let poly_ent = dxf_to_entity(&poly_dxf, "0", None).expect("dxf_to_entity LWPOLYLINE");
        let poly_roundtrip = entity_to_dxf(&poly_ent);
        assert_eq!(poly_roundtrip[0], (0, DxfValue::Str("LWPOLYLINE".into())));
        assert_eq!(poly_roundtrip[2], (8, DxfValue::Str("POLY_LAYER".into())));

        // 3. TEXT
        let text_dxf = vec![
            (0, DxfValue::Str("TEXT".into())),
            (1, DxfValue::Str("Room 101".into())),
            (10, DxfValue::Point([50.0, 50.0, 0.0])),
            (40, DxfValue::Real(3.5)),
            (50, DxfValue::Real(45.0)),
        ];
        let text_ent = dxf_to_entity(&text_dxf, "0", None).expect("dxf_to_entity TEXT");
        let text_roundtrip = entity_to_dxf(&text_ent);
        assert_eq!(text_roundtrip[0], (0, DxfValue::Str("TEXT".into())));
        assert_eq!(text_roundtrip[3], (1, DxfValue::Str("Room 101".into())));

        // 4. MTEXT
        let mtext_dxf = vec![
            (0, DxfValue::Str("MTEXT".into())),
            (1, DxfValue::Str("Multiline\nNotes".into())),
            (10, DxfValue::Point([0.0, 0.0, 0.0])),
            (40, DxfValue::Real(2.0)),
        ];
        let mtext_ent = dxf_to_entity(&mtext_dxf, "0", None).expect("dxf_to_entity MTEXT");
        let mtext_roundtrip = entity_to_dxf(&mtext_ent);
        assert_eq!(mtext_roundtrip[0], (0, DxfValue::Str("MTEXT".into())));
        assert_eq!(mtext_roundtrip[3], (1, DxfValue::Str("Multiline\nNotes".into())));

        // 5. SOLID
        let solid_dxf = vec![
            (0, DxfValue::Str("SOLID".into())),
            (10, DxfValue::Point([0.0, 0.0, 0.0])),
            (11, DxfValue::Point([10.0, 0.0, 0.0])),
            (12, DxfValue::Point([0.0, 10.0, 0.0])),
            (13, DxfValue::Point([10.0, 10.0, 0.0])),
        ];
        let solid_ent = dxf_to_entity(&solid_dxf, "0", None).expect("dxf_to_entity SOLID");
        let solid_roundtrip = entity_to_dxf(&solid_ent);
        assert_eq!(solid_roundtrip[0], (0, DxfValue::Str("SOLID".into())));

        // 6. INSERT
        let insert_dxf = vec![
            (0, DxfValue::Str("INSERT".into())),
            (2, DxfValue::Str("DOOR_BLOCK".into())),
            (10, DxfValue::Point([15.0, 25.0, 0.0])),
            (41, DxfValue::Real(2.0)),
            (42, DxfValue::Real(2.0)),
            (43, DxfValue::Real(1.0)),
            (50, DxfValue::Real(90.0)),
        ];
        let insert_ent = dxf_to_entity(&insert_dxf, "0", None).expect("dxf_to_entity INSERT");
        let insert_roundtrip = entity_to_dxf(&insert_ent);
        assert_eq!(insert_roundtrip[0], (0, DxfValue::Str("INSERT".into())));
        assert_eq!(insert_roundtrip[3], (2, DxfValue::Str("DOOR_BLOCK".into())));
    }

    #[test]
    fn test_rust_lisp_regapp_and_xdata_roundtrip() {
        let mut bridge = OpenCadRustBridge::new();
        // 1. reg_app
        assert!(bridge.reg_app("SURVEY_DATA").unwrap());
        // Second registration returns false, whatever the case
        assert!(!bridge.reg_app("SURVEY_DATA").unwrap());
        assert!(!bridge.reg_app("Survey_Data").unwrap());
        // The name is in the table before any entity carries its xdata
        let name = (2, DxfValue::Str("SURVEY_DATA".into()));
        assert!(bridge.tbl_search("APPID", "survey_data").unwrap().contains(&name));
        assert!(bridge.tbl_search("LAYER", "SURVEY_DATA").is_none());

        // 2. ExtendedDataRecord conversion
        let records = vec![
            (1000, DxfValue::Str("PointElevation".into())),
            (1040, DxfValue::Real(125.75)),
            (1070, DxfValue::Int(7)),
            (1010, DxfValue::Point([12.5, 34.2, 5.0])),
        ];

        let rec = dxf_to_xdata_record("SURVEY_DATA", &records);
        assert_eq!(rec.application_name, "SURVEY_DATA");
        assert_eq!(rec.values.len(), 4);

        let roundtrip = xdata_record_to_dxf(&rec);
        assert_eq!(roundtrip, records);
    }

    #[test]
    fn test_rust_lisp_command_args_multi_step() {
        let mut bridge = OpenCadRustBridge::new();
        let args = vec![
            "_.LINE".to_string(),
            "0.0,0.0".to_string(),
            "10.0,10.0".to_string(),
            "".to_string(),
        ];
        // In unit test / offline environment, execute_command_args succeeds cleanly
        let res = bridge.execute_command_args(&args);
        assert!(res.is_ok());
        assert_eq!(bridge.executed_commands.len(), 1);
        assert_eq!(bridge.executed_commands[0], "_.LINE 0.0,0.0 10.0,10.0 ");
    }

    #[test]
    fn test_rust_lisp_selection_sets_comprehensive() {
        let mut bridge = OpenCadRustBridge::new();

        // 1. ss_add with no handle creates a new empty selection set
        let ss1 = bridge.ss_add(0, None).unwrap();
        assert_eq!(bridge.ss_length(ss1), 0);
        assert_eq!(bridge.ss_name(ss1, 0), None);
        assert!(!bridge.ss_memb(101, ss1));

        // 2. ss_add adds entities to existing set
        assert_eq!(bridge.ss_add(101, Some(ss1)).unwrap(), ss1);
        assert_eq!(bridge.ss_add(102, Some(ss1)).unwrap(), ss1);
        assert_eq!(bridge.ss_length(ss1), 2);
        assert_eq!(bridge.ss_name(ss1, 0), Some(101));
        assert_eq!(bridge.ss_name(ss1, 1), Some(102));
        assert!(bridge.ss_memb(101, ss1));
        assert!(bridge.ss_memb(102, ss1));
        assert!(!bridge.ss_memb(103, ss1));

        // Adding duplicate entity without :D is a no-op
        assert_eq!(bridge.ss_add(101, Some(ss1)).unwrap(), ss1);
        assert_eq!(bridge.ss_length(ss1), 2);

        // 3. ss_del removes entity
        assert!(bridge.ss_del(101, ss1).is_ok());
        assert_eq!(bridge.ss_length(ss1), 1);
        assert_eq!(bridge.ss_name(ss1, 0), Some(102));
        assert!(!bridge.ss_memb(101, ss1));

        // 4. Test spatial and filter logic via mock-populated selection set
        let line_elist = vec![
            (0, DxfValue::Str("LINE".into())),
            (8, DxfValue::Str("WALLS".into())),
            (10, DxfValue::Point([0.0, 0.0, 0.0])),
            (11, DxfValue::Point([10.0, 10.0, 0.0])),
        ];
        let circle_elist = vec![
            (0, DxfValue::Str("CIRCLE".into())),
            (8, DxfValue::Str("FURNITURE".into())),
            (10, DxfValue::Point([50.0, 50.0, 0.0])),
            (40, DxfValue::Real(5.0)),
        ];

        // Verify spatial bounding box helper
        let bbox_line = lisp_cad::get_entity_bbox(&line_elist).unwrap();
        assert_eq!(bbox_line, [0.0, 0.0, 10.0, 10.0]);

        let bbox_circle = lisp_cad::get_entity_bbox(&circle_elist).unwrap();
        assert_eq!(bbox_circle, [45.0, 45.0, 55.0, 55.0]);

        // Window mode "W"
        assert!(lisp_cad::check_spatial("W", Some(&[[0.0, 0.0, 0.0], [20.0, 20.0, 0.0]]), Some(bbox_line)));
        assert!(!lisp_cad::check_spatial("W", Some(&[[0.0, 0.0, 0.0], [5.0, 5.0, 0.0]]), Some(bbox_line)));

        // Crossing mode "C"
        assert!(lisp_cad::check_spatial("C", Some(&[[5.0, 5.0, 0.0], [15.0, 15.0, 0.0]]), Some(bbox_line)));

        // Point pick
        assert!(lisp_cad::check_spatial("", Some(&[[5.0, 5.0, 0.0]]), Some(bbox_line)));
        assert!(!lisp_cad::check_spatial("", Some(&[[100.0, 100.0, 0.0]]), Some(bbox_line)));

        // DXF Filter logic
        let filter_line = vec![(0, DxfValue::Str("LINE".into()))];
        assert!(lisp_cad::eval_dxf_filter(&line_elist, &filter_line));
        assert!(!lisp_cad::eval_dxf_filter(&circle_elist, &filter_line));

        let filter_or = vec![
            (-4, DxfValue::Str("<OR".into())),
            (0, DxfValue::Str("LINE".into())),
            (0, DxfValue::Str("CIRCLE".into())),
            (-4, DxfValue::Str("OR>".into())),
        ];
        assert!(lisp_cad::eval_dxf_filter(&line_elist, &filter_or));
        assert!(lisp_cad::eval_dxf_filter(&circle_elist, &filter_or));

        let filter_gt = vec![
            (-4, DxfValue::Str(">".into())),
            (40, DxfValue::Real(2.0)),
        ];
        assert!(lisp_cad::eval_dxf_filter(&circle_elist, &filter_gt));
    }

    #[test]
    fn test_eval_opencad_lisp_ssget_pipeline() {
        let code = r#"
            (progn
                ;; 1. Empty set creation and query
                (setq ss_empty (ssadd))
                (setq len0 (sslength ss_empty))

                ;; 2. Point pick and window call syntax without crashing
                (setq ss_pt (ssget '(10.0 20.0 0.0)))
                (setq ss_win (ssget "W" '(0.0 0.0) '(100.0 100.0)))
                (setq ss_cross (ssget "C" '(0.0 0.0) '(100.0 100.0)))
                (setq ss_poly (ssget "WP" '((0 0) (10 0) (10 10) (0 10))))
                (setq ss_fence (ssget "F" '((0 0) (5 5) (10 0))))
                (setq ss_single (ssget ":S"))
                (setq ss_all (ssget "X"))

                ;; 3. Return summary list
                (list len0 (null ss_pt) (null ss_win) (null ss_cross) (null ss_poly) (null ss_fence))
            )
        "#;
        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: code.to_string(),
            resp: tx,
            worker_tx,
        });
        let res = rx.recv().unwrap().unwrap().unwrap();
        assert_eq!(res, "(0 T T T T T)");
    }

    #[test]
    fn test_muv_command_move_execution() {
        let code = r#"
            (progn
                (defun c:MUV ( / pt ss)
                  (if (and (princ "\n Select objects to move to 0,0 ")
                           (setq ss (ssget "_:L"))
                           (setq pt (getpoint "\n Enter base point: "))
                           )
                    (command "_MOVE" ss "" "_NONE" pt "_NONE" '(0.0 0.0 0.0))
                    )
                  (princ)
                )

                ;; Create a selection set with an entity handle and execute MOVE
                (setq ss (ssadd))
                (ssadd 42 ss)
                (command "_MOVE" ss "" "_NONE" '(10.0 20.0 0.0) "_NONE" '(0.0 0.0 0.0))
                "MUV_SUCCESS"
            )
        "#;
        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: code.to_string(),
            resp: tx,
            worker_tx,
        });
        let res = rx.recv().unwrap().unwrap().unwrap();
        assert_eq!(res, "\"MUV_SUCCESS\"");

        // Interactive simulation of running (c:muv)
        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let (done_tx, _) = std::sync::mpsc::channel();

        let _ = get_task_tx().send(LispTask::ExecuteCommand {
            lisp_call: "(c:muv)".to_string(),
            worker_tx,
            done: done_tx,
        });

        let mut mock_host = crate::context::DebugHost::new(None);
        let mut cmd = loop {
            match worker_rx.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => {
                    task(&mut mock_host);
                }
                WorkerMsg::InteractiveStarted(c) => break c,
                other => panic!("Expected InteractiveStarted, got {:?}", match other {
                    WorkerMsg::HostCall(_) => "HostCall",
                    WorkerMsg::Finished(_) => "Finished",
                    _ => "Other",
                }),
            }
        };

        // Step 1: Prompt is for object selection
        assert!(cmd.is_selection_gathering(), "MUV should prompt for selection gathering");

        // Step 2: Pick object 42 and Enter
        let step_pick = cmd.on_object_pick(Handle::new(42), [10.0, 20.0, 0.0]);
        assert!(matches!(step_pick, ocs_plugin_api::host::CommandStep::NeedPoint), "step_pick was: {:?}", step_pick);
        let step_enter = cmd.on_enter();
        assert!(matches!(step_enter, ocs_plugin_api::host::CommandStep::NeedPoint), "step_enter was: {:?}", step_enter);

        // Step 3: Base point prompt
        assert!(cmd.prompt().contains("base point"), "Prompt should contain 'base point', got: {:?}", cmd.prompt());
        let step_pt = cmd.on_point([12.5, 3.5, 0.0]);
        match step_pt {
            ocs_plugin_api::host::CommandStep::Dispatch(dispatched) => {
                assert!(dispatched.contains("_MOVE"), "Dispatched command should contain _MOVE: {}", dispatched);
                assert!(dispatched.contains("2A"), "Dispatched command should contain hex handle 2A (42): {}", dispatched);
                assert!(dispatched.contains("12.5000,3.5000,0.0000"), "Dispatched command should contain base point: {}", dispatched);
                assert!(dispatched.contains("0.0000,0.0000,0.0000"), "Dispatched command should contain target point 0,0,0: {}", dispatched);
            }
            other => panic!("Expected CommandStep::Dispatch, got {:?}", other),
        }
    }

    #[test]
    fn test_ssget_interactive_selection_and_locked_layer() {
        use ocs_plugin_api::host::Document as CadDocument;
        use ocs_plugin_api::host::codec::entities::Line;
        use ocs_plugin_api::host::codec::tables::Layer;

        let code = r#"
            (defun c:test_ssget_l ( / ss)
              (setq ss (ssget "_:L"))
              (if ss (sslength ss) 0)
            )
        "#;
        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: code.to_string(),
            resp: tx,
            worker_tx,
        });
        let _ = rx.recv().unwrap();

        let mut doc = CadDocument::new();
        let mut locked_layer = Layer::new("LOCKED_LAYER");
        locked_layer.lock();
        let _ = doc.layers.add(locked_layer);

        let mut l1 = Line::from_coords(0.0, 0.0, 0.0, 10.0, 0.0, 0.0);
        l1.common.layer = "0".into();
        l1.common.handle = Handle::new(101);
        let _ = doc.add_entity(EntityType::Line(l1));

        let mut l2 = Line::from_coords(0.0, 0.0, 0.0, 0.0, 10.0, 0.0);
        l2.common.layer = "LOCKED_LAYER".into();
        l2.common.handle = Handle::new(102);
        let _ = doc.add_entity(EntityType::Line(l2));

        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let (done_tx, _) = std::sync::mpsc::channel();

        let _ = get_task_tx().send(LispTask::ExecuteCommand {
            lisp_call: "(c:test_ssget_l)".to_string(),
            worker_tx,
            done: done_tx,
        });

        let mut mock_host = crate::context::DebugHost::new(None);
        mock_host.doc = std::cell::UnsafeCell::new(Some(doc));
        let mut cmd = loop {
            match worker_rx.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => {
                    task(&mut mock_host);
                }
                WorkerMsg::InteractiveStarted(c) => {
                    // Seed the doc snapshot for testing
                    break c;
                }
                _ => {}
            }
        };

        // Pick locked object (102) and unlocked object (101)
        let s1 = cmd.on_object_pick(Handle::new(102), [0.0, 5.0, 0.0]);
        assert!(matches!(s1, ocs_plugin_api::host::CommandStep::NeedPoint));
        let s2 = cmd.on_object_pick(Handle::new(101), [5.0, 0.0, 0.0]);
        assert!(matches!(s2, ocs_plugin_api::host::CommandStep::NeedPoint));

        let end_step = cmd.on_enter();
        // Since (c:test_ssget_l) evaluates (sslength ss) and finishes,
        // it should complete with Done!
        assert!(matches!(end_step, ocs_plugin_api::host::CommandStep::Done));
    }

    #[test]
    fn test_ssget_selection_complete_and_enter_clean_exit() {
        use ocs_plugin_api::host::Document as CadDocument;
        use ocs_plugin_api::host::codec::entities::Line;

        let code = r#"
            (defun c:test_ssget_gather ( / ss)
                (setq ss (ssget))
                (if ss (sslength ss) 0)
            )
        "#;
        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: code.to_string(),
            resp: tx,
            worker_tx,
        });
        let _ = rx.recv().unwrap();

        let mut doc = CadDocument::new();
        let mut line1 = Line::from_coords(0.0, 0.0, 0.0, 10.0, 0.0, 0.0);
        line1.common.handle = Handle::new(201);
        let _ = doc.add_entity(EntityType::Line(line1));

        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let (done_tx, _) = std::sync::mpsc::channel();

        let _ = get_task_tx().send(LispTask::ExecuteCommand {
            lisp_call: "(c:test_ssget_gather)".to_string(),
            worker_tx,
            done: done_tx,
        });

        let mut mock_host = crate::context::DebugHost::new(None);
        mock_host.doc = std::cell::UnsafeCell::new(Some(doc));
        let mut cmd = loop {
            match worker_rx.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => {
                    task(&mut mock_host);
                }
                WorkerMsg::InteractiveStarted(c) => break c,
                _ => {}
            }
        };

        // Viewport selection engine checks
        assert!(cmd.is_selection_gathering(), "is_selection_gathering must be true for ssget");
        assert!(cmd.accepts_drag_selection(), "accepts_drag_selection must be true for ssget");

        // Simulate host viewport selection completion (e.g. window or crossing box)
        let step_complete = cmd.on_selection_complete(vec![Handle::new(201)]);
        assert!(matches!(step_complete, ocs_plugin_api::host::CommandStep::NeedPoint));

        // Pressing Enter should finish the command cleanly without freezing or timing out
        let start = std::time::Instant::now();
        let end_step = cmd.on_enter();
        let elapsed = start.elapsed();
        assert!(elapsed < std::time::Duration::from_secs(5), "Enter must complete rapidly, elapsed: {:?}", elapsed);
        assert!(matches!(end_step, ocs_plugin_api::host::CommandStep::Done), "Expected Done on enter, got {:?}", end_step);
    }

    #[test]
    fn test_princ_order_and_sequential_setq_no_newline() {
        let code = r#"
            (defun c:test_order_no_nl ( / a b msg ss)
              (if (and (princ "Step 1: Calculating...")
                       (setq a 10)
                       (setq b (+ a 25))
                       (setq msg (strcat "Step 2: Sum is " (itoa b)))
                       (princ msg)
                       (setq ss (ssget))
                       )
                (princ "Step 3: Done")
              )
              (princ)
            )
        "#;
        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: code.to_string(),
            resp: tx,
            worker_tx,
        });
        let _ = rx.recv().unwrap();

        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let (done_tx, _) = std::sync::mpsc::channel();

        let _ = get_task_tx().send(LispTask::ExecuteCommand {
            lisp_call: "(c:test_order_no_nl)".to_string(),
            worker_tx,
            done: done_tx,
        });

        let mut mock_host = crate::context::DebugHost::new(None);
        let mut cmd = loop {
            match worker_rx.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => {
                    task(&mut mock_host);
                }
                WorkerMsg::InteractiveStarted(c) => break c,
                _ => {}
            }
        };

        // Check captured output on mock_host BEFORE user does any interaction!
        let output = mock_host.captured_output.lock().unwrap().clone();
        assert!(output.contains(&"Step 1: Calculating...".to_string()), "Output should contain Step 1 before ssget: {:?}", output);
        assert!(output.contains(&"Step 2: Sum is 35".to_string()), "Output should contain Step 2 with calculated b (35) before ssget: {:?}", output);

        let pos1 = output.iter().position(|s| s == "Step 1: Calculating...").unwrap();
        let pos2 = output.iter().position(|s| s == "Step 2: Sum is 35").unwrap();
        assert!(pos1 < pos2, "Step 1 must be emitted before Step 2");

        let _ = cmd.on_enter();
    }

    #[test]
    fn test_ssget_optional_arguments_and_filter_enhancements() {
        let code = r#"
            (progn
                ;; 1. Tolerating nil optional arguments
                (setq ss_nil1 (ssget nil))
                (setq ss_nil2 (ssget "X" nil))

                ;; 2. Two-point box selection without mode string
                (setq ss_box (ssget '(0.0 0.0) '(100.0 100.0)))

                ;; 3. Relational <> and bitwise & filters
                (setq ss_filt (ssget "X" '((-4 . "<>") (0 . "DIMENSION") (-4 . "&") (70 . 1))))

                ;; 4. Combined L:L mode
                (setq ss_last (ssget "L:L"))
                (setq ss_und_last (ssget "_L:L"))

                (list (null ss_nil1) (null ss_box) (null ss_filt) (null ss_last) (null ss_und_last))
            )
        "#;
        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: code.to_string(),
            resp: tx,
            worker_tx,
        });
        let res = rx.recv().unwrap().unwrap().unwrap();
        assert_eq!(res, "(T T T T T)");
    }

    #[test]
    fn test_parse_ssget_mode_combinations() {
        // 1. Basic / interactive
        let m = parse_ssget_mode("");
        assert_eq!(m.primary, "");
        assert!(!m.reject_locked && !m.single_select && !m.point_only);

        // 2. Modifiers alone
        let m = parse_ssget_mode(":L");
        assert_eq!(m.primary, "");
        assert!(m.reject_locked && !m.single_select);

        let m = parse_ssget_mode("_:L");
        assert_eq!(m.primary, "");
        assert!(m.reject_locked);

        let m = parse_ssget_mode(":S");
        assert_eq!(m.primary, "");
        assert!(m.single_select && !m.reject_locked);

        // 3. Modifier combinations
        let m1 = parse_ssget_mode(":S:L");
        let m2 = parse_ssget_mode(":L:S");
        let m3 = parse_ssget_mode("_:S:L");
        assert_eq!(m1, m2);
        assert_eq!(m1.primary, "");
        assert!(m1.reject_locked && m1.single_select);
        assert!(m3.reject_locked && m3.single_select);

        // 4. Point selection + pickbox (entsel emulation)
        let m = parse_ssget_mode("+.:E:S");
        assert_eq!(m.primary, "");
        assert!(m.point_only && m.pickbox_select && m.single_select && !m.reject_locked);

        let m = parse_ssget_mode("_+.:E:S:L");
        assert_eq!(m.primary, "");
        assert!(m.point_only && m.pickbox_select && m.single_select && m.reject_locked);

        // 5. Database queries with modifiers
        let m = parse_ssget_mode("_X:L");
        assert_eq!(m.primary, "X");
        assert!(m.reject_locked);

        let m = parse_ssget_mode(":L:X");
        assert_eq!(m.primary, "X");
        assert!(m.reject_locked);

        // 6. Geometry / selection methods with modifiers
        let m = parse_ssget_mode("W:L");
        assert_eq!(m.primary, "W");
        assert!(m.reject_locked);

        let m = parse_ssget_mode("_CP:L");
        assert_eq!(m.primary, "CP");
        assert!(m.reject_locked);

        let m = parse_ssget_mode("WP:L");
        assert_eq!(m.primary, "WP");
        assert!(m.reject_locked);

        let m = parse_ssget_mode("F:L");
        assert_eq!(m.primary, "F");
        assert!(m.reject_locked);

        let m = parse_ssget_mode("P:L");
        assert_eq!(m.primary, "P");
        assert!(m.reject_locked);

        // 7. Last entity with reject locked
        let m = parse_ssget_mode("L:L");
        assert_eq!(m.primary, "L");
        assert!(m.reject_locked);

        let m = parse_ssget_mode("_L:L");
        assert_eq!(m.primary, "L");
        assert!(m.reject_locked);

        // 8. Duplicates flag
        let m = parse_ssget_mode(":D:L");
        assert!(m.allow_duplicates && m.reject_locked);

        // 9. BOX and B shorthand (case-insensitive, with or without underscore/modifiers)
        let m = parse_ssget_mode("box");
        assert_eq!(m.primary, "BOX");
        let m = parse_ssget_mode("_B:L");
        assert_eq!(m.primary, "BOX");
        assert!(m.reject_locked);
    }

    #[test]
    fn test_bridge_mode_flags_and_drag_selection() {
        let (bridge, cmd) = crate::interactive::LispInteractiveBridge::new(
            "Select: ".to_string(),
            crate::interactive::InteractionMode::Selection,
            1,
            None,
        );

        // Default: selection gathering true, drag selection true, rejects locked false
        assert!(cmd.is_selection_gathering());
        assert!(cmd.accepts_drag_selection());
        assert!(!cmd.selection_rejects_locked_layers());

        // Set :L
        bridge.set_reject_locked(true);
        assert!(cmd.selection_rejects_locked_layers());

        // Set point_only (+.)
        bridge.set_point_only(true);
        assert!(!cmd.accepts_drag_selection(), "point_only must disable drag selection");

        // Reset
        bridge.set_mode_flags(false, false, false);
        assert!(cmd.accepts_drag_selection());
        assert!(!cmd.selection_rejects_locked_layers());
    }

    #[test]
    fn test_send_host_keepalive_dispatches_get_tab_id() {
        // The global sender is shared: the tests that set it take turns.
        let _guard = crate::paths::TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        use std::sync::atomic::{AtomicUsize, Ordering};
        use ocs_plugin_api::host::{PluginRequestSender, PluginRequestError};
        use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};

        struct MockSender {
            calls: Arc<AtomicUsize>,
        }
        impl PluginRequestSender for MockSender {
            fn request(&self, req: PluginRequest) -> Result<PluginResponse, PluginRequestError> {
                if matches!(req, PluginRequest::GetTabId) {
                    self.calls.fetch_add(1, Ordering::SeqCst);
                    Ok(PluginResponse::TabId(42))
                } else {
                    Err(PluginRequestError("unexpected request".into()))
                }
            }
        }

        let calls = Arc::new(AtomicUsize::new(0));
        let mock = Arc::new(MockSender { calls: calls.clone() });
        crate::context::set_global_sender(Some(mock));

        send_host_keepalive();
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        send_host_keepalive();
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        crate::context::set_global_sender(None);
    }

    #[test]
    fn keepalive_throttle_sends_at_most_one_request_per_interval() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use ocs_plugin_api::host::{PluginRequestSender, PluginRequestError};
        use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};

        struct MockSender {
            calls: Arc<AtomicUsize>,
        }
        impl PluginRequestSender for MockSender {
            fn request(&self, req: PluginRequest) -> Result<PluginResponse, PluginRequestError> {
                if matches!(req, PluginRequest::GetTabId) {
                    self.calls.fetch_add(1, Ordering::SeqCst);
                    Ok(PluginResponse::TabId(42))
                } else {
                    Err(PluginRequestError("unexpected request".into()))
                }
            }
        }

        let calls = Arc::new(AtomicUsize::new(0));
        let sender = MockSender { calls: calls.clone() };
        // What a waiting loop does on every pass: ask the throttle, send when it says so.
        let pass = |throttle: &mut KeepaliveThrottle, interval: Duration| {
            if throttle.due(interval) {
                let _ = sender.request(PluginRequest::GetTabId);
            }
        };

        // A long interval: a million passes right after the start send nothing.
        let mut slow = KeepaliveThrottle::new();
        for _ in 0..1_000_000 {
            pass(&mut slow, Duration::from_secs(3600));
        }
        assert_eq!(calls.load(Ordering::SeqCst), 0, "the clock starts when the throttle is made");

        // A short interval: one request per interval however many passes there are.
        let interval = Duration::from_millis(60);
        let mut fast = KeepaliveThrottle::new();
        for _ in 0..1000 {
            pass(&mut fast, interval);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        std::thread::sleep(interval + Duration::from_millis(20));
        for _ in 0..1000 {
            pass(&mut fast, interval);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        std::thread::sleep(interval + Duration::from_millis(20));
        for _ in 0..1000 {
            pass(&mut fast, interval);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(KEEPALIVE_INTERVAL, Duration::from_secs(2));

        // A file dialog: requests while it is open, none once it is closed.
        calls.store(0, Ordering::SeqCst);
        let held = while_choosing_a_file(Duration::from_millis(20), Some(Arc::new(sender)), || {
            std::thread::sleep(Duration::from_millis(300));
            is_choosing_a_file()
        });
        let told = calls.load(Ordering::SeqCst);
        assert!(held && told >= 2, "{told}");
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(calls.load(Ordering::SeqCst), told);
    }

    #[test]
    fn test_per_drawing_tab_namespace_isolation() {
        let tab_a: u64 = 9001;
        let tab_b: u64 = 9002;

        clean_tab_state(tab_a);
        clean_tab_state(tab_b);

        // 1. In Drawing Tab A: define c:PROJECT_A and a tab-specific c:CALC_PARAM
        crate::context::set_thread_tab_id(Some(tab_a));
        let _ = eval_lisp_str_headless("(defun c:project_a () \"A_ONLY\")").unwrap();
        let _ = eval_lisp_str_headless("(defun c:calc_param () 100)").unwrap();

        assert!(has_lisp_command_for_tab(tab_a, "PROJECT_A"));
        assert!(has_lisp_command_for_tab(tab_a, "CALC_PARAM"));
        assert!(!has_lisp_command_for_tab(tab_b, "PROJECT_A"), "PROJECT_A must not leak into Tab B");
        assert!(!has_lisp_command_for_tab(tab_b, "CALC_PARAM"), "CALC_PARAM must not leak into Tab B");

        // 2. Switch to Drawing Tab B: define c:PROJECT_B and a different c:CALC_PARAM
        crate::context::set_thread_tab_id(Some(tab_b));
        let _ = eval_lisp_str_headless("(defun c:project_b () \"B_ONLY\")").unwrap();
        let _ = eval_lisp_str_headless("(defun c:calc_param () 250)").unwrap();

        assert!(has_lisp_command_for_tab(tab_b, "PROJECT_B"));
        assert!(!has_lisp_command_for_tab(tab_a, "PROJECT_B"), "PROJECT_B must not leak into Tab A");

        // Verify Tab B evaluates its own version of c:calc_param (250) and does not have c:project_a
        let res_b = eval_lisp_str_headless("(c:calc_param)").unwrap();
        assert_eq!(res_b.as_deref(), Some("250"));
        assert!(eval_lisp_str_headless("(c:project_a)").is_err());

        // 3. Switch back to Drawing Tab A: verify Tab A still evaluates its own version (100)
        crate::context::set_thread_tab_id(Some(tab_a));
        let res_a = eval_lisp_str_headless("(c:calc_param)").unwrap();
        assert_eq!(res_a.as_deref(), Some("100"));
        let res_proj_a = eval_lisp_str_headless("(c:project_a)").unwrap();
        assert_eq!(res_proj_a.as_deref(), Some("\"A_ONLY\""));

        // 4. Close Tab A and verify cleanup leaves Tab B untouched
        clean_tab_state(tab_a);
        assert!(!has_lisp_command_for_tab(tab_a, "PROJECT_A"));
        assert!(has_lisp_command_for_tab(tab_b, "PROJECT_B"));

        clean_tab_state(tab_b);
        crate::context::set_thread_tab_id(None);
    }

    #[test]
    fn test_c_testdialog_exact_flow() {
        let code = r#"
            (defun c:testdialog (/ dlg res on-dialog-action)
              (defun on-dialog-action (id action values / picked current-tbl new-tbl count-msg mode-val log-val)
                (cond
                  ((or (= action "pick") (= id "picker"))
                   (setq picked (oc-get "picker" values))
                   (setq current-tbl (oc-get "tbl_files" values))
                   (if (and picked (/= picked ""))
                     (progn
                       (setq new-tbl (append current-tbl (list (list picked "Active"))))
                       (setq count-msg (strcat "Added file. Total in list: " (itoa (length new-tbl))))
                       (list
                         (cons "tbl_files" new-tbl)
                         (cons "picker" "")
                         (cons "lbl_status" count-msg)
                       )
                     )
                     nil
                   ))
                  ((= id "btn_clear")
                   (list
                     (cons "tbl_files" '())
                     (cons "lbl_status" "List cleared. 0 items in table.")
                   ))
                  ((= id "btn_inspect")
                   (setq mode-val (oc-get "cmb_mode" values))
                   (setq log-val (oc-get "chk_log" values))
                   (list
                     (cons "lbl_status"
                           (strcat "Active Mode: " (vl-princ-to-string mode-val)
                                   " | Console Log: " (if log-val "ON" "OFF")))
                   ))
                  (t nil)
                )
              )

              (setq dlg
                (oc-dialog "OpenCAD LISP Reactive Dialog Test"
                  '((width . 560.0) (submit . "Done") (cancel . "Cancel"))
                  (oc-info "lbl_status" "Ready - Pick a file or click buttons to test reactivity")
                  (oc-row
                    (oc-file "picker" "Pick LISP File" "" '((filter . "OpenCAD LISP (*.lsp)") (extensions . ("lsp"))))
                    (oc-button "btn_clear" "Clear List")
                  )
                  (oc-row
                    (oc-table "tbl_files" "Configured Scripts"
                      '("File Path" "Status")
                      '(("C:/example/first.lsp" "Active")
                        ("C:/example/second.lsp" "Active"))
                      '((allow_add . T) (allow_delete . T))
                    )
                  )
                  (oc-row
                    (oc-choice "cmb_mode" "Execution Mode" '("Standard" "Fast" "Debug") "Standard")
                    (oc-checkbox "chk_log" "Log to Console" T)
                    (oc-button "btn_inspect" "Inspect State")
                  )
                )
              )

              (setq res (oc-dialog-show dlg 'on-dialog-action))
              (if res "SUBMITTED" "CANCELLED")
            )
        "#;

        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: code.to_string(),
            resp: tx,
            worker_tx,
        });
        let res = rx.recv().unwrap();
        assert!(res.is_ok(), "eval should succeed: {:?}", res);

        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let (done_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::ExecuteCommand {
            lisp_call: "(c:testdialog)".to_string(),
            worker_tx,
            done: done_tx,
        });

        let mut mock_host = crate::context::DebugHost::new(None);
        let mut cmd = loop {
            match worker_rx.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => {
                    task(&mut mock_host);
                }
                WorkerMsg::InteractiveStarted(c) => break c,
                other => panic!("Expected InteractiveStarted, got {:?}", match other {
                    WorkerMsg::HostCall(_) => "HostCall",
                    WorkerMsg::Finished(r) => panic!("Finished with {:?}", r),
                    _ => "Other",
                }),
            }
        };

        // Verify modal dialog was set
        let dlg = cmd.modal_dialog().expect("Dialog should be set");
        assert_eq!(dlg.title, "OpenCAD LISP Reactive Dialog Test");

        // Simulate button click: btn_inspect
        let mut current_vals = std::collections::HashMap::new();
        current_vals.insert("cmb_mode".to_string(), ocs_plugin_api::dialog::DialogValue::Choice { index: 0, text: "Standard".to_string() });
        current_vals.insert("chk_log".to_string(), ocs_plugin_api::dialog::DialogValue::Bool(true));
        current_vals.insert("tbl_files".to_string(), ocs_plugin_api::dialog::DialogValue::Table(vec![
            vec!["C:/example/first.lsp".to_string(), "Active".to_string()],
        ]));

        let event = ocs_plugin_api::dialog::DialogEvent {
            control_id: "btn_inspect".to_string(),
            action: "click".to_string(),
            value: None,
            current_values: current_vals.clone(),
        };
        let act_resp = cmd.on_dialog_action(event);
        match act_resp {
            ocs_plugin_api::dialog::DialogActionResponse::UpdateValues(vals) => {
                let status = vals.get("lbl_status").expect("lbl_status should be updated");
                match status {
                    ocs_plugin_api::dialog::DialogValue::Text(s) => {
                        assert!(s.contains("Active Mode: Standard"), "Expected 'Active Mode: Standard', got: {s}");
                        assert!(s.contains("Console Log: ON"), "Expected 'Console Log: ON', got: {s}");
                    }
                    other => panic!("Expected Text, got {:?}", other),
                }
            }
            other => panic!("Expected UpdateValues, got {:?}", other),
        }

        // Simulate button click: btn_clear
        let event_clear = ocs_plugin_api::dialog::DialogEvent {
            control_id: "btn_clear".to_string(),
            action: "click".to_string(),
            value: None,
            current_values: current_vals.clone(),
        };
        let act_resp_clear = cmd.on_dialog_action(event_clear);
        match act_resp_clear {
            ocs_plugin_api::dialog::DialogActionResponse::UpdateValues(vals) => {
                let status = vals.get("lbl_status").expect("lbl_status should be updated");
                match status {
                    ocs_plugin_api::dialog::DialogValue::Text(s) => {
                        assert!(s.contains("List cleared"), "Expected 'List cleared', got: {s}");
                    }
                    other => panic!("Expected Text, got {:?}", other),
                }
                let tbl = vals.get("tbl_files").expect("tbl_files should be updated");
                match tbl {
                    ocs_plugin_api::dialog::DialogValue::Table(rows) => {
                        assert_eq!(rows.len(), 0, "Table should be empty");
                    }
                    other => panic!("Expected Table, got {:?}", other),
                }
            }
            other => panic!("Expected UpdateValues, got {:?}", other),
        }

        // Conclude with submit
        let step = cmd.on_dialog_response(ocs_plugin_api::dialog::DialogResponse::Submitted(current_vals));
        assert!(matches!(step, ocs_plugin_api::host::CommandStep::Done));
    }

    /// A dialog from a DCL file through the real dialog loop: an action opens a
    /// second dialog, and the script hides the dialog to ask for a point.
    #[test]
    fn dcl_dialog_opens_another_and_asks_for_a_point() {
        use ocs_plugin_api::dialog::{DialogActionResponse, DialogControl, DialogEvent, DialogResponse, DialogValue};
        let tab_id: u64 = 9011;
        clean_tab_state(tab_id);
        let dir = std::env::temp_dir().join(format!("dcl_worker_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("w.dcl"),
            "main : dialog { label = \"Main\"; : edit_box { key = \"n\"; } : button { key = \"ask\"; label = \"Ask\"; }\
             : button { key = \"pick\"; label = \"Pick\"; } ok_cancel; }\
             ask : dialog { label = \"Sure?\"; ok_cancel; }",
        )
        .unwrap();
        let file = dir.join("w.dcl").to_string_lossy().replace('\\', "/");
        let code = format!(
            r#"(defun c:dcl_worker_test (/ id st)
              (setq id (load_dialog "{file}") st 2)
              (while (= st 2)
                (new_dialog "main" id)
                (if _dcl_pt (set_tile "n" (rtos (car _dcl_pt) 2 0)))
                (action_tile "ask" "(new_dialog \"ask\" id) (setq _dcl_sure (start_dialog)) (set_tile \"n\" (strcat (get_tile \"n\") \"!\"))")
                (action_tile "pick" "(done_dialog 2)")
                (action_tile "accept" "(setq _dcl_n (get_tile \"n\")) (done_dialog 1)")
                (setq st (start_dialog))
                (if (= st 2) (setq _dcl_pt (getpoint "\nPoint: "))))
              (unload_dialog id)
              (princ))"#
        );
        let eval = |code: &str| {
            let (tx, rx) = std::sync::mpsc::channel();
            let (worker_tx, _) = std::sync::mpsc::channel();
            let _ = get_task_tx().send(LispTask::Eval { code: code.to_string(), resp: tx, worker_tx });
            rx.recv().unwrap()
        };
        assert!(eval(&code).is_ok());

        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let (done_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::ExecuteCommand {
            lisp_call: "(c:dcl_worker_test)".to_string(),
            worker_tx,
            done: done_tx,
        });
        let mut host = crate::context::DebugHost::new(None);
        let mut cmd = loop {
            match worker_rx.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => task(&mut host),
                WorkerMsg::InteractiveStarted(c) => break c,
                WorkerMsg::Finished(r) => panic!("finished with {r:?}"),
                _ => panic!("unexpected message"),
            }
        };
        let values = |n: &str| HashMap::from([("n".to_string(), DialogValue::Text(n.to_string()))]);
        let event = |id: &str, action: &str, n: &str| DialogEvent {
            control_id: id.into(),
            action: action.into(),
            value: None,
            current_values: values(n),
        };
        let first_text = |def: &ocs_plugin_api::dialog::DialogDef| match &def.rows[0].controls[0] {
            DialogControl::Text { default, .. } => default.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(cmd.modal_dialog().unwrap().title, "Main");

        // The second dialog takes the first one's place, and the first comes back with its values.
        let DialogActionResponse::ReplaceDialog(ask) = cmd.on_dialog_action(event("ask", "click", "5")) else { panic!() };
        assert_eq!(ask.title, "Sure?");
        assert!(matches!(cmd.on_dialog_action(event("accept", "submit", "")), DialogActionResponse::Submit));
        let step = cmd.on_dialog_response(DialogResponse::Submitted(HashMap::new()));
        assert!(matches!(step, ocs_plugin_api::host::CommandStep::NeedPoint));
        let main = cmd.modal_dialog().expect("the first dialog again");
        assert_eq!((main.title.as_str(), first_text(&main).as_str()), ("Main", "5!"));

        // Hidden for a point, then shown once more.
        assert!(matches!(cmd.on_dialog_action(event("pick", "click", "5!")), DialogActionResponse::Submit));
        cmd.on_dialog_response(DialogResponse::Submitted(values("5!")));
        assert!(cmd.modal_dialog().is_none(), "the point is asked for without a dialog");
        cmd.on_point([42.0, 0.0, 0.0]);
        let main = cmd.modal_dialog().expect("the dialog after the point");
        assert_eq!(first_text(&main), "42");
        assert!(matches!(cmd.on_dialog_action(event("accept", "submit", "43")), DialogActionResponse::Submit));
        let step = cmd.on_dialog_response(DialogResponse::Submitted(values("43")));
        assert!(matches!(step, ocs_plugin_api::host::CommandStep::Done));
        assert!(eval("(list _dcl_sure _dcl_n)").unwrap().unwrap().contains("(1 \"43\")"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_entsel_interactive_object_pick_and_entget_entmod_move() {
        let tab_id: u64 = 9010;
        clean_tab_state(tab_id);

        let code = r#"
            (defun c:entsel_test_flow (/ sel ent elist new_elist)
              (if (setq sel (entsel "\nSelect entity: "))
                (progn
                  (setq ent (car sel))
                  (setq _test_pt (cadr sel))
                  (setq _test_lastp (getvar "LASTPOINT"))
                  (setq elist (entget ent))
                  (setq new_elist (subst '(8 . "MODIFIED_LAYER") (assoc 8 elist) elist))
                  (entmod new_elist)
                  (setq _test_updated (cdr (assoc 8 (entget ent))))
                  (command "_MOVE" sel "" "_NONE" _test_pt "_NONE" '(0.0 0.0 0.0))
                )
              )
              (princ)
            )
            (defun c:entsel_del_test (/ sel)
              (if (setq sel (entsel "\nDelete entity: "))
                (progn
                  (entdel (car sel))
                  (setq _test_deleted (vl-catch-all-error-p (vl-catch-all-apply 'entget (list (car sel)))))
                )
              )
              (princ)
            )
            (defun c:entsel_cancel_test ()
              (setq _test_cancel_sel (entsel "\nPick or press Enter: "))
              (if _test_cancel_sel
                (princ "\nGOT_ENTITY")
                (princ "\nCANCELLED_OK")
              )
              (princ)
            )
        "#;

        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::WithTab {
            tab_id,
            task: Box::new(LispTask::Eval {
                code: code.to_string(),
                resp: tx,
                worker_tx,
            }),
        });
        assert!(rx.recv().unwrap().is_ok());

        // 1. Test interactive object pick + LASTPOINT + entget + entmod + MOVE dispatch
        let mut mock_host = crate::context::DebugHost::new(None);
        let picked_handle = {
            let line = Line::from_coords(10.0, 20.0, 0.0, 30.0, 40.0, 0.0);
            mock_host.document_mut().add_entity(EntityType::Line(line)).unwrap()
        };

        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::WithTab {
            tab_id,
            task: Box::new(LispTask::ExecuteCommand {
                lisp_call: "(c:entsel_test_flow)".to_string(),
                worker_tx,
                done: done_tx,
            }),
        });

        let mut cmd = loop {
            match worker_rx.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => task(&mut mock_host),
                WorkerMsg::Suspended(t) => panic!("unexpected suspend {t}"),
                WorkerMsg::InteractiveStarted(c) => break c,
                WorkerMsg::Finished(r) => panic!("Expected InteractiveStarted, got Finished({:?})", r),
            }
        };

        assert!(cmd.needs_object_pick(), "entsel must set needs_object_pick() = true");
        assert!(!cmd.is_selection_gathering(), "entsel should not use box selection gathering");
        assert_eq!(cmd.prompt(), "\nSelect entity: ");

        let step = cmd.on_object_pick(picked_handle, [15.5, 25.25, 0.0]);
        done_rx.recv().unwrap();

        match step {
            ocs_plugin_api::host::CommandStep::Dispatch(dispatched) => {
                assert!(dispatched.contains("_MOVE"), "Expected _MOVE dispatch, got: {dispatched}");
                let hex_h = format!("{:X}", picked_handle.value());
                assert!(
                    dispatched.contains(&hex_h),
                    "Expected hex handle {hex_h} in MOVE dispatch, got: {dispatched}"
                );
                assert!(
                    dispatched.contains("15.5000,25.2500,0.0000"),
                    "Expected pick point in MOVE dispatch, got: {dispatched}"
                );
            }
            other => panic!("Expected CommandStep::Dispatch, got {:?}", other),
        }

        // Verify worker finished cleanly and updated internal state/vars as expected
        let (tx_chk, rx_chk) = std::sync::mpsc::channel();
        let (wtx_chk, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::WithTab {
            tab_id,
            task: Box::new(LispTask::Eval {
                code: "(list _test_updated _test_lastp (equal _test_pt _test_lastp))".to_string(),
                resp: tx_chk,
                worker_tx: wtx_chk,
            }),
        });
        let chk = rx_chk.recv().unwrap().unwrap().unwrap();
        assert!(
            chk.contains("\"MODIFIED_LAYER\"") && chk.contains("15.5 25.25 0") && chk.contains("T"),
            "Expected entmod layer update and LASTPOINT sync, got: {chk}"
        );

        // 2. Test interactive entdel removes entity from active snapshot
        let (worker_tx_del, worker_rx_del) = std::sync::mpsc::channel();
        let (done_tx_del, done_rx_del) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::WithTab {
            tab_id,
            task: Box::new(LispTask::ExecuteCommand {
                lisp_call: "(c:entsel_del_test)".to_string(),
                worker_tx: worker_tx_del,
                done: done_tx_del,
            }),
        });
        let mut cmd_del = loop {
            match worker_rx_del.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => task(&mut mock_host),
                WorkerMsg::Suspended(t) => panic!("unexpected suspend {t}"),
                WorkerMsg::InteractiveStarted(c) => break c,
                WorkerMsg::Finished(r) => panic!("Expected InteractiveStarted, got Finished({:?})", r),
            }
        };
        assert!(cmd_del.needs_object_pick());
        let step_del = cmd_del.on_object_pick(picked_handle, [10.0, 20.0, 0.0]);
        done_rx_del.recv().unwrap();
        assert!(command_ended(&step_del), "got {:?}", step_del);

        let (tx_del_chk, rx_del_chk) = std::sync::mpsc::channel();
        let (wtx_del_chk, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::WithTab {
            tab_id,
            task: Box::new(LispTask::Eval {
                code: "_test_deleted".to_string(),
                resp: tx_del_chk,
                worker_tx: wtx_del_chk,
            }),
        });
        assert_eq!(rx_del_chk.recv().unwrap().unwrap().as_deref(), Some("T"));

        // 3. Test pressing Enter on entsel returns nil cleanly without falling back to entlast
        let (worker_tx2, worker_rx2) = std::sync::mpsc::channel();
        let (done_tx2, done_rx2) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::WithTab {
            tab_id,
            task: Box::new(LispTask::ExecuteCommand {
                lisp_call: "(c:entsel_cancel_test)".to_string(),
                worker_tx: worker_tx2,
                done: done_tx2,
            }),
        });

        let mut cmd2 = loop {
            match worker_rx2.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => task(&mut mock_host),
                WorkerMsg::Suspended(t) => panic!("unexpected suspend {t}"),
                WorkerMsg::InteractiveStarted(c) => break c,
                WorkerMsg::Finished(r) => panic!("Expected InteractiveStarted, got Finished({:?})", r),
            }
        };
        assert!(cmd2.needs_object_pick());
        assert_eq!(cmd2.prompt(), "\nPick or press Enter: ");

        let step2 = cmd2.on_enter();
        done_rx2.recv().unwrap();
        assert!(
            command_ended(&step2),
            "Expected CommandStep::Done after Enter cancel, got {:?}",
            step2
        );

        let (tx_chk2, rx_chk2) = std::sync::mpsc::channel();
        let (wtx_chk2, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::WithTab {
            tab_id,
            task: Box::new(LispTask::Eval {
                code: "(null _test_cancel_sel)".to_string(),
                resp: tx_chk2,
                worker_tx: wtx_chk2,
            }),
        });
        assert_eq!(rx_chk2.recv().unwrap().unwrap().as_deref(), Some("T"));

        clean_tab_state(tab_id);
    }

    #[test]
    fn test_dual_mode_command_resolution_and_initdia() {
        let bridge = std::sync::Arc::new(std::sync::Mutex::new(OpenCadRustBridge::new()));
        let mut env = lisp_cad::create_cad_env(bridge.clone());

        // 1. (command "LAYER" "M" "TestLay" "") automatically resolves to "-LAYER M TestLay ENTER" and updates CLAYER
        lisp_core::eval_str(r#"(command "LAYER" "M" "TestLay" "")"#, &mut env).unwrap();
        {
            let br = bridge.lock().unwrap();
            assert_eq!(br.executed_commands.last().map(|s| s.as_str()), Some("-LAYER M TestLay ENTER"));
            assert_eq!(br.get_var("CLAYER").unwrap(), DxfValue::Str("TestLay".into()));
            assert_eq!(br.active_host_command, None);
        }

        // 2. Prefix stripping for both "_.layer" and "_.-layer"
        lisp_core::eval_str(r#"(command "_.layer" "_m" "TestLay2" "")"#, &mut env).unwrap();
        assert_eq!(
            bridge.lock().unwrap().executed_commands.last().map(|s| s.as_str()),
            Some("-LAYER _m TestLay2 ENTER")
        );
        lisp_core::eval_str(r#"(command "_.-layer" "_m" "TestLay3" "")"#, &mut env).unwrap();
        assert_eq!(
            bridge.lock().unwrap().executed_commands.last().map(|s| s.as_str()),
            Some("-LAYER _m TestLay3 ENTER")
        );

        // MTEXT and HATCH also have a `-` form that opens no window.
        for (typed, sent) in [("_.MTEXT", "-MTEXT"), ("_.HATCH", "-HATCH")] {
            lisp_core::eval_str(&format!(r#"(command "{typed}" "0,0" "")"#), &mut env).unwrap();
            assert_eq!(
                bridge.lock().unwrap().executed_commands.last().cloned(),
                Some(format!("{sent} 0,0 ENTER"))
            );
        }

        // 3. (initdia 1) preserves GUI dialog command once, then resets init_dia_flag
        lisp_core::eval_str(r#"(initdia 1)"#, &mut env).unwrap();
        assert!(bridge.lock().unwrap().init_dia_flag);
        lisp_core::eval_str(r#"(command "LAYER")"#, &mut env).unwrap();
        {
            let br = bridge.lock().unwrap();
            assert_eq!(br.executed_commands.last().map(|s| s.as_str()), Some("LAYER"));
            assert!(!br.init_dia_flag);
        }
        lisp_core::eval_str(r#"(command "LAYER" "M" "AfterDia" "")"#, &mut env).unwrap();
        assert_eq!(
            bridge.lock().unwrap().executed_commands.last().map(|s| s.as_str()),
            Some("-LAYER M AfterDia ENTER")
        );

        // 4. Progressive multi-call (command "LAYER") followed by (command "M" "SplitLay" "")
        lisp_core::eval_str(r#"(command "LAYER")"#, &mut env).unwrap();
        {
            let br = bridge.lock().unwrap();
            assert_eq!(br.executed_commands.last().map(|s| s.as_str()), Some("-LAYER"));
            assert_eq!(br.active_host_command.as_deref(), Some("-LAYER"));
        }
        lisp_core::eval_str(r#"(command "M" "SplitLay" "")"#, &mut env).unwrap();
        {
            let br = bridge.lock().unwrap();
            assert_eq!(br.executed_commands.last().map(|s| s.as_str()), Some("M SplitLay ENTER"));
            assert_eq!(br.get_var("CLAYER").unwrap(), DxfValue::Str("SplitLay".into()));
            assert_eq!(br.active_host_command, None);
        }

        // 5. (vl-cmdf) returns T and resolves INSERT -> -INSERT
        let vl_res = lisp_core::eval_str(r#"(vl-cmdf "INSERT" "MyBlock" '(0 0) 1 1 0)"#, &mut env).unwrap();
        assert_eq!(vl_res, lisp_core::Value::T);
        assert_eq!(
            bridge.lock().unwrap().executed_commands.last().map(|s| s.as_str()),
            Some("-INSERT MyBlock 0.0000,0.0000 1 1 0")
        );

        // 6. (command-s) returns nil and resolves PURGE -> -PURGE
        let cs_res = lisp_core::eval_str(r#"(command-s "PURGE" "A" "*" "N")"#, &mut env).unwrap();
        assert_eq!(cs_res, lisp_core::Value::Nil);
        assert_eq!(
            bridge.lock().unwrap().executed_commands.last().map(|s| s.as_str()),
            Some("-PURGE A * N")
        );

        // 7. Empty (command) cancels an open -LAYER session with ESC
        lisp_core::eval_str(r#"(command "LA" "M" "UnclosedLayer")"#, &mut env).unwrap();
        assert_eq!(bridge.lock().unwrap().active_host_command.as_deref(), Some("-LAYER"));
        lisp_core::eval_str(r#"(command)"#, &mut env).unwrap();
        {
            let br = bridge.lock().unwrap();
            assert_eq!(br.executed_commands.last().map(|s| s.as_str()), Some("ESC"));
            assert_eq!(br.active_host_command, None);
        }
    }

    #[test]
    fn test_command_line_get_functions_without_dialogs() {
        use ocs_plugin_api::host::{CommandStep, InteractiveInputKind};

        let code = r#"
            (defun c:cmdgettest (/ pt s1 s2 s3 n r k)
              (setq pt (getpoint "\nFirst corner: "))
              (setq s1 (getstring "\nWord: "))
              (setq s2 (getstring T "\nSentence: "))
              (setq s3 (getstring "\nDefault: "))
              (initget 1)
              (setq n (getint "\nCount: "))
              (initget 6)
              (setq r (getreal "\nRadius: "))
              (initget 1 "Red Green Blue")
              (setq k (getkword "\nColor: "))
              (princ (strcat "\nRESULT=" s1 "|" s2 "|" s3 "|" (itoa n) "|" (rtos r 2 2) "|" k))
              (princ)
            )
            (defun c:cmdgetstrdirect (/ s)
              (setq s (getstring T "\nDirect: "))
              (princ (strcat "\nDIRECT=" s))
              (princ)
            )
        "#;

        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: code.to_string(),
            resp: tx,
            worker_tx,
        });
        let res = rx.recv().unwrap();
        assert!(res.is_ok(), "eval should succeed: {:?}", res);

        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::ExecuteCommand {
            lisp_call: "(c:cmdgettest)".to_string(),
            worker_tx,
            done: done_tx,
        });

        let mut mock_host = crate::context::DebugHost::new(None);
        let mut cmd = loop {
            match worker_rx.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => task(&mut mock_host),
                WorkerMsg::Suspended(t) => panic!("unexpected suspend {t}"),
                WorkerMsg::InteractiveStarted(c) => break c,
                WorkerMsg::Finished(r) => panic!("Unexpected early finish: {:?}", r),
            }
        };

        // 1. getpoint -> a point step that also takes text
        assert!(cmd.modal_dialog().is_none(), "getpoint must not open a dialog");
        assert_eq!(cmd.input_kind(), InteractiveInputKind::PointOrText { number: None });
        assert!(matches!(cmd.on_point([1.0, 2.0, 0.0]), CommandStep::NeedPoint));

        // 2. getstring (has_spaces = false) -> FreeText so casing & literal text survive before space truncation
        assert!(cmd.modal_dialog().is_none(), "getstring must not open a dialog");
        assert_eq!(cmd.input_kind(), InteractiveInputKind::FreeText);
        assert!(matches!(cmd.on_text_input("Hello World"), CommandStep::NeedPoint));

        // 3. getstring (has_spaces = true) -> FreeText
        assert!(cmd.modal_dialog().is_none(), "getstring T must not open a dialog");
        assert_eq!(cmd.input_kind(), InteractiveInputKind::FreeText);
        assert!(matches!(cmd.on_text_input("Mixed Case Words"), CommandStep::NeedPoint));

        // 4. getstring bare Enter -> ""
        assert!(cmd.modal_dialog().is_none(), "getstring bare Enter must not open a dialog");
        assert_eq!(cmd.input_kind(), InteractiveInputKind::FreeText);
        assert!(matches!(cmd.on_enter(), CommandStep::NeedPoint));

        // 5. initget 1 + getint -> an integer step with invalid retry & empty retry
        assert!(
            cmd.modal_dialog().is_none(),
            "getint must not open a dialog"
        );
        assert_eq!(
            cmd.input_kind(),
            InteractiveInputKind::Number(ocs_plugin_api::host::NumberKind::Integer)
        );
        assert!(matches!(cmd.on_text_input("abc"), CommandStep::NeedPoint));
        assert!(cmd.modal_dialog().is_none());
        assert_eq!(
            cmd.input_kind(),
            InteractiveInputKind::Number(ocs_plugin_api::host::NumberKind::Integer)
        );
        assert!(matches!(cmd.on_enter(), CommandStep::NeedPoint));
        assert!(cmd.modal_dialog().is_none());
        assert_eq!(
            cmd.input_kind(),
            InteractiveInputKind::Number(ocs_plugin_api::host::NumberKind::Integer)
        );
        assert!(matches!(cmd.on_text_input("7"), CommandStep::NeedPoint));

        // 6. initget 6 + getreal -> a real number step with zero rejected
        assert!(
            cmd.modal_dialog().is_none(),
            "getreal must not open a dialog"
        );
        assert_eq!(
            cmd.input_kind(),
            InteractiveInputKind::Number(ocs_plugin_api::host::NumberKind::Real)
        );
        assert!(matches!(cmd.on_text_input("0"), CommandStep::NeedPoint));
        assert!(cmd.modal_dialog().is_none());
        assert_eq!(
            cmd.input_kind(),
            InteractiveInputKind::Number(ocs_plugin_api::host::NumberKind::Real)
        );
        assert!(matches!(cmd.on_text_input("2.5"), CommandStep::NeedPoint));

        // 7. initget 1 keywords + getkword -> SingleToken with inline options prompt
        assert!(cmd.modal_dialog().is_none(), "getkword must not open a dialog");
        assert_eq!(cmd.input_kind(), InteractiveInputKind::SingleToken);
        assert!(
            cmd.prompt().contains("[Red/Green/Blue]"),
            "Expected keyword options in prompt, got {:?}",
            cmd.prompt()
        );
        let final_step = cmd.on_text_input("g");
        match final_step {
            CommandStep::Dispatch(dispatched) => {
                let ticket = dispatched
                    .strip_prefix(FLUSH_OUTPUT_COMMAND)
                    .expect("expected LSPFLUSH dispatch")
                    .trim();
                flush_pending_command_output(&mut mock_host, ticket);
            }
            other => panic!("Expected Dispatch(LSPFLUSH ...), got {:?}", other),
        }
        done_rx.recv().unwrap();

        let out = mock_host.captured_output.lock().unwrap().clone();
        assert!(
            out.iter().any(|l| l.contains("Requires an integer value.")),
            "Expected retry hint for invalid getint in output: {:?}",
            out
        );
        assert!(
            out.iter().any(|l| l.contains("Value must be positive and nonzero.")),
            "Expected retry hint for zero getreal in output: {:?}",
            out
        );
        assert!(
            out.iter().any(|l| l == "RESULT=Hello|Mixed Case Words||7|2.5|Green"),
            "Expected formatted result line in output: {:?}",
            out
        );

        // 8. Starting a command directly with (getstring ...) must start in FreeText with no dialog
        let (worker_tx2, worker_rx2) = std::sync::mpsc::channel();
        let (done_tx2, done_rx2) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::ExecuteCommand {
            lisp_call: "(c:cmdgetstrdirect)".to_string(),
            worker_tx: worker_tx2,
            done: done_tx2,
        });
        let mut mock_host2 = crate::context::DebugHost::new(None);
        let mut cmd2 = loop {
            match worker_rx2.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => task(&mut mock_host2),
                WorkerMsg::Suspended(t) => panic!("unexpected suspend {t}"),
                WorkerMsg::InteractiveStarted(c) => break c,
                WorkerMsg::Finished(r) => panic!("Unexpected early finish: {:?}", r),
            }
        };
        assert!(cmd2.modal_dialog().is_none(), "Direct getstring must not open a dialog");
        assert_eq!(cmd2.input_kind(), InteractiveInputKind::FreeText);
        match cmd2.on_text_input("Direct Hello") {
            CommandStep::Dispatch(dispatched) => {
                let ticket = dispatched
                    .strip_prefix(FLUSH_OUTPUT_COMMAND)
                    .expect("expected LSPFLUSH dispatch")
                    .trim();
                flush_pending_command_output(&mut mock_host2, ticket);
            }
            other => panic!("Expected Dispatch(LSPFLUSH ...), got {:?}", other),
        }
        done_rx2.recv().unwrap();
        let out2 = mock_host2.captured_output.lock().unwrap().clone();
        assert!(
            out2.iter().any(|l| l == "DIRECT=Direct Hello"),
            "Expected DIRECT output, got: {:?}",
            out2
        );
    }

    #[test]
    fn test_text_then_selection_then_point_session_switch() {
        use ocs_plugin_api::host::{CommandStep, InteractiveInputKind};

        let code = r#"
            (defun c:txtselpt (/ r ss p b)
              (setq r (getreal "
Increment: "))
              (setq ss (ssget "_:L" '((0 . "~VIEWPORT"))))
              (setq p (getpoint "
Base: "))
              (setq b (getpoint p "
Second: "))
              (princ (strcat "
TSP=" (rtos r 2 2) "|" (if ss "ss" "nil") "|" (if b "pt" "nil")))
              (princ)
            )
        "#;
        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: code.to_string(),
            resp: tx,
            worker_tx,
        });
        assert!(rx.recv().unwrap().is_ok());

        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::ExecuteCommand {
            lisp_call: "(c:txtselpt)".to_string(),
            worker_tx,
            done: done_tx,
        });
        let mut mock_host = crate::context::DebugHost::new(None);
        let mut cmd = loop {
            match worker_rx.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => task(&mut mock_host),
                WorkerMsg::Suspended(t) => panic!("unexpected suspend {t}"),
                WorkerMsg::InteractiveStarted(c) => break c,
                WorkerMsg::Finished(r) => panic!("Unexpected early finish: {:?}", r),
            }
        };
        // Text step (a getreal: a real number step)
        assert_eq!(
            cmd.input_kind(),
            InteractiveInputKind::Number(ocs_plugin_api::host::NumberKind::Real)
        );
        assert!(!cmd.is_selection_gathering());
        let step = cmd.on_text_input("2");
        assert!(matches!(step, CommandStep::NeedPoint), "text step: {}", step_name(&step));
        // Selection step: the host must now see a selection session
        assert!(cmd.is_selection_gathering(), "reused bridge must switch to Selection mode");
        let step = cmd.on_selection_complete(vec![]);
        assert!(matches!(step, CommandStep::NeedPoint), "sel complete: {}", step_name(&step));
        let step = cmd.on_enter();
        assert!(matches!(step, CommandStep::NeedPoint), "sel enter: {}", step_name(&step));
        // Point step
        assert!(!cmd.is_selection_gathering());
        assert_eq!(cmd.input_kind(), InteractiveInputKind::PointOrText { number: None });
        let step = cmd.on_point([1.0, 1.0, 0.0]);
        assert!(matches!(step, CommandStep::NeedPoint), "point 1: {}", step_name(&step));
        let step = cmd.on_point([2.0, 2.0, 0.0]);
        match step {
            CommandStep::Dispatch(d) => {
                let ticket = d.strip_prefix(FLUSH_OUTPUT_COMMAND).expect("flush").trim().to_string();
                flush_pending_command_output(&mut mock_host, &ticket);
            }
            // With a host sender present (other tests install one) the output is pushed
            // directly and the command ends without an LSPFLUSH dispatch.
            CommandStep::Done => {}
            other => panic!("final: {}", step_name(&other)),
        }
        done_rx.recv().unwrap();
        let out = mock_host.captured_output.lock().unwrap().clone();
        if !out.is_empty() {
            assert!(out.iter().any(|l| l.contains("TSP=2|nil|pt")), "output: {:?}", out);
        }
    }

    #[test]
    fn test_negated_type_filter_keeps_picked_insert_before_base_point() {
        // A command that reads a number, picks objects with a negated type filter and then asks
        // for a base point. The picked INSERT must survive "~VIEWPORT", so the command reaches
        // its base-point prompt instead of ending silently on an empty selection.
        use ocs_plugin_api::host::{CommandStep, Handle, InteractiveInputKind};

        let mut mock_host = crate::context::DebugHost::new(None);
        let ins = Insert::new("FXB", Vector3::new(1.0, 2.0, 0.0));
        let ins_h = mock_host.add_entity(EntityType::Insert(Box::new(ins))).value();
        assert_ne!(ins_h, 0);

        let code = r#"
            (defun c:negfilt (/ r ss p)
              (setq r (getreal "
Increment: "))
              (setq ss (ssget "_:L" '((0 . "~VIEWPORT"))))
              (if ss
                (progn
                  (setq p (getpoint "
Specify base point: "))
                  (princ (strcat "
NEGF=" (itoa (sslength ss)) "|" (if p "pt" "nil"))))
                (princ "
NEGF=empty"))
              (princ)
            )
        "#;
        let (tx, rx) = std::sync::mpsc::channel();
        let (worker_tx, _) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::Eval {
            code: code.to_string(),
            resp: tx,
            worker_tx,
        });
        assert!(rx.recv().unwrap().is_ok());

        let (worker_tx, worker_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let _ = get_task_tx().send(LispTask::ExecuteCommand {
            lisp_call: "(c:negfilt)".to_string(),
            worker_tx,
            done: done_tx,
        });
        let mut cmd = loop {
            match worker_rx.recv().unwrap() {
                WorkerMsg::HostCall(mut task) => task(&mut mock_host),
                WorkerMsg::Suspended(t) => panic!("unexpected suspend {t}"),
                WorkerMsg::InteractiveStarted(c) => break c,
                WorkerMsg::Finished(r) => panic!("Unexpected early finish: {:?}", r),
            }
        };
        let step = cmd.on_text_input("2");
        assert!(matches!(step, CommandStep::NeedPoint), "text step: {}", step_name(&step));
        assert!(cmd.is_selection_gathering());
        let step = cmd.on_selection_complete(vec![Handle::new(ins_h)]);
        assert!(matches!(step, CommandStep::NeedPoint), "sel complete: {}", step_name(&step));
        let step = cmd.on_enter();
        assert!(matches!(step, CommandStep::NeedPoint), "sel enter: {}", step_name(&step));
        // The command must now ask for the base point; before the fix it had ended with an empty set.
        assert!(!cmd.is_selection_gathering());
        assert_eq!(cmd.input_kind(), InteractiveInputKind::PointOrText { number: None });
        let step = cmd.on_point([1.0, 1.0, 0.0]);
        match step {
            CommandStep::Dispatch(d) => {
                let ticket = d.strip_prefix(FLUSH_OUTPUT_COMMAND).expect("flush").trim().to_string();
                flush_pending_command_output(&mut mock_host, &ticket);
            }
            CommandStep::Done => {}
            other => panic!("final: {}", step_name(&other)),
        }
        done_rx.recv().unwrap();
        let out = mock_host.captured_output.lock().unwrap().clone();
        if !out.is_empty() {
            assert!(out.iter().any(|l| l.contains("NEGF=1|pt")), "output: {:?}", out);
        }
    }

    fn step_name(s: &ocs_plugin_api::host::CommandStep) -> &'static str {
        use ocs_plugin_api::host::CommandStep as C;
        match s {
            C::NeedPoint => "NeedPoint",
            C::Done => "Done",
            C::Cancel => "Cancel",
            C::Dispatch(_) => "Dispatch",
            _ => "Other",
        }
    }
    /// A picked point turned into a cell, then the cell filled: numbering routines do this.
    #[test]
    fn table_cell_found_under_a_point() {
        let mut host = crate::context::DebugHost::new(None);
        let code = r#"
          (vl-load-com)
          (setq ln (entmakex '((0 . "LINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0))))
          (setq ms (vla-get-ModelSpace (vla-get-Document (vlax-ename->vla-object ln))))
          (setq tb (vla-AddTable ms (vlax-3d-point 10 20 0) 4 3 6.0 13.0))
          (vla-SetRowHeight tb 0 8)
          (vla-MergeCells tb 2 3 0 0)
          (setq up (vlax-3d-point '(0 0 1)))
          (defun hit (x y / row col)
            (list (vla-HitTest tb (vlax-3d-point x y 0) up 'row 'col) row col))
          (defun show (k v) (princ (strcat k "=" (vl-prin1-to-string v))) (terpri))
          (show "TITLE" (hit 15 18))
          (show "MID" (hit 30 10))
          (show "MERGED" (hit 12 -3))
          (show "OUT" (list (hit 60 0) (hit 5 10) (hit 15 21)))
          (setq row nil col nil)
          (if (= (vla-HitTest tb (vlax-3d-point 40 2 0) up 'row 'col) :vlax-true)
            (vla-SetText tb row col "N1"))
          (show "SET" (list row col (vla-GetText tb 2 2)))
          (show "CAN" (vlax-method-applicable-p tb 'HitTest))
          (show "BAD" (vl-catch-all-error-p (vl-catch-all-apply 'vla-HitTest (list tb '(1 1 0) up 'row))))
        "#;
        eval_lisp_expr(code, &mut host);
        let out = host.captured_output.lock().unwrap().join("");
        for want in [
            "TITLE=(:vlax-true 0 0)",
            "MID=(:vlax-true 1 1)",
            "MERGED=(:vlax-true 2 0)",
            "OUT=((:vlax-false nil nil) (:vlax-false nil nil) (:vlax-false nil nil))",
            "SET=(2 2 \"N1\")",
            "CAN=T",
            "BAD=T",
        ] {
            assert!(out.contains(want), "missing {want} in:
{out}");
        }
    }

    /// The colour dialogs turn colour numbers and RGB values into each other with the drawing's table.
    #[test]
    fn colour_numbers_and_rgb_agree() {
        let bridge = OpenCadRustBridge::new();
        assert_eq!(bridge.aci_rgb(1), Some([255, 0, 0]));
        assert_eq!(bridge.aci_rgb(5), Some([0, 0, 255]));
        assert_eq!(bridge.nearest_aci([255, 0, 0]), Some(1));
        assert_eq!(bridge.nearest_aci([0, 0, 250]), Some(5));
        for index in 1..=255u8 {
            let rgb = bridge.aci_rgb(index).expect("every number has an RGB");
            let back = bridge.nearest_aci(rgb).expect("every RGB has a number");
            assert_eq!(bridge.aci_rgb(back), Some(rgb), "{index} -> {rgb:?} -> {back}");
        }
    }

    /// Every AcCellAlignment name is bound: a routine aligning its count
    /// column with acMiddleRight used to fail on the unbound name.
    #[test]
    fn table_cell_alignment_names() {
        let mut host = crate::context::DebugHost::new(None);
        let code = r#"
          (vl-load-com)
          (setq ln (entmakex '((0 . "LINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0))))
          (setq ms (vla-get-ModelSpace (vla-get-Document (vlax-ename->vla-object ln))))
          (setq tb (vla-AddTable ms (vlax-3d-point 0 0 0) 4 2 8.0 50.0))
          (vla-SetText tb 2 0 "LINE")
          (vla-SetText tb 2 1 "1")
          (vla-SetCellAlignment tb 2 0 acMiddleLeft)
          (vla-SetCellAlignment tb 2 1 acMiddleRight)
          (princ (strcat "ALIGN=" (vl-prin1-to-string
            (list (vla-GetCellAlignment tb 2 0) (vla-GetCellAlignment tb 2 1)
                  acTopLeft acTopCenter acTopRight acMiddleCenter
                  acBottomLeft acBottomCenter acBottomRight))))
        "#;
        eval_lisp_expr(code, &mut host);
        let out = host.captured_output.lock().unwrap().join("");
        assert!(out.contains("ALIGN=(4 6 1 2 3 5 7 8 9)"), "{out}");
    }

    /// A table made and filled the way parts-list routines do it.
    #[test]
    fn test_vla_table_made_and_filled() {
        use ocs_plugin_api::host::codec::entities::table::CellStylePropertyFlags as Prop;
        let mut host = crate::context::DebugHost::new(None);
        let code = r#"
          (vl-load-com)
          (setq ln (entmakex '((0 . "LINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0))))
          (setq ms (vla-get-ModelSpace (vla-get-Document (vlax-ename->vla-object ln))))
          (setq tb (vla-AddTable ms (vlax-3d-point 10 20 0) 4 3 6.0 13.0))
          (vla-put-RegenerateTableSuppressed tb :vlax-true)
          (vla-put-VertCellMargin tb 0.5)
          (vla-put-HorzCellMargin tb 0.25)
          (vla-SetRowHeight tb 0 8)
          (vla-SetColumnWidth tb 2 20.0)
          (vla-SetTextHeight tb 1 2.0)
          (vla-SetCellTextStyle tb 2 1 "standard")
          (vla-SetCellTextHeight tb 2 1 3.0)
          (vla-SetCellAlignment tb 2 1 5)
          (vla-MergeCells tb 2 3 0 0)
          (vla-SetText tb 0 0 "Title")
          (vla-SetText tb 2 1 "x")
          (vla-put-RegenerateTableSuppressed tb :vlax-false)
          (defun show (k v) (princ (strcat k "=" (vl-prin1-to-string v))) (terpri))
          (show "NAME" (vla-get-ObjectName tb))
          (show "SIZE" (list (vla-get-Rows tb) (vla-get-Columns tb) (vla-get-Width tb) (vla-get-Height tb)))
          (show "MARGIN" (list (vla-get-VertCellMargin tb) (vla-get-HorzCellMargin tb)))
          (show "TEXT" (list (vla-GetText tb 0 0) (vla-GetText tb 2 1) (vla-GetText tb 3 2)))
          (show "ROW" (list (vla-GetRowHeight tb 0) (vla-GetRowHeight tb 1) (vla-GetColumnWidth tb 2)))
          (show "KIND" (list (vla-GetTextHeight tb 1) (vla-GetTextStyle tb 1)))
          (vla-SetCellAlignment tb 2 2 3)
          (show "ALIGN" (list (vla-GetCellAlignment tb 2 1) (vla-GetCellAlignment tb 2 2)))
          (show "STYLE" (vla-get-StyleName tb))
          (show "SEL" (sslength (ssget "_X" '((0 . "ACAD_TABLE")))))
          (show "CAN" (list (vlax-method-applicable-p tb 'SetText) (vlax-method-applicable-p tb 'Rotate)
                            (vlax-property-available-p tb 'Width) (vlax-property-available-p tb 'Width T)))
          (defun bad (f a) (vl-catch-all-error-p (vl-catch-all-apply f a)))
          (show "BAD" (list (bad 'vla-SetText (list tb 4 0 "x")) (bad 'vla-SetCellTextStyle (list tb 0 0 "none"))
                            (bad 'vla-MergeCells (list tb 0 0 0 3)) (bad 'vla-AddTable (list ms '(0 0 0) 0 1 1 1))))
          (show "CTS" (list (getvar "CTABLESTYLE") (bad 'setvar '("CTABLESTYLE" "none")) (getvar "CTABLESTYLE")
                            (progn (setvar "CTABLESTYLE" "standard") (getvar "CTABLESTYLE"))))
          (vla-Move tb '(0 0 0) '(5 0 0))
          (show "AT" (vlax-get tb 'InsertionPoint))
        "#;
        eval_lisp_expr(code, &mut host);
        let out = host.captured_output.lock().unwrap().join("");
        for want in [
            "NAME=\"AcDbTable\"",
            "SIZE=(4 3 46.0 26.0)",
            "MARGIN=(0.5 0.25)",
            "TEXT=(\"Title\" \"x\" \"\")",
            "ROW=(8.0 6.0 20.0)",
            "KIND=(2.0 \"Standard\")",
            "ALIGN=(5 3)",
            "STYLE=\"Standard\"",
            "SEL=1",
            "CAN=(T nil T nil)",
            "BAD=(T T T T)",
            "CTS=(\"Standard\" T \"Standard\" \"Standard\")",
            "AT=(15.0 20.0 0.0)",
        ] {
            assert!(out.contains(want), "missing {want} in:\n{out}");
        }

        let table = host
            .document()
            .entities()
            .find_map(|e| match e {
                EntityType::Table(t) => Some(t),
                _ => None,
            })
            .expect("a table");
        let merged: Vec<_> = table
            .canonical_merged_ranges()
            .iter()
            .map(|r| (r.top_row, r.left_col, r.bottom_row, r.right_col))
            .collect();
        assert!(merged.contains(&(0, 0, 0, 2)), "the title row spans the table: {merged:?}");
        assert!(merged.contains(&(2, 0, 3, 0)), "rows 2-3 of column 0: {merged:?}");
        let style = table.cell(2, 1).and_then(|c| c.style.as_ref()).expect("a cell style");
        assert!(style.property_flags.contains(Prop::TEXT_STYLE | Prop::TEXT_HEIGHT | Prop::ALIGNMENT));
        assert_eq!((style.text_height, style.alignment, style.text_style_name.as_str()), (3.0, 5, "Standard"));
        let heights: Vec<bool> = table
            .rows
            .iter()
            .map(|r| r.style.as_ref().is_some_and(|s| s.text_height == 2.0 && s.sets(Prop::TEXT_HEIGHT)))
            .collect();
        assert_eq!(heights, [false, false, true, true], "data rows only");
    }

    #[test]
    fn entmake_gives_nil_for_a_list_that_makes_no_entity() {
        let mut host = crate::context::DebugHost::new(None);
        let ok = eval_lisp_expr(
            r#"(princ (list
                 (entmake '((0 . "FOO")))
                 (entmakex '((0 . "LINE") (10 0.0 0.0 0.0)))
                 (entmake '((0 . "TEXT") (10 0.0 0.0 0.0) (40 . 1.0)))
                 (entmake '((0 . "LINE") (6 . "NOSUCHLT") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0)))
                 (entmake '((0 . "LINE") (7 . "NOSUCHSTYLE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0)))
                 (entmake '((0 . "LINE") (8 . "a*b") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0)))
                 (entmake '((0 . "LINE") (62 . 300) (10 0.0 0.0 0.0) (11 1.0 0.0 0.0)))
                 (entmake '((0 . "INSERT") (2 . "NOSUCHBLOCK") (10 0.0 0.0 0.0)))
                 (entmake '((0 . "INSERT") (2 . "*Model_Space") (10 0.0 0.0 0.0)))
                 (entmake '((0 . "ENDBLK")))))
               (terpri)
               (entmake '((0 . "BLOCK") (2 . "EMOK") (70 . 0) (10 0.0 0.0 0.0)))
               (entmake '((0 . "POINT") (10 0.0 0.0 0.0)))
               (princ (list (entmake '((0 . "ENDBLK")))
                 (type (entmakex '((0 . "INSERT") (2 . "emok") (10 1.0 1.0 0.0))))
                 (type (entmakex '((0 . "LINE") (6 . "ByLayer") (62 . 256) (7 . "standard") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0))))))
               (terpri)
               (entmake '((0 . "BLOCK") (2 . "EMBAD") (70 . 0) (10 0.0 0.0 0.0)))
               (entmake '((0 . "POINT") (10 0.0 0.0 0.0)))
               (entmake '((0 . "INSERT") (2 . "NOSUCH2") (10 0.0 0.0 0.0)))
               (entmake '((0 . "POINT") (10 1.0 0.0 0.0)))
               (princ (list (entmake '((0 . "ENDBLK"))) (tblsearch "BLOCK" "EMBAD")))"#,
            &mut host,
        );
        let out = host.captured_output.lock().unwrap().join("");
        assert!(ok, "{out}");
        assert!(out.contains("(nil nil nil nil nil nil nil nil nil nil)"), "{out}");
        assert!(out.contains("(\"EMOK\" ENAME ENAME)"), "{out}");
        assert!(out.contains("(nil nil)"), "the failed INSERT drops the open block: {out}");
    }

    #[test]
    fn multileader_content_read_and_changed_through_activex() {
        use ocs_plugin_api::host::codec::entities::{BlockAttribute, MultiLeader};
        let mut host = crate::context::DebugHost::new(None);
        let made = eval_lisp_expr(
            r#"(entmake '((0 . "BLOCK") (2 . "TAG2") (70 . 2) (10 0.0 0.0 0.0)))
               (entmake '((0 . "ATTDEF") (8 . "0") (10 0.0 0.0 0.0) (40 . 1.0) (1 . "A") (2 . "NO") (3 . "No") (70 . 0)))
               (entmake '((0 . "ATTDEF") (8 . "0") (10 0.0 -2.0 0.0) (40 . 1.0) (1 . "B") (2 . "ROW") (3 . "Row") (70 . 0)))
               (entmake '((0 . "ENDBLK")))"#,
            &mut host,
        );
        assert!(made, "{:?}", host.captured_output.lock().unwrap());
        let record = host.document().block_records.get("TAG2").expect("block TAG2").handle;
        let no = host
            .document()
            .entities()
            .find_map(|e| match e {
                EntityType::AttributeDefinition(a) if a.tag == "NO" => Some(a.common.handle),
                _ => None,
            })
            .expect("ATTDEF NO");
        let mut block_leader = MultiLeader::new();
        block_leader.set_block_content(record, Vector3::new(5.0, 5.0, 0.0));
        let mut value = BlockAttribute::new("1");
        value.attribute_definition_handle = Some(no);
        block_leader.block_attributes.push(value);
        let block_leader = host.add_entity(EntityType::MultiLeader(Box::new(block_leader)));
        let text_leader = MultiLeader::with_text("P1", Vector3::new(9.0, 0.0, 0.0), vec![Vector3::ZERO]);
        let text_leader = host.add_entity(EntityType::MultiLeader(Box::new(text_leader)));

        // As a numbering routine does it: find the attributes of the content block, then set them.
        let code = format!(
            r#"(setq b (vlax-ename->vla-object (handent "{:X}")) t1 (vlax-ename->vla-object (handent "{:X}")))
               (setq ids nil tags nil)
               (vlax-for sub (vla-item (vla-get-blocks (vla-get-document b))
                                       (vla-get-contentblockname b))
                 (if (= "AcDbAttributeDefinition" (vla-get-objectname sub))
                   (if (vlax-property-available-p sub 'objectid32)
                     (setq ids (cons (vla-get-objectid32 sub) ids) tags (cons (vla-get-tagstring sub) tags)))))
               (setq ids (reverse ids))
               (princ (list "READ" (cdr (assoc 0 (entget (vlax-vla-object->ename b))))
                            (vla-get-objectname b) (= acblockcontent (vla-get-contenttype b))
                            (vla-get-contentblockname b) (reverse tags)
                            (vla-getblockattributevalue32 b (car ids)) (vla-getblockattributevalue b (cadr ids))
                            (vlax-method-applicable-p b 'setblockattributevalue32)
                            (= acmtextcontent (vla-get-contenttype t1)) (vla-get-textstring t1)))
               (terpri)
               (vla-setblockattributevalue32 b (car ids) "17")
               (vla-setblockattributevalue b (cadr ids) "C")
               (vla-put-textstring t1 "P2")
               (princ (list "BAD" (vl-catch-all-error-p (vl-catch-all-apply 'vla-put-textstring (list b "x")))
                            (vl-catch-all-error-p (vl-catch-all-apply 'vla-setblockattributevalue (list t1 (car ids) "x")))))
               (terpri)"#,
            block_leader.value(),
            text_leader.value()
        );
        let ok = eval_lisp_expr(&code, &mut host);
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(ok, "{out}");
        assert!(
            out.contains(r#"("READ" "MULTILEADER" "AcDbMLeader" T "TAG2" ("NO" "ROW") "1" "B" T T "P1")"#),
            "{out}"
        );
        assert!(out.contains(r#"("BAD" T T)"#), "{out}");
        let Some(EntityType::MultiLeader(ml)) = host.document().get_entity(block_leader) else {
            panic!("block multileader gone");
        };
        let values: Vec<_> = ml.block_attributes.iter().map(|a| (a.index, a.text.as_str())).collect();
        assert_eq!(values, [(0, "17"), (1, "C")]);
        let Some(EntityType::MultiLeader(ml)) = host.document().get_entity(text_leader) else {
            panic!("text multileader gone");
        };
        assert_eq!(ml.text(), Some("P2"));
    }

    #[test]
    fn attdef_made_read_changed_and_used_in_a_block() {
        use ocs_plugin_api::host::codec::entities::{HorizontalAlignment, VerticalAlignment};
        let mut host = crate::context::DebugHost::new(None);
        let code = r#"
          (setq e (entmakex '((0 . "ATTDEF") (8 . "0") (10 1.0 2.0 0.0) (11 1.0 2.0 0.0) (40 . 0.25) (1 . "0")
                              (2 . "IDX") (3 . "Panel index") (70 . 0) (72 . 1) (74 . 2))))
          (setq o (vlax-ename->vla-object e) g (entget e))
          (princ (list "GET" (cdr (assoc 0 g)) (cdr (assoc 2 g)) (cdr (assoc 3 g)) (cdr (assoc 1 g)) (cdr (assoc 280 g)))) (terpri)
          (entmod (subst '(3 . "Number") (assoc 3 g) g))
          (vla-put-LockPosition o :vlax-true)
          (vla-put-Invisible o :vlax-true)
          (vla-put-TextString o "7")
          (vla-Move o '(0.0 0.0 0.0) '(10.0 0.0 0.0))
          (vla-Rotate o '(11.0 2.0 0.0) 0.5)
          (vla-ScaleEntity o '(11.0 2.0 0.0) 2.0)
          (princ (list "SS" (sslength (ssget "_X" '((0 . "ATTDEF") (2 . "IDX")))))) (terpri)
          (princ (list "BAD" (entmake
                   '((0 . "ATTDEF") (10 0.0 0.0 0.0) (40 . 1.0) (1 . "") (2 . "A B") (3 . ""))))) (terpri)
          (entmake '((0 . "BLOCK") (2 . "ATB") (70 . 2) (10 0.0 0.0 0.0)))
          (entmake '((0 . "ATTDEF") (8 . "0") (10 0.0 0.0 0.0) (40 . 1.0) (1 . "") (2 . "PWR") (3 . "Power") (70 . 1)))
          (princ (list "END" (entmake '((0 . "ENDBLK"))))) (terpri)
        "#;
        let ok = eval_lisp_expr(code, &mut host);
        assert!(ok, "{:?}", host.captured_output.lock().unwrap());
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(
            out.contains(r#"("GET" "ATTDEF" "IDX" "Panel index" "0" 0)"#),
            "{out}"
        );
        assert!(out.contains(r#"("SS" 1)"#), "{out}");
        assert!(out.contains(r#"("BAD" nil)"#), "{out}");
        assert!(out.contains(r#"("END" "ATB")"#), "{out}");
        // DebugHost keeps the copies the block is made from, so look them up by tag.
        let def = |tag: &str| {
            host.document()
                .entities()
                .find_map(|e| match e {
                    EntityType::AttributeDefinition(a) if a.tag == tag => Some(a.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("no ATTDEF {tag}"))
        };
        let in_block = def("PWR");
        assert!(in_block.flags.invisible && in_block.prompt == "Power");
        let a = def("IDX");
        assert_eq!(
            (a.tag.as_str(), a.prompt.as_str(), a.default_value.as_str()),
            ("IDX", "Number", "7")
        );
        assert!(a.lock_position && a.flags.invisible && !a.flags.constant);
        assert_eq!(a.horizontal_alignment, HorizontalAlignment::Center);
        assert_eq!(a.vertical_alignment, VerticalAlignment::Middle);
        let at = a.alignment_point;
        assert!(
            (at.x - 11.0).abs() < 1e-9 && (at.y - 2.0).abs() < 1e-9,
            "{at:?}"
        );
        assert_eq!((a.height, a.rotation, a.oblique_angle), (0.5, 0.5, 0.0));
    }

    #[test]
    fn test_insert_attributes_entget_entnext_seqend_entmod() {
        use ocs_plugin_api::host::codec::entities::AttributeEntity;
        let mut host = crate::context::DebugHost::new(None);
        let mut ins = Insert::new("FXB", Vector3::new(1.0, 2.0, 0.0));
        for (tag, val, h) in [("TAG1", "v1", 0x7001u64), ("TAG2", "v2", 0x7002u64)] {
            let mut a = AttributeEntity::new(tag.to_string(), val.to_string());
            a.common.handle = Handle::new(h);
            a.insertion_point = Vector3::new(3.0, 4.0, 0.0);
            a.height = 2.5;
            a.text_style = "Standard".to_string();
            ins.attributes.push(a);
        }
        let ins_h = host.add_entity(EntityType::Insert(Box::new(ins))).value();
        assert_ne!(ins_h, 0);
        let hex = |h: u64| format!("{:X}", h);
        let code = r#"
          (setq i (entnext))
          (setq gi (entget i))
          (princ (strcat "I66=" (if (assoc 66 gi) (itoa (cdr (assoc 66 gi))) "none"))) (terpri)
          (setq a1 (entnext i))
          (setq g1 (entget a1))
          (princ (strcat "A1=" (cdr (assoc 0 g1)) "/" (cdr (assoc 2 g1)) "/" (cdr (assoc 1 g1)) "/" (cdr (assoc 7 g1)))) (terpri)
          (princ (strcat "A1own=" (if (assoc 330 g1) "yes" "no"))) (terpri)
          (setq a2 (entnext a1))
          (princ (strcat "A2=" (cdr (assoc 0 (entget a2))) "/" (cdr (assoc 2 (entget a2))))) (terpri)
          (setq sq (entnext a2))
          (princ (strcat "SQ=" (cdr (assoc 0 (entget sq))))) (terpri)
          (princ (strcat "AFTER=" (if (entnext sq) "more" "end"))) (terpri)
          (entmod (subst (cons 1 "NEW") (assoc 1 g1) g1))
          (entupd i)
          (princ (strcat "MOD=" (cdr (assoc 1 (entget a1))))) (terpri)
        "#;
        assert!(eval_lisp_expr(code, &mut host));
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(out.contains("I66=1"), "INSERT lacks 66: {out}");
        assert!(out.contains("A1=ATTRIB/TAG1/v1/Standard"), "ATTRIB dxf: {out}");
        assert!(out.contains("A1own=yes"), "ATTRIB lacks owner: {out}");
        assert!(out.contains("A2=ATTRIB/TAG2"), "second ATTRIB: {out}");
        assert!(out.contains("SQ=SEQEND"), "no SEQEND: {out}");
        assert!(out.contains("AFTER=end"), "chain continues past SEQEND: {out}");
        assert!(out.contains("MOD=NEW"), "entmod group 1 not applied: {out}");
        let _ = hex(ins_h);
    }

    #[test]
    fn test_insert_attributes_real_host_shape_flat_orphan_attrib() {
        // The real host lists the INSERT with nested attributes of handle 0 and, after it, a flat
        // ATTRIB owned by model space. entnext/entget/entmod must still follow the INSERT chain.
        use ocs_plugin_api::host::codec::entities::AttributeEntity;
        let mut host = crate::context::DebugHost::new(None);
        let mut ins = Insert::new("FXB", Vector3::new(1.0, 2.0, 0.0));
        let mut nested = AttributeEntity::new("TAG1".to_string(), "v1".to_string());
        nested.height = 2.5;
        nested.text_style = "Standard".to_string();
        ins.attributes.push(nested);
        let ins_h = host.add_entity(EntityType::Insert(Box::new(ins))).value();
        let mut flat = AttributeEntity::new("TAG1".to_string(), "v1".to_string());
        flat.height = 2.5;
        flat.text_style = "Standard".to_string();
        let flat_h = host.add_entity(EntityType::AttributeEntity(Box::new(flat))).value();
        assert_ne!(ins_h, 0);
        assert_ne!(flat_h, 0);
        let code = r#"
          (setq i (entnext))
          (setq a1 (entnext i))
          (setq g1 (entget a1))
          (princ (if (equal (cdr (assoc 330 g1)) i) "OWN=INS" "OWN=other")) (terpri)
          (setq sq (entnext a1))
          (princ (strcat "SQ=" (if sq (cdr (assoc 0 (entget sq))) "nil"))) (terpri)
          (princ (strcat "AFTER=" (if (and sq (entnext sq)) "more" "end"))) (terpri)
          (entmod (subst (cons 1 "NEW") (assoc 1 g1) g1))
          (princ (strcat "MOD=" (cdr (assoc 1 (entget a1))))) (terpri)
        "#;
        assert!(eval_lisp_expr(code, &mut host));
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(out.contains("OWN=INS"), "330 is not the INSERT: {out}");
        assert!(out.contains("SQ=SEQEND"), "no SEQEND after the ATTRIB: {out}");
        assert!(out.contains("AFTER=end"), "chain continues past SEQEND: {out}");
        assert!(out.contains("MOD=NEW"), "entmod not visible through entget: {out}");
        // The edit must land inside the INSERT, which is what the host keeps.
        let doc_ins = host.document().get_entity(Handle::new(ins_h)).cloned();
        match doc_ins {
            Some(EntityType::Insert(i)) => assert_eq!(i.attributes[0].value, "NEW", "nested attribute not updated"),
            _ => panic!("INSERT missing"),
        }
        // The flat ATTRIB the host also lists is its stored copy and has to carry the edit too.
        match host.document().get_entity(Handle::new(flat_h)).cloned() {
            Some(EntityType::AttributeEntity(a)) => assert_eq!(a.value, "NEW", "flat ATTRIB not updated"),
            _ => panic!("flat ATTRIB missing"),
        }
    }

    #[test]
    fn test_vla_attributes_and_text_properties() {
        use ocs_plugin_api::host::codec::entities::AttributeEntity;
        use ocs_plugin_api::host::codec::tables::BlockRecord;
        let mut host = crate::context::DebugHost::new(None);
        let mut ins = Insert::new("*U7", Vector3::new(1.0, 2.0, 0.0));
        for (tag, value) in [("IDX", "1"), ("NAME", "a")] {
            let mut a = AttributeEntity::new(tag.to_string(), value.to_string());
            a.height = 2.5;
            a.text_style = "Standard".to_string();
            a.insertion_point = Vector3::new(4.0, 5.0, 0.0);
            ins.attributes.push(a);
        }
        let ins_h = host.add_entity(EntityType::Insert(Box::new(ins))).value();
        host.add_entity(EntityType::Insert(Box::new(Insert::new("PLAIN", Vector3::new(0.0, 0.0, 0.0)))));
        {
            let doc = host.document_mut();
            let mut original = BlockRecord::new("DOOR");
            original.handle = doc.allocate_handle();
            let mut copy = BlockRecord::new("*U7");
            copy.handle = doc.allocate_handle();
            let mut tag = ExtendedDataRecord::new("AcDbBlockRepBTag");
            tag.values.push(XDataValue::Handle(original.handle));
            doc.set_object_xdata_record(copy.handle, tag);
            doc.block_records.add(original).unwrap();
            doc.block_records.add(copy).unwrap();
        }
        let code = r#"
          (setq i (vlax-ename->vla-object (entnext))
                al (vlax-invoke i 'GetAttributes)
                a (cadr al))
          (defun show (k v) (princ (strcat k "=" (vl-prin1-to-string v))) (terpri))
          (show "TAGS" (mapcar 'vla-get-TagString al))
          (show "VALUES" (mapcar 'vla-get-TextString al))
          (show "TYPE" (vla-get-ObjectName a))
          (show "NAMES" (list (vla-get-Name i) (vla-get-EffectiveName i)))
          (show "HAS" (= :vlax-true (vla-get-HasAttributes i)))
          (show "AVAIL" (list (vlax-property-available-p i 'EffectiveName)
                              (vlax-property-available-p a 'TagString t)
                              (vlax-method-applicable-p i 'GetAttributes)
                              (vlax-method-applicable-p a 'GetAttributes)))
          (vla-put-TextString a "b")
          (vla-put-Alignment a acAlignmentMiddleCenter)
          (show "KEPT" (vla-get-TextAlignmentPoint a))
          (vla-put-TextAlignmentPoint a (vlax-3d-point 14 5 0))
          (show "ATT" (list (vla-get-TextString a) (vla-get-Alignment a) (vla-get-InsertionPoint a)))

          (setq tx (vlax-ename->vla-object
                     (entmakex '((0 . "TEXT") (10 1.0 1.0 0.0) (40 . 2.0) (1 . "t")))))
          (show "LEFT" (vl-catch-all-error-p
                         (vl-catch-all-apply 'vla-put-TextAlignmentPoint (list tx '(9.0 9.0 0.0)))))
          (vla-put-Alignment tx acAlignmentMiddleLeft)
          (vla-put-TextAlignmentPoint tx '(3.0 4.0 0.0))
          (vla-put-ScaleFactor tx 0.8)
          (show "TEXT" (list (vla-get-Alignment tx) (cdr (assoc 72 (entget (vlax-vla-object->ename tx))))
                             (cdr (assoc 73 (entget (vlax-vla-object->ename tx))))
                             (vla-get-TextAlignmentPoint tx) (vla-get-ScaleFactor tx) (vla-get-StyleName tx)))

          (setq mt (vla-AddMText (vla-get-ModelSpace (vla-get-Document tx)) '(0.0 0.0 0.0) 30.0 "m"))
          (vla-put-AttachmentPoint mt acAttachmentPointMiddleCenter)
          (show "MTEXT" (list (vla-get-Width mt) (vla-get-AttachmentPoint mt)))
        "#;
        assert!(eval_lisp_expr(code, &mut host), "{:?}", host.captured_output.lock().unwrap());
        let out = host.captured_output.lock().unwrap().join("|");
        for want in [
            r#"TAGS=("IDX" "NAME")"#,
            r#"VALUES=("1" "a")"#,
            r#"TYPE="AcDbAttribute""#,
            r#"NAMES=("*U7" "DOOR")"#,
            "HAS=T",
            "AVAIL=(T T T nil)",
            "KEPT=(4.0 5.0 0.0)",
            r#"ATT=("b" 10 (14.0 5.0 0.0))"#,
            "LEFT=T",
            r#"TEXT=(9 0 2 (3.0 4.0 0.0) 0.8 "Standard")"#,
            "MTEXT=(30.0 5)",
        ] {
            assert!(out.contains(want), "missing {want}: {out}");
        }
        match host.document().get_entity(Handle::new(ins_h)) {
            Some(EntityType::Insert(i)) => assert_eq!(i.attributes[1].value, "b"),
            _ => panic!("INSERT missing"),
        }
    }

    #[test]
    fn test_entmake_insert_with_attribs_seqend_creates_copy() {
        use ocs_plugin_api::host::codec::entities::AttributeEntity;
        let mut host = crate::context::DebugHost::new(None);
        let mut ins = Insert::new("FXB", Vector3::new(1.0, 2.0, 0.0));
        let mut a = AttributeEntity::new("TAG1".to_string(), "v1".to_string());
        a.height = 2.5;
        a.text_style = "Standard".to_string();
        ins.attributes.push(a);
        host.add_entity(EntityType::Insert(Box::new(ins)));
        let code = r#"
          (entmake '((0 . "BLOCK") (2 . "FXB") (70 . 2) (10 0.0 0.0 0.0)))
          (entmake '((0 . "POINT") (10 0.0 0.0 0.0)))
          (entmake '((0 . "ENDBLK")))
          (setq i (entnext))
          (setq g (entget i))
          (setq n (entmakex g))
          (princ (strcat "N=" (if n "ename" "nil"))) (terpri)
          (setq a1 (entnext i))
          (setq ga (entget a1))
          (setq na (entmakex ga))
          (princ (strcat "NA=" (if na "ename" "nil"))) (terpri)
          (setq sq (entnext a1))
          (setq ns (entmakex (entget sq)))
          (princ (strcat "NS=" (if ns "ename" "nil"))) (terpri)
        "#;
        assert!(eval_lisp_expr(code, &mut host));
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(out.contains("N=ename"), "INSERT(66 . 1) not accepted: {out}");
        assert!(out.contains("NS=ename"), "SEQEND did not commit: {out}");
        let inserts: Vec<_> = host
            .document()
            .entities()
            .filter_map(|e| match e { EntityType::Insert(i) => Some(i.clone()), _ => None })
            .collect();
        let with_attr = inserts.iter().filter(|i| i.attributes.len() == 1 && i.attributes[0].tag == "TAG1").count();
        assert!(with_attr >= 2, "copy with its attribute missing, inserts={}: {out}", inserts.len());
    }

    /// The stand-in handle an entmake gets inside an open BLOCK must not be read
    /// as a dynamic-block property by the ActiveX layer.
    #[test]
    fn test_pending_stand_in_handle_is_not_a_dynamic_property() {
        let mut host = crate::context::DebugHost::new(None);
        let code = r#"
          (setq s (entmakex '((0 . "BLOCK") (2 . "STANDIN") (70 . 0) (10 0.0 0.0 0.0))))
          (setq o (vlax-ename->vla-object s))
          (setq r (vl-catch-all-apply 'vla-move (list o (vlax-3d-point 0 0 0) (vlax-3d-point 1 0 0))))
          (princ (strcat "MSG=" (if (vl-catch-all-error-p r) (vl-catch-all-error-message r) "ok"))) (terpri)
          (entmake '((0 . "ENDBLK")))
        "#;
        assert!(eval_lisp_expr(code, &mut host));
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(out.contains("MSG="), "no result: {out}");
        assert!(!out.contains("DynamicBlockReferenceProperty"), "stand-in read as a property: {out}");
    }

    /// Vla-copy of an INSERT that carries attributes copies the attributes and
    /// closes the sequence, so a later entmake is an ordinary one.
    #[test]
    fn test_vla_copy_of_attributed_insert_closes_sequence() {
        use ocs_plugin_api::host::codec::entities::AttributeEntity;
        let mut host = crate::context::DebugHost::new(None);
        let mut ins = Insert::new("FXB", Vector3::new(1.0, 2.0, 0.0));
        let mut a = AttributeEntity::new("TAG1".to_string(), "v1".to_string());
        a.height = 2.5;
        a.text_style = "Standard".to_string();
        ins.attributes.push(a);
        host.add_entity(EntityType::Insert(Box::new(ins)));
        let code = r#"
          (entmake '((0 . "BLOCK") (2 . "FXB") (70 . 2) (10 0.0 0.0 0.0)))
          (entmake '((0 . "POINT") (10 0.0 0.0 0.0)))
          (entmake '((0 . "ENDBLK")))
          (setq o (vlax-ename->vla-object (entnext)))
          (setq c (vla-copy o))
          (princ (strcat "COPY=" (if c "obj" "nil"))) (terpri)
          (setq r (vl-catch-all-apply 'vla-move (list c (vlax-3d-point 0 0 0) (vlax-3d-point 1 0 0))))
          (princ (strcat "MOVE=" (if (vl-catch-all-error-p r) (vl-catch-all-error-message r) "ok"))) (terpri)
          (setq l (entmakex '((0 . "LINE") (10 0.0 0.0 0.0) (11 5.0 0.0 0.0))))
          (princ (strcat "LINE=" (if l "ename" "nil"))) (terpri)
        "#;
        assert!(eval_lisp_expr(code, &mut host));
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(out.contains("COPY=obj"), "copy failed: {out}");
        assert!(out.contains("MOVE=ok"), "the copy is not a real entity: {out}");
        assert!(out.contains("LINE=ename"), "entmake after the copy failed: {out}");
        let inserts: Vec<_> = host
            .document()
            .entities()
            .filter_map(|e| match e { EntityType::Insert(i) => Some(i.clone()), _ => None })
            .collect();
        let with_attr = inserts.iter().filter(|i| i.attributes.len() == 1 && i.attributes[0].tag == "TAG1").count();
        assert_eq!(with_attr, 2, "copy lacks its attribute, inserts={}: {out}", inserts.len());
        let lines = host.document().entities().filter(|e| matches!(e, EntityType::Line(_))).count();
        assert_eq!(lines, 1, "LINE not drawn: {out}");
    }

    /// `(entmake)` drops an open BLOCK: what is made next goes into the drawing.
    #[test]
    fn entmake_without_a_list_drops_the_open_block() {
        let mut host = crate::context::DebugHost::new(None);
        let code = r#"
          (entmake '((0 . "BLOCK") (2 . "LEFTBLK") (70 . 0) (10 0.0 0.0 0.0)))
          (entmake)
          (princ (strcat "LINE=" (if (entmake '((0 . "LINE") (10 0.0 0.0 0.0) (11 5.0 0.0 0.0))) "made" "nil")))
          (princ (strcat " END=" (if (entmake '((0 . "ENDBLK"))) "made" "nil"))) (terpri)
        "#;
        assert!(eval_lisp_expr(code, &mut host));
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(out.contains("LINE=made") && out.contains("END=nil"), "{out}");
        let lines = host.document().entities().filter(|e| matches!(e, EntityType::Line(_))).count();
        assert_eq!(lines, 1, "{out}");
    }

    /// A command of AUTOLOAD can be typed before its file is read. A load without a window goes
    /// on after an ALERT.
    #[test]
    fn autoload_registers_its_commands_and_alert_does_not_end_a_load() {
        let file = std::env::temp_dir().join(format!("ocs_autoload_alert_{}.lsp", std::process::id()));
        std::fs::write(
            &file,
            "(alert \"Loaded\")\n(autoload \"no_such_file\" '(\"ALOADSTUB\"))\n(defun c:AFTERALERT () 1)\n",
        )
        .unwrap();
        let loaded = load_lisp_file_headless(&file);
        let _ = std::fs::remove_file(&file);
        assert!(loaded.is_ok(), "{loaded:?}");
        assert!(has_lisp_command("ALOADSTUB"));
        assert!(has_lisp_command("AFTERALERT"));
    }

    #[test]
    fn test_entmake_block_endblk_defines_block() {
        let mut host = crate::context::DebugHost::new(None);
        let code = r#"
          (setq r1 (entmake '((0 . "BLOCK") (2 . "W2BLK") (70 . 0) (10 0.0 0.0 0.0))))
          (entmake '((0 . "LINE") (10 0.0 0.0 0.0) (11 5.0 0.0 0.0)))
          (setq r2 (entmake '((0 . "ENDBLK"))))
          (princ (strcat "R2=" (if (= (type r2) 'STR) r2 "notstr"))) (terpri)
        "#;
        // DebugHost stubs BlockCreate, so the block table itself is checked on the real exe.
        assert!(eval_lisp_expr(code, &mut host));
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(out.contains("R2=W2BLK"), "ENDBLK did not return the name: {out}");
    }

    #[test]
    fn test_arc_angles_are_radians_roundtrip() {
        let mut host = crate::context::DebugHost::new(None);
        let code = r#"
          (setq e (entmakex '((0 . "ARC") (10 0.0 0.0 0.0) (40 . 5.0) (50 . 0.5) (51 . 1.5))))
          (setq g (entget e))
          (princ (strcat "A50=" (rtos (cdr (assoc 50 g)) 2 4) " A51=" (rtos (cdr (assoc 51 g)) 2 4))) (terpri)
          (setq t1 (entmakex '((0 . "TEXT") (10 0.0 0.0 0.0) (40 . 2.0) (1 . "x") (50 . 0.5))))
          (princ (strcat "T50=" (rtos (cdr (assoc 50 (entget t1))) 2 4))) (terpri)
        "#;
        assert!(eval_lisp_expr(code, &mut host));
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(out.contains("A50=0.5 A51=1.5"), "ARC angles not radians: {out}");
        assert!(out.contains("T50=0.5"), "TEXT rotation not radians: {out}");
    }

    #[test]
    fn test_ssget_x_and_entnext_skip_block_definition_geometry() {
        use ocs_plugin_api::host::codec::tables::BlockRecord;
        let mut host = crate::context::DebugHost::new(None);
        let mut rec = BlockRecord::new("W2DEF");
        rec.handle = Handle::new(0x7F00);
        host.document_mut().block_records.add(rec).unwrap();
        let mut inside = Line::new();
        inside.start = Vector3::new(0.0, 0.0, 0.0);
        inside.end = Vector3::new(5.0, 0.0, 0.0);
        inside.common.owner_handle = Handle::new(0x7F00);
        host.add_entity(EntityType::Line(inside));
        let mut drawn = Line::new();
        drawn.start = Vector3::new(0.0, 1.0, 0.0);
        drawn.end = Vector3::new(5.0, 1.0, 0.0);
        host.add_entity(EntityType::Line(drawn));
        let code = r#"
          (setq s (ssget "X" '((0 . "LINE"))))
          (princ (strcat "N=" (itoa (if s (sslength s) 0)))) (terpri)
          (setq e (entnext) k 0)
          (while e (setq k (1+ k) e (entnext e)))
          (princ (strcat "CHAIN=" (itoa k))) (terpri)
        "#;
        assert!(eval_lisp_expr(code, &mut host));
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(out.contains("N=1"), "block-definition LINE leaked into ssget X: {out}");
        assert!(out.contains("CHAIN=1"), "block-definition LINE leaked into entnext: {out}");
    }

    #[test]
    fn test_phase1_ui_types_wire_compat_with_ocs_plugin_api() {
        use lisp_cad::ui_builtins::{lisp_to_action_response, lisp_to_dialog_def};
        use lisp_cad::{create_cad_env, MockCadBridge};
        use lisp_core::eval_str;

        let mock = std::sync::Arc::new(std::sync::Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock);

        // 1. Build a dialog containing all Phase 1 controls and deserialize directly into ocs_plugin_api::dialog::DialogDef
        let dlg_val = eval_str(
            r##"
            (oc-dialog "Wire Compat"
              (oc-styled-text "Warning banner" '((style . "warning") (align-h . "right")))
              (oc-svg "svg_1" '((width . 100) (height . 50) (shapes . ((line 0 0 100 50 ((stroke . "#fff")))))))
              (oc-folder "dir_1" "Folder" "/tmp")
              (oc-date "dt_1" "Date" "2026-12-01" '((format . "YYYY-MM-DD"))))
            "##,
            &mut env,
        )
        .unwrap();
        let lisp_def = lisp_to_dialog_def(&dlg_val).unwrap();
        let json = serde_json::to_string(&lisp_def).unwrap();
        let host_def: ocs_plugin_api::dialog::DialogDef = serde_json::from_str(&json).unwrap();
        assert_eq!(host_def.title, "Wire Compat");
        assert_eq!(host_def.rows.len(), 4);
        assert!(matches!(
            host_def.rows[0].controls[0],
            ocs_plugin_api::dialog::DialogControl::StyledText {
                style: ocs_plugin_api::dialog::TextStyle::Warning,
                align_h: Some(ocs_plugin_api::dialog::HorizontalAlign::Right),
                ..
            }
        ));
        assert!(matches!(
            host_def.rows[1].controls[0],
            ocs_plugin_api::dialog::DialogControl::Svg { height: Some(50.0), .. }
        ));
        assert!(matches!(
            host_def.rows[2].controls[0],
            ocs_plugin_api::dialog::DialogControl::FolderPicker { .. }
        ));
        assert!(matches!(
            host_def.rows[3].controls[0],
            ocs_plugin_api::dialog::DialogControl::Date { .. }
        ));

        // 2. Verify ReplaceDialog & property-alist UpdateValues deserialize cleanly into ocs_plugin_api::dialog::DialogActionResponse
        let replace_resp = lisp_to_action_response(&dlg_val).unwrap();
        let replace_json = serde_json::to_string(&replace_resp).unwrap();
        let host_replace: ocs_plugin_api::dialog::DialogActionResponse =
            serde_json::from_str(&replace_json).unwrap();
        assert!(matches!(
            host_replace,
            ocs_plugin_api::dialog::DialogActionResponse::ReplaceDialog(_)
        ));

        let upd_val = eval_str(
            r#"
            (list
              (cons "eb_1" '((enabled . nil) (visible . T) (value . "abc")))
              (cons "cmb_1" '((selected . 2))))
            "#,
            &mut env,
        )
        .unwrap();
        let upd_resp = lisp_to_action_response(&upd_val).unwrap();
        let upd_json = serde_json::to_string(&upd_resp).unwrap();
        let host_upd: ocs_plugin_api::dialog::DialogActionResponse =
            serde_json::from_str(&upd_json).unwrap();
        match host_upd {
            ocs_plugin_api::dialog::DialogActionResponse::UpdateValues(map) => {
                assert_eq!(
                    map.get("eb_1:enabled"),
                    Some(&ocs_plugin_api::dialog::DialogValue::Enabled(false))
                );
                assert_eq!(
                    map.get("eb_1:visible"),
                    Some(&ocs_plugin_api::dialog::DialogValue::Visible(true))
                );
                assert_eq!(
                    map.get("eb_1"),
                    Some(&ocs_plugin_api::dialog::DialogValue::Text("abc".into()))
                );
                assert_eq!(
                    map.get("cmb_1"),
                    Some(&ocs_plugin_api::dialog::DialogValue::Choice {
                        index: 2,
                        text: String::new()
                    })
                );
            }
            other => panic!("Expected UpdateValues, got {other:?}"),
        }

        // 3. Verify seed_panel_defaults populates FolderPicker, FilePicker, and Date defaults
        let panel_controls = vec![
            ocs_plugin_api::dialog::DialogControl::FolderPicker {
                id: "seed_dir".into(),
                label: "Dir".into(),
                default_path: "/out".into(),
            },
            ocs_plugin_api::dialog::DialogControl::Date {
                id: "seed_dt".into(),
                label: "Date".into(),
                default: "2026-12-01".into(),
                format: "YYYY-MM-DD".into(),
            },
        ];
        seed_panel_defaults("phase1_seed_test", &panel_controls);
        let map = get_panel_values().lock().unwrap();
        assert_eq!(
            map.get(&("phase1_seed_test".into(), "seed_dir".into())),
            Some(&ocs_plugin_api::dialog::DialogValue::FilePath("/out".into()))
        );
        assert_eq!(
            map.get(&("phase1_seed_test".into(), "seed_dt".into())),
            Some(&ocs_plugin_api::dialog::DialogValue::Text("2026-12-01".into()))
        );
    }

    #[test]
    fn test_api_v37_controls_wire_compat_with_ocs_plugin_api() {
        use lisp_cad::ui_builtins::{lisp_to_action_response, lisp_to_dialog_def};
        use lisp_cad::{create_cad_env, MockCadBridge};
        use lisp_core::eval_str;

        let mock = std::sync::Arc::new(std::sync::Mutex::new(MockCadBridge::new()));
        let mut env = create_cad_env(mock);

        let dlg_val = eval_str(
            r##"
            (oc-dialog "API v37 Controls"
              '((width . 520) (validate . T))
              (oc-slider "sl_op" "Opacity" '((default . 75.0) (min . 0.0) (max . 100.0) (step . 5.0)))
              (oc-radio "rb_mat" "Material" '("Steel" "Concrete" "Timber")
                '((default . "Concrete") (orientation . "horizontal")))
              (oc-listbox "lb_layers" "Layers" '("0" "WALLS" "DIMS")
                '((multi-select . T) (selected . (0 2)) (height . 140.0)))
              (oc-password "pw_tok" "Token" '((default . "secret")))
              (oc-svg-button "btn_pick"
                '((label . "Pick") (width . 24) (height . 24) (action . "pick_pt")
                  (shapes . ((line 12 2 12 22 ((stroke . "#5af"))))))))
            "##,
            &mut env,
        )
        .unwrap();

        let lisp_def = lisp_to_dialog_def(&dlg_val).unwrap();
        let json = serde_json::to_string(&lisp_def).unwrap();
        let host_def: ocs_plugin_api::dialog::DialogDef = serde_json::from_str(&json).unwrap();
        assert_eq!(host_def.title, "API v37 Controls");
        assert!(host_def.validate_on_submit);
        assert_eq!(host_def.rows.len(), 5);

        assert!(matches!(
            host_def.rows[0].controls[0],
            ocs_plugin_api::dialog::DialogControl::Slider {
                default,
                min,
                max,
                step: Some(step),
                ..
            } if (default - 75.0).abs() < 1e-6 && (min - 0.0).abs() < 1e-6 && (max - 100.0).abs() < 1e-6 && (step - 5.0).abs() < 1e-6
        ));
        assert!(matches!(
            host_def.rows[1].controls[0],
            ocs_plugin_api::dialog::DialogControl::RadioGroup {
                default_index: 1,
                horizontal: true,
                ..
            }
        ));
        assert!(matches!(
            &host_def.rows[2].controls[0],
            ocs_plugin_api::dialog::DialogControl::ListBox {
                default_selected,
                multi_select: true,
                height: Some(h),
                ..
            } if default_selected == &vec![0, 2] && (*h - 140.0).abs() < 1e-3
        ));
        assert!(matches!(
            &host_def.rows[3].controls[0],
            ocs_plugin_api::dialog::DialogControl::Password { default, .. } if default == "secret"
        ));
        assert!(matches!(
            &host_def.rows[4].controls[0],
            ocs_plugin_api::dialog::DialogControl::ImageButton {
                label: Some(lbl),
                action: Some(act),
                ..
            } if lbl == "Pick" && act == "pick_pt"
        ));

        // Verify MultiChoice property-alist update deserializes straight into ocs_plugin_api
        let upd_val = eval_str(
            r#"(list (cons "lb_layers" '((selected . (1 2)) (enabled . T))))"#,
            &mut env,
        )
        .unwrap();
        let upd_resp = lisp_to_action_response(&upd_val).unwrap();
        let upd_json = serde_json::to_string(&upd_resp).unwrap();
        let host_upd: ocs_plugin_api::dialog::DialogActionResponse =
            serde_json::from_str(&upd_json).unwrap();
        match host_upd {
            ocs_plugin_api::dialog::DialogActionResponse::UpdateValues(map) => {
                assert_eq!(
                    map.get("lb_layers"),
                    Some(&ocs_plugin_api::dialog::DialogValue::MultiChoice {
                        indices: vec![1, 2],
                        texts: Vec::new(),
                    })
                );
                assert_eq!(
                    map.get("lb_layers:enabled"),
                    Some(&ocs_plugin_api::dialog::DialogValue::Enabled(true))
                );
            }
            other => panic!("Expected UpdateValues, got {other:?}"),
        }
    }

    #[test]
    fn synthetic_bridge_prefixes_are_distinct() {
        let prefixes = [
            PENDING_MAKE_PREFIX,
            SEQEND_HANDLE_PREFIX,
            lisp_cad::activex::VLA_SYNTHETIC_PREFIX,
            lisp_cad::activex::VLA_TABLE_ITEM_PREFIX,
            lisp_cad::activex::DICT_ROOT_HANDLE & 0xFF00_0000_0000_0000,
            lisp_cad::activex::TABLE_OBJ_PREFIX,
            lisp_cad::activex::DICT_OBJ_PREFIX,
            lisp_cad::handle_space::DYN_PROPERTY,
            lisp_cad::handle_space::REACTOR,
        ];
        let unique: std::collections::HashSet<u64> = prefixes.into_iter().collect();
        assert_eq!(unique.len(), prefixes.len());
    }

    #[test]
    fn test_two_tabs_keep_isolated_bridge_and_selection_state() {
        let b1 = bridge_for_tab(1001);
        let b2 = bridge_for_tab(1002);
        assert!(!Arc::ptr_eq(&b1, &b2));

        b1.lock().unwrap().sysvars.insert("USERS1".into(), DxfValue::Str("tab1".into()));
        b2.lock().unwrap().sysvars.insert("USERS1".into(), DxfValue::Str("tab2".into()));
        assert_eq!(
            b1.lock().unwrap().sysvars.get("USERS1"),
            Some(&DxfValue::Str("tab1".into()))
        );
        assert_eq!(
            b2.lock().unwrap().sysvars.get("USERS1"),
            Some(&DxfValue::Str("tab2".into()))
        );

        crate::interactive::update_selection_for_tab(1001, vec![10, 20]);
        crate::interactive::update_selection_for_tab(1002, vec![30]);
        assert_eq!(crate::interactive::get_cached_selection_for_tab(1001), vec![10, 20]);
        assert_eq!(crate::interactive::get_cached_selection_for_tab(1002), vec![30]);

        remove_tab_bridge(1001);
        crate::interactive::clear_selection_for_tab(1001);
        assert!(crate::interactive::get_cached_selection_for_tab(1001).is_empty());
        assert_eq!(crate::interactive::get_cached_selection_for_tab(1002), vec![30]);
        remove_tab_bridge(1002);
        crate::interactive::clear_selection_for_tab(1002);
    }

    #[test]
    fn test_load_resolves_dwgprefix_script_path() {
        let dir = std::env::temp_dir().join(format!(
            "ocs_lisp_load_dwgprefix_{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&dir);
        let script = dir.join("helper_by_dwgprefix.lsp");
        std::fs::write(&script, "(setq _dwg_loaded 1)").unwrap();
        let resolved = resolve_lisp_script_path_with_drawing(
            "helper_by_dwgprefix.lsp",
            Some(dir.as_path()),
        );
        assert_eq!(
            resolved.and_then(|p| p.canonicalize().ok()),
            script.canonicalize().ok(),
            "LOAD path resolver should find bare filename in DWGPREFIX"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_arc_dimension_roundtrip_and_degenerate_dim_rejection() {
        // Degenerate linear/aligned/large-radial dimensions must be rejected at entmake.
        let deg_lin = vec![
            (0, DxfValue::Str("DIMENSION".into())),
            (70, DxfValue::Int(0)),
            (10, DxfValue::Point([0.0, 5.0, 0.0])),
            (13, DxfValue::Point([2.0, 2.0, 0.0])),
            (14, DxfValue::Point([2.0, 2.0, 0.0])),
        ];
        assert!(dimension_from_elist(&deg_lin).is_err());

        let deg_lr = vec![
            (0, DxfValue::Str("LARGE_RADIAL_DIMENSION".into())),
            (10, DxfValue::Point([1.0, 1.0, 0.0])),
            (13, DxfValue::Point([1.0, 1.0, 0.0])),
            (14, DxfValue::Point([3.0, 3.0, 0.0])),
            (15, DxfValue::Point([2.0, 2.0, 0.0])),
        ];
        assert!(large_radial_dimension_from_elist(&deg_lr).is_err());

        // ARC_DIMENSION preserves common group 70 (8 + moved) AND arc-part 70/71/40/41/16/17 across entget -> entmake -> entmod.
        let mut host = crate::context::DebugHost::new(None);
        let code = r#"
          (setq e1 (entmakex '((0 . "ARC_DIMENSION") (100 . "AcDbEntity") (8 . "0")
                               (10 0.0 12.0 0.0) (70 . 136)
                               (13 10.0 0.0 0.0) (14 0.0 10.0 0.0)
                               (15 0.0 0.0 0.0)
                               (70 . 1) (40 . 0.25) (41 . 1.25) (71 . 1)
                               (16 11.0 1.0 0.0) (17 14.0 2.0 0.0))))
          (setq d1 (entget e1))
          (setq e2 (entmakex (vl-remove-if '(lambda (p) (member (car p) '(-1 5 330))) d1)))
          (setq d2 (entget e2))
          (princ (strcat "T=" (cdr (assoc 0 d2)) " F=" (itoa (cdr (assoc 70 d2))))) (terpri)
          (setq after15 (cdr (member (assoc 15 d2) d2)))
          (princ (strcat "ARC70=" (itoa (cdr (assoc 70 after15))) " ARC71=" (itoa (cdr (assoc 71 after15))))) (terpri)
        "#;
        assert!(eval_lisp_expr(code, &mut host));
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(out.contains("T=ARC_DIMENSION F=136"), "lost common flags: {out}");
        assert!(out.contains("ARC70=1 ARC71=1"), "lost arc part flags: {out}");
    }

    #[test]
    fn test_mtext_common_groups_attrib_and_xdata_roundtrip() {
        let mut host = crate::context::DebugHost::new(None);
        {
            let mut froz = ocs_plugin_api::host::codec::tables::Layer::new("FROZ");
            froz.flags.frozen = true;
            let _ = host.document_mut().layers.add(froz);
            let mut offl = ocs_plugin_api::host::codec::tables::Layer::new("OFFL");
            offl.turn_off();
            let _ = host.document_mut().layers.add(offl);
        }
        let code = r#"
          (regapp "XAPP")
          (setq mt (entmakex '((0 . "MTEXT") (8 . "0") (10 1.0 2.0 0.0)
                               (40 . 3.0) (41 . 20.0) (72 . 3) (73 . 2) (44 . 1.25)
                               (60 . 1) (420 . 16711680) (440 . 33554432)
                               (3 . "HELLO ") (1 . "WORLD")
                               (210 0.0 0.0 1.0))))
          (setq md (entget mt))
          (princ (strcat "MT=" (cdr (assoc 1 md))
                         "|72=" (itoa (cdr (assoc 72 md)))
                         "|73=" (itoa (cdr (assoc 73 md)))
                         "|44=" (rtos (cdr (assoc 44 md)) 2 2)
                         "|60=" (itoa (cdr (assoc 60 md)))
                         "|420=" (itoa (cdr (assoc 420 md)))
                         "|440=" (itoa (cdr (assoc 440 md))))) (terpri)

          ;; INSERT + ATTRIB + SEQEND with XData and ATTTRIB metadata 39/71/73
          (entmake '((0 . "BLOCK") (2 . "BLK") (10 0.0 0.0 0.0)))
          (entmake '((0 . "LINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0)))
          (entmake '((0 . "ENDBLK")))
          (entmake '((0 . "INSERT") (2 . "BLK") (10 0.0 0.0 0.0) (66 . 1)
                     (-3 ("XAPP" (1000 . "INS_XD")))))
          (entmake '((0 . "ATTRIB") (2 . "TAG") (1 . "VAL") (10 0.0 0.0 0.0)
                     (40 . 2.0) (39 . 1.5) (71 . 2) (73 . 12)
                     (-3 ("XAPP" (1000 . "ATT_XD")))))
          (setq inh (entmakex '((0 . "SEQEND"))))
          (setq ah (entnext (entlast)))
          (setq gd (entget ah '("XAPP")))
          (princ (strcat "ATT=" (itoa (cdr (assoc 71 gd))) "/" (itoa (cdr (assoc 73 gd)))
                         "/" (rtos (cdr (assoc 39 gd)) 2 1)
                         "|XD=" (cdr (assoc 1000 (cdadr (assoc -3 gd)))))) (terpri)
          (setq insd (entget (entlast) '("XAPP")))
          (princ (strcat "INSXD=" (cdr (assoc 1000 (cdadr (assoc -3 insd)))))) (terpri)

          ;; ssget "A" excludes frozen layers; "W" excludes frozen & off layers; "X" includes all
          (entmakex '((0 . "LINE") (8 . "FROZ") (10 1.0 1.0 0.0) (11 2.0 1.0 0.0)))
          (entmakex '((0 . "LINE") (8 . "OFFL") (10 1.0 1.0 0.0) (11 2.0 1.0 0.0)))
          (entmakex '((0 . "LINE") (8 . "0") (10 1.0 1.0 0.0) (11 2.0 1.0 0.0)))
          (princ (strcat "SSA=" (itoa (sslength (ssget "A" '((0 . "LINE")))))
                         "|SSW=" (itoa (sslength (ssget "W" '(0.0 0.0) '(3.0 3.0) '((0 . "LINE")))))
                         "|SSX=" (itoa (sslength (ssget "X" '((0 . "LINE"))))))) (terpri)
        "#;
        assert!(eval_lisp_expr(code, &mut host));
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(out.contains("MT=HELLO WORLD|72=3|73=2|44=1.25|60=1|420=16711680|440=33554432"), "{out}");
        assert!(out.contains("ATT=2/12/1.5|XD=ATT_XD"), "{out}");
        assert!(out.contains("INSXD=INS_XD"), "{out}");
        assert!(out.contains("SSA=2|SSW=1|SSX=3"), "ssget A vs W vs X layer filters: {out}");
    }

    #[test]
    fn test_entdel_rejects_synthetic_handles() {
        let mut bridge = OpenCadRustBridge::new();
        assert!(bridge.ent_del(PENDING_MAKE_PREFIX | 1).is_err());
        assert!(bridge.ent_del(SEQEND_HANDLE_PREFIX | 1).is_err());
        assert!(bridge.ent_del(lisp_cad::activex::VLA_DOC).is_err());
    }

    #[test]
    fn test_audit_fixes_xdata_mixed_mtext_and_locked_entmod() {
        use ocs_plugin_api::host::{CadDocumentReader, DocumentReader, InteractiveCommand};
        use std::any::Any;

        struct XDataHost {
            inner: crate::context::DebugHost,
            target: Handle,
            record: ocs_plugin_api::host::codec::xdata::ExtendedDataRecord,
        }
        impl HostApi for XDataHost {
            fn tab_index(&self) -> usize { self.inner.tab_index() }
            fn document(&self) -> &CadDocument { self.inner.document() }
            fn document_mut(&mut self) -> &mut CadDocument { self.inner.document_mut() }
            fn add_entity(&mut self, entity: EntityType) -> Handle { self.inner.add_entity(entity) }
            fn bump_geometry(&mut self) { self.inner.bump_geometry(); }
            fn read_record(&self, handle: Handle, app_name: &str) -> Option<&ocs_plugin_api::host::codec::xdata::ExtendedDataRecord> {
                (handle == self.target && app_name.eq_ignore_ascii_case(&self.record.application_name)).then_some(&self.record)
            }
            fn write_record(&mut self, handle: Handle, record: ocs_plugin_api::host::codec::xdata::ExtendedDataRecord) -> bool {
                self.inner.write_record(handle, record)
            }
            fn remove_record(&mut self, handle: Handle, app_name: &str) -> bool {
                self.inner.remove_record(handle, app_name)
            }
            fn push_undo(&mut self, label: &str) { self.inner.push_undo(label); }
            fn set_dirty(&mut self) { self.inner.set_dirty(); }
            fn push_info(&mut self, msg: &str) { self.inner.push_info(msg); }
            fn push_output(&mut self, msg: &str) { self.inner.push_output(msg); }
            fn push_error(&mut self, msg: &str) { self.inner.push_error(msg); }
            fn start_interactive(&mut self, command: Box<dyn InteractiveCommand>) { self.inner.start_interactive(command); }
            fn plugin_state_any(&self, _: &str) -> Option<&(dyn Any + Send + Sync)> { None }
            fn plugin_state_any_mut(&mut self, _: &str) -> Option<&mut (dyn Any + Send + Sync)> { None }
            fn ensure_plugin_state_any(&mut self, _: &'static str, _: &mut dyn FnMut() -> Box<dyn Any + Send + Sync>) -> Option<&mut (dyn Any + Send + Sync)> { None }
            fn document_reader(&self) -> Box<dyn DocumentReader + '_> { Box::new(CadDocumentReader(self.document())) }
        }

        let mut host = crate::context::DebugHost::new(None);
        {
            let mut locked = ocs_plugin_api::host::codec::tables::Layer::new("LOCKED");
            locked.lock();
            let _ = host.document_mut().layers.add(locked);
        }

        // 1. append_xdata_dxf reads host XData for APP2 even when APP1 already matched common.extended_data.
        let mut common = ocs_plugin_api::host::codec::entities::EntityCommon::default();
        common.handle = Handle::new(77);
        common.extended_data.upsert_record(dxf_to_xdata_record(
            "APP1",
            &[(1000, DxfValue::Str("MEM".into()))],
        ));
        let xhost = XDataHost {
            inner: crate::context::DebugHost::new(None),
            target: Handle::new(77),
            record: dxf_to_xdata_record("APP2", &[(1000, DxfValue::Str("HOST".into()))]),
        };
        let mut dxf_out = Vec::new();
        append_xdata_dxf(
            &mut dxf_out,
            &common,
            Handle::new(77),
            Some(&["APP1".into(), "APP2".into()]),
            Some(&xhost),
        );
        let apps = extract_xdata_apps(&dxf_out).expect("both apps");
        assert!(apps.iter().any(|(n, _)| n == "APP1"), "{apps:?}");
        assert!(apps.iter().any(|(n, _)| n == "APP2"), "{apps:?}");

        // 2. apply_elist_to_mtext accepts group 11 even when unchanged 50 is present and takes cons'(1) override.
        let mut mt = MText::default();
        mt.value = "OLD".into();
        mt.rotation = -std::f64::consts::FRAC_PI_4;
        let rot_dxf = mt.rotation.rem_euclid(std::f64::consts::TAU);
        apply_elist_to_mtext(
            &mut mt,
            &[
                (1, DxfValue::Str("NEW".into())),
                (1, DxfValue::Str("OLD".into())),
                (50, DxfValue::Real(rot_dxf)),
                (11, DxfValue::Point([0.0, 2.0, 0.0])),
            ],
        );
        assert_eq!(mt.value, "NEW");
        assert_eq!(mt.dwg_x_direction, Some(Vector3::new(0.0, 1.0, 0.0)));

        // 3. ent_del on locked layer is blocked even in non-deferred mode; entmod moving onto locked succeeds,
        //    and subsequent entmod returns nil (ENTMOD_REFUSED).
        let code = r#"
          (setq e (entmakex '((0 . "LINE") (8 . "0") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0))))
          (setq mv (entmod (subst '(8 . "LOCKED") (assoc 8 (entget e)) (entget e))))
          (setq blocked (entmod (append (entget e) '((62 . 1)))))
          (entdel e)
          (princ (strcat "MV=" (if mv "T" "NIL") "|BLK=" (if blocked "T" "NIL")
                         "|HAS=" (if (entget e) "T" "NIL")))
        "#;
        assert!(eval_lisp_expr(code, &mut host));
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(out.contains("MV=T|BLK=NIL|HAS=T"), "{out}");
    }
}

#[cfg(test)]
mod ssget_early_filter_tests {
    use super::*;
    use ocs_plugin_api::host::codec::entities::{Arc as CadArc, Ellipse, Polyline2D, Text};
    use ocs_plugin_api::host::Handle;

    /// The filter of a real selection routine: lines, arcs, open or closed-free light polylines,
    /// polylines, partial ellipses, in model space, not on one layer.
    const CHAIN_FILTER: &str = r#"'((-4 . "<OR") (0 . "LINE,ARC") (-4 . "<AND") (0 . "LWPOLYLINE,SPLINE") (-4 . "<NOT") (-4 . "&=") (70 . 1) (-4 . "NOT>") (-4 . "AND>") (-4 . "<AND") (0 . "POLYLINE") (-4 . "<NOT") (-4 . "&") (70 . 89) (-4 . "NOT>") (-4 . "AND>") (-4 . "<AND") (0 . "ELLIPSE") (-4 . "<OR") (-4 . "<>") (41 . 0.0) (-4 . "<>") (42 . 6.283185307179586) (-4 . "OR>") (-4 . "AND>") (-4 . "OR>") (410 . "Model") (-4 . "<NOT") (-4 . "<OR") (8 . "FrozenLayer") (-4 . "OR>") (-4 . "NOT>"))"#;

    fn chain_filter_dxf() -> Vec<(i16, DxfValue)> {
        let s = |t: &str| DxfValue::Str(t.to_string());
        let mut f: Vec<(i16, DxfValue)> = Vec::new();
        for (c, v) in [
            (-4, "<OR"), (0, "LINE,ARC"), (-4, "<AND"), (0, "LWPOLYLINE,SPLINE"), (-4, "<NOT"), (-4, "&="),
        ] {
            f.push((c, s(v)));
        }
        f.push((70, DxfValue::Int(1)));
        for (c, v) in [(-4, "NOT>"), (-4, "AND>"), (-4, "<AND"), (0, "POLYLINE"), (-4, "<NOT"), (-4, "&")] {
            f.push((c, s(v)));
        }
        f.push((70, DxfValue::Int(89)));
        for (c, v) in [(-4, "NOT>"), (-4, "AND>"), (-4, "<AND"), (0, "ELLIPSE"), (-4, "<OR"), (-4, "<>")] {
            f.push((c, s(v)));
        }
        f.push((41, DxfValue::Real(0.0)));
        f.push((-4, s("<>")));
        f.push((42, DxfValue::Real(6.283185307179586)));
        for (c, v) in [(-4, "OR>"), (-4, "AND>"), (-4, "OR>")] {
            f.push((c, s(v)));
        }
        f.push((410, s("Model")));
        for (c, v) in [(-4, "<NOT"), (-4, "<OR"), (8, "FrozenLayer"), (-4, "OR>"), (-4, "NOT>")] {
            f.push((c, s(v)));
        }
        f
    }

    fn lw(closed: bool, layer: &str, owner: u64, x: f64) -> EntityType {
        let mut p = LwPolyline::new();
        p.vertices = vec![LwVertex::from_coords(x, 0.0), LwVertex::from_coords(x + 1.0, 1.0), LwVertex::from_coords(x + 2.0, 0.0)];
        p.is_closed = closed;
        p.common.layer = layer.to_string();
        p.common.owner_handle = Handle::new(owner);
        EntityType::LwPolyline(p)
    }

    /// `n` of every kind: lines, arcs, open and closed light polylines, circles, texts, polylines
    /// and ellipses (whole and partial), on layer "0" and on "FrozenLayer", plus lines in a layout.
    fn synthetic_drawing(host: &mut crate::context::DebugHost, n: usize) {
        // The document's own paper-space block holds the layout's entities.
        let paper = host
            .document()
            .block_records
            .iter()
            .find(|r| r.is_paper_space() && r.is_layout())
            .map(|r| r.handle.value())
            .expect("a default paper-space layout");
        for i in 0..n {
            let x = i as f64 * 3.0;
            for layer in ["0", "FrozenLayer"] {
                let mut l = Line::new();
                l.end = Vector3::new(x + 1.0, 1.0, 0.0);
                l.common.layer = layer.to_string();
                host.add_entity(EntityType::Line(l));
                let mut a = CadArc::new();
                a.radius = 1.0 + x;
                a.common.layer = layer.to_string();
                host.add_entity(EntityType::Arc(a));
                host.add_entity(lw(false, layer, 0, x));
                host.add_entity(lw(true, layer, 0, x));
                let mut c = Circle::new();
                c.common.layer = layer.to_string();
                host.add_entity(EntityType::Circle(c));
                let mut t = Text::new();
                t.value = "T".into();
                t.common.layer = layer.to_string();
                host.add_entity(EntityType::Text(Box::new(t)));
                let mut e = Ellipse::new();
                e.common.layer = layer.to_string();
                host.add_entity(EntityType::Ellipse(Box::new(e.clone())));
                e.start_parameter = 0.5;
                host.add_entity(EntityType::Ellipse(Box::new(e)));
                let mut p = Polyline2D::new();
                p.common.layer = layer.to_string();
                host.add_entity(EntityType::Polyline2D(Box::new(p)));
            }
            let mut l = Line::new();
            l.common.owner_handle = Handle::new(paper);
            host.add_entity(EntityType::Line(l));
            host.add_entity(lw(false, "0", paper, x));
        }
    }

    fn built() -> usize {
        ENTITY_LISTS_BUILT.with(|c| c.get())
    }

    /// A quoted LISP association list as a DXF filter.
    fn parse_filter(text: &str) -> Vec<(i16, DxfValue)> {
        // Only parsed: a CAD environment would reset state the other tests share.
        let value = lisp_core::parser::parse_one(text.trim_start_matches('\'')).expect("the filter parses");
        lisp_cad::lisp_to_dxf(&value).expect("the filter is a DXF list")
    }

    /// Handles of `ssget "X"` with the filter, in order, as hex text, and how many entity lists it
    /// built. It runs on its own bridge on this thread: the LISP worker and its output buffer are
    /// shared with the tests that run at the same time.
    fn select(host: &mut crate::context::DebugHost, filter: &str) -> (Vec<String>, usize) {
        let filter = parse_filter(filter);
        let _guard = crate::context::HostGuard::new(host);
        let mut bridge = OpenCadRustBridge::new();
        let before = built();
        let set = bridge.ss_get("X", None, Some(&filter)).expect("ssget runs");
        let lists = built() - before;
        let handles = match set {
            Some(h) => (0..bridge.ss_length(h))
                .map(|i| format!("{:X}", bridge.ss_name(h, i).unwrap()))
                .collect(),
            None => Vec::new(),
        };
        (handles, lists)
    }

    /// The selection the exact filter gives, from the full list of every entity, in the order
    /// ssget returns it (newest first).
    fn exact_selection(host: &crate::context::DebugHost, filter: &[(i16, DxfValue)]) -> Vec<String> {
        let doc = host.document();
        let layouts = entity_header::Layouts::of(doc);
        let mut out: Vec<String> = canvas_entities(doc)
            .into_iter()
            .filter(|e| lisp_cad::eval_dxf_filter(&entity_list(e, &layouts), filter))
            .map(|e| format!("{:X}", e.common().handle.value()))
            .collect();
        out.reverse();
        out
    }

    #[test]
    fn early_filter_selects_what_the_exact_filter_selects() {
        let mut host = crate::context::DebugHost::new(None);
        synthetic_drawing(&mut host, 6);
        let filter = chain_filter_dxf();
        let expected = exact_selection(&host, &filter);
        assert!(!expected.is_empty());

        let (with_early, _) = select(&mut host, CHAIN_FILTER);
        EARLY_FILTER_OFF.with(|c| c.set(true));
        let (without, lists_without) = select(&mut host, CHAIN_FILTER);
        EARLY_FILTER_OFF.with(|c| c.set(false));
        assert_eq!(with_early, expected, "early filter changed the selection");
        assert_eq!(without, expected, "exact path differs from the full-list filter");
        // Without the early filter every entity gets its list built.
        assert_eq!(lists_without, canvas_entities(host.document()).len());

        // Other filters keep the same result with and without it.
        for f in [
            r#"'((0 . "LINE"))"#,
            r#"'((0 . "LINE") (8 . "FrozenLayer"))"#,
            r#"'((-4 . "<NOT") (0 . "LINE,ARC,CIRCLE") (-4 . "NOT>"))"#,
            r#"'((-4 . "<XOR") (0 . "TEXT") (8 . "0") (-4 . "XOR>"))"#,
            r#"'((-4 . "<OR") (0 . "CIRCLE") (410 . "Layout1") (-4 . "OR>"))"#,
            r#"'((410 . "Layout1") (0 . "LINE"))"#,
            r#"'((-4 . "<AND") (0 . "ELLIPSE") (-4 . ">") (41 . 0.1) (-4 . "AND>"))"#,
            r#"'((67 . 1))"#,
            r#"'((0 . "*LINE") (100 . "AcDbEntity"))"#,
            r#"'((-4 . "<OR") (0 . "LINE"))"#,
        ] {
            let (a, _) = select(&mut host, f);
            EARLY_FILTER_OFF.with(|c| c.set(true));
            let (b, _) = select(&mut host, f);
            EARLY_FILTER_OFF.with(|c| c.set(false));
            assert_eq!(a, b, "early filter changed the selection for {f}");
        }
    }

    #[test]
    fn early_filter_does_not_build_lists_of_entities_rejected_by_type() {
        let mut host = crate::context::DebugHost::new(None);
        synthetic_drawing(&mut host, 5);
        let total = canvas_entities(host.document()).len();
        let (_, lists) = select(&mut host, CHAIN_FILTER);
        // Per index: model-space, not frozen: line, arc, 2 light polylines, polyline, 2 ellipses
        // may match; circles, texts, everything frozen and the layout lines are rejected unbuilt.
        assert_eq!(lists, 5 * 7, "lists built: {lists} of {total}");
        assert!(lists < total / 2);
        // A type that matches nothing builds nothing.
        let (none, lists) = select(&mut host, r#"'((0 . "HELIX"))"#);
        assert!(none.is_empty());
        assert_eq!(lists, 0);
    }

    #[test]
    fn known_groups_filter_is_three_valued() {
        let known = [(0, DxfValue::Str("LINE".into())), (8, DxfValue::Str("A".into()))];
        let codes = [0, 8];
        let f = |items: Vec<(i16, DxfValue)>| lisp_cad::eval_dxf_filter_known(&known, &codes, &items);
        let s = |c: i16, v: &str| (c, DxfValue::Str(v.into()));
        let op = |v: &str| (-4, DxfValue::Str(v.into()));
        assert_eq!(f(vec![s(0, "LINE")]), Some(true));
        assert_eq!(f(vec![s(0, "CIRCLE")]), Some(false));
        assert_eq!(f(vec![s(0, "LINE"), (70, DxfValue::Int(1))]), None);
        assert_eq!(f(vec![s(0, "CIRCLE"), (70, DxfValue::Int(1))]), Some(false));
        assert_eq!(f(vec![op("<OR"), s(0, "LINE"), (70, DxfValue::Int(1)), op("OR>")]), Some(true));
        assert_eq!(f(vec![op("<OR"), s(0, "ARC"), (70, DxfValue::Int(1)), op("OR>")]), None);
        assert_eq!(f(vec![op("<NOT"), (70, DxfValue::Int(1)), op("NOT>")]), None);
        assert_eq!(f(vec![op("<NOT"), s(0, "LINE"), op("NOT>")]), Some(false));
        assert_eq!(f(vec![op("<XOR"), s(0, "LINE"), (70, DxfValue::Int(1)), op("XOR>")]), None);
        assert_eq!(f(vec![op("<XOR"), s(0, "LINE"), s(8, "B"), op("XOR>")]), Some(true));
        // Not well formed: the exact filter rejects everything.
        assert_eq!(f(vec![op("<OR"), s(0, "LINE")]), Some(false));
        assert_eq!(f(vec![]), Some(true));
    }

    /// The names the early filter uses are the ones the full list holds.
    #[test]
    fn quick_groups_match_the_full_list() {
        let mut host = crate::context::DebugHost::new(None);
        synthetic_drawing(&mut host, 1);
        let doc = host.document();
        let layouts = entity_header::Layouts::of(doc);
        for ent in canvas_entities(doc) {
            let full = entity_list(ent, &layouts);
            let name = quick_type_name(ent).expect("synthetic types are quick");
            let groups = |code: i16| full.iter().filter(|(c, _)| *c == code).map(|(_, v)| v.clone()).collect::<Vec<_>>();
            assert_eq!(groups(0), vec![DxfValue::Str(name.into())]);
            assert_eq!(groups(8), vec![DxfValue::Str(ent.common().layer.clone())]);
            let space = entity_header::space_groups(ent, &layouts);
            for code in [67, 410] {
                let want: Vec<_> = space.iter().filter(|(c, _)| *c == code).map(|(_, v)| v.clone()).collect();
                assert_eq!(groups(code), want, "group {code} of {name}");
            }
        }
    }

    #[test]
    fn test_entnext_cache_coherency_and_1000_entity_walk() {
        let mut host = crate::context::DebugHost::new(None);
        let ok = eval_lisp_expr(
            r#"
            (progn
              ;; 1. Make 1000 lines and probe (entnext (entlast)) each iteration
              (setq i 0 after_last_hits 0)
              (while (< i 1000)
                (entmake (list '(0 . "LINE") (list 10 (float i) 0.0 0.0) (list 11 (float i) 1.0 0.0)))
                (if (entnext (entlast)) (setq after_last_hits (1+ after_last_hits)))
                (setq i (1+ i)))
              ;; 2. Walk all 1000 entities and entmod each one (non-structural update)
              (setq e (entnext) walked 0 first_e e)
              (while e
                (setq d (entget e))
                (entmod (subst '(62 . 3) (assoc 62 d) (append d '((62 . 3)))))
                (setq walked (1+ walked))
                (setq e (entnext e)))
              ;; 3. Delete the first entity and verify entnext invalidates and skips it
              (entdel first_e)
              (setq e (entnext) after_del 0)
              (while e
                (setq after_del (1+ after_del))
                (setq e (entnext e)))
              ;; 4. Make a heavy POLYLINE with 2 vertices and walk its sub-entities from (entnext (entlast))
              (entmake '((0 . "POLYLINE") (66 . 1) (10 0.0 0.0 0.0)))
              (entmake '((0 . "VERTEX") (10 0.0 0.0 0.0)))
              (entmake '((0 . "VERTEX") (10 5.0 0.0 0.0)))
              (entmake '((0 . "SEQEND")))
              (setq pl (entlast) sub (entnext pl) sub_types nil)
              (while sub
                (setq sub_types (cons (cdr (assoc 0 (entget sub))) sub_types))
                (setq sub (entnext sub)))
              (princ (strcat
                "HITS=" (itoa after_last_hits)
                " WALKED=" (itoa walked)
                " AFTER_DEL=" (itoa after_del)
                " SUBS=" (vl-prin1-to-string (reverse sub_types)))))
            "#,
            &mut host,
        );
        let out = host.captured_output.lock().unwrap().join("");
        assert!(ok, "eval failed: {out}");
        assert!(
            out.contains("HITS=0 WALKED=1000 AFTER_DEL=999 SUBS=(\"VERTEX\" \"VERTEX\" \"SEQEND\")"),
            "unexpected output: {out}"
        );
    }

    #[test]
    fn test_vl_load_all_propagates_to_open_and_future_tabs() {
        let tab_a = 9411;
        let tab_b = 9412;
        let tab_c = 9413;
        use super::tests::eval_on_tab;
        clean_tab_state(tab_a);
        clean_tab_state(tab_b);
        clean_tab_state(tab_c);

        // Open tab A and tab B before calling vl-load-all; leave tab C unopened until afterwards.
        assert_eq!(eval_on_tab(tab_a, "(setq _only_tab_a 10)").as_deref(), Some("10"));
        assert_eq!(eval_on_tab(tab_b, "(setq _only_tab_b 20)").as_deref(), Some("20"));

        let path = std::env::temp_dir().join(format!(
            "ocs_multi_tab_vl_load_all_{}.lsp",
            std::process::id()
        ));
        std::fs::write(
            &path,
            "(setq *multi_tab_shared* 4242)\n(defun _multi_tab_add1 (n) (1+ n))\n",
        )
        .unwrap();
        let abs_key = std::path::absolute(&path)
            .unwrap_or_else(|_| path.clone())
            .to_string_lossy()
            .into_owned();
        let escaped = path.to_string_lossy().replace('\\', "\\\\");

        // vl-load-all returns nil (none output when quiet/nil -> "nil") and loads into tab A + already-open tab B.
        assert_eq!(
            eval_on_tab(tab_a, &format!(r#"(vl-load-all "{escaped}")"#)).as_deref(),
            Some("nil")
        );
        assert_eq!(
            eval_on_tab(tab_a, "(_multi_tab_add1 *multi_tab_shared*)").as_deref(),
            Some("4243")
        );
        assert_eq!(
            eval_on_tab(tab_b, "(_multi_tab_add1 *multi_tab_shared*)").as_deref(),
            Some("4243")
        );
        // Tab-local variables remain isolated across tabs.
        assert_eq!(eval_on_tab(tab_b, "_only_tab_a").as_deref(), Some("nil"));

        // Opening tab C AFTER vl-load-all automatically replays the session load-all list!
        assert_eq!(
            eval_on_tab(tab_c, "(_multi_tab_add1 *multi_tab_shared*)").as_deref(),
            Some("4243")
        );

        // Clean up session state and temporary file so other tests on the worker thread stay pristine.
        if let Ok(mut list) = SESSION_LOAD_ALL.lock() {
            list.retain(|x| x != &abs_key);
        }
        let _ = std::fs::remove_file(&path);
        clean_tab_state(tab_a);
        clean_tab_state(tab_b);
        clean_tab_state(tab_c);
    }

    #[test]
    fn test_common_entity_properties_roundtrip_on_real_host_line() {
        let mut host = crate::context::DebugHost::new(None);
        let ok = eval_lisp_expr(
            r#"
            (progn
              (setq ln (entmakex '((0 . "LINE") (8 . "0") (10 0.0 0.0 0.0) (11 10.0 0.0 0.0))))
              (setpropertyvalue ln "LinetypeScale" 2.5)
              (setpropertyvalue ln "Lineweight" 35)
              (setpropertyvalue ln "Thickness" 4.0)
              (setq nrm (getpropertyvalue ln "Normal"))
              (princ (strcat
                "LTS=" (rtos (getpropertyvalue ln "LinetypeScale") 2 2)
                " LW=" (itoa (getpropertyvalue ln "Lineweight"))
                " THK=" (rtos (getpropertyvalue ln "Thickness") 2 2)
                " VIS=" (itoa (getpropertyvalue ln "Visible"))
                " NRM=" (itoa (length nrm)))))
            "#,
            &mut host,
        );
        let out = host.captured_output.lock().unwrap().join("");
        assert!(ok, "eval failed: {out}");
        assert!(
            out.contains("LTS=2.5 LW=35 THK=4 VIS=1 NRM=3")
                || out.contains("LTS=2.50 LW=35 THK=4.00 VIS=1 NRM=3"),
            "unexpected output: {out}"
        );
    }

    #[test]
    fn test_undoctl_bit_8_tracks_vla_undo_marks() {
        let mut host = crate::context::DebugHost::new(None);
        let ok = eval_lisp_expr(
            r#"
            (progn
              (setq doc (vla-get-activedocument (vlax-get-acad-object)))
              (setq before (logand 8 (getvar 'undoctl)))
              (vla-startundomark doc)
              (setq during (logand 8 (getvar 'undoctl)))
              (while (= 8 (logand 8 (getvar 'undoctl)))
                (vla-endundomark doc))
              (setq after (logand 8 (getvar 'undoctl)))
              (princ (strcat "B=" (itoa before) " D=" (itoa during) " A=" (itoa after))))
            "#,
            &mut host,
        );
        let out = host.captured_output.lock().unwrap().join("");
        assert!(ok, "eval failed: {out}");
        assert!(out.contains("B=0 D=8 A=0"), "unexpected UNDOCTL output: {out}");
    }

    #[test]
    fn test_entmake_lwpolyline_with_nil_tail() {
        let mut host = crate::context::DebugHost::new(None);
        let ok = eval_lisp_expr(
            r#"
            (progn
              (setq src (entmakex '((0 . "LWPOLYLINE") (100 . "AcDbEntity") (100 . "AcDbPolyline")
                                    (90 . 4) (70 . 1)
                                    (10 0.0 0.0) (10 10.0 0.0) (10 10.0 10.0) (10 0.0 10.0))))
              (setq circ (entmakex '((0 . "CIRCLE") (8 . "0") (10 5.0 5.0 0.0) (40 . 2.0))))
              (setq enx (entget circ))
              (setq made (entmake
                (append
                  (list '(0 . "LWPOLYLINE") '(100 . "AcDbEntity") '(100 . "AcDbPolyline") '(90 . 3) '(70 . 1))
                  (list '(10 20.0 20.0) '(10 24.0 20.0) '(10 22.0 24.0))
                  (list (assoc 999 enx)))))
              (princ (strcat "OK=" (if made "1" "0") " CNT=" (itoa (length (vl-remove-if-not '(lambda (x) (= 10 (car x))) (entget src)))))))
            "#,
            &mut host,
        );
        let out = host.captured_output.lock().unwrap().join("");
        assert!(ok, "eval failed: {out}");
        assert!(out.contains("OK=1 CNT=4"), "unexpected output: {out}");
    }

    #[test]
    fn test_getinterfaceobject_accmcolor_nearest_aci_with_host_palette() {
        let mut host = crate::context::DebugHost::new(None);
        let ok = eval_lisp_expr(
            r#"
            (progn
              (setq o (vla-getinterfaceobject
                        (vlax-get-acad-object)
                        (strcat "autocad.accmcolor." (substr (getvar 'acadver) 1 2))))
              (vla-setrgb o 255 255 0)
              (setq c1 (vla-get-colorindex o))
              (vla-put-colorindex o 5)
              (setq rgb5 (list (vla-get-red o) (vla-get-green o) (vla-get-blue o)))
              (vlax-release-object o)
              (princ (strcat "C1=" (itoa c1) " RGB5=" (vl-princ-to-string rgb5))))
            "#,
            &mut host,
        );
        let out = host.captured_output.lock().unwrap().join("");
        assert!(ok, "eval failed: {out}");
        assert!(
            out.contains("C1=2 RGB5=(0 0 255)"),
            "unexpected AcCmColor output: {out}"
        );
    }

    #[test]
    fn test_lwpolyline_dxf_header_order_and_nentselp_vertex_insert() {
        let mut host = crate::context::DebugHost::new(None);
        let ok = eval_lisp_expr(
            r#"
            (progn
              (setq e (entmakex '((0 . "LWPOLYLINE") (100 . "AcDbEntity") (100 . "AcDbPolyline")
                                  (90 . 3) (70 . 0)
                                  (10 0.0 0.0) (40 . 0.0) (41 . 0.0) (42 . 0.0)
                                  (10 10.0 0.0) (40 . 0.0) (41 . 0.0) (42 . 0.0)
                                  (10 10.0 10.0) (40 . 0.0) (41 . 0.0) (42 . 0.0))))
              (setq hit (nentselp '(5.0 0.0 0.0)))
              (setq enx (entget (car hit)))
              (setq h (reverse (member (assoc 39 enx) (reverse enx))))
              (setq v (assoc 90 h))
              (setq modded (entmod
                (append
                  (subst (cons 90 (1+ (cdr v))) v h)
                  (list '(10 0.0 0.0) '(40 . 0.0) '(41 . 0.0) '(42 . 0.0)
                        '(10 5.0 0.0) '(40 . 0.0) '(41 . 0.0) '(42 . 0.0)
                        '(10 10.0 0.0) '(40 . 0.0) '(41 . 0.0) '(42 . 0.0)
                        '(10 10.0 10.0) '(40 . 0.0) '(41 . 0.0) '(42 . 0.0)
                        (assoc 210 enx)))))
              (setq new-n (cdr (assoc 90 (entget e))))
              (princ (strcat "HIT=" (if hit "1" "0") " V=" (itoa (cdr v)) " NEW=" (itoa new-n))))
            "#,
            &mut host,
        );
        let out = host.captured_output.lock().unwrap().join("");
        assert!(ok, "eval failed: {out}");
        assert!(
            out.contains("HIT=1 V=3 NEW=4"),
            "unexpected lwpolyline nentselp/entmod output: {out}"
        );
    }

    #[test]
    fn test_nentselp_hits_large_bulge_arc_and_elevated_lwpolyline() {
        let mut host = crate::context::DebugHost::new(None);
        let ok = eval_lisp_expr(
            r#"
            (progn
              ;; Semicircle of radius 1000 from (0,0) to (2000,0) with bulge 1.0 (midpoint at (1000,-1000))
              (setq arc_pl (entmakex '((0 . "LWPOLYLINE") (100 . "AcDbEntity") (100 . "AcDbPolyline")
                                       (90 . 2) (70 . 0) (38 . 25.0)
                                       (10 0.0 0.0) (40 . 0.0) (41 . 0.0) (42 . 1.0)
                                       (10 2000.0 0.0) (40 . 0.0) (41 . 0.0) (42 . 0.0))))
              (setq hit (nentselp '(1000.0 -1000.0 0.0)))
              (princ (strcat "BULGE_HIT=" (if (and hit (equal (car hit) arc_pl)) "1" "0"))))
            "#,
            &mut host,
        );
        let out = host.captured_output.lock().unwrap().join("");
        assert!(ok, "eval failed: {out}");
        assert!(
            out.contains("BULGE_HIT=1"),
            "expected nentselp to hit large-radius elevated bulged polyline: {out}"
        );
    }

    /// A 3D polyline and an ellipse that lie above the pick point are hit in plan, as a
    /// line is, and a large ellipse is not missed between two chords.
    #[test]
    fn nentselp_hits_raised_and_large_curves() {
        let mut host = crate::context::DebugHost::new(None);
        let ok = eval_lisp_expr(
            r#"
            (progn
              (setq pl (entmakex '((0 . "POLYLINE") (100 . "AcDbEntity") (100 . "AcDb3dPolyline")
                                   (10 0.0 0.0 0.0) (70 . 8))))
              (entmake '((0 . "VERTEX") (10 0.0 0.0 40.0) (70 . 32)))
              (entmake '((0 . "VERTEX") (10 100.0 0.0 60.0) (70 . 32)))
              (entmake '((0 . "SEQEND")))
              (setq el (entmakex '((0 . "ELLIPSE") (100 . "AcDbEntity") (100 . "AcDbEllipse")
                                   (10 0.0 50000.0 30.0) (11 20000.0 0.0 0.0) (40 . 1.0)
                                   (41 . 0.0) (42 . 6.283185307179586))))
              (setq a (nentselp '(50.0 0.5 0.0)))
              (setq u (/ pi 64.0))
              (setq b (nentselp (list (* 20000.0 (cos u)) (+ 50000.0 (* 20000.0 (sin u))) 0.0)))
              (princ (strcat "PL=" (if a (cdr (assoc 0 (entget (car a)))) "none")
                             " EL=" (if (and b (equal (car b) el)) "1" "0"))))
            "#,
            &mut host,
        );
        let out = host.captured_output.lock().unwrap().join("");
        assert!(ok, "eval failed: {out}");
        assert!(out.contains("PL=POLYLINE EL=1") || out.contains("PL=VERTEX EL=1"), "{out}");
    }

    // The UCS variables are shared by all tests, so the change of place is tried on its own.
    #[test]
    fn a_ucs_point_is_placed_in_the_world() {
        let place = |p| super::ucs_point_to_world(p, [1000.0, 0.0, 5.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]);
        assert_eq!(place([50.0, 0.0, 0.0]), [1000.0, 50.0, 5.0]);
        assert_eq!(place([0.0, 20.0, 3.0]), [980.0, 0.0, 8.0]);
    }

    #[test]
    fn a_true_color_keeps_its_book_name_and_gives_way_to_an_index() {
        let mut host = crate::context::DebugHost::new(None);
        let ok = eval_lisp_expr(
            r#"
            (progn
              (setq o (vla-getinterfaceobject (vlax-get-acad-object) "AutoCAD.AcCmColor"))
              (vla-setrgb o 1 2 3)
              (vla-setnames o "437 C" "PANTONE")
              (setq line (entmakex '((0 . "LINE") (8 . "0") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0))))
              (setq obj (vlax-ename->vla-object line))
              (vla-put-truecolor obj o)
              (setq tc (vla-get-truecolor obj))
              (princ (strcat (vla-get-bookname tc) "/" (vla-get-colorname tc) "/" (itoa (vla-get-blue tc))))
              (vla-put-color obj 1)
              (setq ed (entget line))
              (princ (strcat " " (itoa (vla-get-color obj)) (if (or (assoc 420 ed) (assoc 430 ed)) " kept" " gone"))))
            "#,
            &mut host,
        );
        let out = host.captured_output.lock().unwrap().join("");
        assert!(ok, "eval failed: {out}");
        assert!(out.contains("PANTONE/437 C/3 1 gone"), "{out}");
    }

    #[test]
    fn block_add_nonzero_origin_copyobjects_and_explode_roundtrip() {
        let mut host = crate::context::DebugHost::new(None);
        let ok = eval_lisp_expr(
            r#"
            (progn
              (setq doc (vla-get-activedocument (vlax-get-acad-object)))
              (setq ms (vla-get-modelspace doc))
              (setq line (entmakex '((0 . "LINE") (8 . "0") (10 10.0 20.0 0.0) (11 20.0 20.0 0.0))))
              (setq obj (vlax-ename->vla-object line))
              ;; Create block with non-zero base point (10, 20, 0)
              (setq def (vla-add (vla-get-blocks doc) (vlax-3d-point '(10.0 20.0 0.0)) "$tmp_test"))
              (setq orig (vlax-safearray->list (vlax-variant-value (vla-get-origin def))))
              ;; Copy the line into the block definition
              (setq sa (vlax-make-safearray vlax-vbobject '(0 . 0)))
              (vlax-safearray-fill sa (list obj))
              (vla-copyobjects doc (vlax-make-variant sa) def)
              ;; Insert at (100, 50, 0) rotated 90 deg (pi/2)
              (setq blk (vla-insertblock ms (vlax-3d-point '(100.0 50.0 0.0)) "$tmp_test" 1.0 1.0 1.0 (/ pi 2.0)))
              (setq exp (vlax-safearray->list (vlax-variant-value (vla-explode blk))))
              (setq e0 (vlax-vla-object->ename (car exp)))
              (setq p10 (cdr (assoc 10 (entget e0))))
              (setq p11 (cdr (assoc 11 (entget e0))))
              (vla-delete blk)
              (vla-delete def)
              (princ (strcat "ORIG=" (rtos (car orig) 2 1) "," (rtos (cadr orig) 2 1)
                             " P10=" (rtos (car p10) 2 1) "," (rtos (cadr p10) 2 1)
                             " P11=" (rtos (car p11) 2 1) "," (rtos (cadr p11) 2 1)
                             " DEL=" (if (tblsearch "BLOCK" "$tmp_test") "no" "yes"))))
            "#,
            &mut host,
        );
        let out = host.captured_output.lock().unwrap().join("");
        assert!(ok, "eval failed: {out}");
        assert!(
            out.contains("ORIG=10,20 P10=100,50 P11=100,60 DEL=yes"),
            "unexpected block add/copy/explode output: {out}"
        );
    }

    #[test]
    fn vla_explode_nonuniform_circle_mirrored_and_minsert() {
        let mut host = crate::context::DebugHost::new(None);
        let ok = eval_lisp_expr(
            r#"
            (progn
              (setq doc (vla-get-activedocument (vlax-get-acad-object)))
              (setq ms (vla-get-modelspace doc))
              ;; Block with a circle at (0,0,0) radius 5
              (entmake '((0 . "BLOCK") (2 . "CIRCBLK") (70 . 0) (10 0.0 0.0 0.0)))
              (entmake '((0 . "CIRCLE") (8 . "0") (10 0.0 0.0 0.0) (40 . 5.0)))
              (entmake '((0 . "ENDBLK")))
              ;; 1) Non-uniform scale X=2, Y=1 around a circle -> ELLIPSE
              (setq b1 (vla-insertblock ms (vlax-3d-point '(10.0 20.0 0.0)) "CIRCBLK" 2.0 1.0 1.0 0.0))
              (setq e1 (vlax-vla-object->ename (car (vlax-safearray->list (vlax-variant-value (vla-explode b1))))))
              (setq d1 (entget e1))
              (setq t1 (cdr (assoc 0 d1)))
              (setq c1 (cdr (assoc 10 d1)))
              (setq m1 (cdr (assoc 11 d1)))
              (setq r1 (cdr (assoc 40 d1)))

              ;; 2) Mirrored insert (210 = (0 0 -1)) around a circle at (3,0,0) radius 2
              (entmake '((0 . "BLOCK") (2 . "MIRBLK") (70 . 0) (10 0.0 0.0 0.0)))
              (entmake '((0 . "CIRCLE") (8 . "0") (10 3.0 0.0 0.0) (40 . 2.0)))
              (entmake '((0 . "ENDBLK")))
              (setq b2e (entmakex '((0 . "INSERT") (8 . "0") (2 . "MIRBLK") (10 10.0 0.0 0.0)
                                    (41 . 1.0) (42 . 1.0) (43 . 1.0) (50 . 0.0) (210 0.0 0.0 -1.0))))
              (setq e2 (vlax-vla-object->ename (car (vlax-safearray->list (vlax-variant-value (vla-explode (vlax-ename->vla-object b2e)))))))
              (setq d2 (entget e2))
              (setq t2 (cdr (assoc 0 d2)))
              (setq c2 (cdr (assoc 10 d2)))
              (setq n2 (cdr (assoc 210 d2)))

              ;; 3) Array insert (MINSERT) -> vla-Explode returns an error
              (setq b3e (entmakex '((0 . "INSERT") (8 . "0") (2 . "CIRCBLK") (10 0.0 0.0 0.0)
                                    (41 . 1.0) (42 . 1.0) (43 . 1.0) (50 . 0.0)
                                    (70 . 2) (71 . 3) (44 . 10.0) (45 . 10.0))))
              (setq err3 (vl-catch-all-apply 'vla-explode (list (vlax-ename->vla-object b3e))))

              (princ (strcat "T1=" t1
                             " C1=" (rtos (car c1) 2 1) "," (rtos (cadr c1) 2 1)
                             " M1=" (rtos (car m1) 2 1) "," (rtos (cadr m1) 2 1)
                             " R1=" (rtos r1 2 2)
                             " T2=" t2
                             " C2=" (rtos (car c2) 2 1) "," (rtos (cadr c2) 2 1)
                             " N2=" (rtos (caddr n2) 2 1)
                             " MINS=" (if (vl-catch-all-error-p err3) "err" "ok"))))
            "#,
            &mut host,
        );
        let out = host.captured_output.lock().unwrap().join("");
        assert!(ok, "eval failed: {out}");
        assert!(
            out.contains("T1=ELLIPSE C1=10,20 M1=10,0 R1=0.5 T2=CIRCLE C2=13,0 N2=-1 MINS=err")
                || out.contains("T1=ELLIPSE C1=10,20 M1=10,0 R1=0.50 T2=CIRCLE C2=13,0 N2=-1 MINS=err"),
            "unexpected explode results: {out}"
        );
    }

    #[test]
    fn vla_copyobjects_attributed_insert_into_block_resets_child_handles() {
        let mut host = crate::context::DebugHost::new(None);
        let setup = eval_lisp_expr(
            r#"
            (progn
              (entmake '((0 . "BLOCK") (2 . "TAGBLK") (70 . 2) (10 0.0 0.0 0.0)))
              (entmake '((0 . "ATTDEF") (8 . "0") (10 0.0 0.0 0.0) (40 . 1.0)
                         (1 . "VAL") (2 . "TAG") (3 . "Prompt") (70 . 0)))
              (entmake '((0 . "ENDBLK"))))
            "#,
            &mut host,
        );
        assert!(setup);

        // Add an attributed INSERT with explicit non-null ATTRIB and SEQEND handles, as the host stores it.
        let orig_attr_h = ocs_plugin_api::host::Handle::new(0x501);
        let orig_seqend_h = ocs_plugin_api::host::Handle::new(0x502);
        let mut ins = ocs_plugin_api::host::codec::entities::Insert::new(
            "TAGBLK",
            ocs_plugin_api::host::codec::types::Vector3::ZERO,
        );
        let mut attr = ocs_plugin_api::host::codec::entities::AttributeEntity::new(
            "TAG".to_string(),
            "HELLO".to_string(),
        );
        attr.common.handle = orig_attr_h;
        attr.common.owner_handle = ocs_plugin_api::host::Handle::new(0x500);
        ins.attributes.push(attr);
        ins.seqend_handle = Some(orig_seqend_h);
        let orig_h = host.add_entity(EntityType::Insert(Box::new(ins)));

        let ok = eval_lisp_expr(
            r#"
            (progn
              (setq doc (vla-get-activedocument (vlax-get-acad-object)))
              (setq ins (entlast))
              (setq hostdef (vla-add (vla-get-blocks doc) (vlax-3d-point '(0.0 0.0 0.0)) "HOSTBLK"))
              (setq sa (vlax-make-safearray vlax-vbobject '(0 . 0)))
              (vlax-safearray-fill sa (list (vlax-ename->vla-object ins)))
              (vla-copyobjects doc (vlax-make-variant sa) hostdef)
              (princ "OK"))
            "#,
            &mut host,
        );
        let out = host.captured_output.lock().unwrap().join("");
        assert!(ok && out.contains("OK"), "eval failed: {out}");

        let doc = host.document();
        let copy = doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Insert(i) if i.block_name == "TAGBLK" && i.common.handle != orig_h => {
                    Some(i)
                }
                _ => None,
            })
            .next()
            .expect("expected copied attributed insert inside HOSTBLK");
        assert_eq!(copy.attributes.len(), 1);
        assert_ne!(
            copy.attributes[0].common.handle, orig_attr_h,
            "copied insert must not share ATTRIB handle with original"
        );
        assert_ne!(
            copy.attributes[0].common.owner_handle,
            ocs_plugin_api::host::Handle::new(0x500),
            "copied insert must not share ATTRIB owner handle with original"
        );
        assert_ne!(
            copy.seqend_handle,
            Some(orig_seqend_h),
            "copied insert must not share SEQEND handle with original"
        );
    }

    #[test]
    fn refused_block_name_during_grread_returns_error() {
        let mut host = crate::context::DebugHost::new(None);
        // Pre-create a real block "DUP" in the host document.
        let ok = eval_lisp_expr(
            r#"(progn (entmake '((0 . "BLOCK") (2 . "DUP") (70 . 0) (10 0.0 0.0 0.0)))
                      (entmake '((0 . "LINE") (8 . "0") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0)))
                      (entmake '((0 . "ENDBLK"))))"#,
            &mut host,
        );
        assert!(ok);

        let snap = host.document().clone();
        let (bridge, _cmd) = crate::interactive::LispInteractiveBridge::new(
            String::new(),
            crate::interactive::InteractionMode::GrRead,
            snap.next_handle(),
            Some(snap),
        );
        crate::context::set_active_interactive(Some(bridge.clone()));

        // Hosted grread step: host refuses duplicate name "DUP" and invalid name "*BAD" ->
        // must return Err, never silently fall back to snapshot-only.
        {
            let _guard = crate::context::HostGuard::new(&mut host);
            let dup_err = super::block_objects::make_block("DUP", [0.0; 3]);
            assert!(
                dup_err.is_err(),
                "duplicate block name refused by host must return Err during grread"
            );
            assert!(
                !bridge.coordinator.is_snapshot_only_block("DUP"),
                "refused block name must not be marked snapshot-only"
            );

            let invalid_err = super::block_objects::make_block("*BAD", [0.0; 3]);
            assert!(
                invalid_err.is_err(),
                "invalid block name refused by host must return Err during grread"
            );
            assert!(
                !bridge.coordinator.is_snapshot_only_block("*BAD"),
                "refused invalid block name must not be marked snapshot-only"
            );
        }

        crate::context::set_active_interactive(None);
    }

    #[test]
    fn deferred_setvars_coalesces_to_last_write_preserving_order() {
        use ocs_plugin_api::host::{PluginRequestError, PluginRequestSender};
        use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};

        struct RecordingSender(Mutex<Vec<String>>);
        impl PluginRequestSender for RecordingSender {
            fn request(&self, req: PluginRequest) -> Result<PluginResponse, PluginRequestError> {
                match req {
                    PluginRequest::SetSystemVariable { name, value } => {
                        self.0.lock().unwrap().push(format!("{name} {value:?}"));
                        Ok(PluginResponse::SystemVariableResult(Ok(value)))
                    }
                    _ => Err(PluginRequestError("unused".into())),
                }
            }
        }

        let rec = Arc::new(RecordingSender(Mutex::new(Vec::new())));
        let mut host = crate::context::DebugHost::new(Some(rec.clone()));
        let edits = super::DeferredEdits {
            ticket: 0,
            tab_id: 0,
            made: Vec::new(),
            vars: vec![
                ("DIMZIN".into(), DxfValue::Int(0)),
                ("DIMZIN".into(), DxfValue::Int(8)),
                ("DIMZIN".into(), DxfValue::Int(0)),
                ("DIMZIN".into(), DxfValue::Int(8)),
            ],
            mods: Vec::new(),
            dels: Vec::new(),
            end_undo_group: false,
            selection: None,
        };
        edits.apply(&mut host);
        let cmds = rec.0.lock().unwrap();
        let dimzin_cmds: Vec<_> = cmds.iter().filter(|c| c.contains("DIMZIN")).collect();
        assert_eq!(
            dimzin_cmds.len(),
            1,
            "repeated DIMZIN toggles should coalesce to one final write, got: {dimzin_cmds:?}"
        );
        assert_eq!(dimzin_cmds[0], "DIMZIN Number(8.0)");
    }
}
