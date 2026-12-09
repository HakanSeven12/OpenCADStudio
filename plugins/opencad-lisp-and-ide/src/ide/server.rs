use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufReader, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use crate::ide::protocol::{
    port_file_path, read_bounded_line, DebugCommand, DebugEvent, IdeToPlugin, ParenBreakpoint,
    PluginToIde, MAX_AUTH_LINE_BYTES, MAX_AUTOMATION_REPLY_BYTES, MAX_IPC_LINE_BYTES,
};

const MAX_ACTIVE_CLIENTS: usize = 16;
static ACTIVE_HANDLERS: AtomicUsize = AtomicUsize::new(0);
static ACTIVE_CLIENTS: Mutex<Vec<Arc<Mutex<TcpStream>>>> = Mutex::new(Vec::new());
static ACTIVE_BREAKPOINTS: Mutex<Option<HashMap<String, HashSet<ParenBreakpoint>>>> =
    Mutex::new(None);
static ACTIVE_DEBUG_FILE: Mutex<Option<String>> = Mutex::new(None);
static DEBUG_COMMAND_QUEUE: OnceLock<(Mutex<VecDeque<DebugCommand>>, Condvar)> = OnceLock::new();

fn debug_cmd_sync() -> &'static (Mutex<VecDeque<DebugCommand>>, Condvar) {
    DEBUG_COMMAND_QUEUE.get_or_init(|| (Mutex::new(VecDeque::new()), Condvar::new()))
}

pub fn set_active_debug_file(file: String) {
    *ACTIVE_DEBUG_FILE.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
    let guard = ACTIVE_BREAKPOINTS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(map) = guard.as_ref() {
        push_breakpoints_to_lisp_core(map);
    }
}

pub fn get_active_debug_file() -> String {
    ACTIVE_DEBUG_FILE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_else(|| "script.lsp".to_string())
}

