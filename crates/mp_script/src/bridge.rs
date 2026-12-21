//! Panic-safe flat `StableId` handle bridge between Luau and `GameApp`.
//!
//! No ECS borrows or `hecs` handles are ever stored inside Lua userdata; every
//! call operates on flat `u64` `StableId` values through a scoped thread-local
//! pointer cleared unconditionally when the callback exits.

use std::cell::Cell;
use std::sync::{Arc, Mutex};

use mlua::{Lua, Table};
use mp_core::{DeterministicRng, StableId, sin_cos_rad};
use mp_runtime::GameApp;
use mp_schema::Transform;

use crate::{ScriptError, map_mlua_error};

thread_local! {
    static ACTIVE_APP: Cell<*mut GameApp> = const { Cell::new(std::ptr::null_mut()) };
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
    bind_math_rng_clock(lua, mp, standalone_rng)?;
    bind_entities(lua, mp)?;

    let log_fn = lua
        .create_function(|_, _msg: mlua::String| Ok(()))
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
        .create_function(|_, ()| Ok(with_current_app(|app| app.tick()).unwrap_or(0)))
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("tick", tick_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let dt_fn = lua
        .create_function(|_, ()| Ok(with_current_app(|app| app.world_dt()).unwrap_or(0.0)))
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("dt", dt_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let utc_fn = lua
        .create_function(|_, ()| Ok(with_current_app(|app| app.utc_timestamp_secs()).unwrap_or(0)))
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("utc_secs", utc_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    Ok(())
}

fn bind_entities(lua: &Lua, mp: &Table) -> Result<(), ScriptError> {
    let entity_fn = lua
        .create_function(|_, name: mlua::String| {
            let Ok(borrowed) = name.to_str() else {
                return Ok(None);
            };
            Ok(with_current_app(|app| app.find_named(&borrowed).map(StableId::raw)).flatten())
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("entity", entity_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let pos_fn = lua
        .create_function(|_, id: u64| {
            let res = with_current_app(|app| {
                let entity = app.world().entity(StableId(id))?;
                let tr = app.world().world().get::<&Transform>(entity).ok()?;
                Some((tr.x, tr.y))
            })
            .flatten();
            Ok(match res {
                Some((x, y)) => (Some(x), Some(y)),
                None => (None, None),
            })
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("pos", pos_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let set_pos_fn = lua
        .create_function(|_, (id, x, y): (u64, f32, f32)| {
            if !x.is_finite() || !y.is_finite() {
                return Ok(false);
            }
            Ok(with_current_app(|app| {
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
            .unwrap_or(false))
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("set_pos", set_pos_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let scale_fn = lua
        .create_function(|_, id: u64| {
            let res = with_current_app(|app| {
                let entity = app.world().entity(StableId(id))?;
                let tr = app.world().world().get::<&Transform>(entity).ok()?;
                Some((tr.scale_x, tr.scale_y))
            })
            .flatten();
            Ok(match res {
                Some((sx, sy)) => (Some(sx), Some(sy)),
                None => (None, None),
            })
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("scale", scale_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let set_scale_fn = lua
        .create_function(|_, (id, sx, sy): (u64, f32, f32)| {
            if !sx.is_finite() || !sy.is_finite() {
                return Ok(false);
            }
            Ok(with_current_app(|app| {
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
            .unwrap_or(false))
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("set_scale", set_scale_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let rot_fn = lua
        .create_function(|_, id: u64| {
            let res = with_current_app(|app| {
                let entity = app.world().entity(StableId(id))?;
                let tr = app.world().world().get::<&Transform>(entity).ok()?;
                Some(tr.rot)
            })
            .flatten();
            Ok(res)
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("rot", rot_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let set_rot_fn = lua
        .create_function(|_, (id, r): (u64, f32)| {
            if !r.is_finite() {
                return Ok(false);
            }
            Ok(with_current_app(|app| {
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
            .unwrap_or(false))
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("set_rot", set_rot_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let despawn_fn = lua
        .create_function(|_, id: u64| {
            Ok(with_current_app(|app| app.despawn(StableId(id))).unwrap_or(false))
        })
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    mp.set("despawn", despawn_fn)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;

    Ok(())
}
