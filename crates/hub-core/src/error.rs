//! Erreurs montrées à l'utilisateur.

use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

/// Une phrase en français qui dit quoi faire, et le détail technique à copier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub message: String,
    pub detail: String,
}

impl Error {
    pub fn new(message: impl Into<String>, detail: impl fmt::Display) -> Self {
        Error { message: message.into(), detail: detail.to_string() }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}
