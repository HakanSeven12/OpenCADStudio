//! One error type with plain words, so the caller can show the surveyor
//! what went wrong instead of a stack trace.

use std::fmt;

/// What kind of trouble we hit. The message carries the plain words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// Not enough data (too few points or pairs).
    NotEnoughData,
    /// The data cannot carry a solution: points in a line, all on one spot.
    Degenerate,
    /// The caller asked for something impossible (a negative distance, ...).
    InvalidInput,
}

impl ErrorKind {
    fn label(self) -> &'static str {
        match self {
            ErrorKind::NotEnoughData => "not enough data",
            ErrorKind::Degenerate => "cannot solve",
            ErrorKind::InvalidInput => "wrong input",
        }
    }
}

/// A problem the surveyor can read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlignError {
    pub kind: ErrorKind,
    pub message: String,
}

impl AlignError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        AlignError { kind, message: message.into() }
    }

    pub fn not_enough(what: &str, need: usize, got: usize) -> Self {
        AlignError::new(
            ErrorKind::NotEnoughData,
            format!("{what}: needs at least {need}, got {got}"),
        )
    }

    pub fn degenerate(message: impl Into<String>) -> Self {
        AlignError::new(ErrorKind::Degenerate, message)
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        AlignError::new(ErrorKind::InvalidInput, message)
    }
}

impl fmt::Display for AlignError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind.label(), self.message)
    }
}

impl std::error::Error for AlignError {}

/// Result of anything in this crate.
pub type Result<T> = std::result::Result<T, AlignError>;
