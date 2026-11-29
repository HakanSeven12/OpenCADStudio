//! REST transport — the automation API over plain localhost HTTP.
//!
//! `OpenCADStudio --http 8090` serves the same operation dispatcher as
//! `--serve` behind resource-oriented JSON endpoints that any HTTP client —
//! curl, Python `urllib`/`requests`, JS `fetch`, C# `HttpClient` — can call
//! with no SDK and no AI-specific machinery. The REST layer is a thin
//! adapter: every route builds the protocol-1 JSON request and feeds the
//! shared `automation_op`, so GUI, stdio, TCP, MCP, wasm and HTTP all run
//! the identical handlers with identical validation, undo and idempotency.
//!
//! Conventions: one request per connection (`Connection: close`), JSON
//! bodies, loopback bind only, and every request carries
//! `Authorization: Bearer <token>` (see [`api_token`]). Loopback is shared by
//! every process and user on the machine, and a web page can aim requests at
//! it too, so the port alone proves nothing; no CORS headers are sent, so a
//! browser page cannot read an answer either.
//! Connections are served one thread each: a slow op (plot, open a large
//! drawing) or a client that connects and stalls must never keep other
//! callers — `state`, `get_selection`, `cancel`, `operation` — from being
//! answered. Mutation endpoints get a server-generated `request_id` and the
//! active `document_id`; a stale-state refusal refreshes state and retries
//! once.
//!
//! The route table is shared: `plan` resolves (method, path) to a `Plan`
//! that this headless server executes directly and the GUI-hosted bridge
//! executes over the live editor's envelope queue (`app::control::http_bridge`),
//! so both `--http` modes serve the identical surface.

use crate::app::OpenCADStudio;
use crate::io::line_read::{is_line_too_long, read_line_capped, DeadlineStream};
use serde_json::{json, Value};
use std::io::{BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU16, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_BODY: usize = 16 * 1024 * 1024;

/// Per-line cap for the request line and each header line. `BufRead::read_line`
/// grows its `String` by doubling, so a client streaming `X: AAAA…` with no
/// CRLF could otherwise push a single line to gigabytes until the allocation
/// aborts the process — which is not a catchable panic. 8 KiB matches the
/// usual reverse-proxy header-line allowance.
const MAX_LINE: usize = 8 * 1024;

/// Cap on the whole header block: every individual line may sit under
/// [`MAX_LINE`] while their count is infinite. 64 KiB matches common
/// reverse-proxy header-buffer budgets.
const MAX_HEADER_BYTES: usize = 64 * 1024;

/// Serial for request ids stamped onto `POST /api/v1/{op}` passthroughs that
/// arrive without one — the protocol-1 envelope requires a unique id, and
/// the caller's own id always wins when present.
static PASSTHROUGH_SERIAL: AtomicU64 = AtomicU64::new(0);

/// Connections served at once. A client that connects and stalls pins one
/// thread until its deadline, not the whole listener.
const MAX_CONNECTIONS: usize = 16;

/// Wall-clock budget to receive the request line and full header block.
const HEADER_TIMEOUT: Duration = Duration::from_secs(5);

/// How long one connection may take to transmit its request body or wait for
/// idle socket teardown.
const IDLE_TIMEOUT: Duration = Duration::from_secs(15);

/// Loopback REST channel hosted by the GUI process: `OpenCADStudio.exe
/// "<file>" --http <port>` boots the editor with a bridge that forwards
/// requests into the live app (see `app::control::http_bridge`), so a client
/// can read what the person at the screen selected. `--http` without files
/// keeps the headless server above.
pub fn set_gui_http_port(port: u16) {
    crate::app::control::http_bridge::set_gui_http_port(port);
}

/// Failure codes worth one state refresh + retry (the request never started).
pub(crate) const RETRYABLE: &[&str] = &[
    "document_required",
    "document_closed",
    "document_not_active",
    "stale_state",
    "session_changed",
];

pub fn serve(port: u16, read_only: bool) {
    listen(
        OpenCADStudio::new_headless(read_only),
        port,
        Arc::new(AtomicU16::new(0)),
    );
}

/// The secret every TCP automation client presents: `OCS_API_TOKEN` when the
/// launcher set one (so a script knows it in advance), otherwise 32 random
/// bytes printed once on stderr when a listener starts. The GUI's private
/// channel keeps its own per-session token in the user-only descriptor.
pub fn api_token() -> &'static str {
    static TOKEN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TOKEN.get_or_init(|| {
        if let Some(token) = std::env::var("OCS_API_TOKEN")
            .ok()
            .filter(|token| !token.trim().is_empty())
        {
            return token.trim().to_owned();
        }
        let mut secret = [0u8; 32];
        getrandom::fill(&mut secret).expect("system random source");
        secret.iter().map(|byte| format!("{byte:02x}")).collect()
    })
}

/// Tells a listener's user how to authenticate. A token the launcher chose
/// is not echoed back.
pub(crate) fn announce_token() {
    if std::env::var("OCS_API_TOKEN").map_or(true, |token| token.trim().is_empty()) {
        eprintln!(
            "API token (or set OCS_API_TOKEN before launch): {}",
            api_token()
        );
    }
}

/// Constant-time equality comparison for shared tokens and proofs.
pub(crate) use crate::sys::constant_time_eq;

/// Whether `presented` is the session's token, compared in constant time.
pub(crate) fn token_matches(presented: Option<&str>) -> bool {
    let expected = api_token().as_bytes();
    let Some(presented) = presented.map(str::as_bytes) else {
        return false;
    };
    constant_time_eq(presented, expected)
}

/// The answer to a request without the session's token.
pub(crate) fn unauthorized() -> Value {
    json!({
        "ok": false,
        "code": "unauthorized",
        "error": "Send the session token (printed at startup, or OCS_API_TOKEN): Authorization: Bearer <token> over HTTP, \"token\" in each --serve --port request",
    })
}

pub(crate) struct HttpRequest {
    pub(crate) method: String,
    pub(crate) path: String,
    query: Vec<(String, String)>,
    body: Vec<u8>,
    bearer: Option<String>,
}

