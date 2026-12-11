//! The MCP front door: a client-neutral adapter over stdio or streamable
//! HTTP, with the managed mode that keeps an agent's files in the work folder.
//!
//! All drawing work is forwarded to the authenticated GUI control bridge, so
//! this crate depends only on the drawing model, the renderer, the file code
//! and the command layer, never on the application shell.

#![recursion_limit = "512"]

pub mod mcp;
pub mod mcp_http;
pub mod mcp_intent;
pub(crate) mod mcp_managed;
pub mod mcp_ops;

// Internal layers of the stdio/HTTP server (see `mcp`): error taxonomy,
// OS checks, stores, embedded guides, capture diffing, the tool catalog,
// the JSON-RPC protocol layer and the transport inbox.
pub(crate) mod agent_sync;
pub(crate) mod bridge;
pub(crate) mod capture;
pub(crate) mod capture_diff;
pub(crate) mod catalog;
pub(crate) mod config;
pub(crate) mod error;
pub(crate) mod guides;
pub(crate) mod platform;
pub(crate) mod protocol;
pub(crate) mod pump;
pub(crate) mod resources;
pub(crate) mod server;
pub(crate) mod tasks;
pub(crate) mod tools;
pub(crate) mod util;

#[cfg(test)]
pub(crate) mod testsupport;
