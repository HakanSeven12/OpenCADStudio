//! Shared helpers for the crate's unit tests, which live with the
//! modules they exercise.

use crate::pump::{CancelPump, NotificationHub, expired_clients_queue};
use crate::tasks::McpTask;
use crate::util::iso8601_now;
use serde_json::{Value, json};
use std::collections::VecDeque;

/// A pump with no reader: waits behave exactly as before (quiet
/// immediately), so tests that never cancel need no other changes.
pub(crate) fn detached_pump() -> CancelPump {
    let (_tx, rx) = std::sync::mpsc::channel();
    CancelPump {
        rx,
        backlog: VecDeque::new(),
        outbox: VecDeque::new(),
        hub: NotificationHub::new(),
        expired_clients: expired_clients_queue(),
    }
}

pub(crate) fn modern_params() -> Value {
    json!({"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{"extensions":{"io.modelcontextprotocol/tasks":{}}}}})
}

pub(crate) fn stub_task(id: &str) -> McpTask {
    McpTask {
        id: id.into(),
        name: "ocs_read".into(),
        arguments: json!({}),
        created_at: iso8601_now(),
        last_updated_at: iso8601_now(),
        result: None,
        error: None,
        cancelled: false,
        progress_token: None,
        polls: 0,
    }
}

/// Deterministic pseudo-random generator for the parser round-trip
/// tests: arbitrary input must never panic, and agreement must hold for
/// every string the codec can produce. The generator is deterministic,
/// so a failure reproduces exactly.
pub(crate) struct Lcg(pub(crate) u64);

impl Lcg {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    /// A string from a pool of the characters these parsers split on.
    pub(crate) fn text(&mut self, max_len: usize) -> String {
        const POOL: &[&str] = &[
            "%", "2", "F", "0", "/", ":", "[", "]", "-", ".", "p", "n", "g", " ", "\t",
            "\"", "é", "中", "\u{2028}", "\\", "+", "&", "=", "1", "9",
        ];
        let len = (self.next() as usize) % (max_len + 1);
        (0..len).map(|_| POOL[(self.next() as usize) % POOL.len()]).collect()
    }
}
