//! Structured failure taxonomy and bounded excerpts for `mp build web`.

use serde_json::{Value, json};

use crate::CliError;
use crate::build_log::{error_excerpt, sanitize_line};

/// Stable failure category emitted as `error_class` and mapped to exit codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ErrorClass {
    Usage,
    Project,
    Paths,
    Assets,
    Toolchain,
    Cargo,
    Artifact,
    Bindgen,
    Publish,
    Budget,
}

impl ErrorClass {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Usage => "usage",
            Self::Project => "project",
            Self::Paths => "paths",
            Self::Assets => "assets",
            Self::Toolchain => "toolchain",
            Self::Cargo => "cargo",
            Self::Artifact => "artifact",
            Self::Bindgen => "bindgen",
            Self::Publish => "publish",
            Self::Budget => "budget",
        }
    }

    pub(crate) fn exit_code(self) -> u8 {
        match self {
            Self::Usage | Self::Project | Self::Paths => 1,
            Self::Assets => 2,
            Self::Budget => crate::EXIT_DIVERGENCE,
            Self::Toolchain | Self::Cargo | Self::Artifact | Self::Bindgen | Self::Publish => 4,
        }
    }

    pub(crate) fn hint(self) -> &'static str {
        match self {
            Self::Usage => "check `mp build web --help` and pass only supported flags",
            Self::Project => {
                "fix mindpalace.toml/Cargo.toml (cdylib + wasm-bindgen) and ensure the main scene exists"
            }
            Self::Paths => {
                "choose an output directory inside the project that is not the root or an ancestor and contains no symlinks"
            }
            Self::Assets => {
                "remove symlinks, Lua scripts, invalid or reserved paths, and excess or oversized assets"
            }
            Self::Toolchain => {
                "install rustc, cargo, the wasm32-unknown-unknown target, wasm-bindgen-cli matching Cargo.lock, and (for scripted web builds) wasi-sdk 34+ via WASI_SDK_PATH"
            }
            Self::Cargo => "fix the Rust compile errors shown in error_excerpt",
            Self::Artifact => "build exactly one cdylib wasm library artifact for this Cargo.toml",
            Self::Bindgen => {
                "install wasm-bindgen-cli matching the wasm-bindgen version pinned in Cargo.lock"
            }
            Self::Publish => {
                "ensure the output parent is writable and remove stale or conflicting files"
            }
            Self::Budget => {
                "reduce wasm or asset size (use `[profile.web]`, trim unused features/assets) to stay under the raw/gzip web bundle ceiling"
            }
        }
    }
}

/// A web build failure with a bounded sanitized excerpt where available.
#[derive(Debug)]
pub(crate) struct Failure {
    pub(crate) class: ErrorClass,
    pub(crate) message: String,
    pub(crate) excerpt: Vec<String>,
    pub(crate) extra: Option<serde_json::Map<String, Value>>,
}

impl Failure {
    pub(crate) fn new(class: ErrorClass, message: impl Into<String>) -> Self {
        Self {
            class,
            message: message.into(),
            excerpt: Vec::new(),
            extra: None,
        }
    }

    pub(crate) fn with_excerpt(mut self, excerpt: Vec<String>) -> Self {
        self.excerpt = excerpt;
        self
    }

    pub(crate) fn with_extra(mut self, extra: serde_json::Map<String, Value>) -> Self {
        self.extra = Some(extra);
        self
    }

    pub(crate) fn json(&self, command: &str) -> Value {
        let mut value = json!({
            "ok": false,
            "exit_code": self.class.exit_code(),
            "command": command,
            "error": self.message,
            "error_class": self.class.as_str(),
            "hint": self.class.hint(),
        });
        if matches!(command, "build web" | "doctor") {
            value["mode"] = json!("web");
        }
        if !self.excerpt.is_empty() {
            value["error_excerpt"] = json!(self.excerpt);
        }
        if let (Some(extra), Some(obj)) = (&self.extra, value.as_object_mut()) {
            for (k, v) in extra {
                obj.insert(k.clone(), v.clone());
            }
        }
        value
    }

    pub(crate) fn into_cli(self, reported: bool) -> CliError {
        let code = self.class.exit_code();
        let message = self.message;
        let error = match code {
            1 => CliError::validation(message),
            2 => CliError::asset(message),
            3 => CliError::divergence(message),
            _ => CliError::toolchain(message),
        };
        error.reported_if(reported)
    }
}

/// Bounded, sanitized root-cause excerpt for captured child-process output.
pub(crate) fn excerpt_from(output: &str) -> Vec<String> {
    let mut lines = error_excerpt(output);
    if lines.is_empty() {
        for raw in output.lines() {
            let cleaned = sanitize_line(raw);
            let trimmed = cleaned.trim();
            if trimmed.is_empty() {
                continue;
            }
            let line: String = trimmed.chars().take(300).collect();
            if !lines.contains(&line) {
                lines.push(line);
            }
            if lines.len() >= 8 {
                break;
            }
        }
    }
    lines.truncate(20);
    lines
}
