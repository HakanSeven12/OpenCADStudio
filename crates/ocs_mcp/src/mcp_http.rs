//! Streamable HTTP for the MCP adapter: `OpenCADStudio --mcp --http [HOST:]PORT`.
//!
//! For the OpenAEC SuperCloud, where the MCP client is another process in or
//! beside the container. Every `POST /mcp` carries one JSON-RPC message and
//! gets one JSON answer, without server-sent events (MCP 2025-06-18,
//! basic/transports): a notification or a client's response is answered
//! `202 Accepted` with no body. The messages go to the same loop as stdio
//! ([`crate::mcp::serve_messages`]), one at a time in arrival order, so a
//! `notifications/cancelled` posted while a request waits still cancels it.
//!
//! The MCP specification asks a server to validate Origin, to bind only to
//! localhost when it runs locally, and to authenticate its connections
//! (2025-06-18, basic/transports, "Security Warning"). The rules are those of
//! Open Infra Studio's MCP server:
//! - A bare port listens on 127.0.0.1. Off loopback a token is required
//!   (`OCS_MCP_TOKEN`, at least [`MIN_TOKEN`] characters); without one the
//!   server does not start. When the token is set it is required on every
//!   address, as `Authorization: Bearer <token>`, and compared in constant
//!   time; a missing or wrong token gets 401.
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
use ocs_io::io::connection_workers::ConnectionWorkers;
use ocs_io::io::line_read::{is_line_too_long, read_line_capped, DeadlineStream};
use serde_json::{json, Value};
use std::io::{BufReader, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Shortest token accepted off loopback, in characters.
pub const MIN_TOKEN: usize = 32;

const LOOPBACK_NAMES: [&str; 3] = ["localhost", "127.0.0.1", "::1"];

/// Largest request body; the REST transport allows the same.
const MAX_BODY: usize = 16 * 1024 * 1024;

/// Longest request or header line, and the whole header block: the caps of
/// the REST transport (`rest.rs` in the application).
const MAX_LINE: usize = 8 * 1024;
const MAX_HEADER_BYTES: usize = 64 * 1024;

/// How long a client may take to send the request line and the headers, all
/// told, so a peer that trickles a byte at a time cannot hold a connection.
const HEADER_TIMEOUT: Duration = Duration::from_secs(5);

/// Connections served at once. Messages are handled one at a time, so the
/// others wait for their answer; a cancel still needs a free connection.
const MAX_CONNECTIONS: usize = 8;

/// How long a client may take to send the body, and to take each part of
/// the answer. Waiting for the answer itself has no limit: a request may
/// wait minutes for the person at the drawing.
const IDLE_TIMEOUT: Duration = Duration::from_secs(15);

/// Serve MCP over HTTP until the process ends. Returns an exit code: 2 when
/// the address may not be used, 1 when it cannot be bound.
pub fn run(host: Option<&str>, port: u16) -> i32 {
    let token = std::env::var("OCS_MCP_TOKEN")
        .ok()
        .map(|token| token.trim().to_string())
        .filter(|token| !token.is_empty());
    let host = match host.map(str::trim) {
        None | Some("") => "127.0.0.1".to_string(),
        Some(name) if name.eq_ignore_ascii_case("localhost") => "127.0.0.1".to_string(),
        Some(name) => name.to_string(),
    };
    if let Err(message) = may_listen(&host, token.as_deref()) {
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
    let gate = Arc::new(Gate::new(
        token,
        &listen,
        &env_list("OCS_MCP_HOSTS"),
        &env_list("OCS_MCP_ORIGINS"),
    ));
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
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (gate, inbox) = (Arc::clone(&gate), inbox.clone());
            workers.try_execute(move || serve_connection(stream, &gate, &inbox));
        }
    });
    crate::mcp::serve_messages(messages, false);
    0
}

