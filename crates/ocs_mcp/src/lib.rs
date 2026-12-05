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
