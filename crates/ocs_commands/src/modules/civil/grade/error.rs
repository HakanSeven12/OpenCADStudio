//! Why a grade operation was refused.

/// Why a grade operation was refused. Every message is in plain words, so
/// it can be shown to the user as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The settings do not make sense: a range that does not rise, a
    /// spacing of zero, a distance that is not a number.
    Settings(String),
    /// The data is not there: the alignment has no point at a chainage, a
    /// string does not reach a chainage, the ground is not there.
    Data(String),
}

impl Error {
    /// The message, in plain words.
    pub fn message(&self) -> &str {
        match self {
            Error::Settings(m) | Error::Data(m) => m,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for Error {}
