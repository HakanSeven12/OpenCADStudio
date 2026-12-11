//! The one JSON-RPC loop behind every transport, and the [`Server`]
//! state it owns: connected editor clients, MCP tasks, per-client
//! resources, and the inbound pump. Transports feed messages in and
//! write answers out; this loop is the only stdout writer on stdio.
//!
//! Seam notes: transports differ by policy ([`TransportPolicy`]: exit on
//! rebuild is stdio-only) and by sink, not by loop. Per-client state is
//! keyed by the transport's client id (stdio, or an HTTP session id);
//! eviction of idle clients/resources/tasks belongs here — the HTTP
//! transport expires its session ids and the loop drops their state when
//! a client id is no longer presented (resources/tasks already expire
//! lazily on access).

use crate::agent_sync::sync_agent_tool_schemas;
use crate::bridge::GuiClient;
use crate::config::McpConfig;
use crate::protocol::{handle_message_for, rpc_error};
use crate::pump::{CancelPump, ExpiredClients, Inbound, NotificationHub, write_stdout_line};
use crate::resources::ResourceStore;
use crate::tasks::TaskStore;
use crate::util::{exe_fingerprint, exe_superseded};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::io;
use std::sync::mpsc::Receiver;
use std::thread;

/// How a transport drives the loop.
#[derive(Clone, Copy)]
pub(crate) struct TransportPolicy {
    /// Exit (after serving the in-flight request) when the executable was
    /// replaced by a rebuild, so the client respawns a fresh bridge.
    /// Stdio only: an HTTP server has nobody to respawn it.
    pub(crate) exit_on_rebuild: bool,
    /// Mirror the tool schemas into a local agent client's config dir at
    /// startup when one is present.
    pub(crate) schema_sync: bool,
}

/// All mutable server state, owned by the loop thread.
pub(crate) struct Server {
    pub(crate) config: McpConfig,
    pub(crate) clients: HashMap<String, GuiClient>,
    pub(crate) tasks: TaskStore,
    pub(crate) resources: ResourceStore,
    pub(crate) pump: CancelPump,
}

impl Server {
    pub(crate) fn new(
        rx: Receiver<Result<Inbound, String>>,
        hub: NotificationHub,
        config: McpConfig,
        expired_clients: ExpiredClients,
    ) -> Server {
        Server {
            config,
            clients: HashMap::new(),
            tasks: TaskStore::default(),
            resources: ResourceStore::default(),
            pump: CancelPump {
                rx,
                backlog: VecDeque::new(),
                outbox: VecDeque::new(),
                hub,
                expired_clients,
            },
        }
    }

    /// Drop one MCP client's retained state: stored tasks, cached
    /// resources, and anything of its still queued in the pump. Called
    /// by the loop when the HTTP transport reports the client's session
    /// expired; stdio never expires, so its state is never evicted.
    pub(crate) fn evict_client(&mut self, client: &str) {
        self.tasks.remove_client(client);
        self.resources.remove_client(client);
        self.pump.outbox.retain(|(queued, _)| queued != client);
        self.pump.backlog.retain(|inbound| inbound.client != client);
    }

    /// Answer one parsed JSON-RPC message for `client`.
    pub(crate) fn dispatch(&mut self, client: &str, message: Value) -> Option<Value> {
        handle_message_for(
            client,
            message,
            &mut self.clients,
            &mut self.tasks,
            &mut self.resources,
            &self.config,
            &mut self.pump,
        )
    }
}

/// A cancel arriving while nothing waits targets an op that is pending
/// server-side between polls: find its GUI request via the inflight map and
/// dismiss it now, so the next poll answers `cancelled`. Unknown ids are
/// ignored (spec: fire-and-forget, races expected).
pub(crate) fn idle_cancel(clients: &mut HashMap<String, GuiClient>, params: &Value) {
    let Some(key) = params.get("requestId").map(|id| id.to_string()) else {
        return;
    };
    for gui in clients.values_mut() {
        if let Some(gui_id) = gui.inflight.remove(&key) {
            gui.dismiss(Some(&gui_id));
        }
    }
}

/// Agent schema sync is a local convenience, not protocol: operators
/// disable it with `OCS_SKIP_SCHEMA_SYNC` set to any value.
pub(crate) fn schema_sync_enabled() -> bool {
    std::env::var_os("OCS_SKIP_SCHEMA_SYNC").is_none()
}

/// Run the MCP stdio loop until the client closes stdin.
///
/// A reader thread feeds lines through a channel so wait loops can observe
/// `notifications/cancelled` mid-wait (see `crate::pump::CancelPump`). The
/// reader never writes: this loop is the only stdout writer.
pub fn run() {
    let (tx, rx) = std::sync::mpsc::channel::<Result<Inbound, String>>();
    let stdin = io::stdin();
    thread::spawn(move || {
        for line in
            ocs_io::io::line_read::lines_capped(stdin.lock(), ocs_io::io::line_read::MAX_LINE_BYTES)
        {
            let inbound = line
                .map(|line| Inbound {
                    line,
                    reply: None,
                    client: "stdio".to_string(),
                })
                .map_err(|error| error.to_string());
            if tx.send(inbound).is_err() {
                break;
            }
        }
    });
    serve_messages(
        rx,
        TransportPolicy {
            exit_on_rebuild: true,
            schema_sync: true,
        },
        NotificationHub::new(),
        crate::pump::expired_clients_queue(),
    );
}

