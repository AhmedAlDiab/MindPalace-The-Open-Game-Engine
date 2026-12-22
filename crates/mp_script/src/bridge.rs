//! Panic-safe flat `StableId` handle bridge between Luau and `GameApp`.
//!
//! No ECS borrows or `hecs` handles are ever stored inside Lua userdata; every
//! call operates on flat `u64` `StableId` values through a scoped thread-local
//! pointer cleared unconditionally when the callback exits.

use std::cell::Cell;
use std::sync::{Arc, Mutex};

use mlua::{FromLua, Lua, MultiValue, Table, Value};
use mp_core::{DeterministicRng, StableId, sin_cos_rad};
use mp_runtime::GameApp;
use mp_schema::Transform;

use crate::{ScriptError, map_mlua_error};

thread_local! {
    static ACTIVE_APP: Cell<*mut GameApp> = const { Cell::new(std::ptr::null_mut()) };
}

const LOG_RING_CAPACITY: usize = 64;
const LOG_ENTRY_CAPACITY: usize = 256;

/// Fixed-capacity log storage shared only by one VM and its `mp.log` callback.
pub(crate) struct LogRing {
    bytes: [[u8; LOG_ENTRY_CAPACITY]; LOG_RING_CAPACITY],
    lengths: [u16; LOG_RING_CAPACITY],
    head: usize,
    len: usize,
}
impl LogRing {
    pub(crate) const fn new() -> Self {
        Self {
            bytes: [[0; LOG_ENTRY_CAPACITY]; LOG_RING_CAPACITY],
            lengths: [0; LOG_RING_CAPACITY],
            head: 0,
            len: 0,
        }
    }

    fn push(&mut self, text: &[u8]) {
        if self.len == LOG_RING_CAPACITY {
            // Deterministically discard the oldest entry when full.
            self.head = (self.head + 1) % LOG_RING_CAPACITY;
            self.len -= 1;
        }
        let slot = (self.head + self.len) % LOG_RING_CAPACITY;
        let len = text.len().min(LOG_ENTRY_CAPACITY);
        self.bytes[slot][..len].copy_from_slice(&text[..len]);
        self.lengths[slot] = len as u16;
        self.len += 1;
    }

    /// Copy whole FIFO records into caller-owned storage without allocating.
    pub(crate) fn drain(&mut self, bytes: &mut [u8], record_lengths: &mut [usize]) -> usize {
        let mut bytes_written = 0;
        let mut records_written = 0;
        while records_written < self.len && records_written < record_lengths.len() {
            let slot = (self.head + records_written) % LOG_RING_CAPACITY;
            let record_len = self.lengths[slot] as usize;
            if bytes_written + record_len > bytes.len() {
                break;
            }
            bytes[bytes_written..bytes_written + record_len]
                .copy_from_slice(&self.bytes[slot][..record_len]);
            record_lengths[records_written] = record_len;
            bytes_written += record_len;
            records_written += 1;
        }
        self.head = (self.head + records_written) % LOG_RING_CAPACITY;
        self.len -= records_written;
        records_written
    }
}

pub(crate) fn no_scope() -> mlua::Error {
    mlua::Error::RuntimeError("MP_SCRIPT_NO_SCOPE".to_owned())
}

pub(crate) fn next_arg<T: FromLua>(lua: &Lua, args: &mut impl Iterator<Item = Value>) -> Option<T> {
    T::from_lua(args.next().unwrap_or(Value::Nil), lua).ok()
}

struct ScopeGuard(*mut GameApp);

impl Drop for ScopeGuard {
    fn drop(&mut self) {
        ACTIVE_APP.with(|slot| slot.set(self.0));
    }
}

/// Bind `app` for the duration of `f` so `mp.*` callbacks can access it safely.
pub fn with_app_scope<R>(app: &mut GameApp, f: impl FnOnce() -> R) -> R {
    let prev = ACTIVE_APP.with(|slot| {
        let old = slot.get();
        slot.set(std::ptr::from_mut(app));
        old
    });
    let _guard = ScopeGuard(prev);
    f()
}

/// Execute `f` with the active scoped `&mut GameApp`, if one is installed.
pub(crate) fn with_current_app<R>(f: impl FnOnce(&mut GameApp) -> R) -> Option<R> {
    let ptr = ACTIVE_APP.with(Cell::get);
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `ptr` is set exclusively by `with_app_scope` for the synchronous
    // duration of its closure on this thread and restored on drop (even on unwind).
    let app = unsafe { &mut *ptr };
    Some(f(app))
}

