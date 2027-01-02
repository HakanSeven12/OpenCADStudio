//! `vlax-create-object "WinHttp.WinHttpRequest.5.1"` against a server of this test.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use lisp_cad::{create_cad_env, MockCadBridge};
use lisp_core::eval_str;

/// Answers one request per entry of `answers`; gives what it was asked.
fn serve(answers: Vec<&'static [u8]>) -> (String, std::thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let asked = std::thread::spawn(move || {
        answers
            .into_iter()
            .map(|answer| {
                let (mut stream, _) = listener.accept().unwrap();
                let mut got = Vec::new();
                let mut part = [0; 4096];
                loop {
                    let read = stream.read(&mut part).unwrap();
                    got.extend_from_slice(&part[..read]);
                    let text = String::from_utf8_lossy(&got).into_owned();
                    let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
                    let length = head
                        .lines()
                        .find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length: ")?.parse().ok())
                        .unwrap_or(0);
                    if body.len() >= length {
                        break;
                    }
                }
                stream.write_all(answer).unwrap();
                String::from_utf8(got).unwrap()
            })
            .collect()
    });
    (address, asked)
}

#[test]
fn a_routine_sends_a_request_and_reads_the_answer() {
    if std::process::Command::new("curl").arg("--version").output().is_err() {
        return; // no curl on this system: the object says so when it sends
    }
    let (address, asked) = serve(vec![
        b"HTTP/1.1 200 OK\r\nX-Kind: A\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
        b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\nno",
    ]);
    let mock = Arc::new(Mutex::new(MockCadBridge::new()));
    let mut env = create_cad_env(mock);
    let mut run = |code: &str| {
        eval_str(&code.replace("URL", &address), &mut env)
            .map(|v| v.to_string())
            .unwrap_or_else(|e| format!("error: {e}"))
    };

    run("(vl-load-com)");
    assert_eq!(run("(type (setq http (vlax-create-object \"WinHttp.WinHttpRequest.5.1\")))"), "VLA-OBJECT");
    assert!(run("(vlax-get-property http 'Status)").contains("call Send first"));
    assert!(run("(vlax-invoke-method http 'Send)").contains("call Open first"));
    assert!(run("(vlax-invoke-method http 'Open \"GET\" \"file:///etc/passwd\" :vlax-false)").starts_with("error"));
    assert!(run("(vlax-invoke-method http 'Open \"GET\" \"URL/a\nurl = x\" :vlax-false)").starts_with("error"));

    run("(vlax-invoke-method http 'Open \"GET\" \"URL/a?b=[1]\" :vlax-false)");
    run("(vlax-invoke-method http 'SetRequestHeader \"X-Token\" \"a \\\"b\\\"\")");
    assert!(!run("(vlax-invoke-method http 'Send)").starts_with("error"));
    assert_eq!(run("(vlax-get-property http 'Status)"), "200");
    assert_eq!(run("(vlax-get http 'ResponseText)"), "\"hello\"");
    assert_eq!(run("(vlax-invoke http 'GetResponseHeader \"x-kind\")"), "\"A\"");
    assert_eq!(run("(vlax-method-applicable-p http 'Send)"), "T");

    run("(vlax-invoke http 'Open \"POST\" \"URL/p\" 0)");
    assert!(!run("(vlax-invoke http 'Send \"@line 1\\nline 2\")").starts_with("error"));
    assert_eq!(run("(list (vlax-get http 'Status) (vlax-get http 'StatusText))"), "(404 \"Not Found\")");

    run("(vlax-release-object http)");
    assert!(run("(vlax-get-property http 'Status)").starts_with("error"));

    let asked = asked.join().unwrap();
    assert!(asked[0].starts_with("GET /a?b=[1] HTTP/1.1\r\n"), "{}", asked[0]);
    assert!(asked[0].contains("X-Token: a \"b\"\r\n"), "{}", asked[0]);
    assert!(asked[1].starts_with("POST /p HTTP/1.1\r\n"), "{}", asked[1]);
    assert!(asked[1].ends_with("\r\n\r\n@line 1\nline 2"), "{}", asked[1]);
}
