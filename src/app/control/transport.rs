//! Private local discovery and a bounded GUI message queue.
use super::{session_id, Envelope, Reply};
use crate::io::line_read::{read_line_capped, DeadlineStream};
use iced::futures::{channel::mpsc, Stream};
use serde_json::{json, Value};
use std::{
    io::{BufReader, Write},
    net::TcpListener,
    time::{Duration, Instant},
};

pub(in crate::app) fn subscribe() -> iced::Subscription<Envelope> {
    iced::Subscription::run(worker)
}

fn worker() -> impl Stream<Item = Envelope> {
    iced::stream::channel(32, |sender| async move {
        std::thread::spawn(move || {
            if let Err(error) = listen(sender, false) {
                eprintln!("Automation unavailable: {error}");
            }
        });
        iced::futures::future::pending::<()>().await;
    })
}

/// The control bridge without a window (`--headless-session`, which
/// `--mcp --headless` starts): the same private descriptor and socket as the
/// editor's, each request run on a headless document session. Requests that
/// need a window answer `gui_required`. The process ends after
/// [`HEADLESS_IDLE`] without a request, so a session an agent left behind
/// does not run forever.
pub(in crate::app) fn serve_headless(read_only: bool) {
    use iced::futures::StreamExt;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;
    let (sender, mut receiver) = mpsc::channel(32);
    std::thread::spawn(move || {
        if let Err(error) = listen(sender, true) {
            eprintln!("Automation unavailable: {error}");
            std::process::exit(1);
        }
    });
    let started = Instant::now();
    let last = Arc::new(AtomicU64::new(0));
    let watched = last.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(30));
        let idle = started.elapsed().as_secs().saturating_sub(watched.load(Ordering::Relaxed));
        if idle >= HEADLESS_IDLE.as_secs() {
            if let Some(dir) = crate::config::config_dir() {
                let _ = std::fs::remove_file(dir.join("automation").join(format!("{}.json", session_id())));
            }
            std::process::exit(0);
        }
    });
    let mut app = crate::app::OpenCADStudio::new_headless(read_only);
    while let Some(Envelope { request, reply }) = iced::futures::executor::block_on(receiver.next()) {
        // u64::MAX while a request runs, so a long one is never idle.
        last.store(u64::MAX, Ordering::Relaxed);
        let response = app.automation_op(&request.to_string());
        if let Reply::Native(reply) = reply {
            let _ = reply.send(response);
        }
        last.store(started.elapsed().as_secs(), Ordering::Relaxed);
    }
}

/// How long a headless session waits for its next request before it ends.
const HEADLESS_IDLE: Duration = Duration::from_secs(30 * 60);

fn listen(sender: mpsc::Sender<Envelope>, headless: bool) -> std::io::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let dir = crate::config::config_dir()
        .ok_or_else(|| std::io::Error::other("No user directory"))?
        .join("automation");
    std::fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let mut secret = [0u8; 32];
    getrandom::fill(&mut secret).map_err(std::io::Error::other)?;
    let token: String = secret.iter().map(|v| format!("{v:02x}")).collect();
    let descriptor = json!({"protocol":1,"session_id":session_id(),"pid":std::process::id(),"port":listener.local_addr()?.port(),"token":token,"executable":std::env::current_exe()?.to_string_lossy(),"headless":headless});
    let path = dir.join(format!("{}.json", session_id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path)?;
    write!(file, "{descriptor}")?;
    drop(file);
    let _ = crate::mcp::sync_agent_tool_schemas();
    let workers = crate::io::connection_workers::ConnectionWorkers::new("ocs-control", 8)?;
    for stream in listener.incoming().flatten() {
        // Replies are one-shot request/response lines: Nagle would hold each
        // reply's tail segment for the peer's delayed ACK (the bridge sends
        // nothing back until the full reply arrives). Disable coalescing on
        // both ends of the exchange.
        let _ = stream.set_nodelay(true);
        let mut sender = sender.clone();
        let token = token.clone();
        workers.try_execute(move || {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
            if let Ok(mut writer) = stream.try_clone() {
                let mut reader = BufReader::new(DeadlineStream::new(
                    stream,
                    Instant::now() + Duration::from_secs(15),
                ));
                // One bounded request per connection; operation polling reconnects.
                let mut line = String::new();
                if read_line_capped(&mut reader, &mut line, 1_048_576)
                    .is_ok_and(|n| n > 0 && line.ends_with('\n'))
                {
                    if let Ok(mut request) = serde_json::from_str::<Value>(&line) {
                        if request["token"]
                            .as_str()
                            .is_some_and(|presented| {
                                crate::rest::constant_time_eq(presented.as_bytes(), token.as_bytes())
                            })
                        {
                            if let Some(object) = request.as_object_mut() {
                                object.remove("token");
                            }
                            let (reply, response) = std::sync::mpsc::channel();
                            let result = if sender
                                .try_send(Envelope {
                                    request,
                                    reply: Reply::Native(reply),
                                })
                                .is_ok()
                            {
                                response.recv_timeout(Duration::from_secs(15)).unwrap_or_else(|_| json!({"ok":false,"code":"response_timeout","error":"Query operation status with the same request_id; execution may continue."}))
                            } else {
                                json!({"ok":false,"code":"busy","error":"GUI queue full"})
                            };
                            // write_fmt streams a Value Display token by
                            // token: one unbuffered TCP syscall per JSON
                            // token (tens of thousands for a records reply,
                            // ~20 us each on loopback = the dominant ocs_read
                            // cost). Serialize once, write once; the bytes
                            // are identical (Value's Display == to_string).
                            let mut reply_line = result.to_string();
                            reply_line.push('\n');
                            let _ = writer.write_all(reply_line.as_bytes());
                        }
                    }
                }
            }
        });
    }
    let _ = std::fs::remove_file(path);
    Ok(())
}
