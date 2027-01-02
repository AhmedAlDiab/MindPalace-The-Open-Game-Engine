//! `GamePlugin` implementation that mounts a sandboxed Luau script onto `GameApp`.

use std::cell::RefCell;
use std::collections::HashMap;

use mlua::{Function, Table, Value};
use mp_runtime::{GameApp, GamePlugin, GestureKind, RuntimeHook, WidgetEvent};
use serde_json::Value as JsonValue;

use crate::bridge::with_app_scope;
use crate::state_sync::{MAX_STATE_DEPTH, lua_value_to_canonical_json};
use crate::{ScriptConfig, ScriptError, ScriptVm};

/// Runs a sandboxed Luau module as a deterministic [`GamePlugin`].
///
/// The script module may return a table exposing optional callbacks:
/// `on_init(state)`, `on_tick(state, dt)`, `on_gesture(state, kind, x, y, dx, dy)`,
/// `on_ui(state, widget_id, kind, name)`, and `on_reload(state)` for pure state migration.
#[derive(Clone, Debug)]
pub struct ScriptPlugin {
    name: String,
    source: String,
    config: ScriptConfig,
}

impl ScriptPlugin {
    /// Create a plugin from an in-memory Luau source string.
    pub fn from_source(
        name: impl Into<String>,
        source: impl Into<String>,
        config: ScriptConfig,
    ) -> Self {
        Self {
            name: name.into(),
            source: source.into(),
            config,
        }
    }

    /// Create a plugin by reading a `.luau` file from disk.
    pub fn from_file(
        path: impl Into<std::path::PathBuf>,
        config: ScriptConfig,
    ) -> Result<Self, ScriptError> {
        let path = path.into();
        let source = std::fs::read_to_string(&path)
            .map_err(|err| ScriptError::Runtime(format!("{}: {err}", path.display())))?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("script.luau")
            .to_owned();
        Ok(Self {
            name,
            source,
            config,
        })
    }
}

impl GamePlugin for ScriptPlugin {
    fn register(&self, app: &mut GameApp) {
        let hook = match ScriptRuntimeHook::new(&self.name, &self.source, self.config.clone()) {
            Ok(hook) => ScriptHook::Loaded(Box::new(hook)),
            Err(err) => ScriptHook::Failed(FailedRuntimeHook::new(
                self.name.clone(),
                self.config.clone(),
                err.to_string(),
            )),
        };
        app.set_runtime_hook(Box::new(hook));
    }
}

enum ScriptHook {
    Loaded(Box<ScriptRuntimeHook>),
    Failed(FailedRuntimeHook),
}

impl RuntimeHook for ScriptHook {
    fn on_init(&mut self, app: &mut GameApp) {
        if let ScriptHook::Loaded(hook) = self {
            hook.on_init(app);
        }
    }

    fn on_fixed_tick(&mut self, app: &mut GameApp) {
        if let ScriptHook::Loaded(hook) = self {
            hook.on_fixed_tick(app);
        }
    }

    fn snapshot_state(&self) -> Option<JsonValue> {
        match self {
            ScriptHook::Loaded(hook) => hook.snapshot_state(),
            ScriptHook::Failed(_) => None,
        }
    }

    fn used_memory(&self) -> usize {
        match self {
            ScriptHook::Loaded(hook) => hook.used_memory(),
            ScriptHook::Failed(_) => 0,
        }
    }

    fn last_error(&self) -> Option<&str> {
        match self {
            ScriptHook::Loaded(hook) => hook.last_error(),
            ScriptHook::Failed(failed) => Some(failed.last_error.as_str()),
        }
    }

    fn last_tick_had_error(&self) -> bool {
        match self {
            ScriptHook::Loaded(hook) => hook.last_tick_had_error(),
            ScriptHook::Failed(_) => true,
        }
    }

    fn last_tick_instructions(&self) -> u32 {
        match self {
            ScriptHook::Loaded(hook) => hook.last_tick_instructions(),
            ScriptHook::Failed(_) => 0,
        }
    }

    fn instruction_limit(&self) -> u32 {
        match self {
            ScriptHook::Loaded(hook) => hook.instruction_limit(),
            ScriptHook::Failed(failed) => failed.config.instruction_limit_per_tick,
        }
    }

    fn drain_logs(&mut self, bytes: &mut [u8], record_lengths: &mut [usize]) -> usize {
        match self {
            ScriptHook::Loaded(hook) => hook.drain_logs(bytes, record_lengths),
            ScriptHook::Failed(_) => 0,
        }
    }