/// The one JSON-RPC loop behind every transport: answer each message in
/// arrival order until every sender is gone.
pub(crate) fn serve_messages(
    rx: Receiver<Result<Inbound, String>>,
    policy: TransportPolicy,
    hub: NotificationHub,
    expired_clients: ExpiredClients,
) {
    let mut server = Server::new(rx, hub, McpConfig::snapshot(), expired_clients);
    if policy.schema_sync && schema_sync_enabled() && sync_agent_tool_schemas() {
        eprintln!("MCP agent schemas synchronized");
        if policy.exit_on_rebuild {
            server.pump.notify(
                "stdio",
                crate::protocol::log_notification("info", "Agent tool schemas synchronized."),
            );
        }
    }
    let exe_stamp = if policy.exit_on_rebuild {
        exe_fingerprint()
    } else {
        None
    };
    loop {
        let Some(inbound) = server.pump.next() else {
            // Flush queued notifications before leaving (e.g. a log line
            // queued by the failing reader) — best effort on the way out.
            for notification in server.pump.drain_outbox() {
                let _ = write_stdout_line(&notification);
            }
            break;
        };
        // Serve the in-flight request with the old schema first (it was made
        // against it), then exit so the client respawns a fresh bridge. This
        // ordering means a rebuild never fails a call that is already running.
        let superseded = policy.exit_on_rebuild && exe_superseded(&exe_stamp);
        let client = inbound.client.clone();
        for expired in server.pump.take_expired_clients() {
            server.evict_client(&expired);
        }
        if superseded {
            server.pump.notify(
                &client,
                crate::protocol::log_notification(
                    "info",
                    "MCP bridge superseded by rebuild; exiting for respawn.",
                ),
            );
        }
        let line = inbound.line;
        let response = if line.trim().is_empty() {
            None
        } else {
            match serde_json::from_str::<Value>(&line) {
                Ok(message) => {
                    if message.get("id").is_none()
                        && message.get("method").and_then(Value::as_str)
                            == Some("notifications/cancelled")
                    {
                        idle_cancel(&mut server.clients, &message["params"]);
                        None
                    } else {
                        server.dispatch(&client, message)
                    }
                }
                Err(error) => Some(rpc_error(Value::Null, -32700, error)),
            }
        };
        if let Some(reply) = inbound.reply {
            // The HTTP connection may have gone; its answer is then moot.
            let _ = reply.send(response);
        } else if let Some(response) = response {
            // One String + one write_all: write_fmt on a Value Display would
            // stream every JSON token as its own write.
            if write_stdout_line(&response).is_err() {
                break;
            }
        }
        // Server-initiated notifications queued while answering (task
        // progress, log lines) go out after the response, same writer.
        let drained = server
            .pump
            .drain_outbox()
            .iter()
            .all(|notification| write_stdout_line(notification).is_ok());
        if !drained {
            break;
        }
        if superseded {
            eprintln!("MCP bridge superseded by rebuild; exiting for respawn");
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use crate::testsupport::*;
    use serial_test::serial;
    #[test]
    fn server_evicts_an_expired_clients_state() {
        let (_tx, rx) = std::sync::mpsc::channel();
        let mut server = Server::new(
            rx,
            NotificationHub::new(),
            McpConfig::snapshot(),
            crate::pump::expired_clients_queue(),
        );
        server.tasks.insert_for("http-1", stub_task("t1"));
        server.tasks.insert_for("stdio", stub_task("t2"));
        server
            .resources
            .for_client("http-1")
            .insert("s1", "h1", "eA==".into(), 2, json!({}));
        server
            .resources
            .for_client("stdio")
            .insert("s1", "h2", "eA==".into(), 2, json!({}));
        server.pump.notify("http-1", json!({"n": 1}));
        server.pump.notify("stdio", json!({"n": 2}));

        server.evict_client("http-1");

        assert!(server.tasks.get_mut_for("http-1", "t1").is_none());
        assert!(server.tasks.get_mut_for("stdio", "t2").is_some());
        assert!(server.resources.of_client("http-1").is_none());
        assert!(server.resources.of_client("stdio").is_some());
        assert_eq!(server.pump.drain_outbox(), vec![json!({"n": 2})]);
    }

    #[test]
    #[serial]
    fn schema_sync_respects_opt_out() {
        std::env::set_var("OCS_SKIP_SCHEMA_SYNC", "1");
        assert!(!schema_sync_enabled());
        std::env::remove_var("OCS_SKIP_SCHEMA_SYNC");
        assert!(schema_sync_enabled());
    }
}
