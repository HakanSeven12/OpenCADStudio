//! Tool-call error taxonomy, shared by the bridge client and the tool
//! dispatch: tool-domain failures stay model-actionable `isError` results,
//! infrastructure failures become protocol errors, and a cancelled request
//! gets no response at all. The protocol layer (`protocol.rs`) is the only
//! place that renders these into wire shapes.

use std::time::Duration;

/// Tool-call failure split for error routing: Tool-domain failures carry
/// model-actionable guidance and stay `isError` results (SEP-1303); bridge
/// and GUI infrastructure failures (nothing the model can fix) become
/// JSON-RPC errors. `From<String>` defaults to Tool so existing sites keep
/// working unchanged; infrastructure sites opt in explicitly.
#[derive(Debug)]
pub(crate) enum CallError {
    Tool(String),
    Infra(String),
    /// Client cancelled the in-flight request: send nothing back.
    Cancelled,
}

/// Interactive picks may legitimately take a human minutes; everything else
/// keeps the 60 s clamp. This bounds a single call; agents re-poll with
/// small waits by design.
pub(crate) const INTERACTIVE_MAX_WAIT: Duration = Duration::from_secs(600);

impl From<String> for CallError {
    fn from(message: String) -> Self {
        CallError::Tool(message)
    }
}

impl From<&str> for CallError {
    fn from(message: &str) -> Self {
        CallError::Tool(message.to_string())
    }
}

// Collapses back to String where the caller maps everything to one code
// anyway (resources/read not-found codes); the routing decision is made
// by the caller, not the classification.
impl From<CallError> for String {
    fn from(error: CallError) -> Self {
        error.message().to_string()
    }
}

impl CallError {
    pub(crate) fn message(&self) -> &str {
        match self {
            CallError::Tool(message) | CallError::Infra(message) => message,
            CallError::Cancelled => "cancelled by client",
        }
    }

    pub(crate) fn infra(message: impl ToString) -> Self {
        CallError::Infra(message.to_string())
    }
}