impl HttpRequest {
    fn param(&self, key: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    pub(crate) fn parse_json(&self) -> Result<Value, String> {
        if self.body.is_empty() || self.body.iter().all(|b| b.is_ascii_whitespace()) {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&self.body).map_err(|e| e.to_string())
    }

    pub(crate) fn authorized(&self) -> bool {
        token_matches(self.bearer.as_deref())
    }
}

/// One request handed from a connection thread to the dispatcher that owns
/// the private app. `OpenCADStudio` is not `Send` (it holds `Rc`/`RefCell`
/// scene state), so — exactly like the GUI-hosted bridge queues envelopes
/// into the editor — connections funnel JSON through this channel and the
/// dispatcher (the thread that called `listen`) answers on the per-request
/// reply channel.
struct Job {
    request: HttpRequest,
    reply: std::sync::mpsc::Sender<(u16, Value)>,
}

fn listen(mut app: OpenCADStudio, port: u16, bound_port: Arc<AtomicU16>) {
    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("--http: cannot bind 127.0.0.1:{port}: {error}");
            return;
        }
    };
    let bound = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    bound_port.store(bound, Ordering::SeqCst);
    eprintln!("OpenCADStudio REST listening on http://127.0.0.1:{bound}/api/v1");
    announce_token();
    let (jobs, incoming) = std::sync::mpsc::channel::<Job>();
    // Slow connections occupy independent workers without creating a fresh
    // OS thread for every request or status poll.
    let workers = match crate::io::connection_workers::ConnectionWorkers::new(
        "ocs-rest",
        MAX_CONNECTIONS,
    ) {
        Ok(workers) => workers,
        Err(error) => {
            eprintln!("--http: cannot start connection workers: {error}");
            return;
        }
    };
    let acceptor = jobs.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let jobs = acceptor.clone();
            workers.try_execute(move || {
                serve_connection(stream, jobs);
            });
        }
    });
    // The dispatcher keeps the private app on the thread that called
    // `listen` and answers one request at a time — the same one-session
    // pipeline every transport shares; concurrency lives in the connection
    // threads above, not in the app.
    let mut document_id: Option<u64> = None;
    let mut counter: u64 = 0;
    // Between requests, plugins' worker threads are still served, as the
    // window's timer does in the GUI.
    loop {
        match incoming.recv_timeout(std::time::Duration::from_millis(50)) {
            Ok(job) => {
                let (status, body) = route(&mut app, &job.request, &mut document_id, &mut counter);
                let _ = job.reply.send((status, body));
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => app.pump_plugin_requests(),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

/// Read one request off a connection, hand it to the dispatcher, write the
/// answer. Everything here is per-connection I/O; the app is never touched.
fn serve_connection(mut stream: TcpStream, jobs: std::sync::mpsc::Sender<Job>) {
    let _ = stream.set_read_timeout(Some(IDLE_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IDLE_TIMEOUT));
    let Ok(Some(request)) = read_request(&mut stream) else {
        return;
    };
    if !request.authorized() {
        let _ = write_response(&mut stream, 401, &unauthorized());
        return;
    }
    let (reply, answer) = std::sync::mpsc::channel();
    if jobs.send(Job { request, reply }).is_err() {
        return;
    }
    if let Ok((status, mut body)) = answer.recv() {
        if let Some(object) = body.as_object_mut() {
            object.insert("http_status".into(), json!(status));
        }
        let _ = write_response(&mut stream, status, &body);
    }
}

fn refuse_error(
    stream: &mut TcpStream,
    status: u16,
    code: &str,
    message: &str,
) -> std::io::Result<Option<HttpRequest>> {
    let body = json!({
        "ok": false,
        "code": code,
        "error": message,
    });
    let _ = write_response(stream, status, &body);
    Ok(None)
}

/// Answer a peer whose request line or header block blew a size cap — RFC
/// 9110's `431` — then hand the caller `Ok(None)` so it closes without
/// dispatching. Writing the refusal from here keeps the headless `--http`
/// server and the GUI-hosted bridge (`app::control::http_bridge`), which both
/// call `read_request`, answering identically.
fn refuse_oversized(stream: &mut TcpStream) -> std::io::Result<Option<HttpRequest>> {
    refuse_error(
        stream,
        431,
        "header_too_large",
        "Request line or headers exceed the size limit.",
    )
}

/// Parse one HTTP/1.1 request. `Ok(None)` = the peer hung up cleanly, or the
/// request failed validation / auth (the corresponding HTTP error response has
/// already been written).
pub(crate) fn read_request(stream: &mut TcpStream) -> std::io::Result<Option<HttpRequest>> {
    let mut reader = BufReader::new(DeadlineStream::new(
        stream.try_clone()?,
        Instant::now() + HEADER_TIMEOUT,
    ));
    let mut line = String::new();
    match read_line_capped(&mut reader, &mut line, MAX_LINE) {
        Ok(0) => return Ok(None),
        Ok(_) => {}
        Err(error) if is_line_too_long(&error) => return refuse_oversized(stream),
        Err(error) => return Err(error),
    }
    let mut parts = line.split_whitespace();
    let Some(method_raw) = parts.next() else {
        return refuse_error(stream, 400, "malformed_request", "Missing HTTP method");
    };
    let Some(target_raw) = parts.next() else {
        return refuse_error(stream, 400, "malformed_request", "Missing HTTP target");
    };
    let method = method_raw.to_ascii_uppercase();
    let (path, raw_query) = match target_raw.split_once('?') {
        Some((path, query)) => (path.to_string(), Some(query.to_string())),
        None => (target_raw.to_string(), None),
    };

    let mut content_length: Option<usize> = None;
    let mut header_bytes = 0usize;
    let mut bearer = None;
    loop {
        let mut header = String::new();
        match read_line_capped(&mut reader, &mut header, MAX_LINE) {
            Ok(0) => return Ok(None),
            Ok(_) => {}
            Err(error) if is_line_too_long(&error) => return refuse_oversized(stream),
            Err(error) => return Err(error),
        }
        header_bytes += header.len();
        if header_bytes > MAX_HEADER_BYTES {
            return refuse_oversized(stream);
        }
        let header = header.trim();
        if header.is_empty() {
            break;
        }
        let Some((name, value)) = header.split_once(':') else {
            return refuse_error(stream, 400, "malformed_header", "Malformed HTTP header line");
        };
        let name = name.trim();
        let value = value.trim();
        if name.eq_ignore_ascii_case("transfer-encoding") {
            return refuse_error(
                stream,
                501,
                "unsupported_transfer_encoding",
                "Transfer-Encoding is not supported; send a bounded Content-Length instead",
            );
        } else if name.eq_ignore_ascii_case("content-length") {
            let Ok(parsed) = value.parse::<usize>() else {
                return refuse_error(
                    stream,
                    400,
                    "invalid_content_length",
                    "Invalid Content-Length header",
                );
            };
            if let Some(prev) = content_length {
                if prev != parsed {
                    return refuse_error(
                        stream,
                        400,
                        "conflicting_content_length",
                        "Conflicting Content-Length headers",
                    );
                }
            }
            content_length = Some(parsed);
        } else if name.eq_ignore_ascii_case("authorization")
            && value.get(..7).is_some_and(|prefix| prefix.eq_ignore_ascii_case("bearer "))
        {
            bearer = Some(value[7..].trim().to_owned());
        }
    }

    if !token_matches(bearer.as_deref()) {
        let _ = write_response(stream, 401, &unauthorized());
        return Ok(None);
    }

    let query = match raw_query {
        Some(raw) => match parse_query_strict(&raw) {
            Ok(query) => query,
            Err(error) => return refuse_error(stream, 400, "invalid_uri", &error),
        },
        None => Vec::new(),
    };

    let len = content_length.unwrap_or(0);
    if len > MAX_BODY {
        return refuse_error(
            stream,
            413,
            "payload_too_large",
            &format!("Request body exceeds {MAX_BODY} byte limit"),
        );
    }

    reader
        .get_mut()
        .set_deadline(Instant::now() + IDLE_TIMEOUT);
    let mut body = vec![0u8; len];
    if len > 0 {
        reader.read_exact(&mut body)?;
    }
    Ok(Some(HttpRequest {
        method,
        path,
        query,
        body,
        bearer,
    }))
}

fn parse_query_strict(raw: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for pair in raw.split('&').filter(|pair| !pair.is_empty()) {
        match pair.split_once('=') {
            Some((key, value)) => out.push((
                percent_decode_strict(key, true)?,
                percent_decode_strict(value, true)?,
            )),
            None => out.push((percent_decode_strict(pair, true)?, String::new())),
        }
    }
    Ok(out)
}

fn percent_decode_strict(raw: &str, plus_as_space: bool) -> Result<String, String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err(format!("truncated percent-encoding in `{raw}`"));
            }
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3])
                .map_err(|_| format!("invalid percent-encoding in `{raw}`"))?;
            let byte = u8::from_str_radix(hex, 16)
                .map_err(|_| format!("invalid hex escape `%{hex}` in `{raw}`"))?;
            out.push(byte);
            index += 3;
        } else if plus_as_space && bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| format!("non-UTF-8 percent-encoded sequence in `{raw}`"))
}

pub(crate) fn write_response(
    stream: &mut TcpStream,
    status: u16,
    body: &Value,
) -> std::io::Result<()> {
    let body = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).unwrap_or_default()
    };
    let reason = match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        _ => "OK",
    };
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    if !body.is_empty() {
        stream.write_all(&body)?;
    }
    stream.flush()
}

/// One resolved REST call, shared by the two `--http` transports: this
/// headless server executes it against its private app, and the GUI-hosted
/// bridge (`app::control::http_bridge`) forwards the same request into the
/// live editor's automation queue. Building the request here keeps both
/// surfaces identical — same URLs, same ops, same document-id handling.
pub(crate) enum Plan {
    /// Answer without the automation pipeline (OpenAPI, unknown routes).
    Local(u16, Value),
    /// `GET /ready`: a state read rebuilt as the readiness snapshot.
    Ready,
    /// Run one prebuilt protocol-1 request as-is — reads, and callers that
    /// manage `document_id` themselves (the MCP-style clients).
    Run { request: Value, created: u16 },
    /// Run one op through the mutation wrapper: envelope with a request id,
    /// the cached `document_id` when the caller omitted it, one state-refresh
    /// retry after a stale refusal, and the bulky `state` snapshot stripped
    /// from the answer.
    Mutate {
        op: String,
        fields: Value,
        created: u16,
    },
}

impl Plan {
    /// The automation op this plan runs, for transports that vary connection
    /// behavior per op (the GUI bridge parks the interactive picks).
    pub(crate) fn op(&self) -> Option<&str> {
        match self {
            Plan::Local(..) | Plan::Ready => None,
            Plan::Run { request, .. } => request["op"].as_str(),
            Plan::Mutate { op, .. } => Some(op),
        }
    }
}

fn decode_segment(raw: &str) -> Result<String, Plan> {
    percent_decode_strict(raw, false).map_err(|error| {
        Plan::Local(
            400,
            json!({"ok": false, "code": "invalid_encoding", "error": error}),
        )
    })
}

