//! HTTP request objects: `(vlax-create-object "WinHttp.WinHttpRequest.5.1")` and
//! its MSXML relatives, on every system.
//!
//! The request is made by the system's own `curl` (part of Windows 10 and later and of
//! macOS, and packaged by every Linux), so no TLS library is linked in here. Everything
//! curl has to know goes through its standard input, never through its command line,
//! where other users of the machine could read a password or a token.

use std::collections::HashMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};

use lisp_core::{LispError, Value};

use crate::activex;

pub(crate) const LABEL: &str = "IWinHttpRequest";

/// WinHTTP's own default for making the connection, in milliseconds.
const CONNECT_TIMEOUT_MS: i64 = 60_000;
/// Its default for a server that stops sending.
const RECEIVE_TIMEOUT_MS: i64 = 30_000;

#[derive(Clone, Default)]
struct Response {
    status: i64,
    status_text: String,
    /// As received, one per line.
    headers: String,
    text: String,
}

#[derive(Clone)]
struct Request {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    credentials: Option<(String, String)>,
    connect_ms: i64,
    receive_ms: i64,
    response: Option<Response>,
}

impl Default for Request {
    fn default() -> Self {
        Self {
            method: String::new(),
            url: String::new(),
            headers: Vec::new(),
            credentials: None,
            connect_ms: CONNECT_TIMEOUT_MS,
            receive_ms: RECEIVE_TIMEOUT_MS,
            response: None,
        }
    }
}

#[derive(Default)]
struct Registry {
    next_seq: u64,
    by_id: HashMap<u64, Request>,
}

fn registry() -> &'static Mutex<HashMap<u64, Registry>> {
    static REQUESTS: OnceLock<Mutex<HashMap<u64, Registry>>> = OnceLock::new();
    REQUESTS.get_or_init(Default::default)
}

fn with_scope<R>(run: impl FnOnce(&mut Registry) -> R) -> R {
    let scope = activex::current_scope();
    run(registry().lock().unwrap_or_else(|e| e.into_inner()).entry(scope).or_default())
}

pub(crate) fn drop_scope(scope: u64) {
    registry().lock().unwrap_or_else(|e| e.into_inner()).remove(&scope);
}

pub(crate) fn is_request(handle: u64) -> bool {
    crate::handle_space::is_kind(handle, crate::handle_space::HTTP_OBJ)
}

pub(crate) fn exists(handle: u64) -> bool {
    with_scope(|requests| requests.by_id.contains_key(&handle))
}

pub(crate) fn remove(handle: u64) {
    with_scope(|requests| requests.by_id.remove(&handle));
}

/// A new request for one of the ProgIDs routines use, `None` for any other.
pub(crate) fn create_from_progid(progid: &str) -> Option<u64> {
    let name = progid.trim().to_ascii_lowercase();
    let known = ["winhttp.winhttprequest", "msxml2.xmlhttp", "msxml2.serverxmlhttp", "microsoft.xmlhttp"];
    let version = |rest: &str| {
        rest.is_empty() || (rest.starts_with('.') && rest[1..].chars().all(|c| c.is_ascii_digit() || c == '.'))
    };
    known.iter().any(|id| name.strip_prefix(id).is_some_and(version)).then(|| {
        with_scope(|requests| {
            requests.next_seq += 1;
            let id = crate::handle_space::HTTP_OBJ | requests.next_seq;
            requests.by_id.insert(id, Request::default());
            id
        })
    })
}

fn gone() -> LispError {
    LispError::Cad("The HTTP request object no longer exists".into())
}

fn edit<R>(handle: u64, run: impl FnOnce(&mut Request) -> Result<R, LispError>) -> Result<R, LispError> {
    with_scope(|requests| requests.by_id.get_mut(&handle).map_or_else(|| Err(gone()), run))
}

pub(crate) fn has_property(prop_upper: &str, check_writable: bool) -> bool {
    !check_writable && matches!(prop_upper, "STATUS" | "STATUSTEXT" | "RESPONSETEXT" | "READYSTATE")
}

pub(crate) fn has_method(method_upper: &str) -> bool {
    matches!(
        method_upper,
        "OPEN"
            | "SEND"
            | "SETREQUESTHEADER"
            | "GETRESPONSEHEADER"
            | "GETALLRESPONSEHEADERS"
            | "SETCREDENTIALS"
            | "SETTIMEOUTS"
            | "WAITFORRESPONSE"
            | "ABORT"
    )
}

