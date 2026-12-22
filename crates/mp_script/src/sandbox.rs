//! Sandbox policy and deterministic standard-library overrides for Luau.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use mlua::{Function, Lua, Table, Value};
use mp_core::DeterministicRng;
use mp_platform::assets::resolve_within;

use crate::bridge::{LogRing, install_bridge_with_log_ring};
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
    install_sandbox_with_log_ring(
        lua,
        config,
        standalone_rng,
        Arc::new(AtomicU32::new(0)),
        Arc::new(Mutex::new(LogRing::new())),
    )
}

pub(crate) fn install_sandbox_with_log_ring(
    lua: &Lua,
    config: &ScriptConfig,
    standalone_rng: Arc<Mutex<DeterministicRng>>,
    instructions: Arc<AtomicU32>,
    log_ring: Arc<Mutex<LogRing>>,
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
    install_bridge_with_log_ring(lua, &mp, standalone_rng, log_ring)?;
    install_ui_bridge(lua, &mp)?;
    globals
        .set("mp", mp.clone())
        .map_err(|err| crate::map_mlua_error(err, "<sandbox>"))?;

    install_require(lua, &globals, config.root_dir.clone(), instructions)?;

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
    instructions: Arc<AtomicU32>,
) -> Result<(), ScriptError> {
    let cache = Arc::new(Mutex::new(HashMap::<String, Value>::new()));
    let active = Arc::new(Mutex::new(std::collections::HashSet::<String>::new()));
    let require_fn = lua
        .create_function(move |lua, req: String| {
            let Some(root) = root_dir.as_deref() else {
                return Err(mlua::Error::RuntimeError(
                    "MP_SANDBOX_VIOLATION: require is disabled without root_dir".to_owned(),
                ));
            };
            let rel = normalize_require_path(validate_require_path(&req)?);
            let resolved = resolve_within(root, root, &rel)
                .map_err(|err| mlua::Error::RuntimeError(format!("MP_SANDBOX_VIOLATION: {err}")))?;
            if let Some(value) = cache
                .lock()
                .map_err(|_| mlua::Error::RuntimeError("require cache poisoned".to_owned()))?
                .get(&rel)
                .cloned()
            {
                return Ok(value);
            }
            {
                let mut loading = active
                    .lock()
                    .map_err(|_| mlua::Error::RuntimeError("require state poisoned".to_owned()))?;
                if !loading.insert(rel.clone()) {
                    return Err(mlua::Error::RuntimeError(format!(
                        "MP_REQUIRE_CYCLE: {rel}"
                    )));
                }
            }
            let source = std::fs::read_to_string(root.join(&resolved)).map_err(|err| {
                mlua::Error::RuntimeError(format!("MP_SANDBOX_VIOLATION: cannot read {rel}: {err}"))
            });
            instructions.store(0, Ordering::Relaxed);
            let result = match source {
                Ok(source) => lua.load(&source).set_name(rel.as_str()).eval::<Value>(),
                Err(err) => Err(err),
            };
            if let Ok(mut loading) = active.lock() {
                loading.remove(&rel);
            }
            let value = result
                .map_err(|err| crate::map_mlua_error(err, &rel))
                .map_err(|err| mlua::Error::RuntimeError(format!("{rel}: {err}")))?;
            cache
                .lock()
                .map_err(|_| mlua::Error::RuntimeError("require cache poisoned".to_owned()))?
                .insert(rel, value.clone());
            Ok(value)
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

fn normalize_require_path(path: String) -> String {
    let normalized = path
        .split('/')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect::<Vec<_>>()
        .join("/");
    if normalized.ends_with(".luau") {
        normalized
    } else {
        format!("{normalized}.luau")
    }
}

fn is_windows_drive(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}
