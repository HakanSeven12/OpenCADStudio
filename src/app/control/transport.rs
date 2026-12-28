//! Private local discovery and a bounded GUI message queue.
use super::{session_id, Envelope, Reply};
use crate::io::line_read::{read_line_capped, DeadlineStream};
use ocs_plugin_api::process::{background_work_count, wait_background_work};
use iced::futures::{channel::mpsc, Stream};
use serde_json::{json, Value};
use std::{
    io::{BufReader, Write},
    net::TcpListener,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

static ACTIVE_CONNECTIONS: AtomicUsize = AtomicUsize::new(0);

/// Number of authenticated bridge connections currently open to this session.
pub(in crate::app) fn active_connections() -> usize {
    ACTIVE_CONNECTIONS.load(Ordering::Relaxed)
}

struct ActiveConnectionGuard;

impl ActiveConnectionGuard {
    fn enter() -> Self {
        ACTIVE_CONNECTIONS.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for ActiveConnectionGuard {
    fn drop(&mut self) {
        ACTIVE_CONNECTIONS.fetch_sub(1, Ordering::Relaxed);
    }
}

/// How long a connection waits for the app's answer. A request runs
/// before it is answered, so this covers the bridge's longest wait (60 s);
/// the bridge reports a request it stopped waiting for as running (#5643).
const REPLY_WAIT: Duration = Duration::from_secs(65);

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
/// editor's, on a headless document session. Requests are answered as the
/// editor answers them (`update_control`): at once, while the task an
/// operation returns runs between requests, so `hello`, `state` and
/// `operation` polls, and with them `ocs_sessions`, are answered while a
/// long operation runs. Requests that need a window answer `gui_required`.
/// The process ends after [`HEADLESS_IDLE`] without a request or a running
/// operation, so a session an agent left behind does not run forever.
pub(in crate::app) fn serve_headless(read_only: bool) {
    use iced::futures::{stream, StreamExt};
    let (sender, requests) = mpsc::channel(32);
    std::thread::spawn(move || {
        if let Err(error) = listen(sender, true) {
            eprintln!("Automation unavailable: {error}");
            std::process::exit(1);
        }
    });
    // One pending tick at most: ticks missed while the loop was busy
    // coalesce instead of queueing.
    let (mut tick, ticks) = mpsc::channel::<()>(0);
    std::thread::spawn(move || {
        let mut seen = 0;
        loop {
            wait_background_work(seen, HEADLESS_TICK);
            seen = background_work_count();
            if tick.try_send(()).is_err_and(|error| error.is_disconnected()) {
                break;
            }
        }
    });
    let mut app = crate::app::OpenCADStudio::new_headless(read_only);
    let events = stream::select(
        requests.map(HeadlessEvent::Request),
        ticks.map(|()| HeadlessEvent::Tick),
    );
    run_headless(&mut app, events, HEADLESS_IDLE);
    if let Some(dir) = crate::config::config_dir() {
        let _ = std::fs::remove_file(dir.join("automation").join(format!("{}.json", session_id())));
    }
}

/// How long a headless session waits for its next request before it ends.
const HEADLESS_IDLE: Duration = Duration::from_secs(30 * 60);

/// How often the headless session checks for idleness. A plugin that asks
/// something is served at once: a command that asks a hundred things one after
/// the other would otherwise wait for a hundred ticks.
const HEADLESS_TICK: Duration = Duration::from_millis(100);

/// What the headless session's loop waits for.
enum HeadlessEvent {
    /// A request from the control bridge.
    Request(Envelope),
    /// The timer: plugins, which the window's timer serves in the editor,
    /// and the idle limit.
    Tick,
}

/// Answer the events in arrival order, driving the tasks the requests return
/// between them, until `idle` passes with no request and no task, or the
/// events end and the tasks finish.
fn run_headless<S>(app: &mut crate::app::OpenCADStudio, mut events: S, idle: Duration)
where
    S: Stream<Item = HeadlessEvent> + Unpin,
{
    use super::ReplySend;
    use iced::futures::{
        executor::block_on,
        future::{select, Either},
        StreamExt,
    };
    enum Step {
        Event(Option<HeadlessEvent>),
        // Boxed: an action carries a whole message.
        Action(Option<Box<iced_runtime::Action<crate::app::Message>>>),
    }
    // Tasks run as `drive_headless_task` runs them: the newest stream first.
    let mut tasks: Vec<iced_runtime::futures::BoxStream<iced_runtime::Action<crate::app::Message>>> =
        Vec::new();
    let mut pass = None;
    let mut last = Instant::now();
    let mut open = true;
    loop {
        let step = match (tasks.last_mut(), open) {
            (None, false) => return,
            (None, true) => Step::Event(block_on(events.next())),
            (Some(task), false) => Step::Action(block_on(task.next()).map(Box::new)),
            (Some(task), true) => match block_on(select(events.next(), task.next())) {
                Either::Left((event, _)) => Step::Event(event),
                Either::Right((action, _)) => Step::Action(action.map(Box::new)),
            },
        };
        match step {
            Step::Event(None) => open = false,
            Step::Event(Some(HeadlessEvent::Request(envelope))) => {
                app.pump_plugin_requests();
                let (response, task) = app.control_request(envelope.request);
                envelope.reply.send(response);
                // Idle time starts after the reply: a long request run inline
                // does not count.
                last = Instant::now();
                // Nothing waits for a frame here, as in `drive_headless_task`
                // (#3650): the pass lasts while tasks run.
                let previous = std::mem::replace(&mut app.plugins.plugin_frame_pass, true);
                app.on_plugin_frame_drawn();
                match iced_runtime::task::into_stream(task) {
                    Some(stream) => {
                        if tasks.is_empty() {
                            pass = Some(previous);
                        }
                        tasks.push(stream);
                    }
                    None if tasks.is_empty() => app.plugins.plugin_frame_pass = previous,
                    None => {}
                }
            }
            Step::Event(Some(HeadlessEvent::Tick)) => {
                if tasks.is_empty() && last.elapsed() >= idle {
                    return;
                }
                if plugins_want_drain(app) {
                    app.pump_plugin_requests();
                }
            }
            Step::Action(Some(action)) => match *action {
                iced_runtime::Action::Output(message) => {
                    let next = app.update(message);
                    if let Some(stream) = iced_runtime::task::into_stream(next) {
                        tasks.push(stream);
                    }
                }
                // There is no window to act on; dropping the action cancels
                // whatever waited for its answer.
                action => eprintln!("Headless session: skipped a {} action", action_kind(&action)),
            },
            Step::Action(None) => {
                tasks.pop();
                if tasks.is_empty() {
                    app.finish_all_pending_history();
                    if let Some(pass) = pass.take() {
                        app.plugins.plugin_frame_pass = pass;
                    }
                    last = Instant::now();
                }
            }
        }
    }
}

/// The kind of a runtime action, for the log: never its content, which can
/// be what was copied to the clipboard.
fn action_kind<T>(action: &iced_runtime::Action<T>) -> &'static str {
    match action {
        iced_runtime::Action::Output(_) => "output",
        iced_runtime::Action::Widget(_) => "widget",
        iced_runtime::Action::Clipboard(_) => "clipboard",
        iced_runtime::Action::Window(_) => "window",
        iced_runtime::Action::System(_) => "system",
        _ => "runtime",
    }
}

/// Whether the timer has plugin work for the headless session: the
/// condition of the editor's drain subscription in `view` (keep them alike).
fn plugins_want_drain(app: &crate::app::OpenCADStudio) -> bool {
    crate::plugin::external::with_manager(|manager| !manager.ids().is_empty())
        && (app.plugins.plugin_restart_pending
            || crate::plugin::external::with_manager(|manager| manager.has_legacy_runners())
            || ocs_plugin_api::process::take_background_work())
}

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
        // Replies are request/response lines: Nagle would hold each
        // reply's tail segment for the peer's delayed ACK (the bridge sends
        // nothing back until the full reply arrives). Disable coalescing on
        // both ends of the exchange.
        let _ = stream.set_nodelay(true);
        let mut sender = sender.clone();
        let token = token.clone();
        workers.try_execute(move || serve_stream(stream, &mut sender, &token));
    }
    let _ = std::fs::remove_file(path);
    Ok(())
}