pub fn clear_debug_command_queue() {
    let (lock, _) = debug_cmd_sync();
    lock.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub fn push_debug_command(cmd: DebugCommand) {
    if let DebugCommand::SetBreakpoints(bps) = cmd {
        let active_file = get_active_debug_file();
        sync_breakpoints_for_file(active_file, bps);
        return;
    }
    let (lock, cvar) = debug_cmd_sync();
    lock.lock().unwrap_or_else(|e| e.into_inner()).push_back(cmd);
    cvar.notify_one();
}

fn stop_paused_debugger_and_wait(timeout: Duration) {
    if !crate::rust_lisp::is_currently_paused_in_debugger() {
        return;
    }
    push_debug_command(DebugCommand::Stop);
    let start = std::time::Instant::now();
    while crate::rust_lisp::is_currently_paused_in_debugger() && start.elapsed() < timeout {
        thread::sleep(Duration::from_millis(10));
    }
}

pub fn wait_for_debug_command() -> DebugCommand {
    let (lock, cvar) = debug_cmd_sync();
    let mut queue = lock.lock().unwrap_or_else(|e| e.into_inner());
    let mut ticks = 0u32;
    loop {
        if let Some(cmd) = queue.pop_front() {
            return cmd;
        }
        if !has_active_clients() {
            return DebugCommand::Stop;
        }
        // Send a keepalive immediately on first wait (ticks == 0),
        // and subsequently every 15 seconds (60 ticks @ 250ms).
        if ticks % 60 == 0 && queue.is_empty() {
            drop(queue);
            crate::rust_lisp::send_host_keepalive();
            queue = lock.lock().unwrap_or_else(|e| e.into_inner());
        }
        let (q, _) = cvar
            .wait_timeout(queue, Duration::from_millis(250))
            .unwrap_or_else(|e| e.into_inner());
        queue = q;
        ticks = ticks.wrapping_add(1);
    }
}

fn push_breakpoints_to_lisp_core(map: &HashMap<String, HashSet<ParenBreakpoint>>) {
    let active_file = get_active_debug_file();
    let active_key = std::path::Path::new(&active_file)
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or(&active_file)
        .to_lowercase();
    let vec_bps: Vec<(u32, u32)> = map
        .get(&active_file)
        .or_else(|| map.get(&active_key))
        .map(|set| {
            set.iter()
                .map(|bp| (bp.line as u32, bp.col as u32))
                .collect()
        })
        .unwrap_or_default();
    lisp_core::set_debug_breakpoints(vec_bps);
}

pub fn sync_breakpoints_for_file(file: String, breakpoints: Vec<ParenBreakpoint>) {
    let key = std::path::Path::new(&file)
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or(&file)
        .to_lowercase();
    let mut guard = ACTIVE_BREAKPOINTS.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    if breakpoints.is_empty() {
        map.remove(&key);
        map.remove(&file);
    } else {
        let set: HashSet<ParenBreakpoint> = breakpoints.into_iter().collect();
        map.insert(key.clone(), set.clone());
        map.insert(file.clone(), set);
    }
    let debug_active =
        crate::rust_lisp::is_debug_session_active() || crate::rust_lisp::is_debug_task_running();
    let matches_active = !debug_active || {
        let active = get_active_debug_file();
        let active_key = std::path::Path::new(&active)
            .file_name()
            .and_then(|f| f.to_str())
            .unwrap_or(&active)
            .to_lowercase();
        active == file || active_key == key
    };
    if matches_active {
        if !debug_active {
            *ACTIVE_DEBUG_FILE.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
        }
        push_breakpoints_to_lisp_core(map);
    }
}

pub fn get_active_breakpoints() -> HashMap<String, HashSet<ParenBreakpoint>> {
    ACTIVE_BREAKPOINTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

pub fn has_active_breakpoints() -> bool {
    ACTIVE_BREAKPOINTS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|m| m.values().any(|s| !s.is_empty()))
}

enum MiniTok {
    Open,
    Close,
    Quote,
    Atom(String),
}

fn tokenize_lisp_atoms(code: &str) -> Vec<MiniTok> {
    let bytes = code.as_bytes();
    let len = bytes.len();
    let mut out = Vec::new();
    let mut i = 0usize;

    while i < len {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b';' && i + 1 < len && bytes[i + 1] == b'|' {
            let mut depth = 1usize;
            i += 2;
            while i < len && depth > 0 {
                if i + 1 < len && bytes[i] == b';' && bytes[i + 1] == b'|' {
                    depth += 1;
                    i += 2;
                } else if i + 1 < len && bytes[i] == b'|' && bytes[i + 1] == b';' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }
        if b == b';' {
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'"' {
            i += 1;
            let mut esc = false;
            while i < len {
                if esc {
                    esc = false;
                } else if bytes[i] == b'\\' {
                    esc = true;
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if b == b'(' {
            out.push(MiniTok::Open);
            i += 1;
            continue;
        }
        if b == b')' {
            out.push(MiniTok::Close);
            i += 1;
            continue;
        }
        if b == b'\'' || b == b'`' || b == b',' {
            out.push(MiniTok::Quote);
            i += 1;
            if b == b',' && i < len && bytes[i] == b'@' {
                i += 1;
            }
            continue;
        }
        if b == b'#' && i + 1 < len && bytes[i + 1] == b'\'' {
            out.push(MiniTok::Quote);
            i += 2;
            continue;
        }
        let start = i;
        while i < len {
            let c = bytes[i];
            if c.is_ascii_whitespace() || matches!(c, b'(' | b')' | b'"' | b';' | b'\'' | b'`' | b',') {
                break;
            }
            i += 1;
        }
        out.push(MiniTok::Atom(code[start..i].to_ascii_lowercase()));
    }
    out
}

fn extract_defined_c_command(code: &str) -> Option<String> {
    let toks = tokenize_lisp_atoms(code);
    let mut last_cmd = None;
    for (idx, w) in toks.windows(3).enumerate() {
        if idx > 0 && matches!(toks[idx - 1], MiniTok::Quote) {
            continue;
        }
        if let [MiniTok::Open, MiniTok::Atom(head), MiniTok::Atom(sym)] = w {
            if head == "defun" || head == "defun-q" {
                if let Some(cmd) = sym.strip_prefix("c:") {
                    if !cmd.is_empty() {
                        last_cmd = Some(cmd.to_string());
                    }
                }
            }
        }
    }
    if let Some(ref cmd) = last_cmd {
        let target = format!("c:{cmd}");
        for (idx, w) in toks.windows(2).enumerate() {
            if idx > 0 && matches!(toks[idx - 1], MiniTok::Quote) {
                continue;
            }
            if let [MiniTok::Open, MiniTok::Atom(callee)] = w {
                if callee == &target {
                    return None;
                }
            }
        }
    }
    last_cmd
}

pub fn has_active_clients() -> bool {
    let snapshot: Vec<Arc<Mutex<TcpStream>>> = {
        let clients = ACTIVE_CLIENTS.lock().unwrap_or_else(|e| e.into_inner());
        clients.clone()
    };
    let mut dead = Vec::new();
    let mut any_alive = false;
    for client_mutex in &snapshot {
        let alive = match client_mutex.try_lock() {
            Ok(stream) => stream.peer_addr().is_ok(),
            Err(std::sync::TryLockError::WouldBlock) => true,
            Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner().peer_addr().is_ok(),
        };
        if alive {
            any_alive = true;
        } else {
            dead.push(Arc::clone(client_mutex));
        }
    }
    if !dead.is_empty() {
        let mut clients = ACTIVE_CLIENTS.lock().unwrap_or_else(|e| e.into_inner());
        clients.retain(|c| !dead.iter().any(|d| Arc::ptr_eq(c, d)));
    }
    any_alive
}

/// Attempts to focus an active IDE window. Returns true if at least one client
/// was reachable and successfully received the focus message. If no clients exist
/// or all fail, prunes disconnected clients and returns false.
pub fn focus_or_check_alive() -> bool {
    let Ok(json) = serde_json::to_string(&PluginToIde::FocusWindow) else { return false };
    let line = format!("{json}\n");
    let snapshot: Vec<Arc<Mutex<TcpStream>>> = {
        ACTIVE_CLIENTS.lock().unwrap_or_else(|e| e.into_inner()).clone()
    };
    let mut any_alive = false;
    let mut dead = Vec::new();
    for client_mutex in &snapshot {
        let mut stream = client_mutex.lock().unwrap_or_else(|e| e.into_inner());
        let ok = stream.write_all(line.as_bytes()).is_ok() && stream.flush().is_ok();
        if ok {
            any_alive = true;
        } else {
            dead.push(Arc::clone(client_mutex));
        }
    }
    if !dead.is_empty() {
        let mut clients = ACTIVE_CLIENTS.lock().unwrap_or_else(|e| e.into_inner());
        clients.retain(|c| !dead.iter().any(|d| Arc::ptr_eq(c, d)));
    }
    any_alive
}

/// Broadcast a message from the plugin to all connected IDE instances.
pub fn broadcast_to_ide(msg: &PluginToIde) {
    let Ok(json) = serde_json::to_string(msg) else { return };
    let line = format!("{json}\n");
    let snapshot: Vec<Arc<Mutex<TcpStream>>> = {
        ACTIVE_CLIENTS.lock().unwrap_or_else(|e| e.into_inner()).clone()
    };
    let mut dead = Vec::new();
    for client_mutex in &snapshot {
        let mut stream = client_mutex.lock().unwrap_or_else(|e| e.into_inner());
        let ok_write = stream.write_all(line.as_bytes()).is_ok();
        let _ = stream.flush();
        if !ok_write {
            dead.push(Arc::clone(client_mutex));
        }
    }
    if !dead.is_empty() {
        let mut clients = ACTIVE_CLIENTS.lock().unwrap_or_else(|e| e.into_inner());
        clients.retain(|c| !dead.iter().any(|d| Arc::ptr_eq(c, d)));
    }
}

/// Broadcast a console log string to the connected IDE console.
pub fn ide_log(text: &str, is_error: bool) {
    broadcast_to_ide(&PluginToIde::ConsoleOutput {
        text: text.to_string(),
        is_error,
    });
}

/// Broadcast a selection change event to the connected IDE.
pub fn ide_selection_changed(handles: Vec<u64>) {
    broadcast_to_ide(&PluginToIde::SelectionChanged { handles });
}

static SERVER_ONCE: std::sync::Once = std::sync::Once::new();

/// The secret an IDE must send as its first line; it reaches the IDE only
/// through the user-only port file, so another local user or a process that
/// merely finds the port cannot run LISP here.
static SERVER_TOKEN: OnceLock<String> = OnceLock::new();

fn new_token() -> Option<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).ok()?;
    Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && std::hint::black_box(a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y))) == 0
}

/// `port` and the token on two lines, readable by this user only (written atomically).
fn write_port_file(path: &std::path::Path, port: u16, token: &str) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let _ = std::fs::create_dir_all(parent);
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("ocide_port.txt");
    let tmp_path = parent.join(format!("{file_name}.tmp.{}", std::process::id()));
    let _ = std::fs::remove_file(&tmp_path);

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let write_res = (|| -> std::io::Result<()> {
        let mut f = options.open(&tmp_path)?;
        f.write_all(format!("{port}\n{token}\n").as_bytes())?;
        f.flush()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(path);
        if let Err(e2) = std::fs::rename(&tmp_path, path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(e2);
        }
        let _ = e;
    }
    Ok(())
}

/// Start the background IPC server listening on localhost ephemeral port.
/// Called when OCIDE is launched, not at plugin load, so nothing listens
/// for a user who never opens the IDE.
// ponytail: once started it listens until OCS exits; stopping it when the
// last IDE disconnects needs a non-blocking accept loop.
pub fn start_ide_server() {
    SERVER_ONCE.call_once(|| {
        let Some(token) = new_token() else {
            eprintln!("[plugin] [OCIDE Server] No random source for the connection token; the IDE server stays off.");
            return;
        };
        let _ = SERVER_TOKEN.set(token.clone());
        let listener = match TcpListener::bind("127.0.0.1:0") {
            Ok(l) => l,
            Err(e) => {
                eprintln!("[plugin] [OCIDE Server] Failed to bind TCP listener: {e}");
                return;
            }
        };

        let port = match listener.local_addr() {
            Ok(addr) => addr.port(),
            Err(e) => {
                eprintln!("[plugin] [OCIDE Server] Failed to get local port: {e}");
                return;
            }
        };

        // Write port file synchronously before spawning the accept loop or IDE process.
        let port_path = port_file_path();
        if let Some(parent) = port_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Err(e) = write_port_file(&port_path, port, &token) {
            eprintln!("[plugin] [OCIDE Server] Failed to write port file {}: {e}", port_path.display());
        } else {
            crate::paths::cleanup_stale_legacy_file(
                &port_path,
                &crate::paths::legacy_config_file("ocide_port.txt"),
            );
            eprintln!("[plugin] [OCIDE Server] Listening on 127.0.0.1:{port}, port written to {}", port_path.display());
        }

        thread::spawn(move || {
            for stream in listener.incoming() {
                match stream {
                    Ok(stream) => {
                        thread::spawn(move || {
                            handle_client(stream);
                        });
                    }
                    Err(e) => {
                        eprintln!("[plugin] [OCIDE Server] Incoming connection error: {e}");
                    }
                }
            }
        });
    });
}

struct HandlerGuard;
impl Drop for HandlerGuard {
    fn drop(&mut self) {
        ACTIVE_HANDLERS.fetch_sub(1, Ordering::AcqRel);
    }
}

struct ClientCleanup(Arc<Mutex<TcpStream>>);
impl Drop for ClientCleanup {
    fn drop(&mut self) {
        let mut clients = ACTIVE_CLIENTS.lock().unwrap_or_else(|e| e.into_inner());
        clients.retain(|c| !Arc::ptr_eq(c, &self.0));
    }
}

fn handle_client(stream: TcpStream) {
    let prev = ACTIVE_HANDLERS.fetch_add(1, Ordering::AcqRel);
    let _handler_guard = HandlerGuard;
    if prev >= MAX_ACTIVE_CLIENTS * 2 {
        let _ = stream.shutdown(Shutdown::Both);
        return;
    }

    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let reader_stream = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => {
            let _ = stream.shutdown(Shutdown::Both);
            return;
        }
    };
    let mut reader = BufReader::new(reader_stream);

    let first_line = read_bounded_line(&mut reader, MAX_AUTH_LINE_BYTES);
    let authorised = match (first_line, SERVER_TOKEN.get()) {
        (Ok(Some(first)), Some(token)) => constant_time_eq(first.trim().as_bytes(), token.as_bytes()),
        _ => false,
    };
    if !authorised {
        let _ = stream.shutdown(Shutdown::Both);
        return;
    }

    let _ = reader.get_ref().set_read_timeout(None);
    let stream_arc = Arc::new(Mutex::new(stream));
    {
        let mut clients = ACTIVE_CLIENTS.lock().unwrap_or_else(|e| e.into_inner());
        if clients.len() >= MAX_ACTIVE_CLIENTS {
            if let Ok(s) = stream_arc.lock() {
                let _ = s.shutdown(Shutdown::Both);
            }
            return;
        }
        clients.push(Arc::clone(&stream_arc));
    }
    let _cleanup = ClientCleanup(Arc::clone(&stream_arc));

    while let Ok(Some(line)) = read_bounded_line(&mut reader, MAX_IPC_LINE_BYTES) {
        // A line that is not the protocol ends the connection.
        let Ok(req) = serde_json::from_str::<IdeToPlugin>(&line) else { break };

        match req {
            IdeToPlugin::Ping => {
                let resp = PluginToIde::Pong;
                send_to_stream(&stream_arc, &resp);
            }
            IdeToPlugin::RunScript { title, code } => {
                eprintln!("[plugin] [OCIDE Server] Running OpenCAD LISP script: {title}");
                crate::dispatcher::set_last_dispatched_command(None);
                crate::rust_lisp::store_loaded_script(&title, &code);

                if title.ends_with(".py") {
                    send_to_stream(
                        &stream_arc,
                        &PluginToIde::ConsoleOutput {
                            text: "\n[IDE] Python support is currently shelved; only OpenCAD LISP (.lsp) execution is active.\n".to_string(),
                            is_error: true,
                        },
                    );
                    continue;
                }

                let stream_clone = Arc::clone(&stream_arc);
                let code_clone = code.clone();
                thread::spawn(move || {
                    match crate::rust_lisp::eval_lisp_str_headless(&code_clone) {
                        Ok(out_opt) => {
                            if let Some(out) = out_opt {
                                if !out.is_empty() {
                                    send_to_stream(
                                        &stream_clone,
                                        &PluginToIde::ConsoleOutput {
                                            text: format!("{out}\n"),
                                            is_error: false,
                                        },
                                    );
                                }
                            }
                        }
                        Err(e) => {
                            send_to_stream(
                                &stream_clone,
                                &PluginToIde::ConsoleOutput {
                                    text: format!("\n[IDE OpenCAD LISP Error] {e}\n"),
                                    is_error: true,
                                },
                            );
                        }
                    }
                });
            }
            IdeToPlugin::DebugScript {
                title,
                code,
                breakpoints,
                step_into,
            } => {
                eprintln!("[plugin] [OCIDE Server] Running/Debugging OpenCAD LISP script: {title} (step_into={step_into}, bps={})", breakpoints.len());
                crate::dispatcher::set_last_dispatched_command(None);
                crate::rust_lisp::store_loaded_script(&title, &code);
                sync_breakpoints_for_file(title.clone(), breakpoints);

                if title.ends_with(".py") {
                    send_to_stream(
                        &stream_arc,
                        &PluginToIde::ConsoleOutput {
                            text: "\n[IDE] Python support is currently shelved; only OpenCAD LISP (.lsp) execution is active.\n".to_string(),
                            is_error: true,
                        },
                    );
                    continue;
                }

                let stream_clone = Arc::clone(&stream_arc);
                let code_clone = code.clone();
                let title_clone = title.clone();
                thread::spawn(move || {
                    stop_paused_debugger_and_wait(Duration::from_secs(2));
                    clear_debug_command_queue();
                    set_active_debug_file(title_clone);
                    crate::rust_lisp::set_debug_task_running(true);
                    let c_cmd_opt = if step_into {
                        extract_defined_c_command(&code_clone)
                    } else {
                        None
                    };

                    if step_into && c_cmd_opt.is_none() {
                        lisp_core::set_debug_step_mode(lisp_core::DebugStepMode::StepInto);
                    } else {
                        lisp_core::set_debug_step_mode(lisp_core::DebugStepMode::None);
                    }

                    let (eval_res, load_emitted_finished) =
                        crate::rust_lisp::eval_lisp_str_headless_tracked(&code_clone, false);
                    match eval_res {
                        Ok(out_opt) => {
                            if let Some(out) = out_opt {
                                if !out.is_empty() {
                                    send_to_stream(
                                        &stream_clone,
                                        &PluginToIde::ConsoleOutput {
                                            text: format!("{out}\n"),
                                            is_error: false,
                                        },
                                    );
                                }
                            }
                            if let Some(cmd_name) = c_cmd_opt {
                                lisp_core::set_debug_step_mode(lisp_core::DebugStepMode::StepInto);
                                if !dispatch_command_to_cad_automation(&cmd_name) {
                                    let call_expr = format!("(c:{cmd_name})");
                                    let (cmd_res, cmd_emitted_finished) =
                                        crate::rust_lisp::eval_lisp_str_headless_tracked(&call_expr, true);
                                    match cmd_res {
                                        Ok(Some(out)) if !out.is_empty() => {
                                            send_to_stream(
                                                &stream_clone,
                                                &PluginToIde::ConsoleOutput {
                                                    text: format!("{out}\n"),
                                                    is_error: false,
                                                },
                                            );
                                        }
                                        Ok(_) => {}
                                        Err(e) => {
                                            crate::rust_lisp::set_debug_task_running(false);
                                            send_to_stream(
                                                &stream_clone,
                                                &PluginToIde::ConsoleOutput {
                                                    text: format!("\n[IDE OpenCAD LISP Error] {e}\n"),
                                                    is_error: true,
                                                },
                                            );
                                            broadcast_to_ide(&PluginToIde::DebugEvt(DebugEvent::Error(e)));
                                            return;
                                        }
                                    }
                                    crate::rust_lisp::set_debug_task_running(false);
                                    if !cmd_emitted_finished {
                                        broadcast_to_ide(&PluginToIde::DebugEvt(DebugEvent::Finished));
                                    }
                                }
                            } else {
                                crate::rust_lisp::set_debug_task_running(false);
                                if !load_emitted_finished {
                                    broadcast_to_ide(&PluginToIde::DebugEvt(DebugEvent::Finished));
                                }
                            }
                        }
                        Err(e) => {
                            crate::rust_lisp::set_debug_task_running(false);
                            lisp_core::set_debug_step_mode(lisp_core::DebugStepMode::None);
                            send_to_stream(
                                &stream_clone,
                                &PluginToIde::ConsoleOutput {
                                    text: format!("\n[IDE OpenCAD LISP Error] {e}\n"),
                                    is_error: true,
                                },
                            );
                            broadcast_to_ide(&PluginToIde::DebugEvt(DebugEvent::Error(e)));
                        }
                    }
                });
            }
            IdeToPlugin::DebugCmd(cmd) => {
                eprintln!("[plugin] [DEBUG] Received IdeToPlugin::DebugCmd({:?})", cmd);
                if matches!(cmd, DebugCommand::Stop) {
                    crate::rust_lisp::set_debug_task_running(false);
                    if crate::rust_lisp::is_currently_paused_in_debugger() {
                        push_debug_command(cmd);
                    } else {
                        clear_debug_command_queue();
                    }
                } else {
                    push_debug_command(cmd);
                }
            }
            IdeToPlugin::ReplEval { code, mode } => {
                if crate::rust_lisp::is_currently_paused_in_debugger() {
                    send_to_stream(
                        &stream_arc,
                        &PluginToIde::ConsoleOutput {
                            text: "[IDE] Debugger is paused. Resume or stop debugging before running REPL commands, or inspect variables in the Variables panel.\n".to_string(),
                            is_error: true,
                        },
                    );
                    continue;
                }
                let stream_clone = Arc::clone(&stream_arc);
                thread::spawn(move || {
                    let res = match mode {
                        crate::ide::protocol::ReplMode::Lisp => {
                            crate::rust_lisp::eval_lisp_str_headless(&code)
                                .map(|opt| opt.unwrap_or_default())
                        }
                        crate::ide::protocol::ReplMode::Python => {
                            Err("Python support is currently shelved; switch REPL mode to OpenCAD LISP.".to_string())
                        }
                    };

                    match res {
                        Ok(out) => {
                            if !out.is_empty() {
                                send_to_stream(
                                    &stream_clone,
                                    &PluginToIde::ConsoleOutput {
                                        text: format!("{out}\n"),
                                        is_error: false,
                                    },
                                );
                            }
                        }
                        Err(e) => {
                            send_to_stream(
                                &stream_clone,
                                &PluginToIde::ConsoleOutput {
                                    text: format!("Error: {e}\n"),
                                    is_error: true,
                                },
                            );
                        }
                    }
                });
            }
            IdeToPlugin::SyncBreakpoints { file, breakpoints } => {
                sync_breakpoints_for_file(file, breakpoints);
            }
            IdeToPlugin::RestartScript {
                title,
                code,
                breakpoints,
            } => {
                eprintln!("[plugin] [OCIDE Server] Restarting script: {title}");
                if let Some(bridge) = crate::context::active_interactive() {
                    bridge.coordinator.notify_finished();
                }

                crate::rust_lisp::store_loaded_script(&title, &code);
                sync_breakpoints_for_file(title.clone(), breakpoints);

                let last_cmd = crate::dispatcher::get_last_dispatched_command();
                let title_stem = std::path::Path::new(&title)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&title)
                    .to_lowercase();
                let clean_stem = title_stem
                    .strip_prefix("c-")
                    .or_else(|| title_stem.strip_prefix("c_"))
                    .unwrap_or(&title_stem);

                let cmd_to_dispatch = if let Some(ref cmd) = last_cmd {
                    let lower_cmd = cmd.to_lowercase();
                    let parts: Vec<&str> = lower_cmd.split_whitespace().collect();
                    if parts.contains(&clean_stem)
                        || parts.contains(&title_stem.as_str())
                        || lower_cmd.starts_with(clean_stem)
                        || lower_cmd.starts_with(&title_stem)
                    {
                        cmd.clone()
                    } else {
                        clean_stem.to_string()
                    }
                } else {
                    clean_stem.to_string()
                };

                let stream_clone = Arc::clone(&stream_arc);
                let code_clone = code.clone();

                thread::spawn(move || {
                    stop_paused_debugger_and_wait(Duration::from_secs(2));
                    clear_debug_command_queue();
                    std::thread::sleep(std::time::Duration::from_millis(50));

                    eprintln!("[plugin] [OCIDE Server] Attempting dispatch to CAD automation: {cmd_to_dispatch}");
                    if dispatch_command_to_cad_automation(&cmd_to_dispatch) {
                        send_to_stream(
                            &stream_clone,
                            &PluginToIde::ConsoleOutput {
                                text: format!("\n[IDE] Restarted command '{cmd_to_dispatch}' in OpenCADStudio.\n"),
                                is_error: false,
                            },
                        );
                    } else {
                        match crate::rust_lisp::eval_lisp_str_headless(&code_clone) {
                            Ok(out_opt) => {
                                if let Some(out) = out_opt {
                                    if !out.is_empty() {
                                        send_to_stream(
                                            &stream_clone,
                                            &PluginToIde::ConsoleOutput {
                                                text: format!("{out}\n"),
                                                is_error: false,
                                            },
                                        );
                                    }
                                }
                            }
                            Err(e) => {
                                send_to_stream(
                                    &stream_clone,
                                    &PluginToIde::ConsoleOutput {
                                        text: format!("\n[IDE OpenCAD LISP Error] {e}\n"),
                                        is_error: true,
                                    },
                                );
                            }
                        }
                    }
                });
            }
        }
    }
}