pub(crate) fn get_property(handle: u64, prop_upper: &str) -> Result<Value, LispError> {
    edit(handle, |request| {
        if prop_upper == "READYSTATE" {
            let state = match (&request.response, request.url.is_empty()) {
                (Some(_), _) => 4,
                (None, false) => 1,
                (None, true) => 0,
            };
            return Ok(Value::Int(state));
        }
        if !has_property(prop_upper, false) {
            return Err(LispError::Cad(format!("ActiveX property '{prop_upper}' is not supported on {LABEL}")));
        }
        let response = answered(request)?;
        Ok(match prop_upper {
            "STATUS" => Value::Int(response.status),
            "STATUSTEXT" => Value::Str(response.status_text.clone()),
            _ => Value::Str(response.text.clone()),
        })
    })
}

fn answered(request: &Request) -> Result<&Response, LispError> {
    request
        .response
        .as_ref()
        .ok_or_else(|| LispError::Cad("The HTTP request has no response yet: call Send first".into()))
}

fn text<'a>(args: &'a [Value], at: usize, what: &'static str) -> Result<&'a str, LispError> {
    match args.get(at) {
        Some(Value::Str(text)) => Ok(text),
        Some(other) => Err(LispError::TypeError { expected: what, actual: other.to_string() }),
        None => Err(LispError::WrongArgCount { expected: what, actual: args.len() }),
    }
}

/// Text that stays on its line: a header or a URL holds no line break.
fn one_line(text: &str, what: &str) -> Result<String, LispError> {
    if text.chars().any(char::is_control) {
        return Err(LispError::Cad(format!("{what} of an HTTP request holds a control character")));
    }
    Ok(text.trim().to_owned())
}

/// Letters of a method or a header name (RFC 9110 `token`).
fn token(text: &str, what: &str) -> Result<String, LispError> {
    let text = text.trim();
    if text.is_empty() || !text.chars().all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c)) {
        return Err(LispError::Cad(format!("'{text}' is no {what} of an HTTP request")));
    }
    Ok(text.to_owned())
}

pub(crate) fn invoke(handle: u64, method_upper: &str, args: &[Value]) -> Result<Value, LispError> {
    match method_upper {
        "OPEN" => {
            let method = token(text(args, 0, "string (method)")?, "method")?.to_ascii_uppercase();
            let url = one_line(text(args, 1, "string (URL)")?, "The URL")?;
            let lower = url.to_ascii_lowercase();
            if !(lower.starts_with("http://") || lower.starts_with("https://")) {
                return Err(LispError::Cad(format!("An HTTP request needs an http:// or https:// address, got '{url}'")));
            }
            // The third argument asks for a call in the background; the answer is
            // there when Send returns either way.
            let credentials = match args.get(3) {
                Some(Value::Str(user)) => {
                    Some((user.clone(), args.get(4).map_or(Ok(""), |_| text(args, 4, "string (password)"))?.to_owned()))
                }
                _ => None,
            };
            edit(handle, |request| {
                *request = Request {
                    method,
                    url,
                    credentials,
                    connect_ms: request.connect_ms,
                    receive_ms: request.receive_ms,
                    ..Default::default()
                };
                Ok(Value::Nil)
            })
        }
        "SETREQUESTHEADER" => {
            let name = token(text(args, 0, "string (header)")?, "header")?;
            let value = one_line(text(args, 1, "string (value)")?, "A header")?;
            edit(handle, |request| {
                opened(request)?;
                request.headers.push((name, value));
                Ok(Value::Nil)
            })
        }
        "SETCREDENTIALS" => {
            let user = text(args, 0, "string (user)")?.to_owned();
            let password = text(args, 1, "string (password)")?.to_owned();
            edit(handle, |request| {
                opened(request)?;
                request.credentials = Some((user, password));
                Ok(Value::Nil)
            })
        }
        "SETTIMEOUTS" => {
            let [_, connect, _, receive] = args else {
                return Err(LispError::WrongArgCount { expected: "4 (resolve connect send receive)", actual: args.len() });
            };
            let ms = |value: &Value| match value {
                Value::Int(ms) if *ms >= 0 => Ok(*ms),
                other => Err(LispError::TypeError { expected: "milliseconds", actual: other.to_string() }),
            };
            let (connect, receive) = (ms(connect)?, ms(receive)?);
            edit(handle, |request| {
                (request.connect_ms, request.receive_ms) = (connect, receive);
                Ok(Value::Nil)
            })
        }
        "SEND" => {
            let body = match args.first() {
                Some(Value::Str(body)) => Some(body.as_str()),
                _ => None,
            };
            let request = edit(handle, |request| {
                opened(request)?;
                request.response = None;
                Ok(request.clone())
            })?;
            // Not under the lock: another drawing's routine may send meanwhile.
            let response = send(&request, body)?;
            edit(handle, |request| {
                request.response = Some(response);
                Ok(Value::Nil)
            })
        }
        "WAITFORRESPONSE" => edit(handle, |request| answered(request).map(|_| Value::Int(-1))),
        "GETALLRESPONSEHEADERS" => {
            edit(handle, |request| answered(request).map(|response| Value::Str(response.headers.clone())))
        }
        "GETRESPONSEHEADER" => {
            let wanted = text(args, 0, "string (header)")?.trim();
            edit(handle, |request| {
                let response = answered(request)?;
                let values: Vec<&str> = response
                    .headers
                    .lines()
                    .filter_map(|line| line.split_once(':'))
                    .filter(|(name, _)| name.trim().eq_ignore_ascii_case(wanted))
                    .map(|(_, value)| value.trim())
                    .collect();
                if values.is_empty() {
                    return Err(LispError::Cad(format!("The response has no header '{wanted}'")));
                }
                Ok(Value::Str(values.join(", ")))
            })
        }
        "ABORT" => edit(handle, |request| {
            request.response = None;
            Ok(Value::Nil)
        }),
        _ => Err(LispError::Cad(format!("ActiveX method '{method_upper}' is not supported on {LABEL}"))),
    }
}

