//! The transport-neutral inbox. Transports (the stdin reader thread, HTTP
//! connections) post [`Inbound`] messages here; the server loop is the
//! only consumer and the only stdout writer. While a request waits on the
//! editor, [`CancelPump::wait_line`] keeps harvesting the inbox in short
//! quanta so a `notifications/cancelled` (or a stateless request from
//! another client) is answered promptly instead of queueing behind the
//! wait.
//!
//! Seam: server-initiated notifications belong on this channel's outbound
//! twin (an emitter the loop drains between messages); adding one does not
//! change `Inbound`'s shape.

use crate::error::INTERACTIVE_MAX_WAIT;
use serde_json::Value;
use std::collections::VecDeque;
use std::io::{self, Write};
use std::sync::mpsc::{Receiver, Sender};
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


/// Inbox for incoming messages, fed by the stdin reader thread or the HTTP
/// connections. Senders never write output: the main loop (and, during
/// waits, the wait loop) is the only consumer, so stdout stays
/// single-writer. Non-cancel messages met during a wait are stowed in
/// `backlog` and handled in order once the wait ends.
///
/// The pump also carries the outbound queue: server-initiated
/// notifications queued with [`CancelPump::notify`], drained by the loop
/// (and by waits) between responses. stdio notifications are written to
/// stdout; HTTP-client notifications have no channel until the transport
/// gains a server-to-client stream (SSE), so draining drops them.
pub(crate) struct CancelPump {
    pub(crate) rx: Receiver<Result<Inbound, String>>,
    pub(crate) backlog: VecDeque<Inbound>,
    pub(crate) outbox: VecDeque<(String, Value)>,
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

    /// Take the queued stdio notifications, in order, dropping HTTP ones
    /// (no server-to-client channel there yet — see the module note).
    pub(crate) fn drain_outbox(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.outbox)
            .into_iter()
            .filter(|(client, _)| client == "stdio")
            .map(|(_, notification)| notification)
            .collect()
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


