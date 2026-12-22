//! `GamePlugin` implementation that mounts a sandboxed Luau script onto `GameApp`.

use std::cell::RefCell;
use std::collections::HashMap;

use mlua::{Function, Table, Value};
use mp_runtime::{GameApp, GamePlugin, GestureKind, RuntimeHook, WidgetEvent};
use serde_json::{Value as JsonValue, json};

use crate::bridge::with_app_scope;
use crate::state_sync::lua_value_to_canonical_json;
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
        let hook: Box<dyn RuntimeHook> =
            match ScriptRuntimeHook::new(&self.name, &self.source, self.config.clone()) {
                Ok(hook) => Box::new(hook),
                Err(err) => Box::new(FailedRuntimeHook {
                    last_error: err.to_string(),
                }),
            };
        app.set_runtime_hook(hook);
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
    fn on_fixed_tick(&mut self, app: &mut GameApp) {
        if self.last_error.is_some() {
            return;
        }
        if !self.initialized {
            self.initialized = true;
            if let Some(on_init) = self.on_init.take() {
                let res = with_app_scope(app, || {
                    self.vm.call::<_, ()>(&on_init, &self.state, &self.name)
                });
                if let Err(err) = res {
                    self.last_error = Some(err.to_string());
                    return;
                }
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
            return Some(json!({ "$script_error": err }));
        }
        match lua_value_to_canonical_json(&Value::Table(self.state.clone())) {
            Ok(val) => {
                *self.last_good_state.borrow_mut() = Some(val.clone());
                Some(val)
            }
            Err(err) => Some(json!({
                "$script_state_error": err.to_string(),
                "$last_good": self.last_good_state.borrow().clone()
            })),
        }
    }

    fn used_memory(&self) -> usize {
        self.vm.used_memory()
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
        self.on_tick = callbacks.on_tick;
        self.on_gesture = callbacks.on_gesture;
        self.on_ui = callbacks.on_ui;
        self.last_error = None;
        Ok(())
    }
}

struct FailedRuntimeHook {
    last_error: String,
}
impl RuntimeHook for FailedRuntimeHook {
    fn on_fixed_tick(&mut self, _: &mut GameApp) {}
    fn snapshot_state(&self) -> Option<JsonValue> {
        Some(json!({ "$script_error": self.last_error }))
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
    clone_table_inner(vm, table, name, &mut memo)
}

fn clone_table_inner(
    vm: &ScriptVm,
    table: &Table,
    name: &str,
    memo: &mut HashMap<usize, Table>,
) -> Result<Table, ScriptError> {
    let ptr = table.to_pointer() as usize;
    if let Some(cloned) = memo.get(&ptr) {
        return Ok(cloned.clone());
    }
    let cloned = vm
        .lua()
        .create_table()
        .map_err(|e| crate::map_mlua_error(e, name))?;
    memo.insert(ptr, cloned.clone());
    for pair in table.pairs::<Value, Value>() {
        let (key, value) = pair.map_err(|e| crate::map_mlua_error(e, name))?;
        let key = clone_table_value(vm, key, name, memo)?;
        let value = clone_table_value(vm, value, name, memo)?;
        cloned
            .set(key, value)
            .map_err(|e| crate::map_mlua_error(e, name))?;
    }
    Ok(cloned)
}

fn clone_table_value(
    vm: &ScriptVm,
    value: Value,
    name: &str,
    memo: &mut HashMap<usize, Table>,
) -> Result<Value, ScriptError> {
    match value {
        Value::Table(table) => Ok(Value::Table(clone_table_inner(vm, &table, name, memo)?)),
        other => Ok(other),
    }
}
