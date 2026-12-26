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

/// Format a Rust panic payload and optional source location for browser logs and overlays.
#[allow(dead_code)]
pub(crate) fn format_panic_message(
    payload: Option<&str>,
    location: Option<(&str, u32, u32)>,
) -> String {
    let detail = payload
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or("unknown panic payload");
    match location {
        Some((file, line, col)) => format!("panic at {file}:{line}:{col}: {detail}"),
        None => format!("panic: {detail}"),
    }
}

#[cfg(test)]
mod tests {
    use super::format_panic_message;

    #[test]
    fn format_panic_message_includes_payload_and_location() {
        assert_eq!(
            format_panic_message(Some("boom"), Some(("src/web.rs", 42, 7))),
            "panic at src/web.rs:42:7: boom"
        );
        assert_eq!(format_panic_message(Some("boom"), None), "panic: boom");
        assert_eq!(
            format_panic_message(Some("   "), Some(("src/web.rs", 1, 2))),
            "panic at src/web.rs:1:2: unknown panic payload"
        );
        assert_eq!(
            format_panic_message(None, None),
            "panic: unknown panic payload"
        );
    }
}
