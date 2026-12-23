//! The bridge to a running editor session: session discovery from
//! descriptor files, launching an editor when none exists, and the
//! `GuiClient` that forwards requests over a one-shot TCP exchange and
//! polls them to completion (with cancellation harvesting via the pump).
//!
//! Seam: [`BridgeTransport`] isolates the wire framing. Today the only
//! implementation is the one-shot `TcpBridge` (one connection per request,
//! reply read to EOF — matching the editor transport). A persistent,
//! multiplexed transport with editor push can replace it behind this trait
//! without touching `GuiClient`'s request/batch logic; `GuiClient` would
//! then hold a `Box<dyn BridgeTransport>` instead of calling the free
//! `exchange` function.

use crate::catalog::READ_OPS;
use crate::config::McpConfig;
use crate::mcp_managed::Mode;
use crate::error::CallError;
use crate::mcp_ops::{batch_bindings, evaluate_assertion, validate_execute_request};
use crate::protocol::with_bridge_identity;
use crate::tools::compact_state;
use crate::platform::private_descriptor;
#[cfg(any(windows, target_os = "macos"))]
use crate::platform::{live_pids_cached, stale_snapshot_may_delete};
#[cfg(target_os = "linux")]
use crate::platform::pid_alive;
use crate::platform::live_pids_invalidate;
use crate::pump::{CancelPump, PumpEvent, interactive_timeout, mcp_key, wait_deadline};
use crate::tools::hatch_patterns_catalog_response;
use crate::util::{iso8601_now, random_id, required_string};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::{BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

/// Wire transport to one editor session. See the module seam note.
#[allow(dead_code)]
pub(crate) trait BridgeTransport {
    fn exchange(
        &self,
        descriptor: &Descriptor,
        request: Value,
        timeout: Duration,
    ) -> Result<Value, CallError>;
}

/// The one-shot transport: one bounded request per connection. The
/// session client itself reuses a persistent connection (see
/// `GuiClient::exchange_persistent`); this remains for probe/dismiss
/// one-offs that must not disturb it.
#[allow(dead_code)]
pub(crate) struct TcpBridge;

#[allow(dead_code)]
impl BridgeTransport for TcpBridge {
    fn exchange(
        &self,
        descriptor: &Descriptor,
        request: Value,
        timeout: Duration,
    ) -> Result<Value, CallError> {
        exchange(descriptor, request, timeout)
    }
}
pub(crate) const MAX_REQUEST: usize = 1_048_576;
/// The editor did not answer within the read timeout: it is still running
/// this request or one queued before it (#5643). Not a dead connection.
pub(crate) const REPLY_TIMEOUT: &str = "The editor is still busy with a request";

/// Whether `error` is the [`REPLY_TIMEOUT`] of a busy editor.
pub(crate) fn is_reply_timeout(error: &CallError) -> bool {
    matches!(error, CallError::Infra(message) if message == REPLY_TIMEOUT)
}

/// What a request the editor has not answered yet reports: a request with an
/// id is running and can be polled; anything else is told to retry.
fn busy_reply(request_id: Option<&Value>) -> Value {
    match request_id.and_then(Value::as_str) {
        Some(id) => json!({
            "ok": true,
            "status": "running",
            "request_id": id,
            "note": "The editor is still running a request; poll ocs_read operation with this request_id",
        }),
        None => json!({
            "ok": false,
            "status": "failed",
            "code": "editor_busy",
            "error": "The editor is still running another request; retry when it finishes",
        }),
    }
}

pub(crate) const MAX_RESPONSE: u64 = 16 * 1024 * 1024;


#[derive(Clone, Deserialize)]
pub(crate) struct Descriptor {
    pub(crate) session_id: String,
    pub(crate) port: u16,
    pub(crate) token: String,
    /// GUI process id when the descriptor writer knows it. Used to skip dead
    /// sessions without a (possibly hanging) TCP probe; absent on legacy
    /// files, which keep the old probe path.
    #[serde(default)]
    pub(crate) pid: Option<u64>,
}


pub(crate) struct GuiClient {
    pub(crate) descriptor: Descriptor,
    pub(crate) state: Value,
    pub(crate) client_id: String,
    pub(crate) batches: VecDeque<BatchExecution>,
    /// MCP request id (as string) -> GUI request id for ops still pending
    /// server-side. Lets an idle-arriving `notifications/cancelled` find
    /// the GUI op to dismiss. Entries leave on terminal responses and
    /// dismissals; abandoned entries mirror GUI sessions that outlive
    /// interest (pre-existing behavior, two small strings each).
    pub(crate) inflight: HashMap<String, String>,
    /// GUI request ids dismissed by cancel/timeout: late completions and
    /// re-polls answer `cancelled` without touching the GUI. Capped.
    pub(crate) dismissed: VecDeque<String>,
    /// The reused bridge connection, opened lazily on first use and
    /// dropped (then re-opened) on any transport failure.
    pub(crate) conn: Option<PersistentConn>,
}

/// One persistent editor connection: requests marked `"persistent": true`
/// in `bridge_wire` keep it open across calls; an older editor answers
/// and closes, which the client treats as a reconnect-and-resend.
pub(crate) struct PersistentConn {
    pub(crate) writer: TcpStream,
    pub(crate) reader: BufReader<TcpStream>,
}


pub(crate) struct BatchExecution {
    pub(crate) id: String,
    /// The MCP client that made it; another client's id never finds it.
    pub(crate) client: String,
    pub(crate) request: Value,
    pub(crate) steps: Vec<Value>,
    pub(crate) next: usize,
    pub(crate) active: Option<String>,
    pub(crate) pending: Option<Value>,
    pub(crate) results: Vec<Value>,
    pub(crate) changes: Vec<Value>,
    pub(crate) state: Option<Value>,
    pub(crate) terminal: Option<Value>,
    /// Run the steps inside one held GUI transaction (batch `atomic: true`).
    pub(crate) atomic: bool,
    /// The transaction id (the tx_begin request id) for an atomic batch.
    pub(crate) tx_id: Option<String>,
    /// The GUI transaction is currently open for this batch.
    pub(crate) tx_open: bool,
    /// The GUI transaction was rolled back after a failure.
    pub(crate) rolled_back: bool,
    pub(crate) require_checked: bool,
    pub(crate) expect_checked: bool,
    /// Failure detail (`code`/`error`/`assertions`/...) merged into results.
    pub(crate) failure: Option<Value>,
    /// The tx_commit result object, once committed.
    pub(crate) tx_commit_result: Option<Value>,
}


fn bridge_wire(descriptor: &Descriptor, request: Value, persistent: bool) -> Result<Vec<u8>, CallError> {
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
    if persistent {
        // Ask the editor to keep this connection for the next request
        // (older editors answer and close anyway; the client reconnects).
        object.insert("persistent".into(), Value::Bool(true));
    }
    let mut wire = serde_json::to_vec(&Value::Object(object)).map_err(CallError::infra)?;
    wire.push(b'\n');
    if wire.len() > MAX_REQUEST {
        // Caller-caused (batch too big): model-actionable, stays Tool.
        return Err("Request exceeds 1 MiB".to_string().into());
    }
    Ok(wire)
}

fn connect_bridge(descriptor: &Descriptor, timeout: Duration) -> Result<TcpStream, CallError> {
    let stream = TcpStream::connect_timeout(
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
    Ok(stream)
}

/// Read one newline-terminated reply line, capped at [`MAX_RESPONSE`]
/// bytes (the cap the old read-to-EOF path enforced with `take`). An
/// empty return is EOF before any byte. Bytes are accumulated raw and
/// decoded once, so chunk boundaries cannot split a UTF-8 sequence.
fn read_reply_line(reader: &mut BufReader<TcpStream>) -> Result<String, CallError> {
    use std::io::BufRead as _;
    let mut bytes: Vec<u8> = Vec::new();
    loop {
        let available = reader.fill_buf().map_err(|error| {
            if matches!(
                error.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ) {
                CallError::infra(REPLY_TIMEOUT)
            } else {
                CallError::infra(error)
            }
        })?;
        if available.is_empty() {
            break;
        }
        match available.iter().position(|byte| *byte == b'\n') {
            Some(pos) => {
                bytes.extend_from_slice(&available[..=pos]);
                reader.consume(pos + 1);
                break;
            }
            None => {
                bytes.extend_from_slice(available);
                let consumed = available.len();
                reader.consume(consumed);
                if bytes.len() as u64 > MAX_RESPONSE {
                    return Err(CallError::infra(
                        "No valid OCS response; query request_id before retrying a mutation",
                    ));
                }
            }
        }
    }
    if bytes.len() as u64 > MAX_RESPONSE {
        return Err(CallError::infra(
            "No valid OCS response; query request_id before retrying a mutation",
        ));
    }
    String::from_utf8(bytes).map_err(CallError::infra)
}

pub(crate) fn exchange(
    descriptor: &Descriptor,
    request: Value,
    timeout: Duration,
) -> Result<Value, CallError> {
    let wire = bridge_wire(descriptor, request, false)?;
    let mut stream = connect_bridge(descriptor, timeout)?;
    stream.write_all(&wire).map_err(CallError::infra)?;
    let mut reader = BufReader::new(stream);
    let response = read_reply_line(&mut reader)?;
    if response.is_empty() {
        return Err(CallError::infra(
            "No valid OCS response; query request_id before retrying a mutation",
        ));
    }
    serde_json::from_str(response.trim_end()).map_err(CallError::infra)
}

pub(crate) fn descriptors() -> Result<Vec<(Descriptor, Value)>, String> {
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
                let state = match exchange(&descriptor, json!({"op":"hello"}), Duration::from_secs(1))
                {
                    Ok(state) => state,
                    // A busy editor still holds the session: list it with
                    // what it last answered (#5643).
                    Err(error) if is_reply_timeout(&error) => {
                        let last = probe_cache()
                            .lock()
                            .unwrap()
                            .get(path)
                            .map(|probe| probe.state.clone());
                        let mut state = last.unwrap_or_else(
                            || json!({"ok": true, "session_id": descriptor.session_id}),
                        );
                        state["busy"] = json!(true);
                        state
                    }
                    Err(_) => continue,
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
    pub(crate) state: Value,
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

pub(crate) fn log_file() -> Result<File, String> {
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
pub(crate) const STARTUP_LOCK_TTL_SECS: u64 = 60;

pub(crate) fn startup_lock_path_for(directory: &Path) -> PathBuf {
    directory.join(STARTUP_LOCK_FILE)
}

pub(crate) fn now_unix_secs() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn write_startup_lock_at(directory: &Path, pid: u64, started: u64) -> Result<(), String> {
    let text = serde_json::to_string(&json!({"pid": pid, "started": started}))
        .map_err(|error| error.to_string())?;
    // On a profile that never ran the editor nothing has made the folder yet.
    std::fs::create_dir_all(directory).map_err(|error| error.to_string())?;
    std::fs::write(startup_lock_path_for(directory), text).map_err(|error| error.to_string())
}

pub(crate) fn read_startup_lock_at(directory: &Path) -> Option<(u64, u64)> {
    let text = std::fs::read_to_string(startup_lock_path_for(directory)).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    Some((value.get("pid")?.as_u64()?, value.get("started")?.as_u64()?))
}

pub(crate) fn claim_pid_alive(pid: u64) -> bool {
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
pub(crate) fn try_claim_startup_lock(directory: &Path, pid: u64) -> bool {
    let now = now_unix_secs();
    if let Some((owner, started)) = read_startup_lock_at(directory) {
        let fresh = now.saturating_sub(started) < STARTUP_LOCK_TTL_SECS;
        if fresh && claim_pid_alive(owner) {
            return false;
        }
    }
    write_startup_lock_at(directory, pid, now).is_ok()
}

pub(crate) fn release_startup_lock(directory: &Path) {
    let _ = std::fs::remove_file(startup_lock_path_for(directory));
}

/// The arguments that start a session: the desktop editor in a new process,
/// or a session without a window, read-only when asked.
pub(crate) fn launch_args(headless: bool, read_only: bool) -> &'static [&'static str] {
    match (headless, read_only) {
        (false, _) => &["--new-instance"],
        (true, false) => &["--headless-session"],
        (true, true) => &["--headless-session", "--read-only"],
    }
}

pub(crate) fn start_gui(config: &McpConfig) -> Result<Child, String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let log = log_file()?;
    let stderr = log.try_clone().map_err(|error| error.to_string())?;
    Command::new(executable)
        .args(launch_args(config.headless, config.headless_read_only))
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(stderr))
        .spawn()
        .map_err(|error| error.to_string())
}

pub(crate) fn automation_dir() -> Result<PathBuf, String> {
    let base =
        ocs_base::config::config_dir().ok_or_else(|| "No user configuration directory".to_string())?;
    Ok(base.join("automation"))
}

pub(crate) fn sessions(launch_if_none: bool, config: &McpConfig) -> Result<Vec<Value>, String> {
    let mut available = descriptors()?;
    if available.is_empty() && launch_if_none {
        let directory = automation_dir()?;
        // A concurrent caller may already be starting the GUI: wait for its
        // descriptor instead of spawning another window.
        let claimed = try_claim_startup_lock(&directory, std::process::id() as u64);
        let mut child = if claimed {
            let child = start_gui(config)?;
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

pub(crate) fn insert_default(object: &mut Map<String, Value>, key: &str, value: Value) {
    if !object.contains_key(key) {
        object.insert(key.into(), value);
    }
}

impl GuiClient {
    pub(crate) fn connect(session_id: &str) -> Result<Self, CallError> {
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
            conn: None,
        })
    }

    /// Best-effort dismiss of a GUI-pending interactive op: the GUI resolves
    /// a pending `user_select`/`getpoint` as cancelled on `op == "cancel"`
    /// (see `app::control`), and late completions are dropped bridge-side
    /// via `dismissed`. Failures are ignored: dismissal races a GUI that may
    /// already be gone, and the outcome (Cancelled/timeout) stands either way.
    pub(crate) fn dismiss(&mut self, gui_id: Option<&str>) {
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

    /// Poll the running step of this client's batch `id` once, so a read of
    /// the batch (`batch_result`, `operation` with the batch id) shows where
    /// it stands instead of what it last saw (#5643). The batch is not
    /// advanced: sending the batch request again resumes it.
    pub(crate) fn refresh_batch_step(
        &mut self,
        client: &str,
        id: &str,
        pump: &mut CancelPump,
        mcp_id: Option<&Value>,
    ) {
        let Some(index) = self
            .batches
            .iter()
            .position(|batch| batch.id == id && batch.client == client && batch.terminal.is_none())
        else {
            return;
        };
        let Some(step_id) = self.batches[index].active.clone() else {
            return;
        };
        let poll = json!({"op":"operation","request_id":step_id});
        let Ok(mut response) = self.request(poll, 0.0, pump, mcp_id) else {
            return;
        };
        let batch = &mut self.batches[index];
        if let Some(object) = response.as_object_mut() {
            object.remove("state");
            object.insert("step".into(), Value::from(batch.next));
            object.insert("op".into(), batch.steps[batch.next]["op"].clone());
        }
        batch.pending = Some(response);
    }

    /// Managed mode (`crate::mcp_managed`): check a request an agent sent and
    /// rewrite its file fields before the editor sees it. Outside managed
    /// mode nothing changes.
    pub(crate) fn guard(
        &mut self,
        mode: &Mode,
        request: &mut Map<String, Value>,
        pump: &mut CancelPump,
    ) -> Result<(), CallError> {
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
        crate::mcp_managed::guard(mode, request, &client_id, &mut read)
            .map_err(|error| CallError::Tool(format!("managed mode: {error}")))
    }

    /// One request over the reused session connection. A transport
    /// failure drops the connection and resends once on a fresh one:
    /// safe because mutations carry the request_id the editor dedupes
    /// on, and reads/captures are repeatable.
    pub(crate) fn exchange_persistent(
        &mut self,
        request: Value,
        timeout: Duration,
    ) -> Result<Value, CallError> {
        let wire = bridge_wire(&self.descriptor, request, true)?;
        let mut last_error: Option<CallError> = None;
        for _attempt in 0..2 {
            if self.conn.is_none() {
                match connect_bridge(&self.descriptor, timeout) {
                    Ok(stream) => {
                        let writer = match stream.try_clone() {
                            Ok(writer) => writer,
                            Err(error) => {
                                return Err(CallError::infra(error.to_string()));
                            }
                        };
                        self.conn = Some(PersistentConn {
                            writer,
                            reader: BufReader::new(stream),
                        });
                    }
                    Err(error) => return Err(error),
                }
            }
            let conn = self.conn.as_mut().expect("connection opened above");
            let _ = conn.writer.set_read_timeout(Some(timeout));
            let _ = conn.writer.set_write_timeout(Some(timeout));
            let outcome = (|| -> Result<Value, CallError> {
                conn.writer.write_all(&wire).map_err(CallError::infra)?;
                let line = read_reply_line(&mut conn.reader)?;
                if line.is_empty() {
                    return Err(CallError::infra(
                        "No valid OCS response; query request_id before retrying a mutation",
                    ));
                }
                serde_json::from_str(line.trim_end()).map_err(CallError::infra)
            })();
            match outcome {
                Ok(value) => return Ok(value),
                // The request reached a busy editor: sending it again would
                // only queue it a second time behind itself.
                Err(error) if is_reply_timeout(&error) => {
                    self.conn = None;
                    return Err(error);
                }
                Err(error @ CallError::Infra(_)) => {
                    self.conn = None;
                    last_error = Some(error);
                }
                Err(error) => {
                    self.conn = None;
                    return Err(error);
                }
            }
        }
        Err(last_error.expect("two attempts both failed with infra errors"))
    }

    pub(crate) fn request(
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
        let deadline = Instant::now() + wait_deadline(&op, wait_seconds);
        // The editor answers once it has run the request, so a long one holds
        // the reply: wait for it as long as the caller asked (at least 15 s,
        // at most the 60 s cap), then report it running (#5643).
        let first_wait = wait_deadline(&op, wait_seconds)
            .clamp(Duration::from_secs(15), Duration::from_secs(60));
        let mut response = match self.exchange_persistent(Value::Object(object), first_wait) {
            Err(error) if is_reply_timeout(&error) => busy_reply(request_id.as_ref()),
            other => other?,
        };
        if response["code"].as_str() == Some("response_timeout") {
            response = busy_reply(request_id.as_ref());
        }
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
            let remaining = deadline
                .saturating_duration_since(Instant::now())
                .max(Duration::from_secs(1));
            response = match self.exchange_persistent(
                json!({"op":"operation","request_id":request_id}),
                remaining,
            ) {
                Err(error) if is_reply_timeout(&error) => busy_reply(Some(&request_id)),
                other => other?,
            };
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

    /// Best-effort rollback of the batch's held transaction. Returns whether
    /// the editor confirmed the rollback, and the refusal/error otherwise.
    fn attempt_tx_rollback(
        &mut self,
        batch: &BatchExecution,
        wait_seconds: f64,
        pump: &mut CancelPump,
        mcp_id: Option<&Value>,
    ) -> (bool, Option<String>) {
        let Some(tx_id) = batch.tx_id.as_deref() else {
            return (false, Some("atomic batch has no transaction id".into()));
        };
        let request = tx_control_request(
            "tx_rollback",
            tx_id,
            format!("{tx_id}-rollback"),
            None,
            batch_document_id(batch),
        );
        match self.request(request, wait_seconds, pump, mcp_id) {
            Ok(response) if response["ok"] == true => (true, None),
            Ok(response) => (
                false,
                Some(
                    response["error"]
                        .as_str()
                        .map(str::to_string)
                        .or_else(|| response["code"].as_str().map(str::to_string))
                        .unwrap_or_else(|| "transaction rollback was refused".into()),
                ),
            ),
            Err(error) => (false, Some(error.message().to_string())),
        }
    }

    /// Roll back the batch's transaction (when open) and record the outcome.
    fn rollback_and_mark(
        &mut self,
        batch: &mut BatchExecution,
        wait_seconds: f64,
        pump: &mut CancelPump,
        mcp_id: Option<&Value>,
    ) -> (bool, Option<String>) {
        if !batch.tx_open {
            return (false, None);
        }
        let (rolled_back, error) =
            self.attempt_tx_rollback(batch, wait_seconds, pump, mcp_id);
        batch.tx_open = false;
        if rolled_back {
            batch.rolled_back = true;
        }
        (rolled_back, error)
    }

    /// Cancellation of an atomic batch: roll the transaction back and build
    /// the (retained) terminal result the caller caches before reporting the
    /// cancel, so a retry with the same request_id never replays the steps
    /// against a rolled-back transaction.
    fn mark_atomic_cancel(
        &mut self,
        batch: &mut BatchExecution,
        wait_seconds: f64,
        pump: &mut CancelPump,
        mcp_id: Option<&Value>,
    ) -> Value {
        let (rolled_back, rollback_error) =
            self.rollback_and_mark(batch, wait_seconds, pump, mcp_id);
        let mut failure = json!({
            "code": "cancelled",
            "error": if rolled_back {
                "Batch cancelled; the transaction was rolled back"
            } else {
                "Batch cancelled; the transaction could not be rolled back"
            },
        });
        if let Some(error) = rollback_error {
            failure["rollback_error"] = json!(error);
        }
        batch.failure = Some(failure);
        batch_result(batch, "cancelled", false)
    }

    /// Evaluate `require`/`expect`/step assertions. An assertion with a
    /// `check` runs that read request (managed-mode guarded, like a step);
    /// without one it tests `step_response`. A failed or refused check fails
    /// its assertion. Only a client cancellation propagates as an error.
    #[allow(clippy::too_many_arguments)]
    fn run_assertions(
        &mut self,
        mode: &Mode,
        batch: &BatchExecution,
        assertions: &[Value],
        context: &str,
        step: Option<usize>,
        step_response: Option<&Value>,
        wait_seconds: f64,
        pump: &mut CancelPump,
        mcp_id: Option<&Value>,
    ) -> Result<(Vec<Value>, bool), CallError> {
        let mut details = Vec::new();
        for (index, assertion) in assertions.iter().enumerate() {
            let check = assertion.get("check");
            let check_op = check.and_then(|request| request["op"].as_str());
            let (target, dispatch_error) = if let Some(check_request) = check {
                let response = match check_request.as_object().cloned() {
                    Some(mut object) => {
                        for key in [
                            "request_id",
                            "client_id",
                            "revision",
                            "geometry_revision",
                            "camera_revision",
                            "selection",
                            "bindings",
                            "expect",
                        ] {
                            object.remove(key);
                        }
                        if !object.contains_key("document_id") {
                            if let Some(document_id) = batch_document_id(batch) {
                                object.insert("document_id".into(), document_id);
                            }
                        }
                        if check_op == Some("hatch_patterns") {
                            Ok(hatch_patterns_catalog_response(&Value::Object(object)))
                        } else {
                            match self.guard(mode, &mut object, pump) {
                                Ok(()) => self.request(
                                    Value::Object(object),
                                    wait_seconds,
                                    pump,
                                    mcp_id,
                                ),
                                Err(error) => Ok(json!({
                                    "ok": false, "code": "managed_mode", "error": error.message()
                                })),
                            }
                        }
                    }
                    None => Ok(json!({
                        "ok": false, "error": "check must be a request object"
                    })),
                };
                let response = match response {
                    Ok(response) => response,
                    Err(CallError::Cancelled) => return Err(CallError::Cancelled),
                    Err(error) => json!({"ok": false, "error": error.message()}),
                };
                let error = (response["ok"] != true).then(|| {
                    response["error"]
                        .as_str()
                        .map(str::to_string)
                        .or_else(|| response["code"].as_str().map(str::to_string))
                        .unwrap_or_else(|| "check request failed".into())
                });
                // Steps are compacted the same way (state/changes kept out).
                let mut target = response;
                if let Some(object) = target.as_object_mut() {
                    object.remove("state");
                    object.remove("changes");
                }
                (Some(target), error)
            } else {
                (step_response.cloned(), None)
            };
            let mut detail = match &target {
                Some(target) => evaluate_assertion(assertion, target),
                None => json!({"ok": false, "path": assertion["path"].as_str().unwrap_or(""), "exists": false, "actual": null, "error": "assertion has no check request or step response"}),
            };
            if let Some(error) = dispatch_error {
                detail["ok"] = json!(false);
                detail["error"] = json!(error);
            }
            detail["index"] = json!(index);
            detail["context"] = json!(context);
            if let Some(step) = step {
                detail["step"] = json!(step);
            }
            if let Some(check_op) = check_op {
                detail["check_op"] = json!(check_op);
            }
            details.push(detail);
        }
        let satisfied = details
            .iter()
            .all(|detail| detail["ok"].as_bool() == Some(true));
        Ok((details, satisfied))
    }

    pub(crate) fn execute_batch(
        &mut self,
        mode: &Mode,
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
            let atomic = request["atomic"].as_bool() == Some(true);
            let tx_id = if atomic {
                Some(format!("batch-tx-{}", random_id()?))
            } else {
                None
            };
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
                atomic,
                tx_id,
                tx_open: false,
                rolled_back: false,
                require_checked: false,
                expect_checked: false,
                failure: None,
                tx_commit_result: None,
            }
        };

        if let Some(result) = batch.terminal.clone() {
            self.batches.push_back(batch);
            return Ok(result);
        }

        // Preconditions first: a failed `require` runs nothing and opens no
        // transaction. A failed `tx_begin` forgets the batch (nothing was
        // retained), so the same request_id may retry it once the editor is
        // free.
        if batch.atomic && !batch.require_checked {
            batch.require_checked = true;
            let assertions = batch.request["require"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            if !assertions.is_empty() {
                let (details, satisfied) = self.run_assertions(
                    mode,
                    &batch,
                    &assertions,
                    "require",
                    None,
                    None,
                    wait_seconds,
                    pump,
                    mcp_id,
                )?;
                if !satisfied {
                    batch.failure = Some(json!({
                        "code": "assertion_failed",
                        "error": "Batch precondition (require) failed; nothing ran",
                        "assertions": details,
                    }));
                    let result = batch_result(&batch, "failed", false);
                    batch.terminal = Some(result.clone());
                    self.batches.push_back(batch);
                    trim_batches(&mut self.batches);
                    return Ok(result);
                }
            }
        }
        if batch.atomic && !batch.tx_open {
            let tx_id = match &batch.tx_id {
                Some(tx_id) => tx_id.clone(),
                None => {
                    let generated = format!("batch-tx-{}", random_id()?);
                    batch.tx_id = Some(generated.clone());
                    generated
                }
            };
            let label = batch.request["label"].as_str().map(str::to_string);
            let begin = tx_control_request(
                "tx_begin",
                &tx_id,
                tx_id.clone(),
                label.as_deref(),
                batch_document_id(&batch),
            );
            match self.request(begin, wait_seconds, pump, mcp_id) {
                Ok(response) if response["ok"] == true => {
                    batch.tx_open = true;
                    if let Some(state) = response.get("state") {
                        batch.state = Some(state.clone());
                    }
                }
                Ok(response) => {
                    batch.failure = Some(json!({
                        "code": response["code"].clone(),
                        "error": response["error"].clone(),
                    }));
                    return Ok(batch_result(&batch, "failed", false));
                }
                Err(error) => return Err(error),
            }
        }

        let deadline = Instant::now() + Duration::from_secs_f64(wait_seconds.clamp(0.0, 60.0));
        let mut attempted = false;
        loop {
            if batch.next == batch.steps.len() {
                // Batch-level postconditions gate completion (and the commit).
                if !batch.expect_checked {
                    batch.expect_checked = true;
                    let assertions = batch.request["expect"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default();
                    if !assertions.is_empty() {
                        let remaining = deadline
                            .saturating_duration_since(Instant::now())
                            .as_secs_f64();
                        let outcome = self.run_assertions(
                            mode,
                            &batch,
                            &assertions,
                            "expect",
                            None,
                            None,
                            remaining,
                            pump,
                            mcp_id,
                        );
                        match outcome {
                            Ok((_, true)) => {}
                            Ok((details, false)) => {
                                let (rolled_back, rollback_error) = if batch.atomic {
                                    self.rollback_and_mark(&mut batch, remaining, pump, mcp_id)
                                } else {
                                    (false, None)
                                };
                                let mut failure = json!({
                                    "code": "assertion_failed",
                                    "error": if batch.atomic && !rolled_back {
                                        "Batch expectation (expect) failed; the transaction could not be rolled back"
                                    } else if batch.atomic {
                                        "Batch expectation (expect) failed; rolled back"
                                    } else {
                                        "Batch expectation (expect) failed"
                                    },
                                    "assertions": details,
                                });
                                if let Some(error) = rollback_error {
                                    failure["rollback_error"] = json!(error);
                                }
                                batch.failure = Some(failure);
                                let result = batch_result(&batch, "failed", false);
                                batch.terminal = Some(result.clone());
                                self.batches.push_back(batch);
                                trim_batches(&mut self.batches);
                                return Ok(result);
                            }
                            Err(CallError::Cancelled) => {
                                if batch.atomic && batch.tx_open {
                                    let result = self.mark_atomic_cancel(
                                        &mut batch, remaining, pump, mcp_id,
                                    );
                                    batch.terminal = Some(result);
                                    self.batches.push_back(batch);
                                    trim_batches(&mut self.batches);
                                }
                                return Err(CallError::Cancelled);
                            }
                            Err(error) => {
                                self.batches.push_back(batch);
                                trim_batches(&mut self.batches);
                                return Err(error);
                            }
                        }
                    }
                }
                let waiting = batch
                    .state
                    .as_ref()
                    .is_some_and(|state| !state["command"].is_null());
                if batch.atomic && batch.tx_open {
                    let remaining = deadline
                        .saturating_duration_since(Instant::now())
                        .as_secs_f64();
                    if waiting {
                        // A command still waiting for input never finished:
                        // an atomic batch that did not complete rolls back.
                        let (_, rollback_error) =
                            self.rollback_and_mark(&mut batch, remaining, pump, mcp_id);
                        let mut failure = json!({
                            "code": "atomic_waiting_input",
                            "error": "Batch ended with a command waiting for input; the transaction was rolled back",
                        });
                        if let Some(error) = rollback_error {
                            failure["rollback_error"] = json!(error);
                        }
                        batch.failure = Some(failure);
                        let result = batch_result(&batch, "failed", false);
                        batch.terminal = Some(result.clone());
                        self.batches.push_back(batch);
                        trim_batches(&mut self.batches);
                        return Ok(result);
                    }
                    let tx_id = batch
                        .tx_id
                        .clone()
                        .expect("atomic batch has a transaction id");
                    let commit = tx_control_request(
                        "tx_commit",
                        &tx_id,
                        format!("{tx_id}-commit"),
                        None,
                        batch_document_id(&batch),
                    );
                    match self.request(commit, remaining, pump, mcp_id) {
                        Ok(response) if response["ok"] == true => {
                            batch.tx_open = false;
                            batch.tx_commit_result = Some(response["result"].clone());
                            if let Some(state) = response.get("state") {
                                batch.state = Some(state.clone());
                            }
                        }
                        Ok(response) => {
                            let (_, rollback_error) =
                                self.rollback_and_mark(&mut batch, remaining, pump, mcp_id);
                            let mut failure = json!({
                                "code": if response["code"].is_null() {
                                    json!("tx_commit_failed")
                                } else {
                                    response["code"].clone()
                                },
                                "error": if response["error"].is_null() {
                                    json!("The atomic transaction could not be committed; rolled back")
                                } else {
                                    response["error"].clone()
                                },
                            });
                            if let Some(error) = rollback_error {
                                failure["rollback_error"] = json!(error);
                            }
                            batch.failure = Some(failure);
                            let result = batch_result(&batch, "failed", false);
                            batch.terminal = Some(result.clone());
                            self.batches.push_back(batch);
                            trim_batches(&mut self.batches);
                            return Ok(result);
                        }
                        Err(error) => {
                            // Outcome uncertain (including a client cancel
                            // after the commit was sent): keep the batch
                            // resumable so the commit is replayed with the
                            // same request id instead of guessed at.
                            self.batches.push_back(batch);
                            trim_batches(&mut self.batches);
                            return Err(error);
                        }
                    }
                }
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
                if batch.atomic && batch.tx_open {
                    let result = self.mark_atomic_cancel(
                        &mut batch,
                        deadline
                            .saturating_duration_since(Instant::now())
                            .as_secs_f64(),
                        pump,
                        mcp_id,
                    );
                    batch.terminal = Some(result);
                    self.batches.push_back(batch);
                    trim_batches(&mut self.batches);
                }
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
                    match self.guard(mode, &mut step, pump) {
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
                // re-poll a dismissed step. An atomic batch first rolls its
                // transaction back and caches that terminal result.
                Err(CallError::Cancelled) => {
                    if batch.atomic && batch.tx_open {
                        let result = self.mark_atomic_cancel(
                            &mut batch,
                            deadline
                                .saturating_duration_since(Instant::now())
                                .as_secs_f64(),
                            pump,
                            mcp_id,
                        );
                        batch.terminal = Some(result);
                        self.batches.push_back(batch);
                        trim_batches(&mut self.batches);
                    }
                    return Err(CallError::Cancelled);
                }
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
                if batch.atomic && batch.tx_open {
                    let (_, rollback_error) = self.rollback_and_mark(
                        &mut batch,
                        deadline
                            .saturating_duration_since(Instant::now())
                            .as_secs_f64(),
                        pump,
                        mcp_id,
                    );
                    let mut failure = json!({
                        "code": "stale_state",
                        "error": response["error"].clone(),
                    });
                    if let Some(error) = rollback_error {
                        failure["rollback_error"] = json!(error);
                    }
                    batch.failure = Some(failure);
                }
                return Ok(batch_result(&batch, "failed", false));
            }

            if response["ok"].as_bool() == Some(false)
                || matches!(response["status"].as_str(), Some("failed" | "cancelled"))
            {
                if batch.atomic && batch.tx_open {
                    let (_, rollback_error) = self.rollback_and_mark(
                        &mut batch,
                        deadline
                            .saturating_duration_since(Instant::now())
                            .as_secs_f64(),
                        pump,
                        mcp_id,
                    );
                    let mut failure = json!({
                        "code": if response["code"].is_null() {
                            json!("batch_step_failed")
                        } else {
                            response["code"].clone()
                        },
                        "error": response["error"].clone(),
                    });
                    if let Some(error) = rollback_error {
                        failure["rollback_error"] = json!(error);
                    }
                    batch.failure = Some(failure);
                }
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
                if batch.atomic && batch.tx_open {
                    let (_, rollback_error) = self.rollback_and_mark(
                        &mut batch,
                        deadline
                            .saturating_duration_since(Instant::now())
                            .as_secs_f64(),
                        pump,
                        mcp_id,
                    );
                    let mut failure = json!({
                        "code": "atomic_waiting_input",
                        "error": "Step left a command waiting for input in an atomic batch; the transaction was rolled back",
                    });
                    if let Some(error) = rollback_error {
                        failure["rollback_error"] = json!(error);
                    }
                    batch.failure = Some(failure);
                    let result = batch_result(&batch, "failed", false);
                    batch.terminal = Some(result.clone());
                    self.batches.push_back(batch);
                    trim_batches(&mut self.batches);
                    return Ok(result);
                }
                let result = batch_result(&batch, "waiting_input", true);
                batch.terminal = Some(result.clone());
                self.batches.push_back(batch);
                trim_batches(&mut self.batches);
                return Ok(result);
            }
            // A step's own expectations gate the batch before the next step:
            // without a check they test the step result just recorded.
            let step_index = batch.next - 1;
            let expectations = batch.steps[step_index]["expect"]
                .as_array()
                .cloned()
                .filter(|expectations| !expectations.is_empty());
            if let Some(expectations) = expectations {
                let step_response = batch.results.last().cloned();
                let remaining = deadline
                    .saturating_duration_since(Instant::now())
                    .as_secs_f64();
                let outcome = self.run_assertions(
                    mode,
                    &batch,
                    &expectations,
                    "step",
                    Some(step_index),
                    step_response.as_ref(),
                    remaining,
                    pump,
                    mcp_id,
                );
                match outcome {
                    Ok((_, true)) => {}
                    Ok((details, false)) => {
                        let (rolled_back, rollback_error) = if batch.atomic {
                            self.rollback_and_mark(&mut batch, remaining, pump, mcp_id)
                        } else {
                            (false, None)
                        };
                        let mut failure = json!({
                            "code": "assertion_failed",
                            "error": if batch.atomic && !rolled_back {
                                format!("Batch step {step_index} expectation failed; the transaction could not be rolled back")
                            } else if batch.atomic {
                                format!("Batch step {step_index} expectation failed; rolled back")
                            } else {
                                format!("Batch step {step_index} expectation failed")
                            },
                            "step": step_index,
                            "assertions": details,
                        });
                        if let Some(error) = rollback_error {
                            failure["rollback_error"] = json!(error);
                        }
                        batch.failure = Some(failure);
                        let result = batch_result(&batch, "failed", false);
                        batch.terminal = Some(result.clone());
                        self.batches.push_back(batch);
                        trim_batches(&mut self.batches);
                        return Ok(result);
                    }
                    Err(CallError::Cancelled) => {
                        if batch.atomic && batch.tx_open {
                            let result =
                                self.mark_atomic_cancel(&mut batch, remaining, pump, mcp_id);
                            batch.terminal = Some(result);
                            self.batches.push_back(batch);
                            trim_batches(&mut self.batches);
                        }
                        return Err(CallError::Cancelled);
                    }
                    Err(error) => {
                        self.batches.push_back(batch);
                        trim_batches(&mut self.batches);
                        return Err(error);
                    }
                }
            }
        }
    }
}

/// `stale_state` on a batch's first step: the GUI refused before running
/// anything. On a later step, earlier steps have already run.
pub(crate) fn stale_before_first_step(batch: &BatchExecution, response: &Value) -> bool {
    batch.next == 1 && response["code"] == "stale_state"
}

/// A fresh `state` for each held connection, so an idle one is not left stale.
/// A connection whose active document changed keeps its state: the bridge
/// must not silently retarget its next edit.
/// Refresh each connected client's cached state from its editor. A
/// client whose editor no longer answers is dropped: its descriptor may
/// point at a dead port (or a restarted editor on a new one), and the
/// next use reconnects through discovery, which re-probes live sessions.
/// A busy editor (no answer within the timeout) keeps its client.
pub(crate) fn refresh_client_states(clients: &mut HashMap<String, GuiClient>) {
    let mut dead = Vec::new();
    for (session_id, client) in clients.iter_mut() {
        match exchange(
            &client.descriptor,
            json!({"op":"state"}),
            Duration::from_secs(5),
        ) {
            Ok(state) => {
                if adopt_refreshed_state(&client.state, &state) {
                    client.state = state;
                }
            }
            // Busy, not gone: keep it with its batches (#5643).
            Err(error) if is_reply_timeout(&error) => {}
            Err(_) => dead.push(session_id.clone()),
        }
    }
    for session_id in dead {
        clients.remove(&session_id);
    }
}

pub(crate) fn adopt_refreshed_state(current: &Value, fresh: &Value) -> bool {
    fresh["ok"] == true && fresh["document_id"] == current["document_id"]
}

/// When a `batch` request supplies `steps_file` instead of inline `steps`,
/// load the JSON file from disk and hydrate `steps` before validation.
pub(crate) fn hydrate_batch_steps_file(request: &mut Value) -> Result<(), String> {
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

pub(crate) fn batch_step_id(id: &str, step: usize) -> String {
    let hash = id
        .as_bytes()
        .iter()
        .fold(0xcbf29ce484222325u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
        });
    format!("batch-{hash:016x}-{step}")
}

/// The document an atomic batch (and its assertion checks) address, when the
/// batch request names one.
fn batch_document_id(batch: &BatchExecution) -> Option<Value> {
    batch.request.get("document_id").filter(|v| !v.is_null()).cloned()
}

/// One held-transaction control request. The begin request's id is the
/// transaction id; commit/rollback carry it as `tx_id` under their own
/// idempotency keys.
fn tx_control_request(
    op: &str,
    tx_id: &str,
    request_id: String,
    label: Option<&str>,
    document_id: Option<Value>,
) -> Value {
    let mut request = json!({"op": op, "request_id": request_id});
    if op != "tx_begin" {
        request["tx_id"] = json!(tx_id);
    }
    if let Some(label) = label {
        request["label"] = json!(label);
    }
    if let Some(document_id) = document_id {
        request["document_id"] = document_id;
    }
    request
}

pub(crate) fn batch_result(batch: &BatchExecution, status: &str, ok: bool) -> Value {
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
    if batch.atomic {
        result["atomic"] = json!(true);
        if let Some(tx_id) = &batch.tx_id {
            result["tx_id"] = json!(tx_id);
        }
        result["rolled_back"] = json!(batch.rolled_back);
    }
    if let Some(commit) = &batch.tx_commit_result {
        result["transaction"] = commit.clone();
    }
    if let Some(failure) = &batch.failure {
        if let Some(object) = failure.as_object() {
            for (key, value) in object {
                result[key] = value.clone();
            }
        }
    }
    if let Some(pending) = &batch.pending {
        result["active_step"] = pending.clone();
    }
    result
}

/// Project only the outgoing response; retained batch results stay lossless.
pub(crate) fn summarize_batch_response(mut response: Value, session_id: &str) -> Value {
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
    // A top-level assertion failure is not a step failure; surface it whole.
    if let Some(assertions) = response.get("assertions") {
        attention.push(json!({
            "code": response["code"],
            "error": response["error"],
            "assertions": assertions,
            "rolled_back": response["rolled_back"],
        }));
    }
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

pub(crate) fn cached_batch_result(
    client: &str,
    clients: &HashMap<String, GuiClient>,
    session_id: &str,
    request_id: &str,
) -> Result<Value, CallError> {
    // Never resume or recreate a batch here: this only reads the stored one
    // (the caller may have polled its running step first).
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

pub(crate) fn trim_batches(batches: &mut VecDeque<BatchExecution>) {
    while batches.len() > 64 {
        batches.pop_front();
    }
}

pub(crate) fn client<'a>(
    clients: &'a mut HashMap<String, GuiClient>,
    session_id: &str,
) -> Result<&'a mut GuiClient, CallError> {
    if !clients.contains_key(session_id) {
        clients.insert(session_id.into(), GuiClient::connect(session_id)?);
    }
    Ok(clients.get_mut(session_id).expect("client inserted"))
}


pub(crate) fn select_session_candidate(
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

pub(crate) fn resolve_intent_session(
    arguments: &Value,
    clients: &HashMap<String, GuiClient>,
    config: &McpConfig,
) -> Result<String, CallError> {
    let explicit = arguments["ocs_session_id"].as_str();
    let connected: Vec<String> = clients.keys().cloned().collect();
    if explicit.is_some_and(|id| !id.is_empty()) || !connected.is_empty() {
        return select_session_candidate(explicit, &connected, &[])?
            .ok_or_else(|| CallError::Tool("No OpenCADStudio session is available".to_string()));
    }
    let discovered = sessions(true, config).map_err(CallError::Infra)?;
    let discovered: Vec<String> = discovered
        .iter()
        .filter_map(|session| session["session_id"].as_str().map(str::to_string))
        .collect();
    select_session_candidate(None, &[], &discovered)?
        .ok_or_else(|| CallError::Tool("No OpenCADStudio session is available".to_string()))
}

pub(crate) fn normalize_intent_arguments(
    name: &str,
    arguments: &Value,
    clients: &HashMap<String, GuiClient>,
    config: &McpConfig,
) -> Result<Value, CallError> {
    let Some(descriptor) = crate::mcp_intent::find_descriptor(name) else {
        return Ok(arguments.clone());
    };
    let mut normalized = arguments.clone();
    normalized["ocs_session_id"] = json!(resolve_intent_session(arguments, clients, config)?);
    if descriptor.kind == crate::mcp_intent::IntentKind::Execute
        && normalized.get("request_id").is_none()
    {
        normalized["request_id"] = json!(random_id()?);
    }
    Ok(normalized)
}

pub(crate) fn resolve_batch_step(step: &Value, index: usize, results: &[Value]) -> Result<Value, String> {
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
    // Step expectations are the batch runner's, never the editor's: strip
    // before validation (strict ops reject unknown keys) and dispatch.
    if let Some(object) = resolved.as_object_mut() {
        object.remove("expect");
    }
    crate::mcp_ops::validate_request(&resolved, true)?;
    Ok(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{task_arguments, tool_result_era};
    use crate::testsupport::*;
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
    fn a_headless_launch_can_be_read_only() {
        assert_eq!(launch_args(false, true), ["--new-instance"]);
        assert_eq!(launch_args(true, false), ["--headless-session"]);
        assert_eq!(launch_args(true, true), ["--headless-session", "--read-only"]);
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
            atomic: false,
            tx_id: None,
            tx_open: false,
            rolled_back: false,
            require_checked: false,
            expect_checked: false,
            failure: None,
            tx_commit_result: None,
        };
        assert!(stale_before_first_step(&batch(1), &stale));
        assert!(!stale_before_first_step(&batch(2), &stale), "step 0 ran");
        assert!(!stale_before_first_step(
            &batch(1),
            &json!({"ok":false,"code":"command_busy"})
        ));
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
                atomic: false,
                tx_id: None,
                tx_open: false,
                rolled_back: false,
                require_checked: false,
                expect_checked: false,
                failure: None,
                tx_commit_result: None,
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

    /// A one-connection fake editor answering by op and recording op order.
    /// With `fail_second_create`, the second `entities_create` fails.
    fn fake_editor(
        fail_second_create: bool,
    ) -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let ops = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded = ops.clone();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            let mut creates = 0usize;
            while reader.read_line(&mut line).unwrap() > 0 {
                let request: Value = serde_json::from_str(&line).unwrap_or(json!({}));
                let op = request["op"].as_str().unwrap_or("").to_string();
                recorded.lock().unwrap().push(op.clone());
                if op == "entities_create" {
                    creates += 1;
                }
                line.clear();
                let state = json!({"document_id":5,"revision":1,"command":null});
                let reply = match op.as_str() {
                    "tx_begin" => json!({"ok":true,"status":"completed","result":{"tx_id":request["request_id"]},"state":state}),
                    "tx_commit" => json!({"ok":true,"status":"completed","result":{"entries":1,"committed":true},"state":state}),
                    "tx_rollback" => json!({"ok":true,"status":"completed","result":{"rolled_back":true},"state":state}),
                    "entities_create" if fail_second_create && creates > 1 => json!({"ok":false,"status":"failed","code":"create_failed","error":"nope","state":state}),
                    "entities_create" => json!({"ok":true,"status":"completed","result":{"handles":["2A"]},"changes":[{"handle":"2A","kind":"Added"}],"state":state}),
                    "query" => json!({"ok":true,"status":"completed","count":1,"entities":[{"handle":"2A"}],"state":state}),
                    _ => json!({"ok":true,"status":"completed","state":state}),
                };
                stream.write_all(format!("{reply}\n").as_bytes()).unwrap();
            }
        });
        (port, ops)
    }

    fn atomic_client(port: u16) -> GuiClient {
        GuiClient {
            descriptor: Descriptor {
                session_id: "s1".into(),
                port,
                token: "t".into(),
                pid: None,
            },
            state: json!({"document_id": 5, "revision": 0, "selection": []}),
            client_id: "test".into(),
            batches: VecDeque::new(),
            inflight: HashMap::new(),
            dismissed: VecDeque::new(),
            conn: None,
        }
    }

    fn recorded_ops(ops: &std::sync::Arc<std::sync::Mutex<Vec<String>>>) -> Vec<String> {
        ops.lock().unwrap().clone()
    }

    #[test]
    fn atomic_batch_commits_after_require_and_expect_pass() {
        let (port, ops) = fake_editor(false);
        let mut client = atomic_client(port);
        let request = json!({
            "op":"batch","request_id":"atomic-1","atomic":true,"document_id":5,
            "require":[{"check":{"op":"query"},"path":"/count","at_least":0}],
            "steps":[{"op":"entities_create","entities":[{"type":"Point","location":[0,0]}],
                "expect":[{"path":"/result/handles/0","equals":"2A"}]}],
            "expect":[{"check":{"op":"query"},"path":"/count","equals":1}]
        });
        let result = client
            .execute_batch(
                &crate::mcp_managed::Mode::Free,
                "stdio",
                request.clone(),
                5.0,
                &mut detached_pump(),
                None,
            )
            .unwrap();
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(result["status"], "completed");
        assert_eq!(result["atomic"], true);
        assert_eq!(result["rolled_back"], false);
        assert_eq!(result["transaction"]["entries"], 1);
        assert_eq!(
            recorded_ops(&ops),
            ["query", "tx_begin", "entities_create", "query", "tx_commit"]
        );
        // A retry returns the retained terminal result without replaying.
        let retry = client
            .execute_batch(&crate::mcp_managed::Mode::Free, "stdio", request, 5.0, &mut detached_pump(), None)
            .unwrap();
        assert_eq!(retry, result);
        assert_eq!(recorded_ops(&ops).len(), 5);
    }

    #[test]
    fn atomic_batch_rolls_back_when_a_step_fails() {
        let (port, ops) = fake_editor(true);
        let mut client = atomic_client(port);
        let create = json!({"op":"entities_create","entities":[{"type":"Point","location":[0,0]}]});
        let request = json!({
            "op":"batch","request_id":"atomic-2","atomic":true,"document_id":5,
            "steps":[create.clone(), create]
        });
        let result = client
            .execute_batch(&crate::mcp_managed::Mode::Free, "stdio", request, 5.0, &mut detached_pump(), None)
            .unwrap();
        assert_eq!(result["ok"], false, "{result}");
        assert_eq!(result["code"], "create_failed");
        assert_eq!(result["rolled_back"], true);
        assert_eq!(
            recorded_ops(&ops),
            ["tx_begin", "entities_create", "entities_create", "tx_rollback"]
        );
    }

    #[test]
    fn atomic_batch_require_failure_runs_nothing() {
        let (port, ops) = fake_editor(false);
        let mut client = atomic_client(port);
        let request = json!({
            "op":"batch","request_id":"atomic-3","atomic":true,"document_id":5,
            "require":[{"check":{"op":"query"},"path":"/count","at_least":5}],
            "steps":[{"op":"entities_create","entities":[{"type":"Point","location":[0,0]}]}]
        });
        let result = client
            .execute_batch(&crate::mcp_managed::Mode::Free, "stdio", request, 5.0, &mut detached_pump(), None)
            .unwrap();
        assert_eq!(result["ok"], false, "{result}");
        assert_eq!(result["code"], "assertion_failed");
        assert_eq!(result["rolled_back"], false);
        assert_eq!(result["assertions"][0]["actual"], 1);
        assert_eq!(recorded_ops(&ops), ["query"], "no transaction was opened");
    }

    #[test]
    fn atomic_batch_step_expectation_failure_rolls_back() {
        let (port, ops) = fake_editor(false);
        let mut client = atomic_client(port);
        let request = json!({
            "op":"batch","request_id":"atomic-4","atomic":true,"document_id":5,
            "steps":[{"op":"entities_create","entities":[{"type":"Point","location":[0,0]}],
                "expect":[{"path":"/result/handles/0","equals":"ZZ"}]}]
        });
        let result = client
            .execute_batch(&crate::mcp_managed::Mode::Free, "stdio", request, 5.0, &mut detached_pump(), None)
            .unwrap();
        assert_eq!(result["ok"], false, "{result}");
        assert_eq!(result["code"], "assertion_failed");
        assert_eq!(result["rolled_back"], true);
        assert_eq!(result["assertions"][0]["step"], 0);
        assert_eq!(
            recorded_ops(&ops),
            ["tx_begin", "entities_create", "tx_rollback"]
        );
    }
}
