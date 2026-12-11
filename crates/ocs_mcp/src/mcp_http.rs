//! Streamable HTTP for the MCP adapter: `OpenCADStudio --mcp --http [HOST:]PORT`.
//!
//! For the OpenAEC SuperCloud, where the MCP client is another process in or
//! beside the container. Every `POST /mcp` carries one JSON-RPC message and
//! gets one JSON answer (MCP 2025-06-18, basic/transports): a notification
//! or a client's response is answered `202 Accepted` with no body. A
//! `GET /mcp` with `Accept: text/event-stream` opens the server-to-client
//! stream: queued notifications arrive as SSE frames with per-session
//! event ids, retained in a bounded history so a reconnect carrying
//! `Last-Event-ID` replays what it missed. The messages go to the same
//! loop as stdio ([`crate::mcp::serve_messages`]), one at a time in
//! arrival order, so a `notifications/cancelled` posted while a request
//! waits still cancels it.
//!
//! The MCP specification asks a server to validate Origin, to bind only to
//! localhost when it runs locally, and to authenticate its connections
//! (2025-06-18, basic/transports, "Security Warning"). The rules are those of
//! Open Infra Studio's MCP server:
//! - A bare port listens on 127.0.0.1. Off loopback a token is required
//!   (`OCS_MCP_TOKEN`, at least [`MIN_TOKEN`] characters); without one the
//!   server does not start. When the token is set it is required on every
//!   address, as `Authorization: Bearer <token>`, and compared in constant
//!   time; a missing or wrong token gets 401. With `OCS_MCP_TOKEN_FILE`
//!   naming a file holding the token instead, the file is re-read when
//!   its mtime changes, so the secret rotates without a restart.
//! - Host must name this server: localhost, 127.0.0.1, ::1, the address it
//!   listens on, or a name in `OCS_MCP_HOSTS` (comma-separated). That stops
//!   DNS rebinding, where a web page points its own host name at 127.0.0.1.
//!   Any other Host gets 403.
//! - A request with an Origin header (from a browser) gets 403 unless that
//!   origin is in `OCS_MCP_ORIGINS`. MCP clients that are not browsers send
//!   none.
//! - JSON-RPC is only accepted as `application/json` (else 415), which a
//!   cross-site form or "simple" request cannot send without a CORS preflight.

use crate::mcp::Inbound;
use crate::pump::{ExpiredClients, NotificationHub, expired_clients_queue};
use ocs_io::http::{IDLE_TIMEOUT, MAX_BODY};
use ocs_io::io::connection_workers::ConnectionWorkers;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// Shortest token accepted off loopback, in characters.
pub const MIN_TOKEN: usize = 32;

const LOOPBACK_NAMES: [&str; 3] = ["localhost", "127.0.0.1", "::1"];

/// Connections served at once. Messages are handled one at a time, so the
/// others wait for their answer; a cancel still needs a free connection.
const MAX_CONNECTIONS: usize = 8;

/// How long an HTTP session id stays valid without use (sliding: every
/// authenticated request renews it). Expired ids are pruned lazily in
/// [`session_for`], bounding the session set of a long-lived server.
const SESSION_TTL: Duration = Duration::from_secs(24 * 60 * 60);

/// Idle SSE streams emit a comment frame this often so proxies and
/// clients never mistake the connection for dead.
const SSE_KEEPALIVE: Duration = Duration::from_secs(15);

/// Serve MCP over HTTP until the process ends. Returns an exit code: 2 when
/// the address may not be used, 1 when it cannot be bound.
pub fn run(host: Option<&str>, port: u16) -> i32 {
    // A token file wins over the env secret and can be rotated in place
    // (see TokenSource); the env secret is the static fallback.
    let token = std::env::var("OCS_MCP_TOKEN")
        .ok()
        .map(|token| token.trim().to_string())
        .filter(|token| !token.is_empty());
    let token_file = std::env::var("OCS_MCP_TOKEN_FILE")
        .ok()
        .map(|path| path.trim().to_string())
        .filter(|path| !path.is_empty())
        .map(std::path::PathBuf::from);
    let host = match host.map(str::trim) {
        None | Some("") => "127.0.0.1".to_string(),
        Some(name) if name.eq_ignore_ascii_case("localhost") => "127.0.0.1".to_string(),
        Some(name) => name.to_string(),
    };
    let initial_token = match &token_file {
        Some(path) => read_token_file(path),
        None => token.clone(),
    };
    if let Err(message) = may_listen(&host, initial_token.as_deref()) {
        eprintln!("OpenCADStudio --mcp --http: {message}");
        return 2;
    }
    let listener = match TcpListener::bind((host.as_str(), port)) {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("OpenCADStudio --mcp --http: cannot listen on {host}:{port}: {error}");
            return 1;
        }
    };
    let bound = listener.local_addr().ok();
    let mut listen = vec![host.clone()];
    listen.extend(bound.map(|address| address.ip().to_string()));
    let gate = Arc::new(match token_file {
        Some(path) => Gate::new_with_token_file(
            path,
            &listen,
            &env_list("OCS_MCP_HOSTS"),
            &env_list("OCS_MCP_ORIGINS"),
        ),
        None => Gate::new(
            token,
            &listen,
            &env_list("OCS_MCP_HOSTS"),
            &env_list("OCS_MCP_ORIGINS"),
        ),
    });
    let workers = match ConnectionWorkers::new("ocs-mcp-http", MAX_CONNECTIONS) {
        Ok(workers) => workers,
        Err(error) => {
            eprintln!("OpenCADStudio --mcp --http: cannot start connection workers: {error}");
            return 1;
        }
    };
    let shown = if host.contains(':') {
        format!("[{host}]")
    } else {
        host.clone()
    };
    let port = bound.map_or(port, |address| address.port());
    eprintln!("OpenCADStudio MCP on http://{shown}:{port}/mcp");
    let (inbox, messages) = std::sync::mpsc::channel();
    let sessions: Arc<Mutex<HashMap<String, Instant>>> = Arc::new(Mutex::new(HashMap::new()));
    let hub = NotificationHub::new();
    let expired_clients = expired_clients_queue();
    let hub_thread = hub.clone();
    let expired_thread = expired_clients.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (gate, inbox, sessions, hub, expired) = (
                Arc::clone(&gate),
                inbox.clone(),
                Arc::clone(&sessions),
                hub_thread.clone(),
                expired_thread.clone(),
            );
            workers.try_execute(move || {
                serve_connection(stream, &gate, &inbox, &sessions, &hub, &expired)
            });
        }
    });
    crate::mcp::serve_messages(
        messages,
        crate::server::TransportPolicy {
            exit_on_rebuild: false,
            schema_sync: true,
        },
        hub,
        expired_clients,
    );
    0
}