    fn reload_script(&mut self, name: &str, source: &str) -> Result<(), String> {
        let (label, config) = match self {
            ScriptHook::Loaded(hook) => return hook.reload_script(name, source),
            ScriptHook::Failed(failed) => (
                if name.is_empty() {
                    failed.name.clone()
                } else {
                    name.to_owned()
                },
                failed.config.clone(),
            ),
        };
        match ScriptRuntimeHook::new(&label, source, config) {
            Ok(hook) => {
                *self = ScriptHook::Loaded(Box::new(hook));
                Ok(())
            }
            Err(err) => {
                let message = err.to_string();
                if let ScriptHook::Failed(failed) = self {
                    failed.last_error = message.clone();
                }
                Err(message)
            }
        }
    }
}

struct ScriptRuntimeHook {
    name: String,
    vm: ScriptVm,
    state: Table,
    on_init: Option<Function>,
    on_tick: Option<Function>,
    on_gesture: Option<Function>,
    on_ui: Option<Function>,
    initialized: bool,
    init_failed: bool,
    last_tick_instructions: u32,
    last_tick_had_error: bool,
    last_error: Option<String>,
    last_good_state: RefCell<Option<JsonValue>>,
}

impl ScriptRuntimeHook {
    fn new(name: &str, source: &str, config: ScriptConfig) -> Result<Self, ScriptError> {
        let vm = ScriptVm::new(config)?;
        let module = vm.load_module(name, source)?;
        let state = vm
            .lua()
            .create_table()
            .map_err(|err| crate::map_mlua_error(err, name))?;
        let on_init = optional_fn(&module, "on_init")?;
        let on_tick = optional_fn(&module, "on_tick")?;
        let on_gesture = optional_fn(&module, "on_gesture")?;
        let on_ui = optional_fn(&module, "on_ui")?;
        Ok(Self {
            name: name.to_owned(),
            vm,
            state,
            on_init,
            on_tick,
            on_gesture,
            on_ui,
            initialized: false,
            init_failed: false,
            last_tick_instructions: 0,
            last_tick_had_error: false,
            last_error: None,
            last_good_state: RefCell::new(None),
        })
    }

    fn dispatch_gestures(&mut self, app: &mut GameApp) -> bool {
        let Some(on_gesture) = self.on_gesture.clone() else {
            return true;
        };
        let count = app.gesture_events().len();
        if count == 0 {
            return true;
        }
        for i in 0..count {
            let ev = app.gesture_events()[i];
            let kind = match ev.kind {
                GestureKind::Tap => "tap",
                GestureKind::LongPress { .. } => "long_press",
                GestureKind::Swipe { .. } => "swipe",
                GestureKind::DragStart => "drag_start",
                GestureKind::DragMove => "drag_move",
                GestureKind::DragEnd { cancelled: false } => "drag_end",
                GestureKind::DragEnd { cancelled: true } => "drag_cancel",
                GestureKind::Pinch { .. } => "pinch",
                GestureKind::TwoFingerTap { .. } => "two_finger_tap",
            };
            let (x, y) = match ev.kind {
                GestureKind::DragStart => (ev.start[0], ev.start[1]),
                _ => (ev.end[0], ev.end[1]),
            };
            let dx = ev.end[0] - ev.start[0];
            let dy = ev.end[1] - ev.start[1];
            let res = with_app_scope(app, || {
                self.vm
                    .call::<_, ()>(&on_gesture, (&self.state, kind, x, y, dx, dy), &self.name)
            });
            self.last_tick_instructions = self
                .last_tick_instructions
                .saturating_add(self.vm.last_instructions());
            if let Err(err) = res {
                self.last_tick_had_error = true;
                if self.last_error.is_none() {
                    self.last_error = Some(format!("tick {}: {err}", app.tick()));
                }
                return false;
            }
        }
        true
    }

    fn dispatch_ui(&mut self, app: &mut GameApp) -> bool {
        let Some(on_ui) = self.on_ui.clone() else {
            return true;
        };
        let count = app.ui_events().len();
        if count == 0 {
            return true;
        }
        for i in 0..count {
            let ev = app.ui_events()[i];
            let (widget, kind) = match ev {
                WidgetEvent::Click { widget } => (widget, "click"),
                WidgetEvent::ToggleChanged { widget, .. } => (widget, "toggle"),
                WidgetEvent::SliderChanged { widget, .. } => (widget, "slider"),
                WidgetEvent::DetentTick { widget } => (widget, "detent"),
                WidgetEvent::ScrollChanged { widget, .. } => (widget, "scroll"),
                WidgetEvent::ModalDismissed { widget } => (widget, "modal_dismissed"),
            };
            // Authored names fit exactly; never truncate a name passed to Lua.
            let mut name_bytes = [0u8; mp_schema::MAX_WIDGET_NAME_BYTES];
            let name = app.ui_widget_name(widget).and_then(|name| {
                let bytes = name.as_bytes();
                if bytes.len() > name_bytes.len() {
                    return None;
                }
                name_bytes[..bytes.len()].copy_from_slice(bytes);
                std::str::from_utf8(&name_bytes[..bytes.len()]).ok()
            });
            let res = with_app_scope(app, || {
                self.vm
                    .call::<_, ()>(&on_ui, (&self.state, widget, kind, name), &self.name)
            });
            self.last_tick_instructions = self
                .last_tick_instructions
                .saturating_add(self.vm.last_instructions());
            if let Err(err) = res {
                self.last_tick_had_error = true;
                if self.last_error.is_none() {
                    self.last_error = Some(format!("tick {}: {err}", app.tick()));
                }
                return false;
            }
        }
        true
    }
}

