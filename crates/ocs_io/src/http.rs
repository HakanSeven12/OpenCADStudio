//! The HTTP/1.1 front-door plumbing the REST and MCP transports share: a
//! bounded, deadline-guarded request-head reader and one response writer.
//!
//! Policy stays with each transport. This module reads the request line and
//! header block within fixed size and time caps, validates `Content-Length`
//! (one value, or repeated identical ones), and hands back the buffered reader
//! so the caller can authenticate, inspect headers and then read the body. It
//! knows nothing of tokens, routes, origins or MCP.

use std::io::{BufReader, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use crate::io::line_read::{is_line_too_long, read_line_capped, DeadlineStream};

/// Largest request body either transport accepts.
pub const MAX_BODY: usize = 16 * 1024 * 1024;
/// Longest request or header line.
pub const MAX_LINE: usize = 8 * 1024;
/// Cap on the whole header block.
pub const MAX_HEADER_BYTES: usize = 64 * 1024;
/// Budget to receive the request line and headers.
pub const HEADER_TIMEOUT: Duration = Duration::from_secs(5);
/// Budget to receive the body, and to take each part of an answer.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(15);

/// One request line and header block, before any policy: the transports
/// decide on auth, content type, transfer coding and the body cap.
pub struct Head {
    pub method: String,
    /// The request target as sent, query included.
    pub target: String,
    /// Header lines in arrival order: name lowercased, value trimmed.
    pub headers: Vec<(String, String)>,
    /// The `Content-Length`, when the request declares one.
    pub content_length: Option<usize>,
}

impl Head {
    /// Every value of header `name` (give it lowercase), in arrival order.
    pub fn values(&self, name: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
            .collect()
    }
}

/// Why a request head was refused.
#[derive(Debug)]
pub enum HeadError {
    MalformedRequestLine,
    MalformedHeader,
    InvalidContentLength,
    ConflictingContentLength,
    /// The request line or the header block passed a size cap (RFC 9110 431).
    TooLarge,
    Io(std::io::Error),
}

impl From<std::io::Error> for HeadError {
    fn from(error: std::io::Error) -> Self {
        HeadError::Io(error)
    }
}

/// Read one request line and header block, bounded and deadline-guarded.
/// `Ok(None)`: the peer hung up or stalled before sending a full head. The
/// buffered reader comes along so the caller reads the body through it (it
/// may already hold part of the body).
pub fn read_head(
    stream: &mut TcpStream,
) -> Result<Option<(Head, BufReader<DeadlineStream>)>, HeadError> {
    let mut reader = BufReader::new(DeadlineStream::new(
        stream.try_clone()?,
        Instant::now() + HEADER_TIMEOUT,
    ));
    let mut line = String::new();
    match read_line_capped(&mut reader, &mut line, MAX_LINE) {
        Ok(0) => return Ok(None),
        Ok(_) => {}
        Err(error) if is_line_too_long(&error) => return Err(HeadError::TooLarge),
        Err(error) => return Err(HeadError::Io(error)),
    }
    let mut parts = line.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
        return Err(HeadError::MalformedRequestLine);
    };
    let method = method.to_ascii_uppercase();
    let target = target.to_string();

    let mut headers = Vec::new();
    let mut header_bytes = 0usize;
    let mut content_length: Option<usize> = None;
    loop {
        let mut header = String::new();
        match read_line_capped(&mut reader, &mut header, MAX_LINE) {
            Ok(0) => return Ok(None),
            Ok(_) => {}
            Err(error) if is_line_too_long(&error) => return Err(HeadError::TooLarge),
            Err(error) => return Err(HeadError::Io(error)),
        }
        header_bytes += header.len();
        if header_bytes > MAX_HEADER_BYTES {
            return Err(HeadError::TooLarge);
        }
        let header = header.trim();
        if header.is_empty() {
            break;
        }
        let Some((name, value)) = header.split_once(':') else {
            return Err(HeadError::MalformedHeader);
        };
        let (name, value) = (name.trim().to_ascii_lowercase(), value.trim().to_string());
        if name == "content-length" {
            let parsed = value
                .parse::<usize>()
                .map_err(|_| HeadError::InvalidContentLength)?;
            if content_length.is_some_and(|previous| previous != parsed) {
                return Err(HeadError::ConflictingContentLength);
            }
            content_length = Some(parsed);
        }
        headers.push((name, value));
    }
    Ok(Some((
        Head {
            method,
            target,
            headers,
            content_length,
        },
        reader,
    )))
}

