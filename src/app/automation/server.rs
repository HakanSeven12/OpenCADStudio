//! The headless session: standard input, the socket, batch runs and exports.

use super::*;

/// Run the headless JSON server. Default transport is stdin/stdout; with
/// `--port <N>` it instead listens on `127.0.0.1:<N>` and serves one client at
/// a time (the document session persists across reconnects); every socket
/// request carries `"token"` (see `rest::api_token`).
#[cfg(not(target_arch = "wasm32"))]
pub fn serve(read_only: bool) {
    let mut app = OpenCADStudio::new_headless(read_only);
    match port_arg() {
        Some(port) => serve_socket(
            &mut app,
            port,
            &std::sync::Arc::new(std::sync::atomic::AtomicU16::new(0)),
        ),
        None => serve_stdio(&mut app),
    }
}

/// Headless one-shot format conversion (`--export IN OUT`). Loads `input`,
/// writes `output` (format chosen from `output`'s extension), and returns a
/// process exit code (0 on success, 3 when MTEXT data, or an object that a DXF
/// or a converter's format cannot hold, would be lost without `allow_lossy`). No window is created.
#[cfg(not(target_arch = "wasm32"))]
pub fn export_headless(
    input: &std::path::Path,
    output: &std::path::Path,
    target_version: Option<&str>,
    allow_lossy: bool,
) -> i32 {
    crate::servers::allow_chosen(input);
    let doc = match crate::io::load_file(input) {
        Ok(doc) => doc,
        Err(e) => {
            eprintln!("export: cannot read {}: {e}", input.display());
            return 1;
        }
    };
    let servers = crate::io::drawing_servers::refused_servers(&doc);
    if !servers.is_empty() {
        eprintln!(
            "export: files on {} were not loaded: the server is not allowed",
            servers.join(", ")
        );
    }
    let version = match target_version {
        Some(value) => match crate::io::parse_target_version(value) {
            Ok(version) => version,
            Err(e) => {
                eprintln!("export: {e}");
                return 2;
            }
        },
        None => doc.version,
    };
    let is_dxf = output
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("dxf"));
    let mut losses: Vec<String> = crate::io::mtext_losses_on_save(&doc, version, is_dxf)
        .into_iter()
        .map(|(loss, count)| loss.message(count))
        .collect();
    if is_dxf {
        losses.extend(crate::io::dropped_on_dxf_save(&doc, version));
    }
    let extension = output.extension().unwrap_or_default().to_string_lossy();
    if let Some(format) = ocs_save::external_format(&extension) {
        let prepared = crate::io::prepare_document_for_save(doc.clone(), version);
        // A write that fails outright is reported by the save itself.
        losses.extend(ocs_save::external_losses(&prepared, format).unwrap_or_default());
    }
    for loss in &losses {
        eprintln!("export: {} would lose {loss}", output.display());
    }
    if !losses.is_empty() && !allow_lossy {
        eprintln!("export: refused; pass --allow-lossy to write it anyway");
        return 3;
    }
    match crate::io::save_copy(&doc, output, version, allow_lossy) {
        Ok(()) => {
            println!("Exported {} → {}", input.display(), output.display());
            0
        }
        Err(e) => {
            eprintln!("export: cannot write {}: {e}", output.display());
            1
        }
    }
}

/// Unattended script run (`--batch SCRIPT`, or `--each SCRIPT FILES...`)
/// with no window; returns the process exit code (2: unreadable script).
#[cfg(not(target_arch = "wasm32"))]
pub fn run_batch(script: &std::path::Path, files: &[PathBuf], read_only: bool) -> i32 {
    match std::fs::read_to_string(script) {
        Ok(text) => OpenCADStudio::new_headless(read_only).run_batch(&text, files),
        Err(e) => {
            eprintln!("batch: cannot read {}: {e}", script.display());
            2
        }
    }
}