fn opened(request: &Request) -> Result<(), LispError> {
    if request.url.is_empty() {
        return Err(LispError::Cad("The HTTP request is not open: call Open first".into()));
    }
    Ok(())
}

/// The config file curl reads from its standard input.
fn curl_config(request: &Request, body: Option<&str>) -> String {
    let mut config = String::new();
    let mut option = |name: &str, value: &str| {
        let value = value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('\n', "\\n")
            .replace('\r', "\\r")
            .replace('\t', "\\t");
        config.push_str(&format!("{name} = \"{value}\"\n"));
    };
    option("url", &request.url);
    option("proto", "=http,https");
    option("proto-redir", "=http,https");
    option("max-redirs", "10");
    if request.connect_ms > 0 {
        option("connect-timeout", &seconds(request.connect_ms).to_string());
    }
    if request.receive_ms > 0 {
        option("speed-limit", "1");
        option("speed-time", &seconds(request.receive_ms).to_string());
    }
    if let Some((user, password)) = &request.credentials {
        option("user", &format!("{user}:{password}"));
    }
    for (name, value) in &request.headers {
        // curl sends an empty header only when it ends in a semicolon.
        option("header", &if value.is_empty() { format!("{name};") } else { format!("{name}: {value}") });
    }
    if let Some(body) = body {
        // data-raw: a body that begins with @ is no file name.
        option("data-raw", body);
        if !request.headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("content-type")) {
            option("header", "Content-Type: text/plain; charset=utf-8");
        }
    }
    // After the body, which makes curl's own choice POST. A HEAD has no body to wait for.
    if request.method == "HEAD" {
        config.push_str("head\n");
    } else {
        option("request", &request.method);
    }
    config
}

fn seconds(ms: i64) -> i64 {
    (ms.saturating_add(999) / 1000).max(1)
}