pub fn automation_dir() -> std::path::PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        std::path::PathBuf::from(appdata).join("OpenCADStudio").join("automation")
    } else if let Some(home) = std::env::var_os("HOME") {
        let mut p = std::path::PathBuf::from(home);
        #[cfg(target_os = "macos")]
        {
            p.push("Library");
            p.push("Application Support");
        }
        #[cfg(not(target_os = "macos"))]
        {
            if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
                p = std::path::PathBuf::from(xdg);
            } else {
                p.push(".config");
            }
        }
        p.join("OpenCADStudio").join("automation")
    } else {
        std::path::PathBuf::from("automation")
    }
}

pub fn dispatch_command_to_cad_automation(cmd: &str) -> bool {
    let dir = automation_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return false;
    };

    let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "json") {
            let mtime = entry.metadata().and_then(|m| m.modified()).unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            files.push((mtime, path));
        }
    }

    // Sort by last modified time descending (newest first)
    files.sort_by(|a, b| b.0.cmp(&a.0));

    for (_mtime, path) in files {
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&content) else {
            continue;
        };

        let Some(port) = val["port"].as_u64().map(|p| p as u16) else {
            continue;
        };
        let Some(token) = val["token"].as_str() else {
            continue;
        };

        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let Ok(mut stream) = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(600)) else {
            // Stale file from an old terminated session, prune it
            let _ = std::fs::remove_file(&path);
            continue;
        };

        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
        let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(5)));

        let req = serde_json::json!({
            "token": token,
            "op": "run",
            "cmd": cmd,
        });

        let line = format!("{}\n", req.to_string());
        if stream.write_all(line.as_bytes()).is_ok() && stream.flush().is_ok() {
            let mut reader = BufReader::new(stream);
            if let Ok(Some(reply_line)) = read_bounded_line(&mut reader, MAX_AUTOMATION_REPLY_BYTES) {
                eprintln!("[plugin] [Automation] Sent '{cmd}' to CAD (port {port}), reply: {}", reply_line.trim());
                return true;
            }
        }
    }

    false
}

