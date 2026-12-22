//! Error type of the crate.

use std::fmt;

/// Errors returned by the decoder.
///
/// Malformed input never panics: every length, offset and allocation derived
/// from the file is checked, and a problem is reported through one of these
/// variants.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// I/O error while reading the source (only from [`crate::Ecw::open`]).
    Io(std::io::Error),
    /// The data is not an ECW file (unknown signature).
    NotEcw,
    /// The file ends before a structure that should be there.
    Truncated(&'static str),
    /// A structure is internally inconsistent (corrupt or not understood).
    Corrupt(String),
    /// A feature of the format that this decoder does not implement.
    /// The decoder refuses instead of producing wrong pixels.
    Unsupported(String),
    /// An argument passed by the caller is out of range.
    InvalidArgument(String),
    /// A buffer of the requested size could not be allocated.
    OutOfMemory,
    /// The call would exceed the configured [`crate::Limits`].
    LimitExceeded(String),
}

/// Result alias used across the crate.
pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "I/O error: {e}"),
            Error::NotEcw => write!(f, "not an ECW file"),
            Error::Truncated(what) => write!(f, "truncated ECW file: {what}"),
            Error::Corrupt(m) => write!(f, "corrupt ECW file: {m}"),
            Error::Unsupported(m) => write!(f, "unsupported ECW feature: {m}"),
            Error::InvalidArgument(m) => write!(f, "invalid argument: {m}"),
            Error::OutOfMemory => write!(f, "out of memory"),
            Error::LimitExceeded(m) => write!(f, "limit exceeded: {m}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e)
    }
}

pub(crate) fn corrupt(m: impl Into<String>) -> Error {
    Error::Corrupt(m.into())
}

pub(crate) fn unsupported(m: impl Into<String>) -> Error {
    Error::Unsupported(m.into())
}

/// Allocates a zero-filled vector, reporting allocation failure as an error.
pub(crate) fn alloc_vec<T: Clone + Default>(n: usize) -> Result<Vec<T>> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).map_err(|_| Error::OutOfMemory)?;
    v.resize(n, T::default());
    Ok(v)
}

/// Copy of a format error (a property of the file, worth memoising so it
/// is not rediscovered by repeating I/O); `None` for errors that depend on
/// the moment or the caller (I/O, memory, limits, arguments).
pub(crate) fn format_error_copy(e: &Error) -> Option<Error> {
    match e {
        Error::NotEcw => Some(Error::NotEcw),
        Error::Truncated(w) => Some(Error::Truncated(w)),
        Error::Corrupt(m) => Some(Error::Corrupt(m.clone())),
        Error::Unsupported(m) => Some(Error::Unsupported(m.clone())),
        Error::Io(_) | Error::InvalidArgument(_) | Error::OutOfMemory | Error::LimitExceeded(_) => {
            None
        }
    }
}
