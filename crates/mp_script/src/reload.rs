//! State-preserving mid-play Luau hot reload.
//!
//! New script source is checked (Stage 1 `--!strict`, purity, `require`, syntax)
//! and compiled in isolation before touching the active callback slots. Any error
//! leaves the live callbacks and Lua `state` table untouched.

use mlua::{Function, Table};

use crate::check::{ScriptDiagnostic, check_script_source};
use crate::{ScriptVm, parse_error_line};

/// Callback table extracted from a freshly compiled Luau module chunk.
pub struct ReloadedCallbacks {
    pub on_tick: Option<Function>,
    pub on_gesture: Option<Function>,
    pub on_ui: Option<Function>,
}

impl ScriptVm {
    /// Validate and compile `new_source` in isolation without disturbing live callbacks.
    ///
    /// Returns a structured [`ScriptDiagnostic`] on any Stage 1, syntax, sandbox,
    /// or module-evaluation failure. `on_init` is intentionally not re-run.
    pub fn hot_reload(
        &self,
        name: &str,
        new_source: &str,
    ) -> Result<ReloadedCallbacks, ScriptDiagnostic> {
        if let Some(diag) = check_script_source(name, new_source).into_iter().next() {
            return Err(diag);
        }
        let module = self.load_module(name, new_source).map_err(|err| {
            let message = err.to_string();
            let line = parse_error_line(&message).unwrap_or(1);
            ScriptDiagnostic {
                file: name.to_owned(),
                line,
                code: "MP_SCRIPT_RELOAD_ERROR".to_owned(),
                message,
            }
        })?;
        Ok(ReloadedCallbacks {
            on_tick: optional_fn(&module, "on_tick"),
            on_gesture: optional_fn(&module, "on_gesture"),
            on_ui: optional_fn(&module, "on_ui"),
        })
    }
}

fn optional_fn(module: &Table, key: &str) -> Option<Function> {
    module.get::<Option<Function>>(key).ok().flatten()
}