impl RuntimeHook for ScriptRuntimeHook {
    fn on_init(&mut self, app: &mut GameApp) {
        if self.last_error.is_some() || self.init_failed || self.initialized {
            return;
        }
        if let Some(on_init) = self.on_init.clone() {
            let res = with_app_scope(app, || {
                self.vm.call::<_, ()>(&on_init, &self.state, &self.name)
            });
            self.last_tick_instructions = self.vm.last_instructions();
            if let Err(err) = res {
                self.init_failed = true;
                self.last_tick_had_error = true;
                self.last_error = Some(err.to_string());
                return;
            }
        }
        self.initialized = true;
        self.on_init = None;
    }

    fn on_fixed_tick(&mut self, app: &mut GameApp) {
        if self.init_failed {
            return;
        }
        if !self.initialized {
            self.on_init(app);
            if self.init_failed {
                return;
            }
        }
        self.last_tick_had_error = false;
        self.last_tick_instructions = 0;
        if !self.dispatch_gestures(app) || !self.dispatch_ui(app) {
            return;
        }
        if let Some(on_tick) = &self.on_tick {
            let dt = app.world_dt();
            let res = with_app_scope(app, || {
                self.vm
                    .call::<_, ()>(on_tick, (&self.state, dt), &self.name)
            });
            self.last_tick_instructions = self
                .last_tick_instructions
                .saturating_add(self.vm.last_instructions());
            if let Err(err) = res {
                self.last_tick_had_error = true;
                if self.last_error.is_none() {
                    self.last_error = Some(format!("tick {}: {err}", app.tick()));
                }
            }
        }
    }

    fn snapshot_state(&self) -> Option<JsonValue> {
        if self.last_error.is_some() {
            return self.last_good_state.borrow().clone();
        }
        match lua_value_to_canonical_json(&Value::Table(self.state.clone())) {
            Ok(val) => {
                *self.last_good_state.borrow_mut() = Some(val.clone());
                Some(val)
            }
            Err(_) => None,
        }
    }

    fn used_memory(&self) -> usize {
        self.vm.used_memory()
    }

    fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    fn last_tick_had_error(&self) -> bool {
        self.last_tick_had_error
    }

    fn last_tick_instructions(&self) -> u32 {
        self.last_tick_instructions
    }

    fn instruction_limit(&self) -> u32 {
        self.vm.instruction_limit()
    }

    fn drain_logs(&mut self, bytes: &mut [u8], record_lengths: &mut [usize]) -> usize {
        self.vm.drain_logs(bytes, record_lengths)
    }

    fn reload_script(&mut self, name: &str, source: &str) -> Result<(), String> {
        let label = if name.is_empty() {
            self.name.as_str()
        } else {
            name
        };
        let mut callbacks = self.vm.hot_reload(label, source).map_err(|diag| {
            format!(
                "{}:{}: {}: {}",
                diag.file, diag.line, diag.code, diag.message
            )
        })?;
        if let Some(migrate) = callbacks.on_reload.take() {
            let candidate = clone_table(&self.vm, &self.state, label).map_err(|e| e.to_string())?;
            self.vm
                .call::<_, ()>(&migrate, &candidate, label)
                .map_err(|e| e.to_string())?;
            self.state = candidate;
        }
        let rerun_init = !self.initialized || self.init_failed;
        self.on_tick = callbacks.on_tick;
        self.on_gesture = callbacks.on_gesture;
        self.on_ui = callbacks.on_ui;
        if rerun_init {
            self.on_init = callbacks.on_init;
            self.initialized = false;
            self.init_failed = false;
        }
        self.last_error = None;
        Ok(())
    }
}

struct FailedRuntimeHook {
    name: String,
    config: ScriptConfig,
    last_error: String,
}