/// The whole REST surface: map (method, path) to the automation request it
/// runs. The caller splits `/api/v1` off already; the remaining segments
/// select the arm.
pub(crate) fn plan(method: &str, rest: &[&str], request: &HttpRequest) -> Plan {
    match plan_inner(method, rest, request) {
        Ok(planned) | Err(planned) => planned,
    }
}

fn plan_inner(method: &str, rest: &[&str], request: &HttpRequest) -> Result<Plan, Plan> {
    let raw = request.parse_json().map_err(|error| {
        Plan::Local(
            400,
            json!({"ok": false, "code": "invalid_json", "error": format!("invalid JSON body: {error}")}),
        )
    })?;
    let body = if raw.is_object() {
        raw.clone()
    } else {
        json!({})
    };
    Ok(match (method, rest) {
        ("GET", ["ready"]) | ("GET", []) | ("GET", [""]) => Plan::Ready,
        ("GET", ["capabilities"]) => Plan::Run {
            request: json!({"op":"capabilities"}),
            created: 200,
        },
        ("GET", ["state"]) | ("GET", ["documents"]) => Plan::Run {
            request: json!({"protocol":1,"op":"state"}),
            created: 200,
        },
        ("POST", ["documents"]) => {
            if let Some(template) = body["template"].as_str() {
                Plan::Mutate {
                    op: "new".into(),
                    fields: json!({"template": template}),
                    created: 201,
                }
            } else if let Some(path) = body["path"].as_str() {
                Plan::Run {
                    request: json!({"op":"open","path":path}),
                    created: 201,
                }
            } else {
                // A fresh untitled document in
                // its own tab, so cross-document operations have a target.
                Plan::Mutate {
                    op: "new".into(),
                    fields: json!({}),
                    created: 201,
                }
            }
        }
        ("DELETE", ["documents", id]) => {
            let mut fields = json!({});
            if let Ok(id) = id.parse::<u64>() {
                fields["document_id"] = json!(id);
            }
            if request
                .param("discard")
                .is_some_and(|v| v == "true" || v == "1")
            {
                fields["discard"] = json!(true);
            }
            Plan::Mutate {
                op: "close".into(),
                fields,
                created: 200,
            }
        }
        ("GET", ["sysvars"]) => {
            let names = request
                .param("names")
                .map(|csv| json!(csv.split(',').collect::<Vec<_>>()))
                .unwrap_or_else(|| json!([]));
            Plan::Mutate {
                op: "sysvar".into(),
                fields: json!({"get": names}),
                created: 200,
            }
        }
        ("POST", ["sysvars"]) => Plan::Mutate {
            op: "sysvar".into(),
            fields: body,
            created: 200,
        },
        ("POST", ["layouts"]) => Plan::Mutate {
            op: "layout_create".into(),
            fields: body,
            created: 201,
        },
        ("GET", ["layouts"]) => Plan::Run {
            request: json!({"op":"layouts"}),
            created: 200,
        },
        ("GET", ["xrefs"]) => Plan::Run {
            request: json!({"op":"xrefs"}),
            created: 200,
        },
        ("PATCH", ["layouts", name]) => Plan::Mutate {
            op: "layout_rename".into(),
            fields: json!({"name": decode_segment(name)?, "new_name": body["new_name"]}),
            created: 200,
        },
        ("DELETE", ["layouts", name]) => Plan::Mutate {
            op: "layout_delete".into(),
            fields: json!({"name": decode_segment(name)?}),
            created: 200,
        },
        ("POST", ["layouts", name, "activate"]) => Plan::Mutate {
            op: "layout_activate".into(),
            fields: json!({"name": decode_segment(name)?}),
            created: 200,
        },
        ("GET", ["layouts", layout, "page-setup"]) => Plan::Run {
            request: json!({"op":"page_setup_get","layout":decode_segment(layout)?}),
            created: 200,
        },
        ("PUT", ["layouts", layout, "page-setup"]) => {
            let mut fields = body;
            fields["layout"] = json!(decode_segment(layout)?);
            Plan::Mutate {
                op: "page_setup_set".into(),
                fields,
                created: 200,
            }
        }
        ("POST", ["entities", "copy-to"]) => Plan::Mutate {
            op: "entities_copy_to".into(),
            fields: body,
            created: 201,
        },
        ("POST", ["groups"]) => Plan::Mutate {
            op: "group_create".into(),
            fields: body,
            created: 201,
        },
        ("POST", ["selection-sets"]) => Plan::Mutate {
            op: "selection_set_save".into(),
            fields: body,
            created: 201,
        },
        ("GET", ["selection-sets", name]) => {
            let select = request
                .param("select")
                .is_some_and(|v| v == "true" || v == "1");
            Plan::Mutate {
                op: "selection_set_load".into(),
                fields: json!({"name": decode_segment(name)?, "select": select}),
                created: 200,
            }
        }
        ("GET", ["entities"]) => {
            let mut request_json = json!({"op":"query"});
            if let Some(v) = request.param("type") {
                request_json["type"] = json!(v);
            }
            if let Some(v) = request.param("layer") {
                request_json["layer"] = json!(v);
            }
            if let Some(v) = request.param("xdata_app") {
                request_json["xdata_app"] = json!(v);
            }
            if let Some(v) = request.param("detail") {
                request_json["detail"] = json!(v);
            }
            if let Some(v) = request.param("offset") {
                request_json["offset"] = json!(v);
            }
            if let Some(v) = request.param("limit") {
                request_json["limit"] = json!(v);
            }
            if let Some(v) = request.param("fields") {
                request_json["fields"] = json!(v.split(',').collect::<Vec<_>>());
            }
            if let Some(v) = request.param("handles") {
                request_json["handles"] = json!(v.split(',').collect::<Vec<_>>());
            }
            if let Some(v) = request.param("bounds") {
                let numbers: Vec<f64> = v.split(',').filter_map(|n| n.parse().ok()).collect();
                if numbers.len() == 4 {
                    request_json["bounds"] = json!(numbers);
                }
            }
            if let Some(v) = request.param("near") {
                let numbers: Vec<f64> = v.split(',').filter_map(|n| n.parse().ok()).collect();
                request_json["near"] = json!(numbers);
            }
            if let Some(v) = request.param("contains_point") {
                let numbers: Vec<f64> = v.split(',').filter_map(|n| n.parse().ok()).collect();
                request_json["contains_point"] = json!(numbers);
            }
            if let Some(v) = request.param("intersections") {
                request_json["intersections"] = json!(v.split(',').collect::<Vec<_>>());
            }
            if let Some(v) = request.param("where") {
                match serde_json::from_str::<Value>(v) {
                    Ok(filters) => request_json["where"] = filters,
                    Err(error) => {
                        return Ok(Plan::Local(
                            400,
                            json!({"ok": false, "code": "invalid_where", "error": format!("where must be a JSON array: {error}")}),
                        ))
                    }
                }
            }
            Plan::Run {
                request: request_json,
                created: 200,
            }
        }
        ("GET", ["entities", handle]) => Plan::Run {
            request: json!({"op":"query","handles":[handle],"detail":"full"}),
            created: 200,
        },
        ("POST", ["entities"]) => Plan::Mutate {
            op: "entities_create".into(),
            fields: body,
            created: 201,
        },
        ("DELETE", ["entities"]) => {
            let handles = match request.param("handles") {
                Some(csv) => json!(csv.split(',').collect::<Vec<_>>()),
                None => body["handles"].clone(),
            };
            Plan::Mutate {
                op: "entities_delete".into(),
                fields: json!({"handles": handles}),
                created: 200,
            }
        }
        ("POST", ["entities", "transform"]) => Plan::Mutate {
            op: "entities_transform".into(),
            fields: body,
            created: 200,
        },
        ("GET", ["entities", handle, "xdata"]) => {
            let mut request_json = json!({"protocol":1,"op":"xdata_get","handles":[handle]});
            if let Some(app_name) = request.param("app") {
                request_json["app"] = json!(app_name);
            }
            Plan::Run {
                request: request_json,
                created: 200,
            }
        }
        ("PUT", ["entities", handle, "xdata", app_name]) => {
            let data = if raw.is_null() { json!([]) } else { raw };
            Plan::Mutate {
                op: "xdata_set".into(),
                fields: json!({"handles":[handle], "app": decode_segment(app_name)?, "data": data}),
                created: 200,
            }
        }
        ("DELETE", ["entities", handle, "xdata", app_name]) => Plan::Mutate {
            op: "xdata_set".into(),
            fields: json!({"handles":[handle], "app": decode_segment(app_name)?, "data": []}),
            created: 200,
        },
        ("POST", ["blocks"]) => Plan::Mutate {
            op: "block_define".into(),
            fields: body,
            created: 201,
        },
        ("DELETE", ["blocks", name]) => {
            // `?force=true` mirrors the control op: it erases the referencing
            // inserts instead of refusing a referenced definition.
            let mut fields = json!({"name": decode_segment(name)?});
            if request
                .param("force")
                .is_some_and(|value| value == "true" || value == "1")
            {
                fields["force"] = json!(true);
            }
            Plan::Mutate {
                op: "block_delete".into(),
                fields,
                created: 200,
            }
        }
        ("POST", ["file-identity"]) => Plan::Mutate {
            op: "file_identity".into(),
            fields: body,
            created: 200,
        },
        ("POST", ["plot"]) => Plan::Mutate {
            op: "plot".into(),
            fields: body,
            created: 200,
        },
        ("POST", ["wblock"]) => Plan::Mutate {
            op: "wblock".into(),
            fields: body,
            created: 200,
        },
        ("POST", ["images"]) => Plan::Mutate {
            op: "embed_image".into(),
            fields: body,
            created: 201,
        },
        ("POST", ["commands"]) => {
            // The GUI channel refuses `run` without the tab's document_id.
            let mut request = json!({"op":"run","cmd":body["cmd"]});
            if let Some(id) = body["document_id"].as_u64() {
                request["document_id"] = json!(id);
            }
            Plan::Run {
                request,
                created: 200,
            }
        }
        ("POST", ["undo"]) | ("POST", ["redo"]) => {
            let op = if rest == ["undo"] { "undo" } else { "redo" };
            let mut request = json!({"op":op});
            if let Some(id) = body["document_id"].as_u64() {
                request["document_id"] = json!(id);
            }
            Plan::Run {
                request,
                created: 200,
            }
        }
        ("POST", ["save"]) => {
            let mut fields = json!({});
            if let Some(path) = body["path"].as_str() {
                fields["path"] = json!(path);
            }
            if let Some(id) = body["document_id"].as_u64() {
                fields["document_id"] = json!(id);
            }
            Plan::Mutate {
                op: "save".into(),
                fields,
                created: 200,
            }
        }
        ("GET", ["layers"]) => Plan::Run {
            request: json!({"op":"layers"}),
            created: 200,
        },
        ("GET", ["header"]) => Plan::Run {
            request: json!({"op":"header"}),
            created: 200,
        },
        ("GET", ["records"]) => {
            let mut request_json = json!({"op":"records"});
            if let Some(v) = request.param("collection") {
                request_json["collection"] = json!(v);
            }
            if let Some(v) = request.param("type") {
                request_json["type"] = json!(v);
            }
            if let Some(v) = request.param("offset") {
                request_json["offset"] = json!(v);
            }
            if let Some(v) = request.param("limit") {
                request_json["limit"] = json!(v);
            }
            Plan::Run {
                request: request_json,
                created: 200,
            }
        }
        ("GET", ["openapi"]) => Plan::Local(
            200,
            serde_json::from_str(include_str!("rest_openapi.json")).unwrap_or(json!({})),
        ),
        ("POST", [op]) if crate::mcp_ops::is_rest_envelope_op(op) => Plan::Mutate {
            op: (*op).to_string(),
            fields: body,
            created: 200,
        },
        ("POST", [op]) => {
            let mut request_json = body;
            request_json["op"] = json!(op);
            // Stamp protocol and a request id the way the GUI bridge's
            // `prepare` does: the passthrough exists for ops only the
            // protocol-1 envelope knows (`user_select`, `operation`,
            // `cancel`), and unstamped they die as "unknown op" on the
            // legacy path instead of answering with their real contract.
            request_json["protocol"] = json!(1);
            if request_json["request_id"]
                .as_str()
                .is_none_or(str::is_empty)
            {
                let serial = PASSTHROUGH_SERIAL.fetch_add(1, Ordering::Relaxed);
                request_json["request_id"] = json!(format!("rest-{serial}"));
            }
            Plan::Run {
                request: request_json,
                created: 200,
            }
        }
        (method, _) if matches!(method, "GET" | "POST" | "PUT" | "PATCH" | "DELETE") => {
            let path = request.path.trim_end_matches('/');
            let path = if path.is_empty() { "/" } else { path };
            Plan::Local(
                404,
                json!({"ok": false, "code": "unknown_route", "error": format!("No route {method} {path}")}),
            )
        }
        _ => Plan::Local(
            405,
            json!({"ok": false, "code": "method_not_allowed", "error": format!("{method} not supported here")}),
        ),
    })
}

