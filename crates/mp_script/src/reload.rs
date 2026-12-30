//! State-preserving mid-play Luau hot reload.
//!
//! New script source is checked (Stage 1 `--!strict`, purity, `require`, syntax)
//! and validated in an isolated sandbox [`ScriptVm`] before touching the live
//! Lua state or active callback slots. Any error leaves the live globals,
//! callbacks, and Lua `state` table untouched.

use mlua::{Function, Table};

use crate::check::{ScriptDiagnostic, check_script_source};
use crate::{ScriptVm, parse_error_line};

/// Callback table extracted from a freshly compiled Luau module chunk.
pub struct ReloadedCallbacks {
    /// On init.
    pub on_init: Option<Function>,
    /// On tick.
    pub on_tick: Option<Function>,
    /// On gesture.
    pub on_gesture: Option<Function>,
    /// On UI.
    pub on_ui: Option<Function>,
    /// On reload.
    pub on_reload: Option<Function>,
}

impl ScriptVm {
    /// Validate and compile `new_source` in isolation without disturbing live callbacks.
    ///
    /// Returns a structured [`ScriptDiagnostic`] on any Stage 1, syntax, sandbox,
    /// or module-evaluation failure. A successful reload returns `on_init` for
    /// failed-initialization recovery without re-running it during normal reloads.
    pub fn hot_reload(
        &self,
        name: &str,
        new_source: &str,
    ) -> Result<ReloadedCallbacks, ScriptDiagnostic> {
        if let Some(diag) = check_script_source(name, new_source).into_iter().next() {
            return Err(diag);
        }

        // Validate and evaluate inside a fresh sandbox VM first so a rejected
        // reload can never mutate live globals before failing.
        let sandbox = ScriptVm::new(self.config().clone()).map_err(|err| ScriptDiagnostic {
            file: name.to_owned(),
            line: 1,
            code: "MP_SCRIPT_RELOAD_ERROR".to_owned(),
            message: err.to_string(),
        })?;
        let sandbox_module = sandbox.load_module(name, new_source).map_err(|err| {
            let message = err.to_string();
            let line = parse_error_line(&message).unwrap_or(1);
            ScriptDiagnostic {
                file: name.to_owned(),
                line,
                code: "MP_SCRIPT_RELOAD_ERROR".to_owned(),
                message,
            }
        })?;
        extract_callbacks(&sandbox_module).map_err(|message| ScriptDiagnostic {
            file: name.to_owned(),
            line: 1,
            code: "MP_SCRIPT_RELOAD_ERROR".to_owned(),
            message,
        })?;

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
        extract_callbacks(&module).map_err(|message| ScriptDiagnostic {
            file: name.to_owned(),
            line: 1,
            code: "MP_SCRIPT_RELOAD_ERROR".to_owned(),
            message,
        })
    }
}

fn extract_callbacks(module: &Table) -> Result<ReloadedCallbacks, String> {
    Ok(ReloadedCallbacks {
        on_init: optional_fn(module, "on_init")?,
        on_tick: optional_fn(module, "on_tick")?,
        on_gesture: optional_fn(module, "on_gesture")?,
        on_ui: optional_fn(module, "on_ui")?,
        on_reload: optional_fn(module, "on_reload")?,
    })
}

fn optional_fn(module: &Table, key: &str) -> Result<Option<Function>, String> {
    let value: mlua::Value = module.get(key).map_err(|err| err.to_string())?;
    match value {
        mlua::Value::Nil => Ok(None),
        mlua::Value::Function(function) => Ok(Some(function)),
        other => Err(format!(
            "module field '{key}' must be a function or nil, got {}",
            other.type_name()
        )),
    }
}

#[cfg(test)]
mod tests {
    use crate::{ScriptConfig, ScriptVm};

    #[test]
    fn rejected_hot_reload_leaves_live_globals_untouched() {
        let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");
        vm.lua()
            .globals()
            .set("sentinel", "intact")
            .expect("set sentinel");

        let bad_source = "--!strict\nsentinel = 'corrupted'\nerror('boom')\nreturn {}\n";
        let err = vm.hot_reload("bad.luau", bad_source);
        assert!(err.is_err());

        let after: String = vm.lua().globals().get("sentinel").expect("get sentinel");
        assert_eq!(after, "intact");
    }
}