/// Whether the server may listen on `host` with this token.
fn may_listen(host: &str, token: Option<&str>) -> Result<(), String> {
    if is_loopback(host) || token.is_some_and(|token| token.chars().count() >= MIN_TOKEN) {
        return Ok(());
    }
    Err(format!(
        "will not listen on {host}: off loopback every client must authenticate. Set OCS_MCP_TOKEN to a random secret of at least {MIN_TOKEN} characters (e.g. `export OCS_MCP_TOKEN=$(openssl rand -hex 32)`), or set OCS_MCP_TOKEN_FILE to a file holding one, or listen on loopback only (--http PORT)."
    ))
}

/// Whether an address only reaches this machine: "" or localhost (both
/// bound as 127.0.0.1) or a numeric loopback address. No DNS lookup: the
/// bind looks the name up again, and a second answer can differ.
fn is_loopback(host: &str) -> bool {
    host.is_empty()
        || host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Where the bearer token comes from. `File` is re-read when its mtime
/// changes, so an operator can rotate the secret by rewriting the file
/// (e.g. from a secrets manager) without restarting the server; a file
/// that becomes unreadable keeps the last good token rather than
/// silently dropping authentication.
enum TokenSource {
    Static(Option<String>),
    File(std::path::PathBuf, Mutex<(Option<SystemTime>, Option<String>)>),
}

/// What a request must show before its message is handled.
struct Gate {
    token_source: TokenSource,
    /// Host names a request may use, lowercase, without port.
    hosts: Vec<String>,
    /// Allowed browser origins, lowercase, without a trailing slash.
    origins: Vec<String>,
}

/// Read a token file: contents trimmed, empty counts as no token.
fn read_token_file(path: &std::path::Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|contents| contents.trim().to_string())
        .filter(|token| !token.is_empty())
}

impl Gate {
    /// `listen`: the address as given and as bound; an unspecified address
    /// (`0.0.0.0`, `::`) names no host. `hosts` and `origins` come from
    /// `OCS_MCP_HOSTS` and `OCS_MCP_ORIGINS`.
    fn new(token: Option<String>, listen: &[String], hosts: &[String], origins: &[String]) -> Gate {
        Gate::with_source(TokenSource::Static(token), listen, hosts, origins)
    }

    /// A gate whose token is re-read from `path` whenever the file's
    /// mtime changes (rotation without restart; see [`TokenSource`]).
    fn new_with_token_file(
        path: std::path::PathBuf,
        listen: &[String],
        hosts: &[String],
        origins: &[String],
    ) -> Gate {
        Gate::with_source(
            TokenSource::File(path, Mutex::new((None, None))),
            listen,
            hosts,
            origins,
        )
    }

    fn with_source(
        token_source: TokenSource,
        listen: &[String],
        hosts: &[String],
        origins: &[String],
    ) -> Gate {
        let mut names: Vec<String> = LOOPBACK_NAMES.iter().map(|name| name.to_string()).collect();
        names.extend(hosts.iter().map(|name| hostname(name)));
        for name in listen {
            if !name.parse::<IpAddr>().is_ok_and(|ip| ip.is_unspecified()) {
                names.push(name.to_lowercase());
            }
        }
        names.retain(|name| !name.is_empty());
        Gate {
            token_source,
            hosts: names,
            origins: origins.iter().map(|value| origin(value)).collect(),
        }
    }

    /// The token a request must currently present, if any.
    fn current_token(&self) -> Option<String> {
        match &self.token_source {
            TokenSource::Static(token) => token.clone(),
            TokenSource::File(path, cache) => {
                let mtime = std::fs::metadata(path).and_then(|meta| meta.modified()).ok();
                let mut cache = cache.lock().unwrap();
                if cache.0 != mtime {
                    // Only a successful non-empty read replaces the
                    // cached token; a vanished/emptied file must not
                    // silently drop authentication.
                    if let Some(fresh) = read_token_file(path) {
                        cache.1 = Some(fresh);
                    }
                    cache.0 = mtime;
                }
                cache.1.clone()
            }
        }
    }

