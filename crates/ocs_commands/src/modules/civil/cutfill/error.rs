//! Why a cut/fill operation was refused.

/// Why a cut/fill operation was refused. Every message is in plain words, so
/// it can be shown to the user as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The settings do not make sense: limits that do not rise, a spacing of
    /// zero, a boundary that crosses itself.
    Settings(String),
    /// The surface engine refused the surfaces: they do not overlap, a
    /// boundary crosses itself, there is nothing left of them.
    Surface(String),
}

impl Error {
    /// The message, in plain words.
    pub fn message(&self) -> &str {
        match self {
            Error::Settings(m) | Error::Surface(m) => m,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for Error {}

impl From<ocs_tin::Error> for Error {
    fn from(e: ocs_tin::Error) -> Error {
        Error::Surface(e.0)
    }
}
