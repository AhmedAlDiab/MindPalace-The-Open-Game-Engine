//! Opt-in sandboxed Luau scripting runtime for deterministic gameplay.
//!
//! When a game does not depend on `mp_script` it adds zero bytes to the binary
//! and zero overhead to the fixed tick.
//!
//! Primary types: [`ScriptPlugin`], [`ScriptVm`], and [`MP_API_DECLARATION`].
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use mp_platform::AssetSource;

pub mod bridge;
pub mod bridge_ui;
pub mod check;
pub mod plugin;
pub mod reload;
pub mod sandbox;
pub mod state_sync;
pub mod vm;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod wasm_shim;
mod watchdog;

pub use bridge::with_app_scope;
pub use check::{ScriptDiagnostic, check_script_source};
pub use plugin::ScriptPlugin;
pub use reload::ReloadedCallbacks;
pub use vm::ScriptVm;

/// Analysis-only Luau prelude. Never execute it or install it in a script VM.
pub const MP_API_DECLARATION: &str = include_str!("mp_api.luau");

/// Default per-VM Luau heap ceiling (`16 MiB`).
pub const DEFAULT_MEMORY_LIMIT_BYTES: usize = 16 * 1024 * 1024;
/// Default budget measured in Luau interrupt callbacks per invocation.
pub const DEFAULT_INSTRUCTION_LIMIT: u32 = 1_000_000;
/// Default seed used by standalone VMs when no host `GameApp` RNG is attached.
pub const DEFAULT_SCRIPT_SEED: u64 = 0x5EED_CAFE_1234_5678;

/// Exact Lua runtime error string raised by the instruction watchdog.
pub(crate) const INSTRUCTION_BUDGET_ERROR: &str = "instruction budget exceeded";
/// Legacy sentinel retained so existing serialized errors still map cleanly.
pub(crate) const INSTRUCTION_LIMIT_MARKER: &str = "MP_INSTRUCTION_LIMIT";

/// Resource limits and containment configuration for a [`ScriptVm`].
#[derive(Clone)]
pub struct ScriptConfig {
    /// Hard ceiling enforced by Luau's allocator (`lua.set_memory_limit`).
    pub memory_limit_bytes: usize,
    /// Maximum Luau interrupt callbacks permitted within one script invocation. The watchdog
    /// resets before each module evaluation and callback, including each fixed-tick callback.
    pub instruction_limit_per_tick: u32,
    /// Optional project/script root that confines filesystem `require(...)`.
    pub root_dir: Option<PathBuf>,
    /// Optional virtual asset source used by `require(...)` on browser/virtual hosts.
    pub script_source: Option<Arc<dyn AssetSource>>,
    /// Optional slash-separated prefix joined before relative `require(...)` keys in `script_source`.
    pub script_root_prefix: Option<String>,
    /// Seed for standalone `mp.rng()` calls outside a `GameApp` callback.
    pub seed: u64,
}

impl fmt::Debug for ScriptConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ScriptConfig")
            .field("memory_limit_bytes", &self.memory_limit_bytes)
            .field(
                "instruction_limit_per_tick",
                &self.instruction_limit_per_tick,
            )
            .field("root_dir", &self.root_dir)
            .field("script_source", &self.script_source.as_ref().map(|_| ".."))
            .field("script_root_prefix", &self.script_root_prefix)
            .field("seed", &self.seed)
            .finish()
    }
}

impl PartialEq for ScriptConfig {
    fn eq(&self, other: &Self) -> bool {
        let same_source = match (&self.script_source, &other.script_source) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        self.memory_limit_bytes == other.memory_limit_bytes
            && self.instruction_limit_per_tick == other.instruction_limit_per_tick
            && self.root_dir == other.root_dir
            && same_source
            && self.script_root_prefix == other.script_root_prefix
            && self.seed == other.seed
    }
}

impl Eq for ScriptConfig {}

impl Default for ScriptConfig {
    fn default() -> Self {
        Self {
            memory_limit_bytes: DEFAULT_MEMORY_LIMIT_BYTES,
            instruction_limit_per_tick: DEFAULT_INSTRUCTION_LIMIT,
            root_dir: None,
            script_source: None,
            script_root_prefix: None,
            seed: DEFAULT_SCRIPT_SEED,
        }
    }
}

/// Typed errors produced by compilation, sandboxing, execution, or snapshots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptError {
    /// The Luau VM exceeded `ScriptConfig::memory_limit_bytes`.
    MemoryLimit,
    /// A callback exceeded `ScriptConfig::instruction_limit_per_tick`.
    InstructionLimit,
    /// Compilation failed with a file and 1-based line number when available.
    Syntax {
        /// File.
        file: String,
        /// Line.
        line: u32,
        /// Message.
        message: String,
    },
    /// A script raised a runtime error.
    Runtime(String),
    /// A script attempted to escape the sandbox or use a forbidden API.
    SandboxViolation(String),
    /// A world bridge was called without an active `GameApp` callback scope.
    NoScope,
    /// State canonicalization failed (cycle, function, userdata, or thread).
    Serialization(String),
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MemoryLimit => f.write_str("script exceeded memory limit"),
            Self::InstructionLimit => f.write_str("script exceeded instruction limit"),
            Self::Syntax {
                file,
                line,
                message,
            } => write!(f, "{file}:{line}: syntax error: {message}"),
            Self::Runtime(msg) => write!(f, "script runtime error: {msg}"),
            Self::SandboxViolation(msg) => write!(f, "script sandbox violation: {msg}"),
            Self::NoScope => {
                f.write_str("MP_SCRIPT_NO_SCOPE: world bridge requires an active GameApp callback")
            }
            Self::Serialization(msg) => write!(f, "script serialization error: {msg}"),
        }
    }
}

impl std::error::Error for ScriptError {}

/// Classify an `mlua::Error` into our typed [`ScriptError`].
pub(crate) fn map_mlua_error(err: mlua::Error, file: &str) -> ScriptError {
    match err {
        mlua::Error::MemoryError(_) => ScriptError::MemoryLimit,
        mlua::Error::SyntaxError { message, .. } => {
            let line = parse_error_line(&message).unwrap_or(1);
            ScriptError::Syntax {
                file: file.to_owned(),
                line,
                message,
            }
        }
        other => {
            let msg = other.to_string();
            if msg.contains(INSTRUCTION_BUDGET_ERROR) || msg.contains(INSTRUCTION_LIMIT_MARKER) {
                ScriptError::InstructionLimit
            } else if msg.contains("MP_SANDBOX_VIOLATION:") {
                let clean = msg
                    .split_once("MP_SANDBOX_VIOLATION:")
                    .map(|(_, rest)| rest.trim().to_owned())
                    .unwrap_or(msg);
                ScriptError::SandboxViolation(clean)
            } else if msg.contains("MP_SCRIPT_NO_SCOPE") {
                ScriptError::NoScope
            } else {
                ScriptError::Runtime(msg)
            }
        }
    }
}

/// Extract a 1-based line number from typical Luau error strings.
pub(crate) fn parse_error_line(message: &str) -> Option<u32> {
    // Luau formats syntax/runtime errors as `[string "..."]:LINE: ...` or `file:LINE: ...`.
    for segment in message.split(':') {
        let trimmed = segment.trim();
        if !trimmed.is_empty()
            && trimmed.bytes().all(|b| b.is_ascii_digit())
            && let Ok(line) = trimmed.parse::<u32>()
            && line > 0
        {
            return Some(line);
        }
    }
    None
}
