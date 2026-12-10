//! Process configuration, snapshotted once when the server loop starts.
//!
//! The loop owns one [`McpConfig`] and hands it by reference through
//! dispatch, so per-request work (the managed-mode guard on every step,
//! session launching) never re-reads the environment or re-canonicalizes
//! the managed work folder. The headless flags are the one input that
//! arrives before the loop exists: the application shell calls
//! [`set_headless`] / [`set_headless_read_only`] from its command-line
//! parsing, and the snapshot picks them up.

use crate::mcp_managed::Mode;
use std::sync::Mutex;

/// `(headless, headless_read_only)` as set by the application shell before
/// the loop starts. Written once, before any dispatch; read once, when
/// the snapshot is taken.
static LAUNCH_FLAGS: Mutex<(bool, bool)> = Mutex::new((false, false));

/// `--mcp --headless`: when no editor runs, start a session without a window.
pub fn set_headless() {
    LAUNCH_FLAGS.lock().unwrap().0 = true;
}

/// `--mcp --headless --read-only`: the session without a window that this
/// server starts is read-only.
pub fn set_headless_read_only() {
    LAUNCH_FLAGS.lock().unwrap().1 = true;
}

/// The server's configuration for its whole lifetime.
pub(crate) struct McpConfig {
    /// Managed-mode confinement (`OPENAEC_BEHEERD`/`OPENAEC_MAP`), resolved
    /// once — including work-folder canonicalization — at startup.
    pub(crate) managed: Mode,
    /// Start sessions without a window when none is running
    /// (`--headless`, or `OCS_MCP_HEADLESS=1`).
    pub(crate) headless: bool,
    /// Headless sessions this server starts are read-only.
    pub(crate) headless_read_only: bool,
}

impl McpConfig {
    /// Snapshot the process configuration: launch flags from the shell,
    /// managed mode and the headless env var from the environment.
    pub(crate) fn snapshot() -> McpConfig {
        let (headless_flag, headless_read_only) = *LAUNCH_FLAGS.lock().unwrap();
        McpConfig {
            managed: Mode::from_env(),
            headless: headless_flag || std::env::var("OCS_MCP_HEADLESS").is_ok_and(|v| v == "1"),
            headless_read_only,
        }
    }
}