/// Install core entity, transform, math, RNG, clock, and log bindings.
pub fn install_bridge(
    lua: &Lua,
    mp: &Table,
    standalone_rng: Arc<Mutex<DeterministicRng>>,
) -> Result<(), ScriptError> {
    install_bridge_with_log_ring(
        lua,
        mp,
        standalone_rng,
        Arc::new(Mutex::new(LogRing::new())),
    )
}

pub(crate) fn install_bridge_with_log_ring(
    lua: &Lua,
    mp: &Table,
    standalone_rng: Arc<Mutex<DeterministicRng>>,
    log_ring: Arc<Mutex<LogRing>>,
) -> Result<(), ScriptError> {
    bind_math_rng_clock(lua, mp, standalone_rng)?;
    bind_entities(lua, mp)?;

    let log_fn = lua
        .create_function(move |_, msg: mlua::String| {
            log_ring
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .push(&msg.as_bytes());
            Ok(())
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("log", log_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    Ok(())
}

fn bind_math_rng_clock(
    lua: &Lua,
    mp: &Table,
    standalone_rng: Arc<Mutex<DeterministicRng>>,
) -> Result<(), ScriptError> {
    let sin_fn = lua
        .create_function(|_, rad: f32| Ok(sin_cos_rad(rad).0))
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("sin", sin_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let cos_fn = lua
        .create_function(|_, rad: f32| Ok(sin_cos_rad(rad).1))
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("cos", cos_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let rng_ref = Arc::clone(&standalone_rng);
    let rng_fn = lua
        .create_function(move |_, ()| {
            if let Some(val) = with_current_app(|app| app.rng_mut().next_f32()) {
                return Ok(val);
            }
            let val = rng_ref
                .lock()
                .map_err(|_| mlua::Error::RuntimeError("rng lock poisoned".to_owned()))?
                .next_f32();
            Ok(val)
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("rng", rng_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let rng_range_fn = lua
        .create_function(move |_, (min, max): (i64, i64)| {
            if max < min {
                return Ok(min);
            }
            let raw = match with_current_app(|app| app.rng_mut().next_u64()) {
                Some(v) => v,
                None => standalone_rng
                    .lock()
                    .map_err(|_| mlua::Error::RuntimeError("rng lock poisoned".to_owned()))?
                    .next_u64(),
            };
            let span = (max as i128 - min as i128 + 1) as u64;
            let offset = if span == 0 { 0 } else { raw % span };
            Ok(min.wrapping_add(offset as i64))
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("rng_range", rng_range_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let tick_fn = lua
        .create_function(|_, args: MultiValue| {
            with_current_app(|app| {
                if !args.is_empty() {
                    return Err(mlua::Error::RuntimeError(
                        "expected no arguments".to_owned(),
                    ));
                }
                Ok(app.tick())
            })
            .ok_or_else(no_scope)?
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("tick", tick_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let dt_fn = lua
        .create_function(|_, args: MultiValue| {
            with_current_app(|app| {
                if !args.is_empty() {
                    return Err(mlua::Error::RuntimeError(
                        "expected no arguments".to_owned(),
                    ));
                }
                Ok(app.world_dt())
            })
            .ok_or_else(no_scope)?
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("dt", dt_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let utc_fn = lua
        .create_function(|_, args: MultiValue| {
            with_current_app(|app| {
                if !args.is_empty() {
                    return Err(mlua::Error::RuntimeError(
                        "expected no arguments".to_owned(),
                    ));
                }
                Ok(app.utc_timestamp_secs())
            })
            .ok_or_else(no_scope)?
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("utc_secs", utc_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    Ok(())
}

fn bind_entities(lua: &Lua, mp: &Table) -> Result<(), ScriptError> {
    let entity_fn = lua
        .create_function(|lua, args: MultiValue| {
            let result = with_current_app(|app| {
                let mut args = args.into_iter();
                let name = next_arg::<mlua::String>(lua, &mut args)?;
                let Ok(borrowed) = name.to_str() else {
                    return None;
                };
                app.find_named(&borrowed).map(StableId::raw)
            })
            .ok_or_else(no_scope)?;
            Ok(result)
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("entity", entity_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let pos_fn = lua
        .create_function(|lua, id: Value| {
            let res = with_current_app(|app| {
                let id = u64::from_lua(id, lua).ok()?;
                let entity = app.world().entity(StableId(id))?;
                let tr = app.world().world().get::<&Transform>(entity).ok()?;
                Some((tr.x, tr.y))
            })
            .ok_or_else(no_scope)?;
            Ok(match res {
                Some((x, y)) => (Some(x), Some(y)),
                None => (None, None),
            })
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("pos", pos_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let set_pos_fn = lua
        .create_function(|lua, (id, x, y): (Value, Value, Value)| {
            with_current_app(|app| {
                let (Ok(id), Ok(x), Ok(y)) = (
                    u64::from_lua(id, lua),
                    f32::from_lua(x, lua),
                    f32::from_lua(y, lua),
                ) else {
                    return false;
                };
                if !x.is_finite() || !y.is_finite() {
                    return false;
                }
                let Some(entity) = app.world().entity(StableId(id)) else {
                    return false;
                };
                if let Ok(mut tr) = app.world_mut().world_mut().get::<&mut Transform>(entity) {
                    tr.x = x;
                    tr.y = y;
                    true
                } else {
                    false
                }
            })
            .ok_or_else(no_scope)
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("set_pos", set_pos_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let scale_fn = lua
        .create_function(|lua, args: MultiValue| {
            let res = with_current_app(|app| {
                let mut args = args.into_iter();
                let id = next_arg::<u64>(lua, &mut args)?;
                let entity = app.world().entity(StableId(id))?;
                let tr = app.world().world().get::<&Transform>(entity).ok()?;
                Some((tr.scale_x, tr.scale_y))
            })
            .ok_or_else(no_scope)?;
            Ok(match res {
                Some((sx, sy)) => (Some(sx), Some(sy)),
                None => (None, None),
            })
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("scale", scale_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let set_scale_fn = lua
        .create_function(|lua, args: MultiValue| {
            with_current_app(|app| {
                let mut args = args.into_iter();
                let (Some(id), Some(sx), Some(sy)) = (
                    next_arg::<u64>(lua, &mut args),
                    next_arg::<f32>(lua, &mut args),
                    next_arg::<f32>(lua, &mut args),
                ) else {
                    return false;
                };
                if !sx.is_finite() || !sy.is_finite() {
                    return false;
                }
                let Some(entity) = app.world().entity(StableId(id)) else {
                    return false;
                };
                if let Ok(mut tr) = app.world_mut().world_mut().get::<&mut Transform>(entity) {
                    tr.scale_x = sx;
                    tr.scale_y = sy;
                    true
                } else {
                    false
                }
            })
            .ok_or_else(no_scope)
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("set_scale", set_scale_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let rot_fn = lua
        .create_function(|lua, args: MultiValue| {
            let res = with_current_app(|app| {
                let mut args = args.into_iter();
                let id = next_arg::<u64>(lua, &mut args)?;
                let entity = app.world().entity(StableId(id))?;
                let tr = app.world().world().get::<&Transform>(entity).ok()?;
                Some(tr.rot)
            })
            .ok_or_else(no_scope)?;
            Ok(res)
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("rot", rot_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let set_rot_fn = lua
        .create_function(|lua, args: MultiValue| {
            with_current_app(|app| {
                let mut args = args.into_iter();
                let (Some(id), Some(r)) = (
                    next_arg::<u64>(lua, &mut args),
                    next_arg::<f32>(lua, &mut args),
                ) else {
                    return false;
                };
                if !r.is_finite() {
                    return false;
                }
                let Some(entity) = app.world().entity(StableId(id)) else {
                    return false;
                };
                if let Ok(mut tr) = app.world_mut().world_mut().get::<&mut Transform>(entity) {
                    tr.rot = r;
                    true
                } else {
                    false
                }
            })
            .ok_or_else(no_scope)
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("set_rot", set_rot_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let despawn_fn = lua
        .create_function(|lua, args: MultiValue| {
            with_current_app(|app| {
                let mut args = args.into_iter();
                next_arg::<u64>(lua, &mut args).is_some_and(|id| app.despawn(StableId(id)))
            })
            .ok_or_else(no_scope)
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("despawn", despawn_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    Ok(())
}