fn send_to_stream(stream_arc: &Arc<Mutex<TcpStream>>, msg: &PluginToIde) {
    if let Ok(json) = serde_json::to_string(msg) {
        let line = format!("{json}\n");
        let mut stream = stream_arc.lock().unwrap_or_else(|e| e.into_inner());
        let _ = stream.write_all(line.as_bytes());
        let _ = stream.flush();
    }
}

#[cfg(windows)]
pub fn force_foreground_ide_sync() {
    // SAFETY: Standard Win32 window enumeration and focus API calls with valid buffers/handles.
    unsafe {
        extern "system" {
            fn GetForegroundWindow() -> *mut std::ffi::c_void;
            fn BringWindowToTop(hWnd: *mut std::ffi::c_void) -> i32;
            fn SetForegroundWindow(hWnd: *mut std::ffi::c_void) -> i32;
            fn ShowWindow(hWnd: *mut std::ffi::c_void, nCmdShow: i32) -> i32;
            fn IsIconic(hWnd: *mut std::ffi::c_void) -> i32;
            fn EnumWindows(lpEnumFunc: unsafe extern "system" fn(*mut std::ffi::c_void, isize) -> i32, lParam: isize) -> i32;
            fn GetWindowTextW(hWnd: *mut std::ffi::c_void, lpString: *mut u16, nMaxCount: i32) -> i32;
            fn SetWindowPos(
                hWnd: *mut std::ffi::c_void,
                hWndInsertAfter: *mut std::ffi::c_void,
                X: i32,
                Y: i32,
                cx: i32,
                cy: i32,
                uFlags: u32,
            ) -> i32;
        }

        const HWND_TOPMOST: *mut std::ffi::c_void = -1isize as *mut std::ffi::c_void;
        const HWND_NOTOPMOST: *mut std::ffi::c_void = -2isize as *mut std::ffi::c_void;
        const SWP_NOSIZE: u32 = 0x0001;
        const SWP_NOMOVE: u32 = 0x0002;
        const SWP_SHOWWINDOW: u32 = 0x0040;
        const SW_RESTORE: i32 = 9;

        unsafe extern "system" fn enum_proc(hwnd: *mut std::ffi::c_void, _: isize) -> i32 {
            let mut buf = [0u16; 256];
            let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), 256);
            if len > 0 {
                let title = String::from_utf16_lossy(&buf[..len as usize]);
                if title.contains("(OCIDE)") {
                    let fg = GetForegroundWindow();
                    if fg != hwnd {
                        if IsIconic(hwnd) != 0 {
                            ShowWindow(hwnd, SW_RESTORE);
                        }
                        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
                        SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
                        BringWindowToTop(hwnd);
                        SetForegroundWindow(hwnd);
                    }
                    return 0;
                }
            }
            1
        }
        EnumWindows(enum_proc, 0);
    }
}