    /// The status and reason that stop this request, if any.
    fn refusal(&self, request: &HttpRequest) -> Option<(u16, &'static str)> {
        let host = request.headers("host");
        if host.len() != 1 || !self.hosts.contains(&hostname(host[0])) {
            return Some((403, "Host not allowed (add the host name to OCS_MCP_HOSTS)"));
        }
        if request
            .headers("origin")
            .iter()
            .any(|value| !self.origins.contains(&origin(value)))
        {
            return Some((
                403,
                "Origin not allowed (add the origin to OCS_MCP_ORIGINS)",
            ));
        }
        if let Some(token) = self.current_token() {
            let given = request.headers("authorization");
            if given.len() != 1 || !bearer_matches(given[0], &token) {
                return Some((401, "unauthorized"));
            }
        }
        None
    }
}

/// `Authorization: Bearer <token>`, the scheme in any case.
fn bearer_matches(header: &str, token: &str) -> bool {
    let header = header.trim();
    let (scheme, credential) = header.split_once(' ').unwrap_or((header, ""));
    let matches = ocs_base::sys::constant_time_eq(credential.trim().as_bytes(), token.as_bytes());
    scheme.eq_ignore_ascii_case("bearer") && matches
}

/// The host of a Host header or a `host[:port]` entry: lowercase, without
/// port or brackets; "" when there is none.
fn hostname(value: &str) -> String {
    let value = value.trim().to_lowercase();
    let digits = |port: &str| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
    if let Some(rest) = value.strip_prefix('[') {
        return match rest.split_once(']') {
            Some((address, tail))
                if (tail.is_empty() || tail.strip_prefix(':').is_some_and(digits))
                    && !address.contains(['[', ']']) =>
            {
                address.to_string()
            }
            _ => String::new(),
        };
    }
    if let Some((host, port)) = value.rsplit_once(':') {
        if digits(port) && !host.contains(':') {
            return host.to_string();
        }
    }
    value
}

fn origin(value: &str) -> String {
    // Trim and lowercase, and drop any trailing slashes: an allowlist entry and
    // a request header must normalize to the same text. Both classes are
    // stripped in one pass so normalizing twice gives the same answer.
    value
        .trim()
        .to_lowercase()
        .trim_end_matches(|c: char| c == '/' || c.is_whitespace())
        .to_string()
}

