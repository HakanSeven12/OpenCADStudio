//! The session without a window `--mcp --headless` starts
//! (`--headless-session`): it publishes a descriptor and answers the private
//! control bridge.

#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Every `*.json` under `dir` whose parent folder is `automation`.
fn descriptors(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "json")
                && path
                    .parent()
                    .and_then(Path::file_name)
                    .is_some_and(|name| name == "automation")
            {
                found.push(path);
            }
        }
    }
    found
}

/// Stops the session when the test ends, a failed assertion included: on its
/// own it would wait half an hour for requests.
struct Session(std::process::Child);

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn headless_session_serves_the_bridge() {
    let home = tempfile::tempdir().unwrap();
    // The configuration directory follows HOME / XDG_CONFIG_HOME, or the
    // temporary directory in a test-isolated build: all point into `home`.
    let mut session = Session(
        Command::new(env!("CARGO_BIN_EXE_OpenCADStudio"))
            .args(["--headless-session", "--read-only"])
            .env("HOME", home.path())
            .env("XDG_CONFIG_HOME", home.path().join("config"))
            .env("TMPDIR", home.path())
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let child = &mut session.0;

    let deadline = Instant::now() + Duration::from_secs(60);
    let path = loop {
        // A descriptor can be listed before its content is written.
        let ready = descriptors(home.path()).into_iter().find(|path| {
            std::fs::read_to_string(path)
                .is_ok_and(|text| serde_json::from_str::<serde_json::Value>(&text).is_ok())
        });
        if let Some(path) = ready {
            break path;
        }
        assert!(
            child.try_wait().unwrap().is_none(),
            "the session exited while starting"
        );
        assert!(Instant::now() < deadline, "no session descriptor appeared");
        std::thread::sleep(Duration::from_millis(50));
    };
    let descriptor: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(descriptor["pid"], child.id());
    assert_eq!(descriptor["headless"], true);

    let port = descriptor["port"].as_u64().unwrap() as u16;
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    let hello = serde_json::json!({
        "protocol": 1,
        "op": "hello",
        "token": descriptor["token"],
        "session_id": descriptor["session_id"],
    });
    stream.write_all(format!("{hello}\n").as_bytes()).unwrap();
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).unwrap();
    let reply: serde_json::Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["mode"], "headless", "{reply}");
    assert_eq!(reply["session_id"], descriptor["session_id"], "{reply}");
    assert_eq!(reply["read_only"], true, "{reply}");
}