#[cfg(windows)]
pub fn force_foreground_ide() {
    std::thread::spawn(force_foreground_ide_sync);
}

#[cfg(not(windows))]
pub fn force_foreground_ide_sync() {
    force_foreground_ide();
}

#[cfg(windows)]
pub fn force_foreground_ocide() {
    force_foreground_ide();
}

#[cfg(target_os = "macos")]
pub fn force_foreground_ide() {
    let _ = std::process::Command::new("osascript")
        .args(["-e", "tell application \"opencad_lisp_ide\" to activate"])
        .spawn();
}

#[cfg(target_os = "macos")]
pub fn force_foreground_ocide() {
    force_foreground_ide();
}

#[cfg(target_os = "linux")]
pub fn force_foreground_ide() {
    let _ = std::process::Command::new("wmctrl")
        .args(["-a", "OCIDE"])
        .spawn()
        .or_else(|_| {
            std::process::Command::new("xdotool")
                .args(["search", "--name", "OCIDE", "windowactivate"])
                .spawn()
        });
}

#[cfg(target_os = "linux")]
pub fn force_foreground_ocide() {
    force_foreground_ide();
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn force_foreground_ide() {}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn force_foreground_ocide() {}

#[cfg(windows)]
pub fn force_foreground_cad() {
    // SAFETY: Standard Win32 window enumeration and focus API calls with valid buffers/handles.
    std::thread::spawn(|| unsafe {
        extern "system" {
            fn GetForegroundWindow() -> *mut std::ffi::c_void;
            fn BringWindowToTop(hWnd: *mut std::ffi::c_void) -> i32;
            fn SetForegroundWindow(hWnd: *mut std::ffi::c_void) -> i32;
            fn ShowWindow(hWnd: *mut std::ffi::c_void, nCmdShow: i32) -> i32;
            fn IsIconic(hWnd: *mut std::ffi::c_void) -> i32;
            fn EnumWindows(lpEnumFunc: unsafe extern "system" fn(*mut std::ffi::c_void, isize) -> i32, lParam: isize) -> i32;
            fn GetWindowTextW(hWnd: *mut std::ffi::c_void, lpString: *mut u16, nMaxCount: i32) -> i32;
            fn SetWindowPos(
                hWnd: *mut std::ffi::c_void,
                hWndInsertAfter: *mut std::ffi::c_void,
                X: i32,
                Y: i32,
                cx: i32,
                cy: i32,
                uFlags: u32,
            ) -> i32;
        }

        const HWND_TOPMOST: *mut std::ffi::c_void = -1isize as *mut std::ffi::c_void;
        const HWND_NOTOPMOST: *mut std::ffi::c_void = -2isize as *mut std::ffi::c_void;
        const SWP_NOSIZE: u32 = 0x0001;
        const SWP_NOMOVE: u32 = 0x0002;
        const SWP_SHOWWINDOW: u32 = 0x0040;
        const SW_RESTORE: i32 = 9;

        unsafe extern "system" fn enum_proc(hwnd: *mut std::ffi::c_void, _: isize) -> i32 {
            let mut buf = [0u16; 256];
            let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), 256);
            if len > 0 {
                let title = String::from_utf16_lossy(&buf[..len as usize]);
                let is_cad = (title.contains("Open CAD Studio") || title.contains("OpenCAD"))
                    && !title.contains("(OCIDE)");
                if is_cad {
                    let fg = GetForegroundWindow();
                    if fg != hwnd {
                        if IsIconic(hwnd) != 0 {
                            ShowWindow(hwnd, SW_RESTORE);
                        }
                        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
                        SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
                        BringWindowToTop(hwnd);
                        SetForegroundWindow(hwnd);
                    }
                    return 0;
                }
            }
            1
        }
        EnumWindows(enum_proc, 0);
    });
}