/// Whether the server may listen on `host` with this token.
fn may_listen(host: &str, token: Option<&str>) -> Result<(), String> {
    if is_loopback(host) || token.is_some_and(|token| token.chars().count() >= MIN_TOKEN) {
        return Ok(());
    }
    Err(format!(
        "will not listen on {host}: off loopback every client must authenticate. Set OCS_MCP_TOKEN to a random secret of at least {MIN_TOKEN} characters (e.g. `export OCS_MCP_TOKEN=$(openssl rand -hex 32)`), or listen on loopback only (--http PORT)."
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

/// What a request must show before its message is handled.
struct Gate {
    token: Option<String>,
    /// Host names a request may use, lowercase, without port.
    hosts: Vec<String>,
    /// Allowed browser origins, lowercase, without a trailing slash.
    origins: Vec<String>,
}

impl Gate {
    /// `listen`: the address as given and as bound; an unspecified address
    /// (`0.0.0.0`, `::`) names no host. `hosts` and `origins` come from
    /// `OCS_MCP_HOSTS` and `OCS_MCP_ORIGINS`.
    fn new(token: Option<String>, listen: &[String], hosts: &[String], origins: &[String]) -> Gate {
        let mut names: Vec<String> = LOOPBACK_NAMES.iter().map(|name| name.to_string()).collect();
        names.extend(hosts.iter().map(|name| hostname(name)));
        for name in listen {
            if !name.parse::<IpAddr>().is_ok_and(|ip| ip.is_unspecified()) {
                names.push(name.to_lowercase());
            }
        }
        names.retain(|name| !name.is_empty());
        Gate {
            token,
            hosts: names,
            origins: origins.iter().map(|value| origin(value)).collect(),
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
        if let Some(token) = &self.token {
            let given = request.headers("authorization");
            if given.len() != 1 || !bearer_matches(given[0], token) {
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
fn serve_connection(mut stream: TcpStream, gate: &Gate, inbox: &Sender<Result<Inbound, String>>) {
    let _ = stream.set_write_timeout(Some(IDLE_TIMEOUT));
    let (status, body, extra) = match read_request(&mut stream) {
        Ok(Some(request)) => answer(gate, &request, inbox),
        Ok(None) => return,
        Err((status, reason)) => (status, json!({"error": reason}), NO_HEADERS),
    };
    let _ = write_response(&mut stream, status, &body, extra);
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
    const TOO_LARGE: (u16, &str) = (431, "request line or headers too large");
    let reader = stream
        .try_clone()
        .map(|clone| DeadlineStream::new(clone, Instant::now() + HEADER_TIMEOUT));
    let Ok(reader) = reader else {
        return Ok(None);
    };
    let mut reader = BufReader::new(reader);
    let read_line = |reader: &mut BufReader<DeadlineStream>| {
        let mut line = String::new();
        match read_line_capped(reader, &mut line, MAX_LINE) {
            Ok(0) => Ok(None),
            Ok(_) => Ok(Some(line)),
            Err(error) if is_line_too_long(&error) => Err(TOO_LARGE),
            Err(_) => Ok(None),
        }
    };
    let Some(line) = read_line(&mut reader)? else {
        return Ok(None);
    };
    let mut parts = line.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
        return Err((400, "malformed request line"));
    };
    let method = method.to_ascii_uppercase();
    let path = target.split_once('?').map_or(target, |(path, _)| path);
    let path = path.to_string();
    let mut headers = Vec::new();
    let mut header_bytes = 0;
    let mut content_length = 0usize;
    loop {
        let Some(header) = read_line(&mut reader)? else {
            return Ok(None);
        };
        header_bytes += header.len();
        if header_bytes > MAX_HEADER_BYTES {
            return Err(TOO_LARGE);
        }
        let header = header.trim();
        if header.is_empty() {
            break;
        }
        let Some((name, value)) = header.split_once(':') else {
            return Err((400, "malformed header line"));
        };
        // Header names are case-insensitive (RFC 9110 5.1).
        let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
        if name == "content-length" {
            content_length = value.parse().map_err(|_| (400, "invalid Content-Length"))?;
        }
        headers.push((name, value.to_string()));
    }
    let oversized = content_length > MAX_BODY;
    let mut body = vec![0u8; if oversized { 0 } else { content_length }];
    reader.get_mut().set_deadline(Instant::now() + IDLE_TIMEOUT);
    if !body.is_empty() && reader.read_exact(&mut body).is_err() {
        return Ok(None);
    }
    Ok(Some(HttpRequest {
        method,
        path,
        headers,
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
    extra: Headers,
) -> std::io::Result<()> {
    let body = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).unwrap_or_default()
    };
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        411 => "Length Required",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        431 => "Request Header Fields Too Large",
        _ => "Service Unavailable",
    };
    let mut header = format!("HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\n");
    for (name, value) in extra {
        header.push_str(&format!("{name}: {value}\r\n"));
    }
    header.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    ));
    stream.write_all(header.as_bytes())?;
    stream.write_all(&body)?;
    stream.flush()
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
            json!({"error":"no server-sent events; POST JSON-RPC to /mcp"}),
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
        client.write_all(raw.as_bytes()).unwrap();
        serve_connection(server, gate, &inbox);
        drop(inbox);
        let mut answer = String::new();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        client.read_to_string(&mut answer).unwrap();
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
}