/// Read the declared body through the head's reader, with the idle deadline.
pub fn read_body(reader: &mut BufReader<DeadlineStream>, len: usize) -> std::io::Result<Vec<u8>> {
    reader.get_mut().set_deadline(Instant::now() + IDLE_TIMEOUT);
    let mut body = vec![0u8; len];
    if len > 0 {
        reader.read_exact(&mut body)?;
    }
    Ok(body)
}

/// Reason phrase for `status`: the statuses the two transports answer.
pub fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        _ => "OK",
    }
}

/// Write one JSON answer with `extra` header lines, then close.
pub fn write_response(
    stream: &mut TcpStream,
    status: u16,
    extra: &[(&str, &str)],
    body: &[u8],
) -> std::io::Result<()> {
    let mut header = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: application/json\r\n",
        reason(status)
    );
    for (name, value) in extra {
        header.push_str(&format!("{name}: {value}\r\n"));
    }
    header.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    ));
    stream.write_all(header.as_bytes())?;
    if !body.is_empty() {
        stream.write_all(body)?;
    }
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read as _;
    use std::net::TcpListener;
    use std::thread;

    type Read = Result<Option<(Head, BufReader<DeadlineStream>)>, HeadError>;

    /// Send `raw` over a loopback pair and read the head on the server side.
    fn head_of(raw: &'static [u8]) -> Read {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let writer = thread::spawn(move || {
            let mut client = TcpStream::connect(address).unwrap();
            client.write_all(raw).unwrap();
        });
        let (mut server, _) = listener.accept().unwrap();
        let read = read_head(&mut server);
        writer.join().unwrap();
        read
    }

    #[test]
    fn a_request_head_reads_its_line_and_headers() {
        let head = head_of(
            b"POST /mcp?x=1 HTTP/1.1\r\nHost: localhost\r\nContent-Length: 12\r\n\r\nhello",
        );
        let (head, mut reader) = head.expect("read").expect("a head");
        assert_eq!(head.method, "POST");
        assert_eq!(head.target, "/mcp?x=1");
        assert_eq!(head.values("host"), vec!["localhost"]);
        assert_eq!(head.content_length, Some(12));
        let mut body = String::new();
        let _ = reader.read_to_string(&mut body);
        assert_eq!(body, "hello");
    }

    #[test]
    fn repeated_identical_lengths_agree_and_a_conflict_is_refused() {
        let head = head_of(
            b"POST /x HTTP/1.1\r\nContent-Length: 3\r\nContent-Length: 3\r\n\r\nabc",
        );
        let (head, _) = head.expect("read").expect("a head");
        assert_eq!(head.content_length, Some(3));

        let head = head_of(b"POST /x HTTP/1.1\r\nContent-Length: 3\r\nContent-Length: 4\r\n\r\nabc");
        assert!(matches!(head, Err(HeadError::ConflictingContentLength)));
    }

    #[test]
    fn an_overlong_header_line_is_too_large() {
        let raw = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(MAX_LINE));
        let bytes: &'static [u8] = Box::leak(raw.into_bytes().into_boxed_slice());
        assert!(matches!(head_of(bytes), Err(HeadError::TooLarge)));
    }

    #[test]
    fn a_malformed_line_names_the_fault() {
        assert!(matches!(
            head_of(b"GET / HTTP/1.1\r\nnot a header\r\n\r\n"),
            Err(HeadError::MalformedHeader)
        ));
        assert!(matches!(
            head_of(b"GET\r\n\r\n"),
            Err(HeadError::MalformedRequestLine)
        ));
        assert!(matches!(
            head_of(b"POST / HTTP/1.1\r\nContent-Length: two\r\n\r\n"),
            Err(HeadError::InvalidContentLength)
        ));
    }
}