#[cfg(target_os = "macos")]
pub fn force_foreground_cad() {
    let _ = std::process::Command::new("osascript")
        .args(["-e", "tell application \"OpenCADStudio\" to activate"])
        .spawn();
}

#[cfg(target_os = "linux")]
pub fn force_foreground_cad() {
    let _ = std::process::Command::new("wmctrl")
        .args(["-a", "Open CAD Studio"])
        .spawn()
        .or_else(|_| {
            std::process::Command::new("xdotool")
                .args(["search", "--name", "Open CAD Studio", "windowactivate"])
                .spawn()
        });
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub fn force_foreground_cad() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_c_command_ignores_comments_and_strings() {
        let code = r#"
            ; (defun c:fake1 () nil)
            ;| (defun c:fake2 () nil) |;
            (setq s "(defun c:fake3 () nil)")
            (defun-q c:real () (c:other) (princ))
        "#;
        assert_eq!(extract_defined_c_command(code).as_deref(), Some("real"));

        let suppressed = "(defun c:foo () nil) (c:foo)";
        assert_eq!(extract_defined_c_command(suppressed), None);

        let similar = "(defun c:foo () nil) (c:foobar)";
        assert_eq!(extract_defined_c_command(similar).as_deref(), Some("foo"));

        let quoted = "'(defun c:quoted () nil) (defun c:real2 () (c:quoted))";
        assert_eq!(extract_defined_c_command(quoted).as_deref(), Some("real2"));
    }

    #[test]
    fn write_port_file_overwrites_atomically() {
        let dir = std::env::temp_dir().join(format!("ocide_port_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("ocide_port.txt");
        write_port_file(&path, 1234, "tok1").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "1234\ntok1\n");
        write_port_file(&path, 5678, "tok2").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "5678\ntok2\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn auth_and_bounded_line_reject_bad_or_oversized_input() {
        assert!(constant_time_eq(b"secret123", b"secret123"));
        assert!(!constant_time_eq(b"secret123", b"secret124"));
        assert!(!constant_time_eq(b"secret123", b"secret"));

        let oversized = vec![b'a'; MAX_AUTH_LINE_BYTES + 16];
        let mut cursor = std::io::Cursor::new(oversized);
        let err = read_bounded_line(&mut cursor, MAX_AUTH_LINE_BYTES).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
        assert!(!has_active_clients());

        if let Ok(listener) = TcpListener::bind("127.0.0.1:0") {
            use std::io::Read;
            if let Ok(addr) = listener.local_addr() {
                if let Ok(mut client) = TcpStream::connect(addr) {
                    let (server_stream, _) = listener.accept().unwrap();
                    let t = thread::spawn(move || handle_client(server_stream));
                    let _ = client.write_all(b"wrong-token\n");
                    let _ = client.flush();
                    let mut buf = [0u8; 16];
                    let n = client.read(&mut buf).unwrap_or(0);
                    assert_eq!(n, 0, "unauthenticated client should be disconnected");
                    t.join().unwrap();
                    assert!(!has_active_clients());
                }
            }
        }
    }

    #[test]
    fn breakpoints_scope_to_active_file() {
        sync_breakpoints_for_file("alpha.lsp".into(), vec![ParenBreakpoint::new(3, 5)]);
        sync_breakpoints_for_file("beta.lsp".into(), vec![ParenBreakpoint::new(10, 2)]);
        let map = get_active_breakpoints();
        assert!(map.get("alpha.lsp").is_some_and(|s| s.contains(&ParenBreakpoint::new(3, 5))));
        assert!(map.get("beta.lsp").is_some_and(|s| s.contains(&ParenBreakpoint::new(10, 2))));

        // While debugging alpha.lsp, switching to beta.lsp must not switch active_debug_file.
        set_active_debug_file("alpha.lsp".into());
        crate::rust_lisp::set_debug_task_running(true);
        sync_breakpoints_for_file("beta.lsp".into(), vec![ParenBreakpoint::new(10, 2)]);
        assert_eq!(get_active_debug_file(), "alpha.lsp");
        crate::rust_lisp::set_debug_task_running(false);

        // Clean up test breakpoints
        sync_breakpoints_for_file("alpha.lsp".into(), vec![]);
        sync_breakpoints_for_file("beta.lsp".into(), vec![]);
    }
}
