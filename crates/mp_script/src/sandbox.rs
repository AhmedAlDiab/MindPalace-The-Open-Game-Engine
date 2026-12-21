//! Sandbox policy and deterministic standard-library overrides for Luau.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use mlua::{Function, Lua, Table, Value};
use mp_core::DeterministicRng;
use mp_platform::assets::resolve_within;

use crate::bridge::install_bridge;
use crate::bridge_ui::install_ui_bridge;
use crate::{ScriptConfig, ScriptError};

/// Banned global names removed from the script environment.
const STRIPPED_GLOBALS: &[&str] = &["io", "debug", "loadfile", "dofile"];
/// Banned `math.*` functions replaced with errors.
const STRIPPED_MATH: &[&str] = &["random", "randomseed"];
/// Banned `os.*` functions replaced with errors.
const STRIPPED_OS: &[&str] = &["clock", "time", "date"];

/// Apply strict sandboxing, memory limits, and deterministic `mp.*` bindings.
pub fn install_sandbox(
    lua: &Lua,
    config: &ScriptConfig,
    standalone_rng: Arc<Mutex<DeterministicRng>>,
) -> Result<Table, ScriptError> {
    lua.set_memory_limit(config.memory_limit_bytes)
        .map_err(|err| crate::map_mlua_error(err, "<sandbox>"))?;

    let globals = lua.globals();
    for name in STRIPPED_GLOBALS {
        globals
            .set(*name, Value::Nil)
            .map_err(|err| crate::map_mlua_error(err, "<sandbox>"))?;
    }

    strip_table_fns(lua, &globals, "math", STRIPPED_MATH)?;
    strip_table_fns(lua, &globals, "os", STRIPPED_OS)?;

    let mp = lua
        .create_table()
        .map_err(|err| crate::map_mlua_error(err, "<sandbox>"))?;
    install_bridge(lua, &mp, standalone_rng)?;
    install_ui_bridge(lua, &mp)?;
    globals
        .set("mp", mp.clone())
        .map_err(|err| crate::map_mlua_error(err, "<sandbox>"))?;

    install_require(lua, &globals, config.root_dir.clone())?;

    // Enable Luau read-only globals / safeenv sandboxing after installing `mp`.
    lua.sandbox(true)
        .map_err(|err| crate::map_mlua_error(err, "<sandbox>"))?;

    Ok(mp)
}

fn strip_table_fns(
    lua: &Lua,
    globals: &Table,
    table_name: &str,
    fn_names: &[&str],
) -> Result<(), ScriptError> {
    let Ok(table) = globals.get::<Table>(table_name) else {
        return Ok(());
    };
    for name in fn_names {
        let label = format!("MP_SANDBOX_VIOLATION: {table_name}.{name} is disabled");
        let blocker: Function = lua
            .create_function(move |_, ()| -> mlua::Result<()> {
                Err(mlua::Error::RuntimeError(label.clone()))
            })
            .map_err(|err| crate::map_mlua_error(err, "<sandbox>"))?;
        table
            .set(*name, blocker)
            .map_err(|err| crate::map_mlua_error(err, "<sandbox>"))?;
    }
    Ok(())
}

fn install_require(
    lua: &Lua,
    globals: &Table,
    root_dir: Option<PathBuf>,
) -> Result<(), ScriptError> {
    let require_fn = lua
        .create_function(move |lua, req: String| {
            let Some(root) = root_dir.as_deref() else {
                return Err(mlua::Error::RuntimeError(
                    "MP_SANDBOX_VIOLATION: require is disabled without root_dir".to_owned(),
                ));
            };
            let rel = validate_require_path(&req)?;
            let resolved = resolve_within(root, root, &rel)
                .map_err(|err| mlua::Error::RuntimeError(format!("MP_SANDBOX_VIOLATION: {err}")))?;
            let source = std::fs::read_to_string(&resolved).map_err(|err| {
                mlua::Error::RuntimeError(format!("MP_SANDBOX_VIOLATION: cannot read {rel}: {err}"))
            })?;
            lua.load(&source).set_name(rel).eval::<Value>()
        })
        .map_err(|err| crate::map_mlua_error(err, "<sandbox>"))?;
    globals
        .set("require", require_fn)
        .map_err(|err| crate::map_mlua_error(err, "<sandbox>"))?;
    Ok(())
}

/// Validate that a `require(...)` target is strictly relative and cannot escape.
pub fn validate_require_path(raw: &str) -> mlua::Result<String> {
    if raw.is_empty()
        || raw.starts_with('/')
        || raw.starts_with('\\')
        || raw.contains('\0')
        || is_windows_drive(raw)
        || raw
            .split(['/', '\\'])
            .any(|seg| seg == ".." || seg.is_empty())
    {
        return Err(mlua::Error::RuntimeError(format!(
            "MP_SANDBOX_VIOLATION: require path '{raw}' must be a safe relative path"
        )));
    }
    let normalized = raw.replace('\\', "/");
    if normalized.ends_with(".luau") {
        Ok(normalized)
    } else {
        Ok(format!("{normalized}.luau"))
    }
}

fn is_windows_drive(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}