/// The headless executor: run a resolved plan against this server's private
/// app. The GUI-hosted bridge runs the same plans over its envelope queue.
fn route(
    app: &mut OpenCADStudio,
    request: &HttpRequest,
    document_id: &mut Option<u64>,
    counter: &mut u64,
) -> (u16, Value) {
    let path = request.path.trim_end_matches('/');
    let path = if path.is_empty() { "/" } else { path };
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    if segments.first() != Some(&"api") || segments.get(1) != Some(&"v1") {
        return (
            404,
            json!({"ok": false, "code": "unknown_route", "error": "Use /api/v1/…"}),
        );
    }
    match plan(&request.method, &segments[2..], request) {
        Plan::Local(status, body) => (status, body),
        Plan::Ready => {
            let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
            harvest(document_id, &state);
            (
                200,
                json!({
                    "ok": true,
                    "ready": true,
                    "version": state["version"],
                    "session_id": state["session_id"],
                    "document_id": state["document_id"],
                }),
            )
        }
        Plan::Run {
            mut request,
            created,
        } => {
            if let Some(obj) = request.as_object_mut() {
                obj.insert("protocol".into(), json!(1));
                if obj
                    .get("request_id")
                    .and_then(Value::as_str)
                    .is_none_or(str::is_empty)
                {
                    *counter += 1;
                    obj.insert(
                        "request_id".into(),
                        json!(format!("http-{}-{}", std::process::id(), *counter)),
                    );
                }
            }
            let op = request["op"].as_str().unwrap_or("").to_owned();
            let needs_doc = matches!(op.as_str(), "run" | "undo" | "redo")
                && request.get("document_id").is_none();
            if needs_doc && document_id.is_none() {
                if let Some(id) = fetch_state(app) {
                    *document_id = Some(id);
                }
            }
            if needs_doc {
                if let Some(id) = *document_id {
                    request["document_id"] = json!(id);
                }
            }
            let mut response = app.automation_op(&request.to_string());
            let code = response["code"].as_str().unwrap_or("");
            if needs_doc && response["ok"] == false && RETRYABLE.contains(&code) {
                if let Some(id) = fetch_state(app) {
                    *document_id = Some(id);
                    *counter += 1;
                    request["document_id"] = json!(id);
                    request["request_id"] =
                        json!(format!("http-{}-{}", std::process::id(), *counter));
                    response = app.automation_op(&request.to_string());
                }
            }
            harvest(document_id, &response);
            (map_status(response.clone(), created == 201), response)
        }
        Plan::Mutate {
            op,
            fields,
            created,
        } => run_mutation(app, &op, fields, document_id, counter, created),
    }
}

/// Track the active document from automation responses so later mutations
/// address it without the caller repeating `document_id`.
fn harvest(document_id: &mut Option<u64>, response: &Value) {
    let id = response
        .get("document_id")
        .and_then(Value::as_u64)
        .or_else(|| response["state"]["document_id"].as_u64());
    if let Some(id) = id {
        *document_id = Some(id);
    }
}

/// Wrap an operation in the protocol-1 envelope with a server-generated
/// request_id, address the active document, and — when the dispatcher
/// refuses because our cached state is behind — refresh once and retry.
fn run_mutation(
    app: &mut OpenCADStudio,
    op: &str,
    mut fields: Value,
    document_id: &mut Option<u64>,
    counter: &mut u64,
    created: u16,
) -> (u16, Value) {
    let mut attempt = |app: &mut OpenCADStudio, id: u64, document_id: &mut Option<u64>| -> Value {
        *counter += 1;
        let cached = *document_id;
        let mut envelope = json!({
            "protocol": 1,
            "op": op,
            "request_id": format!("http-{id}-{}", *counter),
        });
        if let Some(id) = cached {
            envelope["document_id"] = json!(id);
        }
        if let Some(object) = fields.as_object_mut() {
            for (key, value) in object.clone() {
                envelope[key] = value;
            }
        }
        let response = app.automation_op(&envelope.to_string());
        // Track the active document before the snapshot is stripped below.
        harvest(document_id, &response);
        compact(response)
    };

    let id = u64::from(std::process::id());
    let mut response = attempt(app, id, document_id);
    let code = response["code"].as_str().unwrap_or("");
    if response["ok"] == false && RETRYABLE.contains(&code) {
        if let Some(state) = fetch_state(app) {
            *document_id = Some(state);
        }
        response = attempt(app, id, document_id);
    }
    let status = map_status(response.clone(), created == 201);
    (if status == 200 { created } else { status }, response)
}

