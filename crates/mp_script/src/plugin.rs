//! `GamePlugin` implementation that mounts a sandboxed Luau script onto `GameApp`.

use std::cell::RefCell;
use std::collections::HashMap;

use mlua::{Function, Table, Value};
use mp_runtime::{GameApp, GamePlugin, GestureKind, RuntimeHook, WidgetEvent};
use serde_json::{Value as JsonValue, json};

use crate::bridge::with_app_scope;
use crate::state_sync::{MAX_STATE_DEPTH, lua_value_to_canonical_json};
use crate::{ScriptConfig, ScriptError, ScriptVm};

/// Runs a sandboxed Luau module as a deterministic [`GamePlugin`].
///
/// The script module may return a table exposing optional callbacks:
/// `on_init(state)`, `on_tick(state, dt)`, `on_gesture(state, kind, x, y, dx, dy)`,
/// `on_ui(state, widget_id, kind)`, and `on_reload(state)` for pure state migration.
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
            ScriptHook::Failed(failed) => Some(json!({ "$script_error": failed.last_error })),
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

    fn drain_logs(&mut self, bytes: &mut [u8], record_lengths: &mut [usize]) -> usize {
        match self {
            ScriptHook::Loaded(hook) => hook.drain_logs(bytes, record_lengths),
            ScriptHook::Failed(_) => 0,
        }
    }

    fn reload_script(&mut self, name: &str, source: &str) -> Result<(), String> {
        if let ScriptHook::Loaded(hook) = self {
            return hook.reload_script(name, source);
        }
        let (label, config) = match self {
            ScriptHook::Failed(failed) => (
                if name.is_empty() {
                    failed.name.clone()
                } else {
                    name.to_owned()
                },
                failed.config.clone(),
            ),
            ScriptHook::Loaded(_) => unreachable!(),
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
            last_error: None,
            last_good_state: RefCell::new(Some(json!({}))),
        })
    }

    fn dispatch_gestures(&mut self, app: &mut GameApp) {
        let Some(on_gesture) = self.on_gesture.clone() else {
            return;
        };
        let count = app.gesture_events().len();
        if count == 0 {
            return;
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
            let dx = ev.end[0] - ev.start[0];
            let dy = ev.end[1] - ev.start[1];
            let res = with_app_scope(app, || {
                self.vm.call::<_, ()>(
                    &on_gesture,
                    (&self.state, kind, ev.end[0], ev.end[1], dx, dy),
                    &self.name,
                )
            });
            if let Err(err) = res {
                self.last_error = Some(err.to_string());
                break;
            }
        }
    }

    fn dispatch_ui(&mut self, app: &mut GameApp) {
        let Some(on_ui) = self.on_ui.clone() else {
            return;
        };
        let count = app.ui_events().len();
        if count == 0 {
            return;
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
            let res = with_app_scope(app, || {
                self.vm
                    .call::<_, ()>(&on_ui, (&self.state, widget, kind), &self.name)
            });
            if let Err(err) = res {
                self.last_error = Some(err.to_string());
                break;
            }
        }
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
            if let Err(err) = res {
                self.init_failed = true;
                self.last_error = Some(err.to_string());
                return;
            }
        }
        self.initialized = true;
        self.on_init = None;
    }

    fn on_fixed_tick(&mut self, app: &mut GameApp) {
        if self.last_error.is_some() || self.init_failed {
            return;
        }
        if !self.initialized {
            self.on_init(app);
            if self.last_error.is_some() || self.init_failed {
                return;
            }
        }
        self.dispatch_gestures(app);
        if self.last_error.is_some() {
            return;
        }
        self.dispatch_ui(app);
        if self.last_error.is_some() {
            return;
        }
        if let Some(on_tick) = &self.on_tick {
            let dt = app.world_dt();
            let res = with_app_scope(app, || {
                self.vm
                    .call::<_, ()>(on_tick, (&self.state, dt), &self.name)
            });
            if let Err(err) = res {
                self.last_error = Some(err.to_string());
            }
        }
    }

    fn snapshot_state(&self) -> Option<JsonValue> {
        if let Some(err) = &self.last_error {
            let last_good = (*self.last_good_state.borrow()).clone();
            return Some(json!({
                "$script_error": err,
                "$last_good": last_good
            }));
        }
        match lua_value_to_canonical_json(&Value::Table(self.state.clone())) {
            Ok(val) => {
                *self.last_good_state.borrow_mut() = Some(val.clone());
                Some(val)
            }
            Err(err) => {
                let last_good = (*self.last_good_state.borrow()).clone();
                Some(json!({
                    "$script_state_error": err.to_string(),
                    "$last_good": last_good
                }))
            }
        }
    }

    fn used_memory(&self) -> usize {
        self.vm.used_memory()
    }

    fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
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
        Some(json!({ "$script_error": self.last_error }))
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
