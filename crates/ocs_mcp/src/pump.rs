//! The transport-neutral inbox. Transports (the stdin reader thread, HTTP
//! connections) post [`Inbound`] messages here; the server loop is the
//! only consumer and the only stdout writer. While a request waits on the
//! editor, [`CancelPump::wait_line`] keeps harvesting the inbox in short
//! quanta so a `notifications/cancelled` (or a stateless request from
//! another client) is answered promptly instead of queueing behind the
//! wait.
//!
//! Server-initiated notifications ride the outbound twin of this channel
//! ([`NotificationHub`]): queued with [`CancelPump::notify`], drained by
//! the loop between messages. stdio notifications are written to stdout;
//! HTTP notifications are routed to the session's SSE stream (see
//! `crate::mcp_http`) and retained in a bounded per-session history so a
//! reconnecting client can replay what it missed (`Last-Event-ID`).

use crate::error::INTERACTIVE_MAX_WAIT;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{self, Write};
use std::sync::{Arc, Mutex, mpsc::{Receiver, Sender}};
use std::time::{Duration, Instant};
/// One JSON-RPC message for the main loop, and where its answer goes.
/// `reply: None` is a stdin line, answered on stdout. `Some` is a message
/// posted over HTTP (`crate::mcp_http`): the answer goes back on that
/// channel, `None` meaning "no answer" (a notification, or a cancelled
/// request).
pub(crate) struct Inbound {
    pub(crate) line: String,
    pub(crate) reply: Option<Sender<Option<Value>>>,
    /// The MCP client this message belongs to: an HTTP session id, or
    /// "stdio" for the standard streams. Tasks and resources are scoped to it.
    pub(crate) client: String,
}


/// How many notifications per HTTP session the hub retains for replay.
const MAX_SSE_HISTORY: usize = 256;

#[derive(Default)]
struct HubSession {
    /// The live SSE stream for this session: (stream id, sender). A new
    /// registration replaces it, dropping the old sender so the replaced
    /// stream's reader sees a disconnect and ends.
    stream: Option<(u64, Sender<(u64, Value)>)>,
    next_event_id: u64,
    next_stream_id: u64,
    history: VecDeque<(u64, Value)>,
}

/// Routes server-initiated notifications to HTTP sessions' SSE streams
/// and retains a bounded per-session history for `Last-Event-ID` replay
/// on reconnect. Shared between the loop thread (which routes drained
/// outbox entries here) and the HTTP connection threads (which register
/// streams and detach on exit).
#[derive(Clone, Default)]
pub(crate) struct NotificationHub {
    sessions: Arc<Mutex<HashMap<String, HubSession>>>,
}

impl NotificationHub {
    pub(crate) fn new() -> NotificationHub {
        NotificationHub::default()
    }

    /// Attach a new SSE stream for `session`, replacing any previous one.
    /// Returns the stream id (for [`NotificationHub::detach`]) and the
    /// receiving end the stream thread forwards from.
    pub(crate) fn register(&self, session: &str) -> (u64, Receiver<(u64, Value)>) {
        let (sender, receiver) = std::sync::mpsc::channel();
        let mut sessions = self.sessions.lock().unwrap();
        let entry = sessions.entry(session.to_string()).or_default();
        entry.next_stream_id += 1;
        let stream_id = entry.next_stream_id;
        entry.stream = Some((stream_id, sender));
        (stream_id, receiver)
    }

    /// End the stream registered as `stream_id` for `session`, if it is
    /// still the current one (a replaced stream must not detach its
    /// replacement). History survives for replay.
    pub(crate) fn detach(&self, session: &str, stream_id: u64) {
        let mut sessions = self.sessions.lock().unwrap();
        if let Some(entry) = sessions.get_mut(session) {
            if entry
                .stream
                .as_ref()
                .is_some_and(|(current, _)| *current == stream_id)
            {
                entry.stream = None;
            }
        }
    }

    /// Assign the next event id, retain the notification for replay, and
    /// forward it to the session's live stream if it has one.
    pub(crate) fn route(&self, session: &str, notification: Value) {
        let mut sessions = self.sessions.lock().unwrap();
        let entry = sessions.entry(session.to_string()).or_default();
        entry.next_event_id += 1;
        let id = entry.next_event_id;
        entry.history.push_back((id, notification.clone()));
        while entry.history.len() > MAX_SSE_HISTORY {
            entry.history.pop_front();
        }
        if let Some((_, sender)) = &entry.stream {
            let _ = sender.send((id, notification));
        }
    }