/// Serve one bridge connection: a sequence of bounded request lines, one
/// reply line each. The connection stays open across requests only when
/// the peer marks them `"persistent": true` (the current bridge does, and
/// reuses one connection per session); an unmarked request is answered
/// and the connection closes, which is what older bridges expect — they
/// read replies to EOF. Either way the 15 s read deadline bounds each
/// line, so an idle connection is dropped and the peer reconnects.
fn serve_stream(stream: std::net::TcpStream, sender: &mut mpsc::Sender<Envelope>, token: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let Ok(mut writer) = stream.try_clone() else {
        return;
    };
    let mut _active_guard: Option<ActiveConnectionGuard> = None;
    loop {
        let Ok(reader_stream) = stream.try_clone() else {
            break;
        };
        let mut reader = BufReader::new(DeadlineStream::new(
            reader_stream,
            Instant::now() + Duration::from_secs(15),
        ));
        let mut line = String::new();
        if !read_line_capped(&mut reader, &mut line, 1_048_576)
            .is_ok_and(|n| n > 0 && line.ends_with('\n'))
        {
            break;
        }
        let Ok(mut request) = serde_json::from_str::<Value>(&line) else {
            break;
        };
        if !request["token"]
            .as_str()
            .is_some_and(|presented| crate::rest::constant_time_eq(presented.as_bytes(), token.as_bytes()))
        {
            break;
        }
        if _active_guard.is_none() {
            _active_guard = Some(ActiveConnectionGuard::enter());
        }
        let persistent = request["persistent"].as_bool() == Some(true);
        if let Some(object) = request.as_object_mut() {
            object.remove("token");
            object.remove("persistent");
        }
        let (reply, response) = std::sync::mpsc::channel();
        let result = if sender
            .try_send(Envelope {
                request,
                reply: Reply::Native(reply),
            })
            .is_ok()
        {
            response.recv_timeout(REPLY_WAIT).unwrap_or_else(|_| json!({"ok":false,"code":"response_timeout","error":"Query operation status with the same request_id; execution may continue."}))
        } else {
            json!({"ok":false,"code":"busy","error":"GUI queue full"})
        };
        // write_fmt streams a Value Display token by token: one unbuffered
        // TCP syscall per JSON token (tens of thousands for a records
        // reply, ~20 us each on loopback = the dominant ocs_read cost).
        // Serialize once, write once; the bytes are identical (Value's
        // Display == to_string).
        let mut reply_line = result.to_string();
        reply_line.push('\n');
        if writer.write_all(reply_line.as_bytes()).is_err() || !persistent {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{run_headless, HeadlessEvent};
    use crate::app::control::{session_id, Envelope, Reply};
    use std::time::Duration;

    fn request(
        request: serde_json::Value,
    ) -> (HeadlessEvent, std::sync::mpsc::Receiver<serde_json::Value>) {
        let (reply, answer) = std::sync::mpsc::channel();
        let envelope = Envelope {
            request,
            reply: Reply::Native(reply),
        };
        (HeadlessEvent::Request(envelope), answer)
    }

    #[test]
    fn persistent_stream_answers_marked_requests_then_closes_on_unmarked() {
        use super::serve_stream;
        use crate::app::control::ReplySend;
        use iced::futures::{StreamExt, channel::mpsc};
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let (mut sender, mut receiver) = mpsc::channel::<Envelope>(32);
        let echo = std::thread::spawn(move || {
            iced::futures::executor::block_on(async {
                while let Some(envelope) = receiver.next().await {
                    // The wire-only keys never reach the dispatcher.
                    assert!(envelope.request.get("token").is_none());
                    assert!(envelope.request.get("persistent").is_none());
                    let op = envelope.request["op"].clone();
                    envelope.reply.send(serde_json::json!({"ok": true, "op": op}));
                }
            });
        });
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            serve_stream(stream, &mut sender, "tok");
        });
        let mut client = std::net::TcpStream::connect(addr).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(client.try_clone().unwrap());
        for (line, expect_op) in [
            (r#"{"token":"tok","persistent":true,"op":"hello"}"#, "hello"),
            (r#"{"token":"tok","persistent":true,"op":"state"}"#, "state"),
            (r#"{"token":"tok","op":"state"}"#, "state"),
        ] {
            client.write_all(format!("{line}\n").as_bytes()).unwrap();
            let mut reply = String::new();
            reader.read_line(&mut reply).unwrap();
            assert!(reply.contains("\"ok\":true"), "{reply}");
            assert!(reply.contains(&format!("\"op\":\"{expect_op}\"")), "{reply}");
        }
        // The unmarked request closed the connection after its reply.
        let mut extra = String::new();
        assert_eq!(reader.read_line(&mut extra).unwrap(), 0);
        drop(reader);
        drop(client);
        server.join().unwrap();
        echo.join().unwrap();
    }

    #[test]
    fn headless_session_answers_polls_while_an_operation_runs() {
        let mut app = crate::app::OpenCADStudio::new_headless(false);
        let _ = app.automation_op(r#"{"protocol":1,"op":"new","request_id":"new-1"}"#);
        let document = app.tabs[app.active_tab].id;
        let (hello, hello_answer) =
            request(serde_json::json!({"protocol":1,"op":"hello","session_id":session_id()}));
        let (line, line_answer) = request(serde_json::json!({
            "protocol":1,"op":"run","request_id":"line-1","session_id":session_id(),
            "document_id":document,"cmd":"LINE 0,0 10,10"
        }));
        let (poll, poll_answer) = request(serde_json::json!({
            "protocol":1,"op":"operation","request_id":"line-1","session_id":session_id()
        }));
        let (again, again_answer) =
            request(serde_json::json!({"protocol":1,"op":"hello","session_id":session_id()}));
        let (second, second_answer) = request(serde_json::json!({
            "protocol":1,"op":"run","request_id":"line-2","session_id":session_id(),
            "document_id":document,"cmd":"LINE 0,0 5,5"
        }));
        // `stream::iter` is always ready and the loop reads requests before
        // it polls a task, so all of these meet the first run still running;
        // it finishes once the events end.
        let events = iced::futures::stream::iter([hello, line, poll, again, second]);

        run_headless(&mut app, events, Duration::from_secs(60));

        let hello = hello_answer.try_recv().expect("hello answered");
        assert_eq!(hello["mode"], "headless", "{hello}");
        let line = line_answer.try_recv().expect("run answered");
        assert_eq!(line["status"], "accepted", "{line}");
        let poll = poll_answer.try_recv().expect("poll answered");
        assert_eq!(poll["status"], "running", "{poll}");
        let again = again_answer.try_recv().expect("hello answered during the run");
        assert_eq!(again["ok"], true, "{again}");
        let second = second_answer.try_recv().expect("second run answered");
        assert_eq!(second["code"], "busy", "{second}");
        let done = app.automation_op(r#"{"protocol":1,"op":"operation","request_id":"line-1"}"#);
        assert_eq!(done["status"], "completed", "{done}");
        let lines = app.automation_op(r#"{"op":"query","type":"LINE","detail":"summary"}"#);
        assert_eq!(lines["entities"].as_array().map(Vec::len), Some(1), "{lines}");
    }

    #[test]
    fn headless_session_ends_when_idle() {
        use iced::futures::StreamExt;
        let mut app = crate::app::OpenCADStudio::new_headless(false);
        let (hello, hello_answer) =
            request(serde_json::json!({"protocol":1,"op":"hello","session_id":session_id()}));
        // Ticks never run out here; only the idle limit ends the loop.
        let ticks = iced::futures::stream::repeat_with(|| HeadlessEvent::Tick);
        let events = iced::futures::stream::iter([hello]).chain(ticks);
        let started = std::time::Instant::now();

        run_headless(&mut app, events, Duration::from_millis(20));

        assert!(started.elapsed() < Duration::from_secs(20));
        assert_eq!(hello_answer.try_recv().expect("hello answered")["ok"], true);
    }
}