fn send(request: &Request, body: Option<&str>) -> Result<Response, LispError> {
    if body.is_some_and(|body| body.contains('\0')) {
        return Err(LispError::Cad("The body of an HTTP request holds a null character".into()));
    }
    let mut curl = Command::new("curl");
    // -q: the user's own .curlrc would change what comes back.
    curl.args(["-q", "--silent", "--show-error", "--include", "--location", "--suppress-connect-headers"])
        .args(["--globoff", "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        curl.creation_flags(CREATE_NO_WINDOW);
    }
    let failed = |why: String| LispError::Cad(format!("HTTP request to {} failed: {why}", request.url));
    let mut child = curl.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => {
            LispError::Cad("An HTTP request needs the program curl, which is not installed here".into())
        }
        _ => failed(e.to_string()),
    })?;
    if let Some(mut stdin) = child.stdin.take() {
        // curl reads all of it before it answers anything.
        stdin.write_all(curl_config(request, body).as_bytes()).map_err(|e| failed(e.to_string()))?;
    }
    let output = child.wait_with_output().map_err(|e| failed(e.to_string()))?;
    if !output.status.success() {
        return Err(failed(String::from_utf8_lossy(&output.stderr).trim().to_owned()));
    }
    parse(&output.stdout).ok_or_else(|| failed("the answer is not HTTP".into()))
}

/// Split what `curl --include --location` writes: the headers of every answer on the
/// way, then the body of the last one.
fn parse(mut bytes: &[u8]) -> Option<Response> {
    loop {
        if !bytes.starts_with(b"HTTP/") {
            return None;
        }
        let end = bytes.windows(4).position(|w| w == b"\r\n\r\n").map(|at| (at, 4));
        let bare = bytes.windows(2).position(|w| w == b"\n\n").map(|at| (at, 2));
        let (at, skip) = match (end, bare) {
            (Some(crlf), Some(lf)) => if crlf.0 < lf.0 { crlf } else { lf },
            (found, other) => found.or(other)?,
        };
        let head = String::from_utf8_lossy(&bytes[..at]).into_owned();
        bytes = &bytes[at + skip..];
        let (first, headers) = head.split_once('\n').unwrap_or((&head, ""));
        let mut words = first.trim_end().splitn(3, ' ');
        let status: i64 = words.nth(1)?.trim().parse().ok()?;
        let status_text = words.next().unwrap_or_default().trim().to_owned();
        let header = |wanted: &str| {
            headers
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(name, _)| name.trim().eq_ignore_ascii_case(wanted))
                .map(|(_, value)| value.trim().to_owned())
        };
        let on_the_way = (100..200).contains(&status) && status != 101
            || (300..400).contains(&status) && header("location").is_some();
        if on_the_way && bytes.starts_with(b"HTTP/") {
            continue;
        }
        let text = decode(bytes, header("content-type").unwrap_or_default().as_str());
        return Some(Response { status, status_text, headers: format!("{}\r\n", headers.trim_end()), text });
    }
}

/// The body as text: UTF-8 where it is that, else the character set the answer names,
/// else the Western European one.
fn decode(bytes: &[u8], content_type: &str) -> String {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    let charset = content_type.split(';').find_map(|part| {
        let (name, value) = part.split_once('=')?;
        name.trim().eq_ignore_ascii_case("charset").then(|| value.trim().trim_matches('"').to_owned())
    });
    lisp_core::builtins::io::decode_labelled(bytes, charset.as_deref().unwrap_or("windows-1252"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_answer_of_a_redirect_counts() {
        let sent = b"HTTP/1.1 301 Moved\r\nLocation: /b\r\n\r\nHTTP/2 200 \r\nX-A: 1\r\nx-a: 2\r\n\r\nHTTP/ is a protocol";
        let got = parse(sent).unwrap();
        assert_eq!((got.status, got.status_text.as_str()), (200, ""));
        assert_eq!(got.text, "HTTP/ is a protocol");
        assert_eq!(got.headers, "X-A: 1\r\nx-a: 2\r\n");
        assert!(parse(b"<html>").is_none());
        assert_eq!(decode(b"caf\xE9", "text/plain; charset=ISO-8859-1"), "caf\u{e9}");
    }

    #[test]
    fn nothing_in_a_value_ends_its_line_of_the_config() {
        let request = Request { method: "POST".into(), url: "http://a/?q=\"x\"".into(), ..Default::default() };
        let config = curl_config(&request, Some("@a\n\"b\\\"\r\nurl = \"http://c\""));
        assert!(config.contains("url = \"http://a/?q=\\\"x\\\"\"\n"), "{config}");
        assert!(config.contains("data-raw = \"@a\\n\\\"b\\\\\\\"\\r\\nurl = \\\"http://c\\\"\"\n"), "{config}");
        assert_eq!(config.lines().filter(|line| line.starts_with("url")).count(), 1);
    }
}
