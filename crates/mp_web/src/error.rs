//! Error type shared by the browser host modules.

use std::fmt;

/// A bounded, human-readable web host failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebError {
    message: String,
}

impl WebError {
    /// Create an error from any string-like message.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    /// The underlying diagnostic message.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for WebError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for WebError {}

impl From<String> for WebError {
    fn from(message: String) -> Self {
        Self::new(message)
    }
}

impl From<&str> for WebError {
    fn from(message: &str) -> Self {
        Self::new(message)
    }
}

impl From<std::io::Error> for WebError {
    fn from(error: std::io::Error) -> Self {
        Self::new(error.to_string())
    }
}

impl From<serde_json::Error> for WebError {
    fn from(error: serde_json::Error) -> Self {
        Self::new(error.to_string())
    }
}