/// `--port <N>` if present on the command line.
#[cfg(not(target_arch = "wasm32"))]
fn port_arg() -> Option<u16> {
    let mut args = std::env::args();
    while let Some(a) = args.next() {
        if a == "--port" {
            return args.next().and_then(|s| s.parse().ok());
        }
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn ready() -> Value {
    json!({
        "ok": true,
        "ready": true,
        "version": env!("OCS_APP_VERSION"),
        "session_id": super::super::control::session_id(),
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn serve_stdio(app: &mut OpenCADStudio) {
    let stdout = std::io::stdout();
    {
        let mut o = stdout.lock();
        let _ = writeln!(o, "{}", ready());
        let _ = o.flush();
    }
    // The lines are read on a thread of their own, so that what plugins ask
    // is served while the next request has not come yet, as in
    // `serve_socket`. One line waits at most.
    let (lines, incoming) = std::sync::mpsc::sync_channel::<String>(1);
    std::thread::spawn(move || {
        for line in lines_capped(std::io::stdin().lock(), MAX_LINE_BYTES) {
            let Ok(line) = line else { break };
            if lines.send(line).is_err() {
                break;
            }
        }
    });
    loop {
        let line = match incoming.recv_timeout(std::time::Duration::from_millis(50)) {
            Ok(line) => line,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                app.pump_plugin_requests();
                continue;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let resp = app.automation_op(line);
        let mut o = stdout.lock();
        let _ = writeln!(o, "{resp}");
        let _ = o.flush();
    }
}

/// Idle timeout for one `--serve` socket client — the same 15 s every other
/// transport in the codebase uses (`rest.rs`, `http_bridge.rs`,
/// `control::transport`), and the only one this path was missing.
#[cfg(not(target_arch = "wasm32"))]
const SERVE_IDLE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// Serve one socket client at a time on `127.0.0.1:port`. An idle client is
/// disconnected after [`SERVE_IDLE_TIMEOUT`] — the accept loop is
/// single-threaded, so a read that never completes would wedge the port for
/// every later client. The document session survives reconnects.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn serve_socket(
    app: &mut OpenCADStudio,
    port: u16,
    bound_port: &std::sync::Arc<std::sync::atomic::AtomicU16>,
) {
    serve_socket_with_idle(app, port, bound_port, SERVE_IDLE_TIMEOUT)
}

/// [`serve_socket`] with an explicit per-client idle timeout (a test seam;
/// production traffic uses [`SERVE_IDLE_TIMEOUT`]).
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn serve_socket_with_idle(
    app: &mut OpenCADStudio,
    port: u16,
    bound_port: &std::sync::Arc<std::sync::atomic::AtomicU16>,
    idle: std::time::Duration,
) {
    const SERVE_MAX_CONNECTIONS: usize = 8;

    struct ServeJob {
        request: String,
        reply: std::sync::mpsc::Sender<Value>,
    }

    let listener = match std::net::TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("--serve: cannot bind 127.0.0.1:{port}: {e}");
            return;
        }
    };
    let bound = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    bound_port.store(bound, std::sync::atomic::Ordering::SeqCst);
    eprintln!("OpenCADStudio --serve listening on 127.0.0.1:{bound}");
    crate::rest::announce_token();
    let workers = match crate::io::connection_workers::ConnectionWorkers::new(
        "ocs-serve",
        SERVE_MAX_CONNECTIONS,
    ) {
        Ok(workers) => workers,
        Err(error) => {
            eprintln!("--serve: cannot start connection workers: {error}");
            return;
        }
    };
    let (jobs, incoming) = std::sync::mpsc::channel::<ServeJob>();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let jobs = jobs.clone();
            workers.try_execute(move || {
                let _ = stream.set_write_timeout(Some(idle));
                let Ok(read_half) = stream.try_clone() else {
                    return;
                };
                let mut writer = stream;
                if writeln!(writer, "{}", ready()).is_err() || writer.flush().is_err() {
                    return;
                }
                let mut reader = std::io::BufReader::new(DeadlineStream::new(
                    read_half,
                    std::time::Instant::now() + idle,
                ));
                let mut authenticated = false;
                let mut line = String::new();
                loop {
                    match read_line_capped(&mut reader, &mut line, MAX_LINE_BYTES) {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {}
                    }
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        if !authenticated {
                            break;
                        }
                        continue;
                    }
                    // Loopback is shared by every process and user on the machine:
                    // each request carries the session token, like the GUI's own
                    // channel, and a connection that fails it is dropped.
                    let mut request: Value = serde_json::from_str(trimmed).unwrap_or(Value::Null);
                    if !crate::rest::token_matches(request["token"].as_str()) {
                        let _ = writeln!(writer, "{}", crate::rest::unauthorized());
                        let _ = writer.flush();
                        break;
                    }
                    authenticated = true;
                    if let Some(object) = request.as_object_mut() {
                        object.remove("token");
                    }
                    let (reply_tx, reply_rx) = std::sync::mpsc::channel();
                    if jobs
                        .send(ServeJob {
                            request: request.to_string(),
                            reply: reply_tx,
                        })
                        .is_err()
                    {
                        break;
                    }
                    let Ok(resp) = reply_rx.recv() else {
                        break;
                    };
                    if writeln!(writer, "{resp}").is_err() || writer.flush().is_err() {
                        break;
                    }
                    reader
                        .get_mut()
                        .set_deadline(std::time::Instant::now() + idle);
                }
            });
        }
    });

    loop {
        match incoming.recv_timeout(std::time::Duration::from_millis(50)) {
            Ok(job) => {
                let resp = app.automation_op(&job.request);
                let _ = job.reply.send(resp);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => app.pump_plugin_requests(),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}