impl FailedRuntimeHook {
    fn new(name: String, config: ScriptConfig, last_error: String) -> Self {
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
        eprintln!("mp_script: failed to load script '{name}': {last_error}");
        #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
        log::error!("mp_script: failed to load script '{name}': {last_error}");
        Self {
            name,
            config,
            last_error,
        }
    }
}

impl RuntimeHook for FailedRuntimeHook {
    fn on_fixed_tick(&mut self, _: &mut GameApp) {}
    fn snapshot_state(&self) -> Option<JsonValue> {
        None
    }
    fn last_error(&self) -> Option<&str> {
        Some(self.last_error.as_str())
    }
}

fn optional_fn(module: &Table, key: &str) -> Result<Option<Function>, ScriptError> {
    let value: Value = module
        .get(key)
        .map_err(|err| crate::map_mlua_error(err, "<module>"))?;
    match value {
        Value::Nil => Ok(None),
        Value::Function(function) => Ok(Some(function)),
        other => Err(ScriptError::Runtime(format!(
            "module field '{key}' must be a function or nil, got {}",
            other.type_name()
        ))),
    }
}

fn clone_table(vm: &ScriptVm, table: &Table, name: &str) -> Result<Table, ScriptError> {
    let mut memo = HashMap::new();
    let mut active = Vec::new();
    clone_table_inner(vm, table, name, &mut memo, &mut active, 0)
}

fn clone_table_inner(
    vm: &ScriptVm,
    table: &Table,
    name: &str,
    memo: &mut HashMap<usize, Table>,
    active: &mut Vec<usize>,
    depth: usize,
) -> Result<Table, ScriptError> {
    let ptr = table.to_pointer() as usize;
    if active.contains(&ptr)
        && let Some(cloned) = memo.get(&ptr)
    {
        return Ok(cloned.clone());
    }
    if depth >= MAX_STATE_DEPTH {
        return Err(ScriptError::Serialization(format!(
            "state nesting exceeds maximum depth of {MAX_STATE_DEPTH}"
        )));
    }
    if let Some(cloned) = memo.get(&ptr) {
        return Ok(cloned.clone());
    }
    let cloned = vm
        .lua()
        .create_table()
        .map_err(|e| crate::map_mlua_error(e, name))?;
    memo.insert(ptr, cloned.clone());
    active.push(ptr);
    let result: Result<(), ScriptError> = (|| {
        for pair in table.pairs::<Value, Value>() {
            let (key, value) = pair.map_err(|e| crate::map_mlua_error(e, name))?;
            let key = clone_table_value(vm, key, name, memo, active, depth)?;
            let value = clone_table_value(vm, value, name, memo, active, depth)?;
            cloned
                .set(key, value)
                .map_err(|e| crate::map_mlua_error(e, name))?;
        }
        Ok(())
    })();
    active.pop();
    result?;
    Ok(cloned)
}

fn clone_table_value(
    vm: &ScriptVm,
    value: Value,
    name: &str,
    memo: &mut HashMap<usize, Table>,
    active: &mut Vec<usize>,
    depth: usize,
) -> Result<Value, ScriptError> {
    match value {
        Value::Table(table) => Ok(Value::Table(clone_table_inner(
            vm,
            &table,
            name,
            memo,
            active,
            depth + 1,
        )?)),
        other => Ok(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mp_schema::Scene;

    fn make_app(source: &str) -> GameApp {
        let plugin = ScriptPlugin::from_source("test.luau", source, ScriptConfig::default());
        let scene: Scene = serde_json::from_str(
            r#"{"version":1,"name":"test","canvas":{"width":320,"height":240},"root_entities":[]}"#,
        )
        .expect("valid scene");
        GameApp::from_scene_with_plugin(scene, 42, &plugin).expect("build app")
    }

    #[test]
    fn script_error_stays_latched_across_subsequent_ticks() {
        let src = r#"
return {
  on_tick = function(state, _dt)
    state.n = (state.n or 0) + 1
    if state.n == 5 then
      error("boom at five")
    end
  end
}
"#;
        let mut app = make_app(src);
        for _ in 0..20 {
            app.step();
        }
        let err = app.script_error().expect("error must stay latched");
        assert!(err.contains("tick 5"), "unexpected error: {err}");
        assert!(err.contains("boom at five"), "unexpected error: {err}");
        assert!(
            !app.last_tick_script_had_error(),
            "tick 20 itself did not throw"
        );
    }

    #[test]
    fn unserializable_state_is_rejected_by_snapshot_state() {
        let src = r#"
return {
  on_tick = function(state, _dt)
    state.fn = function() end
  end
}
"#;
        let mut app = make_app(src);
        app.step();
        let snap = app.canonical_state_string();
        assert!(
            !snap.contains("\"script_state\""),
            "unserializable state must not silently emit script_state: {snap}"
        );
    }
}