    /// Retained events with ids after `after`, oldest first.
    pub(crate) fn replay(&self, session: &str, after: u64) -> Vec<(u64, Value)> {
        let sessions = self.sessions.lock().unwrap();
        sessions
            .get(session)
            .map(|entry| {
                entry
                    .history
                    .iter()
                    .filter(|(id, _)| *id > after)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Session ids with hub entries (live streams and retained history).
    pub(crate) fn session_ids(&self) -> Vec<String> {
        self.sessions.lock().unwrap().keys().cloned().collect()
    }

    /// Drop a session entirely (no stream, no history): expiry.
    #[cfg(test)]
    pub(crate) fn forget(&self, session: &str) {
        self.sessions.lock().unwrap().remove(session);
    }

    /// Drop every session not in `keep` (HTTP session expiry cascade).
    pub(crate) fn retain(&self, keep: &HashSet<String>) {
        self.sessions.lock().unwrap().retain(|id, _| keep.contains(id));
    }
}

/// Inbox for incoming messages, fed by the stdin reader thread or the HTTP
/// connections. Senders never write output: the main loop (and, during
/// waits, the wait loop) is the only consumer, so stdout stays
/// single-writer. Non-cancel messages met during a wait are stowed in
/// `backlog` and handled in order once the wait ends.
///
/// The pump also carries the outbound queue: server-initiated
/// notifications queued with [`CancelPump::notify`], drained by the loop
/// (and by waits) between responses. stdio notifications are written to
/// stdout; HTTP ones are routed through [`NotificationHub`] to the
/// session's SSE stream.
/// HTTP session ids the transport has expired and the loop has not yet
/// evicted state for. Connection threads push; the loop drains.
pub(crate) type ExpiredClients = Arc<Mutex<VecDeque<String>>>;

pub(crate) fn expired_clients_queue() -> ExpiredClients {
    Arc::new(Mutex::new(VecDeque::new()))
}

pub(crate) struct CancelPump {
    pub(crate) rx: Receiver<Result<Inbound, String>>,
    pub(crate) backlog: VecDeque<Inbound>,
    pub(crate) outbox: VecDeque<(String, Value)>,
    pub(crate) hub: NotificationHub,
    pub(crate) expired_clients: ExpiredClients,
}

pub(crate) enum PumpEvent {
    Cancelled,
    Quiet,
}

impl CancelPump {
    /// Queue a server-initiated notification for `client` (an HTTP
    /// session id, or `"stdio"`).
    pub(crate) fn notify(&mut self, client: &str, notification: Value) {
        self.outbox.push_back((client.to_string(), notification));
    }

    /// Queue `notifications/resources/list_changed` for `client`: call
    /// after a cache mutation (capture inserted, tile cached, diff
    /// stored) so the client re-lists resources instead of polling.
    pub(crate) fn notify_resources_changed(&mut self, client: &str) {
        self.notify(
            client,
            json!({
                "jsonrpc": "2.0",
                "method": "notifications/resources/list_changed",
                "params": {}
            }),
        );
    }

    /// Take the queued notifications: stdio ones are returned in order
    /// for the caller to write; HTTP ones are routed to their session's
    /// SSE stream (and retained there for replay) as a side effect.
    pub(crate) fn drain_outbox(&mut self) -> Vec<Value> {
        let mut stdio = Vec::new();
        for (client, notification) in std::mem::take(&mut self.outbox) {
            if client == "stdio" {
                stdio.push(notification);
            } else {
                self.hub.route(&client, notification);
            }
        }
        stdio
    }

    /// Take the expired-client ids queued by the HTTP transport since
    /// the last drain (in expiry order).
    pub(crate) fn take_expired_clients(&mut self) -> Vec<String> {
        self.expired_clients.lock().unwrap().drain(..).collect()
    }

    pub(crate) fn next(&mut self) -> Option<Inbound> {
        if let Some(inbound) = self.backlog.pop_front() {
            return Some(inbound);
        }
        match self.rx.recv() {
            Ok(Ok(inbound)) => Some(inbound),
            Ok(Err(error)) => {
                eprintln!("MCP input error: {error}");
                self.notify(
                    "stdio",
                    crate::protocol::log_notification(
                        "error",
                        &format!("MCP input error: {error}"),
                    ),
                );
                None
            }
            Err(_) => None,
        }
    }

    /// Drain newly arrived lines for up to `quantum`: consume a cancel naming
    /// `mkey`, stow everything else in order. Never blocks past the quantum.
    /// Blocks on the channel (no sleep-polling), so a long interactive wait
    /// costs no CPU between messages.
    pub(crate) fn wait_line(&mut self, quantum: Duration, mkey: Option<&str>) -> PumpEvent {
        let deadline = Instant::now() + quantum;
        loop {
            // Queued notifications go out before blocking again: the
            // wait loop already writes stateless answers on this thread.
            for notification in self.drain_outbox() {
                let _ = write_stdout_line(&notification);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            match self.rx.recv_timeout(remaining) {
                Ok(Ok(inbound)) => {
                    if mkey.is_some_and(|key| is_cancel_for(&inbound.line, key)) {
                        // A notification gets no answer; over HTTP that
                        // is a 202 for the POST that carried it.
                        if let Some(reply) = inbound.reply {
                            let _ = reply.send(None);
                        }
                        return PumpEvent::Cancelled;
                    }
                    // Stateless requests are answered now: the main loop is
                    // waiting on the GUI and would otherwise hold them.
                    let answer = serde_json::from_str::<Value>(&inbound.line)
                        .ok()
                        .and_then(|message| crate::protocol::answer_without_state(&message));
                    match answer {
                        Some(answer) => match inbound.reply {
                            Some(reply) => {
                                let _ = reply.send(answer);
                            }
                            None => {
                                if let Some(answer) = answer {
                                    let _ = write_stdout_line(&answer);
                                }
                            }
                        },
                        None => self.backlog.push_back(inbound),
                    }
                }
                Ok(Err(error)) => {
                    self.notify(
                        "stdio",
                        crate::protocol::log_notification(
                            "error",
                            &format!("MCP input error: {error}"),
                        ),
                    );
                    return PumpEvent::Quiet;
                }
                // Reader gone, or the quantum elapsed: end the wait
                // quietly; the main loop observes the closed channel
                // right after (or simply polls the editor again).
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
                | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    return PumpEvent::Quiet;
                }
            }
        }
    }
}

/// Write one response line to stdout. The main loop and a wait take turns on
/// the same thread, so the lock is taken per write, not held across the loop.
pub(crate) fn write_stdout_line(response: &Value) -> std::io::Result<()> {
    let mut line = response.to_string();
    line.push('\n');
    let mut out = io::stdout().lock();
    out.write_all(line.as_bytes())?;
    out.flush()
}


/// MCP request-id key for cancel matching. String and number ids stay
/// distinct (`7` vs `"7"`): both sides stringify the same JSON value.
pub(crate) fn mcp_key(id: &Value) -> String {
    id.to_string()
}

pub(crate) fn is_cancel_for(line: &str, mkey: &str) -> bool {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return false;
    };
    if message.get("method").and_then(Value::as_str) != Some("notifications/cancelled") {
        return false;
    }
    message
        .get("params")
        .and_then(|params| params.get("requestId"))
        .is_some_and(|id| mcp_key(id) == mkey)
}


pub(crate) fn wait_deadline(op: &str, wait_seconds: f64) -> Duration {
    let capped = if matches!(op, "user_select" | "getpoint") {
        wait_seconds.clamp(0.0, INTERACTIVE_MAX_WAIT.as_secs_f64())
    } else {
        wait_seconds.clamp(0.0, 60.0)
    };
    Duration::from_secs_f64(capped)
}

/// Only a wait that actually reaches the interactive ceiling dismisses the
/// prompt. Shorter waits return `running` so the agent can re-poll; without
/// this distinction the first short poll would kill every interactive op.
pub(crate) fn interactive_timeout(wait_seconds: f64) -> bool {
    wait_seconds >= INTERACTIVE_MAX_WAIT.as_secs_f64()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::answer_without_state;
    use serde_json::json;
    use crate::testsupport::*;
    #[test]
    fn outbox_routes_http_notifications_to_the_hub() {
        let hub = NotificationHub::new();
        let (_stream_id, events) = hub.register("http-1");
        let (_tx, rx) = std::sync::mpsc::channel();
        let mut pump = CancelPump {
            rx,
            backlog: VecDeque::new(),
            outbox: VecDeque::new(),
            hub: hub.clone(),
            expired_clients: crate::pump::expired_clients_queue(),
        };
        pump.notify("http-1", json!({"n": 1}));
        pump.notify("stdio", json!({"n": 2}));
        assert_eq!(pump.drain_outbox(), vec![json!({"n": 2})]);
        let (id, value) = events.recv().unwrap();
        assert_eq!(id, 1);
        assert_eq!(value, json!({"n": 1}));
        assert_eq!(hub.replay("http-1", 0), vec![(1, json!({"n": 1}))]);
        assert!(hub.replay("http-1", 1).is_empty());
    }

    #[test]
    fn outbox_drains_stdio_notifications_and_drops_http_ones() {
        let mut pump = detached_pump();
        pump.notify("stdio", json!({"n": 1}));
        pump.notify("http-session", json!({"n": 2}));
        pump.notify("stdio", json!({"n": 3}));
        assert_eq!(pump.drain_outbox(), vec![json!({"n": 1}), json!({"n": 3})]);
        assert!(pump.drain_outbox().is_empty());
    }

    #[test]
    fn cancel_matching_and_wait_deadlines() {
        // Only a cancel naming our in-flight MCP id counts; anything else
        // (other ids, pings, results) is ignored by the wait, not eaten.
        assert!(is_cancel_for(
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":7}}"#,
            "7"
        ));
        assert!(!is_cancel_for(
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":8}}"#,
            "7"
        ));
        assert!(!is_cancel_for(
            r#"{"jsonrpc":"2.0","id":7,"method":"ping"}"#,
            "7"
        ));
        assert!(!is_cancel_for("not json at all", "7"));
        // String ids compare as strings: 7 != "7".
        assert!(!is_cancel_for(
            r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":7}}"#,
            "\"7\""
        ));
        // Interactive picks may legitimately take minutes; everything else
        // keeps the 60 s clamp.
        assert_eq!(
            wait_deadline("user_select", 3600.0),
            Duration::from_secs(600)
        );
        assert_eq!(wait_deadline("getpoint", 5.0), Duration::from_secs(5));
        assert_eq!(wait_deadline("run", 3600.0), Duration::from_secs(60));
        assert_eq!(wait_deadline("run", 5.0), Duration::from_secs(5));
        // The ceiling dismisses; anything below returns running for re-poll.
        assert!(!interactive_timeout(5.0));
        assert!(!interactive_timeout(599.0));
        assert!(interactive_timeout(600.0));
        assert!(interactive_timeout(3600.0));
    }

    #[test]
    fn stateless_requests_are_answered_from_the_wait() {
        assert!(answer_without_state(&json!({"jsonrpc":"2.0","id":1,"method":"ping"})).is_some());
        assert!(answer_without_state(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).is_some());
        assert!(answer_without_state(&json!({"jsonrpc":"2.0","id":3,"method":"server/discover"})).is_some());
        assert!(answer_without_state(&json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"ocs_inspect","arguments":{}}})).is_none());
        // A notification has no id and stays for the main loop.
        assert!(answer_without_state(&json!({"jsonrpc":"2.0","method":"notifications/initialized"})).is_none());
    }

    #[test]
    fn a_wait_serves_ping_and_keeps_the_rest_in_order() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut pump = CancelPump { rx, backlog: VecDeque::new(), outbox: VecDeque::new(), hub: NotificationHub::new(), expired_clients: crate::pump::expired_clients_queue() };
        let (reply, answered) = std::sync::mpsc::channel();
        tx.send(Ok(Inbound {
            line: r#"{"jsonrpc":"2.0","id":9,"method":"ping"}"#.into(),
            reply: Some(reply),
            client: "c1".into(),
        }))
        .unwrap();
        tx.send(Ok(Inbound {
            line: r#"{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"ocs_inspect","arguments":{}}}"#.into(),
            reply: None,
            client: "c1".into(),
        }))
        .unwrap();
        assert!(matches!(pump.wait_line(Duration::from_millis(10), None), PumpEvent::Quiet));
        let answer = answered.try_recv().expect("ping answered during the wait");
        assert_eq!(answer.unwrap()["id"], 9);
        assert_eq!(pump.backlog.len(), 1, "the stateful request waits its turn");
        assert!(pump.backlog[0].line.contains("tools/call"));
    }
}