fn env_list(name: &str) -> Vec<String> {
    std::env::var(name)
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

/// Read one request, answer it, close. The message itself goes to the
/// MCP loop through `inbox`; this thread waits for its answer.
fn serve_connection(
    mut stream: TcpStream,
    gate: &Gate,
    inbox: &Sender<Result<Inbound, String>>,
    sessions: &Mutex<HashMap<String, Instant>>,
    hub: &NotificationHub,
    expired_clients: &ExpiredClients,
) {
    let _ = stream.set_write_timeout(Some(IDLE_TIMEOUT));
    let request = match read_request(&mut stream) {
        Ok(Some(request)) => request,
        Ok(None) => return,
        Err((status, reason)) => {
            let _ = write_response(&mut stream, status, &json!({"error": reason}), NO_HEADERS);
            return;
        }
    };
    // GET opens the server-to-client event stream (or is refused there);
    // it never carries a message for the loop.
    if request.method == "GET" {
        serve_sse(stream, gate, &request, sessions, hub, expired_clients);
        return;
    }
    // A request that carries a message needs an MCP session; the others
    // (a bare POST, say) are answered without one.
    let session = if request.body.is_empty() {
        String::new()
    } else {
        match session_for(&request, sessions, hub, expired_clients) {
            Ok(session) => session,
            Err((status, reason)) => {
                let _ = write_response(&mut stream, status, &json!({"error": reason}), NO_HEADERS);
                return;
            }
        }
    };
    let (status, body, extra) = answer(gate, &request, inbox, &session);
    let mut headers: Vec<(&str, &str)> = extra.to_vec();
    if !session.is_empty() {
        headers.push(("Mcp-Session-Id", &session));
    }
    let _ = write_response(&mut stream, status, &body, &headers);
}

/// Serve one SSE stream: notifications queued for the session arrive as
/// `message` frames with per-session event ids; a `Last-Event-ID` header
/// replays the retained events after it before going live. The stream
/// ends when the client disconnects (a write fails), the session is
/// forgotten, or a newer stream replaces this one.
fn serve_sse(
    mut stream: TcpStream,
    gate: &Gate,
    request: &HttpRequest,
    sessions: &Mutex<HashMap<String, Instant>>,
    hub: &NotificationHub,
    expired_clients: &ExpiredClients,
) {
    if let Some((status, reason)) = gate.refusal(request) {
        let extra = if status == 401 { ASK_BEARER } else { NO_HEADERS };
        let _ = write_response(&mut stream, status, &json!({"error": reason}), extra);
        return;
    }
    let accepts_sse = request
        .headers("accept")
        .iter()
        .any(|value| value.to_ascii_lowercase().contains("text/event-stream"));
    if !accepts_sse {
        let _ = write_response(
            &mut stream,
            405,
            &json!({"error": "GET requires Accept: text/event-stream"}),
            ALLOW_POST,
        );
        return;
    }
    if !matches!(request.path.trim_end_matches('/'), "" | "/mcp") {
        let _ = write_response(&mut stream, 404, &json!({"error": "not found"}), NO_HEADERS);
        return;
    }
    let session = match session_for(request, sessions, hub, expired_clients) {
        Ok(session) => session,
        Err((status, reason)) => {
            let _ = write_response(&mut stream, status, &json!({"error": reason}), NO_HEADERS);
            return;
        }
    };
    let (stream_id, events) = hub.register(&session);
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\nMcp-Session-Id: {session}\r\n\r\n"
    );
    if stream.write_all(head.as_bytes()).is_err() || stream.flush().is_err() {
        hub.detach(&session, stream_id);
        return;
    }
    if let Some(after) = request
        .headers("last-event-id")
        .first()
        .and_then(|value| value.trim().parse::<u64>().ok())
    {
        for (id, notification) in hub.replay(&session, after) {
            if write_sse_frame(&mut stream, id, &notification).is_err() {
                hub.detach(&session, stream_id);
                return;
            }
        }
    }
    loop {
        match events.recv_timeout(SSE_KEEPALIVE) {
            Ok((id, notification)) => {
                if write_sse_frame(&mut stream, id, &notification).is_err() {
                    break;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if stream.write_all(b": keepalive\n\n").is_err() {
                    break;
                }
                let _ = stream.flush();
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    hub.detach(&session, stream_id);
}

/// One SSE frame: event id, `message` event type, JSON notification.
fn write_sse_frame(stream: &mut TcpStream, id: u64, notification: &Value) -> std::io::Result<()> {
    stream.write_all(format!("id: {id}\nevent: message\ndata: {notification}\n\n").as_bytes())?;
    stream.flush()
}

/// Whether a session last seen at `seen` is expired at `now`. Saturating:
/// a future-dated stamp counts as just-seen instead of panicking on
/// subtraction the way `Instant - Duration` does on a young monotonic
/// clock (whose origin may be less than [`SESSION_TTL`] in the past).
fn session_expired(seen: Instant, now: Instant) -> bool {
    now.saturating_duration_since(seen) >= SESSION_TTL
}

/// The MCP session a request belongs to: the `Mcp-Session-Id` header of an
/// established one, or a fresh id for an `initialize` request. Tasks, batches
/// and resources are scoped by it, so one client never reads another's.
fn session_for(
    request: &HttpRequest,
    sessions: &Mutex<HashMap<String, Instant>>,
    hub: &NotificationHub,
    expired_clients: &ExpiredClients,
) -> Result<String, (u16, &'static str)> {
    let now = Instant::now();
    // Prune expired ids so a long-lived server does not accumulate them,
    // cascade the pruning to retained notification history, and queue
    // the ids for the loop to evict the clients' tasks/resources.
    {
        let mut sessions = sessions.lock().unwrap();
        let mut expired = Vec::new();
        sessions.retain(|id, seen| {
            let live = !session_expired(*seen, now);
            if !live {
                expired.push(id.clone());
            }
            live
        });
        let keep: HashSet<String> = sessions.keys().cloned().collect();
        hub.retain(&keep);
        drop(sessions);
        expired_clients.lock().unwrap().extend(expired);
    }
    if let Some(id) = request.headers("mcp-session-id").first() {
        let mut sessions = sessions.lock().unwrap();
        return match sessions.get_mut(*id) {
            Some(seen) => {
                *seen = now;
                Ok(id.to_string())
            }
            None => Err((404, "unknown Mcp-Session-Id")),
        };
    }
    let initialize = serde_json::from_slice::<Value>(&request.body)
        .ok()
        .and_then(|message| {
            message
                .get("method")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .is_some_and(|method| method == "initialize");
    if !initialize {
        return Err((400, "missing Mcp-Session-Id"));
    }
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| (500, "cannot generate a session id"))?;
    let id: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    sessions.lock().unwrap().insert(id.clone(), now);
    Ok(id)
}

/// One HTTP/1.1 request as this transport reads it.
struct HttpRequest {
    method: String,
    path: String,
    /// Every header line in arrival order: name in lowercase, value trimmed.
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    /// The declared body was larger than [`MAX_BODY`], so it was not read.
    oversized: bool,
}

impl HttpRequest {
    /// The values of every header called `name` (give it in lowercase).
    fn headers(&self, name: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
            .collect()
    }
}

/// Read one request. `Ok(None)`: the peer hung up or stalled, and gets no
/// answer. `Err`: the status and reason to refuse it with, before
/// [`answer`] sees it. Whether the request may be served is [`answer`]'s
/// call: this only reads it, within the size and time caps.
fn read_request(stream: &mut TcpStream) -> Result<Option<HttpRequest>, (u16, &'static str)> {
    use ocs_io::http::HeadError;
    let (head, mut reader) = match ocs_io::http::read_head(stream) {
        Ok(Some(head)) => head,
        Ok(None) => return Ok(None),
        Err(HeadError::Io(_)) => return Ok(None),
        Err(error) => {
            return Err(match error {
                HeadError::MalformedRequestLine => (400, "malformed request line"),
                HeadError::MalformedHeader => (400, "malformed header line"),
                HeadError::InvalidContentLength => (400, "invalid Content-Length"),
                HeadError::ConflictingContentLength => (400, "conflicting Content-Length"),
                HeadError::TooLarge => (431, "request line or headers too large"),
                HeadError::Io(_) => unreachable!(),
            });
        }
    };
    let path = match head.target.split_once('?') {
        Some((path, _)) => path.to_string(),
        None => head.target,
    };
    let content_length = head.content_length.unwrap_or(0);
    let oversized = content_length > MAX_BODY;
    let body = if oversized {
        Vec::new()
    } else {
        match ocs_io::http::read_body(&mut reader, content_length) {
            Ok(body) => body,
            Err(_) => return Ok(None),
        }
    };
    Ok(Some(HttpRequest {
        method: head.method,
        path,
        headers: head.headers,
        body,
        oversized,
    }))
}

/// Write one JSON answer with `extra` header lines and close. A null body
/// is sent as no body at all.
fn write_response(
    stream: &mut TcpStream,
    status: u16,
    body: &Value,
    extra: &[(&str, &str)],
) -> std::io::Result<()> {
    let body = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).unwrap_or_default()
    };
    ocs_io::http::write_response(stream, status, extra, &body)
}

/// Extra header lines of an answer.
type Headers = &'static [(&'static str, &'static str)];
const NO_HEADERS: Headers = &[];
const ALLOW_POST: Headers = &[("Allow", "POST")];
const ASK_BEARER: Headers = &[("WWW-Authenticate", "Bearer")];

fn answer(
    gate: &Gate,
    request: &HttpRequest,
    inbox: &Sender<Result<Inbound, String>>,
    client: &str,
) -> (u16, Value, Headers) {
    if let Some((status, reason)) = gate.refusal(request) {
        let extra = if status == 401 {
            ASK_BEARER
        } else {
            NO_HEADERS
        };
        return (status, json!({"error": reason}), extra);
    }
    if request.method != "POST" {
        return (
            405,
            json!({"error":"POST JSON-RPC to /mcp; GET opens the event stream"}),
            ALLOW_POST,
        );
    }
    if !matches!(request.path.trim_end_matches('/'), "" | "/mcp") {
        return (404, json!({"error":"not found"}), NO_HEADERS);
    }
    let types = request.headers("content-type");
    let json_body = types.len() == 1
        && types[0]
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .eq_ignore_ascii_case("application/json");
    if !json_body {
        return (
            415,
            json!({"error":"Content-Type must be application/json"}),
            NO_HEADERS,
        );
    }
    if !request.headers("transfer-encoding").is_empty()
        || request.headers("content-length").len() != 1
    {
        return (
            411,
            json!({"error":"send the body with one Content-Length, not chunked"}),
            NO_HEADERS,
        );
    }
    if request.oversized {
        return (
            413,
            json!({"error": format!("the body is larger than {MAX_BODY} bytes")}),
            NO_HEADERS,
        );
    }
    let message = std::str::from_utf8(&request.body)
        .ok()
        .filter(|text| serde_json::from_str::<Value>(text).is_ok());
    let Some(message) = message else {
        return (
            400,
            json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
            NO_HEADERS,
        );
    };
    let (reply, answered) = std::sync::mpsc::channel();
    let inbound = Inbound {
        line: message.to_string(),
        reply: Some(reply),
        client: client.to_string(),
    };
    if inbox.send(Ok(inbound)).is_err() {
        return (
            503,
            json!({"error":"the MCP server is stopping"}),
            NO_HEADERS,
        );
    }
    match answered.recv() {
        Ok(Some(response)) => (200, response, NO_HEADERS),
        Ok(None) => (202, Value::Null, NO_HEADERS),
        Err(_) => (
            503,
            json!({"error":"the MCP server is stopping"}),
            NO_HEADERS,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::time::Duration;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    fn gate(token: Option<&str>) -> Gate {
        Gate::new(
            token.map(str::to_string),
            &["10.1.2.3".to_string()],
            &["cad.example:8443".to_string()],
            &["https://app.example/".to_string()],
        )
    }

    /// Send `raw` to a connection served with `gate`; the MCP loop is a
    /// stand-in that answers every message with `reply`. Returns the whole
    /// HTTP answer and the messages the loop saw.
    fn exchange(gate: &Gate, raw: &str, reply: Option<Value>) -> (String, Vec<String>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        let (inbox, messages) = std::sync::mpsc::channel::<Result<Inbound, String>>();
        let loop_thread = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for inbound in messages.into_iter().flatten() {
                seen.push(inbound.line);
                let _ = inbound.reply.expect("an HTTP message").send(reply.clone());
            }
            seen
        });
        // Every test request rides an established session, as a client's do.
        let sessions = Mutex::new(HashMap::from([("test-session".to_string(), Instant::now())]));
        let raw = raw.replacen("\r\n", "\r\nMcp-Session-Id: test-session\r\n", 1);
        client.write_all(raw.as_bytes()).unwrap();
        let hub = NotificationHub::new();
        let expired = expired_clients_queue();
        serve_connection(server, gate, &inbox, &sessions, &hub, &expired);
        drop(inbox);
        let mut answer = Vec::new();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        // Windows can report the server's close as a reset after the whole
        // answer has arrived; the answer is what the tests check.
        match client.read_to_end(&mut answer) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset && !answer.is_empty() => {}
            Err(e) => panic!("reading the answer: {e}"),
        }
        let answer = String::from_utf8(answer).unwrap();
        (answer, loop_thread.join().unwrap())
    }

    fn post(headers: &str, body: &str) -> String {
        format!(
            "POST /mcp HTTP/1.1\r\n{headers}Content-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    const PING: &str = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;

    fn status(answer: &str) -> &str {
        answer.split(' ').nth(1).unwrap_or_default()
    }

    #[test]
    fn a_post_gets_the_loops_answer() {
        let reply = json!({"jsonrpc":"2.0","id":1,"result":{}});
        let (answer, seen) = exchange(
            &gate(None),
            &post(
                "Host: localhost:8765\r\nContent-Type: application/json; charset=utf-8\r\n",
                PING,
            ),
            Some(reply.clone()),
        );
        assert_eq!(status(&answer), "200", "{answer}");
        assert!(answer.ends_with(&reply.to_string()), "{answer}");
        assert_eq!(seen, [PING]);
        // A notification has no answer: 202 without a body.
        let (answer, _) = exchange(
            &gate(None),
            &post(
                "Host: 127.0.0.1\r\nContent-Type: application/json\r\n",
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            ),
            None,
        );
        assert_eq!(status(&answer), "202", "{answer}");
        assert!(
            answer.ends_with("Content-Length: 0\r\nConnection: close\r\n\r\n"),
            "{answer}"
        );
    }

    #[test]
    fn sse_stream_delivers_and_replays_notifications() {
        use std::io::{BufRead, BufReader};
        let hub = NotificationHub::new();
        let sessions = Arc::new(Mutex::new(HashMap::from([(
            "test-session".to_string(),
            Instant::now(),
        )])));
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let (inbox, _messages) = std::sync::mpsc::channel::<Result<Inbound, String>>();
        let gate = Arc::new(gate(None));
        let (handles_tx, handles_rx) = std::sync::mpsc::channel();
        let accept_hub = hub.clone();
        let expired = expired_clients_queue();
        let accept_expired = expired.clone();
        let acceptor = std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (gate, inbox, sessions, hub, expired) = (
                    Arc::clone(&gate),
                    inbox.clone(),
                    Arc::clone(&sessions),
                    accept_hub.clone(),
                    accept_expired.clone(),
                );
                let _ = handles_tx.send(std::thread::spawn(move || {
                    serve_connection(stream, &gate, &inbox, &sessions, &hub, &expired)
                }));
            }
        });

        fn connect(addr: std::net::SocketAddr, last_event_id: Option<u64>) -> BufReader<TcpStream> {
            let mut client = TcpStream::connect(addr).unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let last = last_event_id
                .map(|id| format!("Last-Event-ID: {id}\r\n"))
                .unwrap_or_default();
            client
                .write_all(
                    format!(
                        "GET /mcp HTTP/1.1\r\nHost: localhost\r\nAccept: text/event-stream\r\nMcp-Session-Id: test-session\r\n{last}\r\n"
                    )
                    .as_bytes(),
                )
                .unwrap();
            let mut reader = BufReader::new(client);
            let mut head = String::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                head.push_str(&line);
                if line == "\r\n" || line == "\n" {
                    break;
                }
            }
            assert!(head.starts_with("HTTP/1.1 200"), "{head}");
            assert!(head.contains("text/event-stream"), "{head}");
            reader
        }
        fn read_frame(reader: &mut BufReader<TcpStream>) -> (String, String) {
            let mut id = String::new();
            loop {
                let mut line = String::new();
                assert!(reader.read_line(&mut line).unwrap() > 0, "stream ended early");
                let line = line.trim_end();
                if let Some(rest) = line.strip_prefix("id: ") {
                    id = rest.to_string();
                }
                if let Some(data) = line.strip_prefix("data: ") {
                    return (id, data.to_string());
                }
            }
        }

        let mut first = connect(addr, None);
        hub.route("test-session", json!({"n": 1}));
        assert_eq!(read_frame(&mut first), ("1".to_string(), "{\"n\":1}".to_string()));
        hub.route("test-session", json!({"n": 2}));
        assert_eq!(read_frame(&mut first), ("2".to_string(), "{\"n\":2}".to_string()));

        // Reconnecting with Last-Event-ID replays only what followed it;
        // the new stream replaces the first (its thread then ends).
        let mut second = connect(addr, Some(1));
        assert_eq!(read_frame(&mut second), ("2".to_string(), "{\"n\":2}".to_string()));
        hub.route("test-session", json!({"n": 3}));
        assert_eq!(read_frame(&mut second), ("3".to_string(), "{\"n\":3}".to_string()));

        hub.forget("test-session");
        drop(first);
        drop(second);
        drop(acceptor);
        while let Ok(handle) = handles_rx.try_recv() {
            handle.join().unwrap();
        }
    }

    #[test]
    fn token_file_rotation_takes_effect_without_restart() {
        let dir = std::env::temp_dir().join(format!("ocs-mcp-token-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("token.txt");
        std::fs::write(&path, "token-one-token-one-token-one-1").unwrap();
        let gate = Gate::new_with_token_file(
            path.clone(),
            &["10.1.2.3".to_string()],
            &[],
            &[],
        );
        let json = "Host: localhost\r\nContent-Type: application/json\r\n";
        let attempt = |gate: &Gate, token: &str| {
            let (answer, seen) = exchange(
                gate,
                &post(&format!("{json}Authorization: Bearer {token}\r\n"), PING),
                Some(json!({})),
            );
            (status(&answer).to_string(), seen.len())
        };
        assert_eq!(
            attempt(&gate, "token-one-token-one-token-one-1"),
            ("200".to_string(), 1)
        );
        // Rotate: rewrite the file and bump its mtime past any coarse
        // filesystem timestamp granularity.
        std::fs::write(&path, "token-two-token-two-token-two-2").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(SystemTime::now() + Duration::from_secs(2))
            .unwrap();
        assert_eq!(attempt(&gate, "token-one-token-one-token-one-1").0, "401");
        assert_eq!(
            attempt(&gate, "token-two-token-two-token-two-2"),
            ("200".to_string(), 1)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn requests_that_fail_a_check_never_reach_the_loop() {
        let json = "Content-Type: application/json\r\n";
        let cases: Vec<(&str, String)> = vec![
            ("403", post(&format!("Host: evil.example\r\n{json}"), PING)),
            ("403", post(json, PING)),
            ("403", post(&format!("Host: localhost\r\nHost: evil.example\r\n{json}"), PING)),
            (
                "403",
                post(&format!("Host: localhost\r\nOrigin: https://evil.example\r\n{json}"), PING),
            ),
            ("415", post("Host: localhost\r\nContent-Type: text/plain\r\n", PING)),
            ("415", post("Host: localhost\r\n", PING)),
            ("404", format!("POST /other HTTP/1.1\r\nHost: localhost\r\n{json}Content-Length: 2\r\n\r\n{{}}")),
            ("405", "GET /mcp HTTP/1.1\r\nHost: localhost\r\n\r\n".to_string()),
            ("405", "DELETE /mcp HTTP/1.1\r\nHost: localhost\r\n\r\n".to_string()),
            ("400", post(&format!("Host: localhost\r\n{json}"), "{not json")),
            ("400", post(&format!("Host: localhost\r\n{json}"), "")),
            (
                "411",
                format!("POST /mcp HTTP/1.1\r\nHost: localhost\r\n{json}Transfer-Encoding: chunked\r\n\r\n"),
            ),
            (
                "413",
                format!("POST /mcp HTTP/1.1\r\nHost: localhost\r\n{json}Content-Length: {}\r\n\r\n", MAX_BODY + 1),
            ),
            // Refused while reading; nothing is left unread, so the
            // close is not a reset that could swallow the answer.
            (
                "400",
                format!("POST /mcp HTTP/1.1\r\nHost: localhost\r\n{json}Content-Length: two\r\n\r\n"),
            ),
            ("400", "POST\r\n".to_string()),
        ];
        for (expected, raw) in cases {
            let (answer, seen) = exchange(&gate(None), &raw, None);
            assert_eq!(status(&answer), expected, "{raw:?} -> {answer}");
            assert!(seen.is_empty(), "{raw:?} reached the loop");
        }
        let (answer, _) = exchange(
            &gate(None),
            "GET /mcp HTTP/1.1\r\nHost: localhost\r\n\r\n",
            None,
        );
        assert!(answer.contains("\r\nAllow: POST\r\n"), "{answer}");
    }

    #[test]
    fn hosts_and_origins_from_the_allowlists_pass() {
        let json = "Content-Type: application/json\r\n";
        for headers in [
            "Host: [::1]:8765\r\n",
            "Host: 10.1.2.3:8765\r\n",
            "Host: CAD.example\r\n",
            "Host: localhost\r\nOrigin: https://APP.example\r\n",
        ] {
            let (answer, seen) = exchange(
                &gate(None),
                &post(&format!("{headers}{json}"), PING),
                Some(json!({})),
            );
            assert_eq!(status(&answer), "200", "{headers:?} -> {answer}");
            assert_eq!(seen.len(), 1);
        }
        // Listening on every address names no host.
        let open = Gate::new(None, &["0.0.0.0".to_string()], &[], &[]);
        assert!(!open.hosts.contains(&"0.0.0.0".to_string()));
    }

    #[test]
    fn a_set_token_is_required_on_every_request() {
        let gate = gate(Some(TOKEN));
        let json = "Host: localhost\r\nContent-Type: application/json\r\n";
        for (expected, auth) in [
            ("401", String::new()),
            ("401", "Authorization: Bearer wrong\r\n".to_string()),
            ("401", format!("Authorization: Basic {TOKEN}\r\n")),
            ("401", format!("Authorization: Bearer {TOKEN}x\r\n")),
            (
                "401",
                format!("Authorization: Bearer {TOKEN}\r\nAuthorization: Bearer {TOKEN}\r\n"),
            ),
            ("200", format!("Authorization: Bearer {TOKEN}\r\n")),
            ("200", format!("Authorization: bearer  {TOKEN} \r\n")),
        ] {
            let (answer, seen) = exchange(
                &gate,
                &post(&format!("{json}{auth}"), PING),
                Some(json!({})),
            );
            assert_eq!(status(&answer), expected, "{auth:?} -> {answer}");
            assert_eq!(seen.len(), usize::from(expected == "200"));
            if expected == "401" {
                assert!(
                    answer.contains("\r\nWWW-Authenticate: Bearer\r\n"),
                    "{answer}"
                );
            }
        }
        // GET is refused for the token first, then for the method.
        let (answer, _) = exchange(&gate, "GET /mcp HTTP/1.1\r\nHost: localhost\r\n\r\n", None);
        assert_eq!(status(&answer), "401");
    }

    #[test]
    fn off_loopback_needs_a_long_token() {
        for host in [
            "127.0.0.1",
            "127.8.9.10",
            "::1",
            "localhost",
            "LOCALHOST",
            "",
        ] {
            assert!(may_listen(host, None).is_ok(), "{host}");
        }
        for host in [
            "0.0.0.0",
            "::",
            "10.1.2.3",
            "cad.example",
            "::ffff:127.0.0.1",
        ] {
            assert!(may_listen(host, None).is_err(), "{host}");
            assert!(may_listen(host, Some(&TOKEN[1..])).is_err(), "{host}");
            assert!(may_listen(host, Some(TOKEN)).is_ok(), "{host}");
        }
    }

    #[test]
    fn hostnames_lose_port_and_brackets() {
        for (given, expected) in [
            ("LocalHost:8765", "localhost"),
            ("127.0.0.1", "127.0.0.1"),
            ("[::1]:8765", "::1"),
            ("[::1]", "::1"),
            ("::1", "::1"),
            ("[::1]x", ""),
            ("[::1]:", ""),
            ("cad.example:", "cad.example:"),
            (" cad.example:443 ", "cad.example"),
        ] {
            assert_eq!(hostname(given), expected, "{given}");
        }
        assert_eq!(origin(" HTTPS://App.Example/ "), "https://app.example");
    }

    #[test]
    fn bearer_compares_the_whole_token() {
        assert!(bearer_matches(&format!("Bearer {TOKEN}"), TOKEN));
        assert!(!bearer_matches(TOKEN, TOKEN));
        assert!(!bearer_matches(&format!("Bearer {}", &TOKEN[..31]), TOKEN));
        assert!(!bearer_matches("Bearer", TOKEN));
    }
}

/// Property-style checks for the header parsers: arbitrary input must never
/// panic, and normalization must be idempotent. The generator is
/// deterministic, so a failure reproduces exactly.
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

        fn text(&mut self, max_len: usize) -> String {
            const POOL: &[&str] = &[
                " ", "\t", ":", "/", "[", "]", "h", "t", "t", "p", "s", "e", "c", "u", "r",
                "B", "b", "a", "r", "0", "8", "1", "%", "é",
            ];
            let len = (self.next() as usize) % (max_len + 1);
            (0..len).map(|_| POOL[(self.next() as usize) % POOL.len()]).collect()
        }
    }

    #[test]
    fn host_and_origin_normalization_is_idempotent() {
        let mut rng = Lcg(3);
        for _ in 0..3000 {
            let raw = rng.text(20);
            assert_eq!(hostname(&hostname(&raw)), hostname(&raw), "{raw:?}");
            assert_eq!(origin(&origin(&raw)), origin(&raw), "{raw:?}");
        }
    }

    #[test]
    fn the_bearer_check_is_exact_and_never_panics() {
        let mut rng = Lcg(5);
        for _ in 0..3000 {
            let token = rng.text(12);
            // The check trims the credential, so only trim-stable tokens match.
            if !token.is_empty() && token == token.trim() {
                assert!(bearer_matches(&format!("Bearer {token}"), &token), "{token:?}");
                assert!(bearer_matches(&format!("bearer  {token}  "), &token), "{token:?}");
                assert!(!bearer_matches(&format!("Bearer {token}x"), &token), "{token:?}");
                assert!(!bearer_matches(&format!("Basic {token}"), &token), "{token:?}");
            }
            // Arbitrary headers never panic.
            let _ = bearer_matches(&rng.text(20), &rng.text(12));
        }
    }

    fn request_with(headers: &[(&str, &str)], body: &str) -> HttpRequest {
        HttpRequest {
            method: "POST".into(),
            path: "/mcp".into(),
            headers: headers
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
            body: body.as_bytes().to_vec(),
            oversized: false,
        }
    }

    #[test]
    fn a_session_is_issued_on_initialize_and_required_after() {
        let sessions = Mutex::new(HashMap::new());
        let hub = NotificationHub::new();
        let expired = expired_clients_queue();
        let initialize = request_with(&[], r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#);
        let id = session_for(&initialize, &sessions, &hub, &expired).expect("initialize gets a session");
        assert_eq!(id.len(), 32);

        let again = request_with(
            &[("mcp-session-id", id.as_str())],
            r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
        );
        assert_eq!(session_for(&again, &sessions, &hub, &expired).unwrap(), id);

        let bare = request_with(&[], r#"{"jsonrpc":"2.0","id":3,"method":"ping"}"#);
        assert_eq!(session_for(&bare, &sessions, &hub, &expired).unwrap_err().0, 400);

        let unknown = request_with(
            &[("mcp-session-id", "never-issued")],
            r#"{"jsonrpc":"2.0","id":4,"method":"ping"}"#,
        );
        assert_eq!(session_for(&unknown, &sessions, &hub, &expired).unwrap_err().0, 404);

        // An id idle past the TTL is pruned and no longer accepted. (On a
        // monotonic clock younger than the TTL the backdate below cannot
        // be constructed; the predicate assertions after it still cover
        // the expiry rule itself.)
        match Instant::now().checked_sub(SESSION_TTL + Duration::from_secs(1)) {
            Some(past) => {
                sessions.lock().unwrap().insert(id.clone(), past);
                assert_eq!(session_for(&again, &sessions, &hub, &expired).unwrap_err().0, 404);
                // The expired id was queued for the loop's state eviction.
                assert_eq!(
                    expired.lock().unwrap().iter().cloned().collect::<Vec<_>>(),
                    vec![id.clone()]
                );
            }
            None => {}
        }
        let seen = Instant::now();
        assert!(!session_expired(seen, seen));
        assert!(session_expired(
            seen,
            seen + SESSION_TTL + Duration::from_secs(1)
        ));
    }
}