/// Drop the bulky `state` snapshot from settle responses; REST clients read
/// it explicitly from GET /state.
fn compact(response: Value) -> Value {
    if let Some(object) = response.as_object() {
        let trimmed: serde_json::Map<String, Value> = object
            .iter()
            .filter(|(key, _)| key.as_str() != "state")
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        return Value::Object(trimmed);
    }
    response
}

fn fetch_state(app: &mut OpenCADStudio) -> Option<u64> {
    let state = app.automation_op(r#"{"protocol":1,"op":"state"}"#);
    state["document_id"].as_u64()
}

/// ok:true → 200 (the caller may upgrade to 201 for resource creation);
/// failures map to the closest HTTP status so ordinary clients can branch
/// on the status code, with the symbolic `code` preserved in the body.
pub(crate) fn map_status(response: Value, created: bool) -> u16 {
    if response["ok"] == true {
        return if created { 201 } else { 200 };
    }
    match response["code"].as_str().unwrap_or("") {
        "disabled" => 403,
        "entity_absent" | "layout_missing" | "xref_missing" | "unknown_route" => 404,
        "stale_state" | "session_changed" | "document_not_active" | "gui_required" => 409,
        "busy" => 503,
        _ => 400,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::OpenCADStudio;
    use std::io::BufRead;

    fn request(method: &str, path: &str, body: &str) -> HttpRequest {
        HttpRequest {
            method: method.to_string(),
            path: path.to_string(),
            query: Vec::new(),
            body: body.as_bytes().to_vec(),
            bearer: None,
        }
    }

    #[test]
    fn percent_decode_handles_escaped_and_plus_spaces() {
        assert_eq!(
            percent_decode_strict("Walls%20and%2BFloors", true).as_deref(),
            Ok("Walls and+Floors")
        );
        assert_eq!(
            percent_decode_strict("A+B", true).as_deref(),
            Ok("A B")
        );
        assert_eq!(
            percent_decode_strict("A+B", false).as_deref(),
            Ok("A+B")
        );
        assert_eq!(percent_decode_strict("plain", false).as_deref(), Ok("plain"));
        assert!(percent_decode_strict("bad%2", false).is_err());
        assert!(percent_decode_strict("%FF", false).is_err());
    }

    #[test]
    fn layout_routes_decode_names_and_build_core_requests() {
        let read = |method: &str, segments: &[&str], path: &str| match plan(
            method,
            segments,
            &request(method, path, ""),
        ) {
            Plan::Run { request, created } => {
                assert_eq!(created, 200);
                request
            }
            _ => panic!("layout read must plan a direct automation request"),
        };
        let mutate = |method: &str, segments: &[&str], path: &str, body: &str| match plan(
            method,
            segments,
            &request(method, path, body),
        ) {
            Plan::Mutate {
                op,
                fields,
                created,
            } => {
                assert_eq!(created, 200);
                (op, fields)
            }
            _ => panic!("layout mutation must use the protocol-1 mutation wrapper"),
        };

        assert_eq!(
            read("GET", &["layouts"], "/api/v1/layouts"),
            json!({"op":"layouts"})
        );
        assert_eq!(
            read(
                "GET",
                &["layouts", "Floor%20Plan", "page-setup"],
                "/api/v1/layouts/Floor%20Plan/page-setup",
            ),
            json!({"op":"page_setup_get","layout":"Floor Plan"})
        );

        let (op, fields) = mutate(
            "PATCH",
            &["layouts", "Floor%20Plan"],
            "/api/v1/layouts/Floor%20Plan",
            r#"{"new_name":"Second Floor"}"#,
        );
        assert_eq!(op, "layout_rename");
        assert_eq!(
            fields,
            json!({"name":"Floor Plan","new_name":"Second Floor"})
        );

        let (op, fields) = mutate(
            "POST",
            &["layouts", "Floor%20Plan", "activate"],
            "/api/v1/layouts/Floor%20Plan/activate",
            "",
        );
        assert_eq!(op, "layout_activate");
        assert_eq!(fields, json!({"name":"Floor Plan"}));

        let (op, fields) = mutate(
            "DELETE",
            &["layouts", "Floor%20Plan"],
            "/api/v1/layouts/Floor%20Plan",
            "",
        );
        assert_eq!(op, "layout_delete");
        assert_eq!(fields, json!({"name":"Floor Plan"}));

        let (op, fields) = mutate(
            "PUT",
            &["layouts", "Floor%20Plan", "page-setup"],
            "/api/v1/layouts/Floor%20Plan/page-setup",
            r#"{"paper":"A4"}"#,
        );
        assert_eq!(op, "page_setup_set");
        assert_eq!(fields, json!({"layout":"Floor Plan","paper":"A4"}));
    }

    #[test]
    fn openapi_documents_structured_automation_routes() {
        let document: Value = serde_json::from_str(include_str!("rest_openapi.json"))
            .expect("REST OpenAPI document parses");
        for (path, method) in [
            ("/api/v1/layouts", "get"),
            ("/api/v1/layouts", "post"),
            ("/api/v1/layouts/{name}", "patch"),
            ("/api/v1/layouts/{name}", "delete"),
            ("/api/v1/layouts/{name}/activate", "post"),
            ("/api/v1/layouts/{name}/page-setup", "get"),
            ("/api/v1/layouts/{name}/page-setup", "put"),
            ("/api/v1/entities_set", "post"),
            ("/api/v1/dgn_import", "post"),
            ("/api/v1/xrefs", "get"),
            ("/api/v1/xref_reload", "post"),
            ("/api/v1/xref_unload", "post"),
            ("/api/v1/xref_detach", "post"),
            ("/api/v1/xref_bind", "post"),
            ("/api/v1/xref_set_path", "post"),
            ("/api/v1/xref_set_type", "post"),
        ] {
            assert!(
                document["paths"][path][method].is_object(),
                "missing OpenAPI operation {method} {path}"
            );
        }
        for (path, method) in [
            ("/api/v1/layouts/{name}", "patch"),
            ("/api/v1/layouts/{name}", "delete"),
            ("/api/v1/layouts/{name}/activate", "post"),
            ("/api/v1/layouts/{name}/page-setup", "get"),
            ("/api/v1/layouts/{name}/page-setup", "put"),
        ] {
            assert!(
                document["paths"][path][method]["responses"]["404"].is_object(),
                "missing layout_missing response for {method} {path}"
            );
        }
        for operation in [
            "xref_reload",
            "xref_unload",
            "xref_detach",
            "xref_bind",
            "xref_set_path",
            "xref_set_type",
        ] {
            let path = format!("/api/v1/{operation}");
            assert!(
                document["paths"][&path]["post"]["responses"]["404"].is_object(),
                "missing xref_missing response for POST {path}"
            );
        }
    }

    /// One connection that never sends a request must not keep the listener
    /// from answering the next caller — the whole point of
    /// thread-per-connection (a wedged client used to freeze every read).
    #[test]
    fn listener_answers_while_one_connection_stalls() {
        let bound = Arc::new(AtomicU16::new(0));
        let listen_bound = bound.clone();
        std::thread::spawn(move || {
            listen(OpenCADStudio::new_for_test(), 0, listen_bound);
        });
        let mut port = 0;
        for _ in 0..50 {
            port = bound.load(Ordering::SeqCst);
            if port != 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_ne!(port, 0, "listener never bound a port");

        let status = |authorization: &str| {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            stream
                .write_all(
                    format!("GET /api/v1/ready HTTP/1.1\r\nHost: 127.0.0.1\r\n{authorization}\r\n")
                        .as_bytes(),
                )
                .unwrap();
            let mut status_line = String::new();
            BufReader::new(stream)
                .read_line(&mut status_line)
                .expect("readiness answered");
            status_line
        };
        // Stalls the thread that accepted it: no request line, ever.
        let _stalled = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let answered = status(&format!("Authorization: Bearer {}\r\n", api_token()));
        assert!(answered.contains("200"), "{answered}");
        // Anything else on the machine that finds the port is turned away.
        assert!(status("").contains("401"));
        assert!(status("Authorization: Bearer guess\r\n").contains("401"));
    }

    #[test]
    fn commands_forward_document_id() {
        let plan_for =
            |body: &str| match plan("POST", &["commands"], &request("POST", "/commands", body)) {
                Plan::Run { request, .. } => request,
                _ => panic!("commands must plan a run"),
            };
        assert_eq!(
            plan_for(r#"{"cmd":"LINE 0,0 1,1 ","document_id":2}"#)["document_id"],
            2
        );
        assert!(plan_for(r#"{"cmd":"AUDIT N"}"#)
            .get("document_id")
            .is_none());
    }

    #[test]
    fn failure_codes_map_to_http_statuses() {
        assert_eq!(map_status(json!({"ok": true}), false), 200);
        assert_eq!(map_status(json!({"ok": true}), true), 201);
        assert_eq!(
            map_status(json!({"ok": false, "code": "entity_absent"}), false),
            404
        );
        assert_eq!(
            map_status(json!({"ok": false, "code": "layout_missing"}), false),
            404
        );
        assert_eq!(
            map_status(json!({"ok": false, "code": "xref_missing"}), false),
            404
        );
        assert_eq!(
            map_status(json!({"ok": false, "code": "stale_state"}), false),
            409
        );
        assert_eq!(map_status(json!({"ok": false, "code": "busy"}), false), 503);
        assert_eq!(
            map_status(json!({"ok": false, "code": "invalid_point"}), false),
            400
        );
    }

    #[test]
    fn xrefs_listing_uses_the_structured_read() {
        match plan("GET", &["xrefs"], &request("GET", "/api/v1/xrefs", "")) {
            Plan::Run { request, created } => {
                assert_eq!(created, 200);
                assert_eq!(request, json!({"op":"xrefs"}));
            }
            _ => panic!("xrefs must plan a direct read"),
        }
    }

    #[test]
    fn entity_and_dgn_passthroughs_use_protocol_envelopes() {
        for (operation, body) in [
            ("entities_set", r#"{"handles":["2A"],"color":"ByLayer"}"#),
            ("dgn_import", r#"{"path":"site.dgn"}"#),
            ("xref_set_type", r#"{"id":"2A","reference_type":"overlay"}"#),
        ] {
            let path = format!("/api/v1/{operation}");
            match plan("POST", &[operation], &request("POST", &path, body)) {
                Plan::Mutate { op, .. } => assert_eq!(op, operation),
                _ => panic!("{operation} must use the protocol-1 mutation wrapper"),
            }
        }
    }

    /// The generic `POST /api/v1/{op}` passthrough must reach the protocol-1
    /// envelope: ops like `user_select`/`operation`/`cancel` only exist
    /// there, and unstamped they died as "unknown op" on the legacy path.
    #[test]
    fn passthrough_reaches_envelope_only_ops() {
        let mut app = OpenCADStudio::new();
        app.automation_op(r#"{"op":"new"}"#);
        let mut document_id: Option<u64> = None;
        let mut counter: u64 = 0;
        let (status, body) = route(
            &mut app,
            &request(
                "POST",
                "/api/v1/user_select",
                r#"{"request_id":"us-headless"}"#,
            ),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 409, "{body}");
        assert_eq!(body["code"], "gui_required", "{body}");

        // `operation` is a query: an unknown id answers `unknown_operation`,
        // not "unknown op".
        let (status, body) = route(
            &mut app,
            &request("POST", "/api/v1/operation", r#"{"request_id":"gone"}"#),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 400, "{body}");
        assert_eq!(body["code"], "unknown_operation", "{body}");
    }

    #[test]
    fn get_selection_reports_selected_entities_read_only() {
        let mut app = OpenCADStudio::new();
        let mut document_id: Option<u64> = None;
        let mut counter: u64 = 0;
        let (_, body) = route(
            &mut app,
            &request(
                "POST",
                "/api/v1/entities",
                r#"{"entities":[
                    {"type":"Line","start":[0,0],"end":[10,0]},
                    {"type":"Text","value":"PAGE-01","position":[1,1],"height":2.5}
                ]}"#,
            ),
            &mut document_id,
            &mut counter,
        );
        let handles = body["result"]["handles"].as_array().unwrap().clone();
        assert_eq!(handles.len(), 2);

        // The person "picks" the line and the text; the read mirrors the
        // selection order and matches the `query` field formats.
        app.automation_op(&format!(
            r#"{{"op":"select","handles":["{}","{}"]}}"#,
            handles[0].as_str().unwrap(),
            handles[1].as_str().unwrap()
        ));
        let (status, body) = route(
            &mut app,
            &request("POST", "/api/v1/get_selection", "{}"),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["status"], "completed");
        assert_eq!(body["result"]["count"], 2);
        assert_eq!(
            body["result"]["entities"][0]["handle"],
            handles[0].as_str().unwrap()
        );
        assert_eq!(body["result"]["entities"][0]["type"], "Line");
        assert_eq!(body["result"]["entities"][0]["text"], Value::Null);
        let sample = &body["result"]["entities"][1];
        assert_eq!(sample["type"], "Text");
        assert_eq!(sample["text"], "PAGE-01");
        assert_eq!(sample["value"], "PAGE-01");
        assert!(sample["bounds"].is_object(), "{sample}");
        // A second read is identical — the read is passive.
        let (_, again) = route(
            &mut app,
            &request("POST", "/api/v1/get_selection", "{}"),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(again, body);
    }

    #[test]
    fn rest_surface_round_trips_real_entities() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let mut document_id = None;
        let mut counter = 0;

        // Readiness exposes the version and session.
        let (status, body) = route(
            &mut app,
            &request("GET", "/api/v1/ready", ""),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 200);
        assert_eq!(body["ok"], true);
        assert!(body["session_id"].as_str().is_some());

        // Create: a REST resource POST returns 201 with handles.
        let (status, body) = route(
            &mut app,
            &request(
                "POST",
                "/api/v1/entities",
                r#"{"entities":[
                    {"type":"Line","start":[0,0],"end":[10,0],"layer":"Walls"},
                    {"type":"Circle","center":[5,5],"radius":2},
                    {"type":"Text","value":"PAGE-01","position":[1,1],"height":2.5}
                ]}"#,
            ),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 201, "{body}");
        let handles = body["result"]["handles"].as_array().unwrap().clone();
        assert_eq!(handles.len(), 3);
        assert!(document_id.is_some(), "the server cached the document id");

        // Query through plain GET with query parameters.
        let mut get = request("GET", "/api/v1/entities", "");
        get.query = vec![
            ("type".into(), "Line".into()),
            ("detail".into(), "full".into()),
        ];
        let (status, body) = route(&mut app, &get, &mut document_id, &mut counter);
        assert_eq!(status, 200);
        assert_eq!(body["entities"][0]["start"], json!([0.0, 0.0, 0.0]));

        // One entity by handle.
        let (status, body) = route(
            &mut app,
            &request(
                "GET",
                &format!("/api/v1/entities/{}", handles[1].as_str().unwrap()),
                "",
            ),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 200);
        assert_eq!(body["count"], 1);
        assert_eq!(body["entities"][0]["type"], "Circle");

        // Transform through the dedicated endpoint.
        let (status, body) = route(
            &mut app,
            &request(
                "POST",
                "/api/v1/entities/transform",
                &format!(
                    r#"{{"handles":["{}"],"action":"move","vector":[5,0]}}"#,
                    handles[1].as_str().unwrap()
                ),
            ),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 200, "{body}");
        let mut get = request("GET", "/api/v1/entities", "");
        get.query = vec![
            ("type".into(), "Circle".into()),
            ("detail".into(), "full".into()),
        ];
        let (_, body) = route(&mut app, &get, &mut document_id, &mut counter);
        assert_eq!(body["entities"][0]["center"], json!([10.0, 5.0, 0.0]));

        // XData write via PUT, read via GET.
        let handle = handles[0].as_str().unwrap().to_owned();
        let (status, body) = route(
            &mut app,
            &request(
                "PUT",
                &format!("/api/v1/entities/{handle}/xdata/SPM"),
                r#"[{"code":1000,"value":"PAGE-01"}]"#,
            ),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 200, "{body}");
        let mut get = request("GET", &format!("/api/v1/entities/{handle}/xdata"), "");
        get.query = vec![("app".into(), "SPM".into())];
        let (status, body) = route(&mut app, &get, &mut document_id, &mut counter);
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["items"][0]["xdata"]["SPM"][0], "PAGE-01");

        // Unknown handles are 404 with the symbolic code preserved.
        let mut delete = request("DELETE", "/api/v1/entities", "");
        delete.query = vec![("handles".into(), "FF".into())];
        let (status, body) = route(&mut app, &delete, &mut document_id, &mut counter);
        assert_eq!(status, 404);
        assert_eq!(body["code"], "entity_absent");

        // The OpenAPI document is served and parses as JSON.
        let (status, body) = route(
            &mut app,
            &request("GET", "/api/v1/openapi", ""),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 200);
        assert_eq!(body["openapi"], "3.0.3");

        // Unknown routes are 404, not panics.
        let (status, _) = route(
            &mut app,
            &request("GET", "/api/v1/nope", ""),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 404);
    }

    #[test]
    fn rest_p1_document_surface_routes_end_to_end() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"CIRCLE 0,0 1"}"#);
        app.automation_op(r#"{"op":"run","cmd":"CIRCLE 20,0 5"}"#);
        let mut document_id = None;
        let mut counter = 0;

        // GET /state primes the document-id cache the mutations address.
        let (status, body) = route(
            &mut app,
            &request("GET", "/api/v1/state", ""),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 200);
        let doc = document_id.expect("state caches the document id");
        assert_eq!(body["document_id"].as_u64(), Some(doc));

        // Where filters travel as the JSON-encoded `where` query parameter.
        let mut get = request("GET", "/api/v1/entities", "");
        get.query = vec![
            ("type".into(), "Circle".into()),
            ("detail".into(), "geometry".into()),
            (
                "where".into(),
                r#"[{"path":"/radius","op":"gt","value":2}]"#.into(),
            ),
        ];
        let (status, body) = route(&mut app, &get, &mut document_id, &mut counter);
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["count"], 1);
        assert_eq!(body["entities"][0]["radius"], 5.0);

        // A malformed filter is refused before touching the dispatcher.
        let mut get = request("GET", "/api/v1/entities", "");
        get.query = vec![("where".into(), "not-json".into())];
        let (status, body) = route(&mut app, &get, &mut document_id, &mut counter);
        assert_eq!(status, 400);
        assert_eq!(body["code"], "invalid_where");

        // Sysvars read through GET with a `names` CSV, write through POST.
        let mut get = request("GET", "/api/v1/sysvars", "");
        get.query = vec![("names".into(), "ltscale,mirrtext".into())];
        let (status, body) = route(&mut app, &get, &mut document_id, &mut counter);
        assert_eq!(status, 200, "{body}");
        assert!(body["result"]["values"]["ltscale"].is_number());
        assert_eq!(body["result"]["values"]["mirrtext"], 0);

        let (status, body) = route(
            &mut app,
            &request("POST", "/api/v1/sysvars", r#"{"set":{"ltscale":2.5}}"#),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 200, "{body}");
        let mut get = request("GET", "/api/v1/sysvars", "");
        get.query = vec![("names".into(), "ltscale".into())];
        let (_, body) = route(&mut app, &get, &mut document_id, &mut counter);
        assert_eq!(body["result"]["values"]["ltscale"], 2.5);

        // A layout is created (201) and its page setup patched via PUT.
        let (status, body) = route(
            &mut app,
            &request("POST", "/api/v1/layouts", r#"{"name":"PLAN"}"#),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 201, "{body}");
        assert!(body["result"]["layouts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n == "PLAN"));
        let (status, body) = route(
            &mut app,
            &request(
                "PUT",
                "/api/v1/layouts/PLAN/page-setup",
                r#"{"paper":"ISO_A4_(210.00_x_297.00_MM)","orientation":"landscape","fit":true,"center":true}"#,
            ),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["result"]["layout"], "PLAN");
        assert!(body["result"]["paper"].as_str().unwrap().contains("ISO_A4"));
        assert_eq!(body["result"]["scale"]["fit"], true);

        let (status, body) = route(
            &mut app,
            &request("GET", "/api/v1/layouts", ""),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 200, "{body}");
        assert!(body["layouts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|layout| layout["name"] == "PLAN"));
        let (status, body) = route(
            &mut app,
            &request(
                "PATCH",
                "/api/v1/layouts/plan",
                r#"{"new_name":"Floor Plan"}"#,
            ),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["result"]["new_name"], "Floor Plan");
        let (status, body) = route(
            &mut app,
            &request("POST", "/api/v1/layouts/floor%20plan/activate", ""),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["result"]["current"], "Floor Plan");
        let (status, body) = route(
            &mut app,
            &request("GET", "/api/v1/layouts/Floor%20Plan/page-setup", ""),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["layout"], "Floor Plan");
        assert_eq!(body["page_setup"]["orientation"], "landscape");
        let (status, body) = route(
            &mut app,
            &request("DELETE", "/api/v1/layouts/Floor%20Plan", ""),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["result"]["current"], "Model");
        let (status, body) = route(
            &mut app,
            &request("GET", "/api/v1/layouts/Floor%20Plan/page-setup", ""),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 404, "{body}");
        assert_eq!(body["code"], "layout_missing");

        // Groups and selection sets address the drawing's entities (the
        // created layout also owns a sheet viewport, so filter to circles).
        let q = app.automation_op(r#"{"op":"query","type":"Circle","detail":"summary"}"#);
        let joined = q["entities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| format!("\"{}\"", e["handle"].as_str().unwrap()))
            .collect::<Vec<_>>()
            .join(",");
        let (status, body) = route(
            &mut app,
            &request(
                "POST",
                "/api/v1/groups",
                &format!(r#"{{"name":"FRAME","handles":[{joined}]}}"#),
            ),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 201, "{body}");
        let (status, body) = route(
            &mut app,
            &request(
                "POST",
                "/api/v1/selection-sets",
                &format!(r#"{{"name":"rest-set","handles":[{joined}]}}"#),
            ),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 201, "{body}");
        app.automation_op(r#"{"op":"select","clear":true}"#);
        // Default GET recalls without touching the selection; ?select=true
        // additionally makes the set the current selection.
        let (status, body) = route(
            &mut app,
            &request("GET", "/api/v1/selection-sets/rest-set", ""),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["result"]["handles"].as_array().unwrap().len(), 2);
        assert_eq!(body["result"]["selected"], 0);
        let mut get = request("GET", "/api/v1/selection-sets/rest-set", "");
        get.query = vec![("select".into(), "true".into())];
        let (status, body) = route(&mut app, &get, &mut document_id, &mut counter);
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["result"]["selected"], 2);

        // Copy between documents: the body names the target document.
        let target = app.push_test_document();
        let (status, body) = route(
            &mut app,
            &request(
                "POST",
                "/api/v1/entities/copy-to",
                &format!(r#"{{"handles":[{joined}],"document_id":{target}}}"#),
            ),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 201, "{body}");
        assert_eq!(body["result"]["count"], 2);

        // Blocks: define → replace → delete; the drawing carries a stable
        // file identity GUID.
        let (status, body) = route(
            &mut app,
            &request(
                "POST",
                "/api/v1/blocks",
                &format!(r#"{{"name":"MARK","base":[0,0,0],"handles":[{joined}]}}"#),
            ),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 201, "{body}");
        // Replace re-blocks fresh content under the same name — the define
        // consumed the original circles, SPM-style re-import draws new
        // content and wraps it again.
        let (status, body) = route(
            &mut app,
            &request(
                "POST",
                "/api/v1/entities",
                r#"{"entities":[{"type":"Point","location":[9,9]}]}"#,
            ),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 201, "{body}");
        let fresh = body["result"]["handles"][0].as_str().unwrap().to_owned();
        let (status, body) = route(
            &mut app,
            &request(
                "POST",
                "/api/v1/blocks",
                &format!(
                    r#"{{"name":"MARK","base":[0,0,0],"handles":["{fresh}"],"replace":true}}"#
                ),
            ),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 201, "{body}");
        // A definition the insert still points at is refused without force.
        let (status, body) = route(
            &mut app,
            &request("DELETE", "/api/v1/blocks/MARK", ""),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 400, "{body}");
        assert_eq!(body["code"], "block_referenced", "{body}");
        // `?force=true` erases the referencing insert in the same step.
        let mut forced = request("DELETE", "/api/v1/blocks/MARK", "");
        forced.query = vec![("force".into(), "true".into())];
        let (status, body) = route(&mut app, &forced, &mut document_id, &mut counter);
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["result"]["references"], 1, "{body}");
        assert!(body["result"]["erased"].as_u64().unwrap() >= 1);
        let (status, body) = route(
            &mut app,
            &request("POST", "/api/v1/file-identity", "{}"),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["result"]["identity"].as_str().unwrap().len(), 36);

        // An empty POST /documents opens a fresh
        // untitled document in its own tab — a copy-to target.
        let (status, body) = route(
            &mut app,
            &request("POST", "/api/v1/documents", "{}"),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 201, "{body}");
        let fresh = document_id.expect("fresh document cached");
        assert_ne!(fresh, doc, "a second document opened");

        // Close with discard: the dirty document is dropped, 200 returned.
        let mut delete = request("DELETE", &format!("/api/v1/documents/{doc}"), "");
        delete.query = vec![("discard".into(), "true".into())];
        let (status, body) = route(&mut app, &delete, &mut document_id, &mut counter);
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["result"]["closed"], true);
    }

    /// A connected pair: the test writes the request from `client`,
    /// `read_request` parses it from `server`.
    fn loopback_pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let client = TcpStream::connect(addr).unwrap();
        let (server, _) = listener.accept().unwrap();
        (client, server)
    }

    /// Stream `payload` from a clone of `client` on its own thread: the
    /// bytes exceed any socket buffer, so a single thread would deadlock
    /// writing before `read_request` drains the other end. Write failures
    /// after a refusal are expected and ignored.
    fn spawn_writer(client: &TcpStream, payload: Vec<u8>) -> std::thread::JoinHandle<()> {
        let mut writer = client.try_clone().unwrap();
        std::thread::spawn(move || {
            let _ = writer.write_all(&payload);
            let _ = writer.shutdown(std::net::Shutdown::Write);
        })
    }

    /// Read the status line of the answer the server just wrote.
    fn read_status(client: TcpStream) -> String {
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(client);
        let mut status = String::new();
        reader.read_line(&mut status).expect("server answers");
        status
    }

    /// A request line streamed without CRLF must be refused at the cap
    /// instead of growing one `String` to gigabytes — an allocation failure
    /// aborts the process and is not catchable.
    #[test]
    fn oversize_request_line_is_refused_with_431() {
        let (client, mut server) = loopback_pair();
        let mut payload = b"GET /".to_vec();
        payload.extend(std::iter::repeat(b'A').take(1024 * 1024));
        payload.extend_from_slice(b" HTTP/1.1\r\n\r\n");
        let writer = spawn_writer(&client, payload);

        let parsed =
            read_request(&mut server).expect("an over-cap line is a refusal, not an I/O error");
        assert!(
            parsed.is_none(),
            "over-cap request line must be refused, got a parsed request"
        );

        let status = read_status(client);
        assert!(status.contains("431"), "expected 431, got: {status:?}");
        drop(server);
        writer.join().unwrap();
    }

    /// Individually-fine headers must not add up to an unbounded header
    /// block: a client can send an unlimited number of small lines.
    #[test]
    fn oversize_header_block_is_refused_with_431() {
        let (client, mut server) = loopback_pair();
        let mut payload = b"GET /api/v1/state HTTP/1.1\r\n".to_vec();
        for _ in 0..80 {
            payload.extend_from_slice(b"X-Pad: ");
            payload.extend(std::iter::repeat(b'a').take(1024));
            payload.extend_from_slice(b"\r\n");
        }
        payload.extend_from_slice(b"\r\n");
        let writer = spawn_writer(&client, payload);

        let parsed = read_request(&mut server)
            .expect("an over-cap header block is a refusal, not an I/O error");
        assert!(
            parsed.is_none(),
            "over-cap header block must be refused, got a parsed request"
        );

        let status = read_status(client);
        assert!(status.contains("431"), "expected 431, got: {status:?}");
        drop(server);
        writer.join().unwrap();
    }

    #[test]
    fn stopped_automation_blocks_mutating_rest_run_routes() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let mut document_id = None;
        let mut counter = 0;
        let _ = route(
            &mut app,
            &request("GET", "/api/v1/state", ""),
            &mut document_id,
            &mut counter,
        );
        let (stop_status, stop_body) = route(
            &mut app,
            &request("POST", "/api/v1/stop", "{}"),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(stop_status, 200, "{stop_body}");

        let (status, body) = route(
            &mut app,
            &request("POST", "/api/v1/commands", r#"{"cmd":"LINE 0,0 1,1"}"#),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 403, "{body}");
        assert_eq!(body["code"], "disabled", "{body}");

        for (method, path, payload) in [
            ("POST", "/api/v1/undo", "{}"),
            ("POST", "/api/v1/redo", "{}"),
            ("POST", "/api/v1/documents", r#"{"path":"nope.dwg"}"#),
        ] {
            let (status, body) = route(
                &mut app,
                &request(method, path, payload),
                &mut document_id,
                &mut counter,
            );
            assert_eq!(status, 403, "{path}: {body}");
            assert_eq!(body["code"], "disabled", "{path}: {body}");
        }

        // Read-only queries continue to work when automation is stopped.
        let (status, body) = route(
            &mut app,
            &request("GET", "/api/v1/layouts", ""),
            &mut document_id,
            &mut counter,
        );
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["ok"], true, "{body}");
    }

    #[test]
    fn read_request_enforces_headers_auth_and_payload_limits() {
        let auth = format!("Authorization: bearer {}\r\n", api_token());

        // Mixed-case Content-Length succeeds when authorized.
        let (client, mut server) = loopback_pair();
        let writer = spawn_writer(
            &client,
            format!("POST /api/v1/state HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}CONTENT-LENGTH: 2\r\n\r\n{{}}")
                .into_bytes(),
        );
        let parsed = read_request(&mut server).unwrap().expect("valid request");
        assert_eq!(parsed.body, b"{}");
        drop(server);
        writer.join().unwrap();

        // Invalid Content-Length returns 400.
        let (client, mut server) = loopback_pair();
        let writer = spawn_writer(
            &client,
            format!("POST /api/v1/state HTTP/1.1\r\n{auth}Content-Length: abc\r\n\r\n")
                .into_bytes(),
        );
        assert!(read_request(&mut server).unwrap().is_none());
        assert!(read_status(client).contains("400"));
        drop(server);
        writer.join().unwrap();

        // Conflicting Content-Length returns 400.
        let (client, mut server) = loopback_pair();
        let writer = spawn_writer(
            &client,
            format!("POST /api/v1/state HTTP/1.1\r\n{auth}Content-Length: 2\r\nContent-Length: 4\r\n\r\n")
                .into_bytes(),
        );
        assert!(read_request(&mut server).unwrap().is_none());
        assert!(read_status(client).contains("400"));
        drop(server);
        writer.join().unwrap();

        // Transfer-Encoding returns 501.
        let (client, mut server) = loopback_pair();
        let writer = spawn_writer(
            &client,
            format!("POST /api/v1/state HTTP/1.1\r\n{auth}Transfer-Encoding: chunked\r\n\r\n")
                .into_bytes(),
        );
        assert!(read_request(&mut server).unwrap().is_none());
        assert!(read_status(client).contains("501"));
        drop(server);
        writer.join().unwrap();

        // Authorized Content-Length > MAX_BODY returns 413 without dispatching.
        let (client, mut server) = loopback_pair();
        let writer = spawn_writer(
            &client,
            format!(
                "POST /api/v1/state HTTP/1.1\r\n{auth}Content-Length: {}\r\n\r\n",
                MAX_BODY + 1
            )
            .into_bytes(),
        );
        assert!(read_request(&mut server).unwrap().is_none());
        assert!(read_status(client).contains("413"));
        drop(server);
        writer.join().unwrap();

        // Unauthorized large Content-Length returns 401 without reading body.
        let (client, mut server) = loopback_pair();
        let writer = spawn_writer(
            &client,
            format!(
                "POST /api/v1/state HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
                MAX_BODY
            )
            .into_bytes(),
        );
        assert!(read_request(&mut server).unwrap().is_none());
        assert!(read_status(client).contains("401"));
        drop(server);
        writer.join().unwrap();
    }

    #[test]
    fn plan_rejects_invalid_utf8_and_covers_all_envelope_ops() {
        match plan("GET", &["layouts", "%FF", "page-setup"], &request("GET", "/api/v1/layouts/%FF/page-setup", "")) {
            Plan::Local(status, body) => {
                assert_eq!(status, 400);
                assert_eq!(body["code"], "invalid_encoding");
            }
            _ => panic!("invalid UTF-8 layout must return 400"),
        }
        match plan("POST", &["entities_create"], &request("POST", "/api/v1/entities_create", r#"{"entities":[]}"#)) {
            Plan::Mutate { op, .. } => assert_eq!(op, "entities_create"),
            _ => panic!("entities_create must route through Plan::Mutate"),
        }
        // Non-envelope ops like `run` must stay on Plan::Run so `state` is preserved.
        let mut app = OpenCADStudio::new();
        app.automation_op(r#"{"op":"new"}"#);
        let mut doc_id = None;
        let mut seq = 0;
        let (status, body) = route(&mut app, &request("POST", "/api/v1/run", r#"{"cmd":"CIRCLE 0,0 5"}"#), &mut doc_id, &mut seq);
        assert_eq!(status, 200, "{body}");
        assert!(body["state"].is_object(), "POST /api/v1/run must retain state: {body}");
    }
}
