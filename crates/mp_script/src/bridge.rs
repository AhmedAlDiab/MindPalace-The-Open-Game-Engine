//! Panic-safe flat `StableId` handle bridge between Luau and `GameApp`.
//!
//! No ECS borrows or `hecs` handles are ever stored inside Lua userdata; every
//! call operates on flat `u64` `StableId` values through a scoped thread-local
//! pointer cleared unconditionally when the callback exits.

pub(crate) mod args;
mod audio;
mod entities;
mod math;
mod scenes;
mod script_api;
mod stack;
mod stack_err;
mod storage;
mod visuals;
mod world;

pub(crate) use stack::{bind_audio, bind_hud};

use std::cell::Cell;
use std::sync::{Arc, Mutex};

use mlua::{Lua, Table};
use mp_core::DeterministicRng;
use mp_runtime::GameApp;

use crate::{ScriptError, map_mlua_error};

thread_local! {
    static ACTIVE_APP: Cell<*mut GameApp> = const { Cell::new(std::ptr::null_mut()) };
    static ACTIVE_LOG_RING: Cell<*const Mutex<LogRing>> = const { Cell::new(std::ptr::null()) };
}

pub(crate) struct LogRingGuard(*const Mutex<LogRing>);

impl Drop for LogRingGuard {
    fn drop(&mut self) {
        ACTIVE_LOG_RING.with(|slot| slot.set(self.0));
    }
}

pub(crate) fn with_log_ring<R>(ring: &Arc<Mutex<LogRing>>, f: impl FnOnce() -> R) -> R {
    let prev = ACTIVE_LOG_RING.with(|slot| slot.replace(Arc::as_ptr(ring)));
    let _guard = LogRingGuard(prev);
    f()
}

pub(crate) fn warn_truncation_if_active(bytes: &[u8]) {
    ACTIVE_LOG_RING.with(|slot| {
        let ptr = slot.get();
        if ptr.is_null() {
            return;
        }
        // SAFETY: `with_log_ring` keeps the `Arc<Mutex<LogRing>>` alive for the
        // synchronous duration of the VM invocation on this thread.
        let ring = unsafe { &*ptr };
        ring.lock()
            .unwrap_or_else(|err| err.into_inner())
            .push(bytes);
    });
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
        let mut bytes_written: usize = 0;
        let mut records_written = 0;
        while records_written < self.len && records_written < record_lengths.len() {
            let slot = (self.head + records_written) % LOG_RING_CAPACITY;
            let record_len = self.lengths[slot] as usize;
            let Some(end) = bytes_written.checked_add(record_len) else {
                break;
            };
            if end > bytes.len() {
                break;
            }
            bytes[bytes_written..end].copy_from_slice(&self.bytes[slot][..record_len]);
            record_lengths[records_written] = record_len;
            bytes_written = end;
            records_written += 1;
        }
        self.head = (self.head + records_written) % LOG_RING_CAPACITY;
        self.len -= records_written;
        records_written
    }
}

fn no_scope() -> mlua::Error {
    mlua::Error::RuntimeError("MP_SCRIPT_NO_SCOPE".to_owned())
}

struct ScopeGuard(*mut GameApp);

impl Drop for ScopeGuard {
    fn drop(&mut self) {
        ACTIVE_APP.with(|slot| slot.set(self.0));
    }
}

/// Bind `app` for the duration of `f` so `mp.*` callbacks can access it safely.
pub fn with_app_scope<R>(app: &mut GameApp, f: impl FnOnce() -> R) -> R {
    let prev = ACTIVE_APP.with(|slot| slot.replace(std::ptr::from_mut(app)));
    let _guard = ScopeGuard(prev);
    f()
}

/// Hide the app during host work, including any reentry from component destructors.
fn with_current_app<R>(f: impl FnOnce(&mut GameApp) -> R) -> Option<R> {
    let ptr = ACTIVE_APP.with(|slot| slot.replace(std::ptr::null_mut()));
    if ptr.is_null() {
        return None;
    }
    let _guard = ScopeGuard(ptr);
    // SAFETY: `with_app_scope` holds the exclusive borrow for this synchronous
    // thread-local scope. Removing the pointer before dereferencing it prevents
    // reentrant callbacks from aliasing the borrow. The reference cannot escape
    // `f`, and the guard restores the pointer only after `f` returns or unwinds.
    let app = unsafe { &mut *ptr };
    Some(f(app))
}

/// Install entity, transform, camera, tilemap, scene, storage, math, RNG, clock and log bindings.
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
    math::bind_math_rng_clock(lua, mp, standalone_rng)
        .map_err(|err| map_mlua_error(err, "<bridge>"))?;
    entities::bind_entities(lua, mp).map_err(|err| map_mlua_error(err, "<bridge>"))?;
    visuals::bind_visuals(lua, mp).map_err(|err| map_mlua_error(err, "<bridge>"))?;
    world::bind_world(lua, mp).map_err(|err| map_mlua_error(err, "<bridge>"))?;
    scenes::bind_scenes(lua, mp).map_err(|err| map_mlua_error(err, "<bridge>"))?;
    storage::bind_storage(lua, mp).map_err(|err| map_mlua_error(err, "<bridge>"))?;
    script_api::bind_script_api(lua, mp).map_err(|err| map_mlua_error(err, "<bridge>"))?;

    let log_fn = lua
        .create_function(move |_, msg: mlua::LuaString| {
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

#[test]
fn app_borrow_unwind_and_nested_scopes_restore_access() {
    let scene: mp_schema::Scene =
        serde_json::from_str(r#"{"name":"scope","canvas":{"width":640,"height":480}}"#)
            .expect("scene");
    let mut outer = GameApp::from_scene(scene.clone(), 42).expect("outer app");
    let mut inner = GameApp::from_scene(scene, 43).expect("inner app");
    inner.run_ticks(1);

    with_app_scope(&mut outer, || {
        with_app_scope(&mut inner, || {
            let result = std::panic::catch_unwind(|| {
                with_current_app::<()>(|_| panic!("host callback failed"))
            });
            assert!(result.is_err());
            assert_eq!(with_current_app(|app| app.tick()), Some(1));
        });
        assert_eq!(with_current_app(|app| app.tick()), Some(0));
    });
    assert!(with_current_app(|_| ()).is_none());
}

#[cfg(test)]
mod log_ring_tests {
    use super::*;

    #[test]
    fn log_ring_drops_oldest_truncates_and_retains_short_buffers() {
        let mut ring = LogRing::new();
        for i in 1..=70 {
            ring.push(i.to_string().as_bytes());
        }
        let mut bytes = [0u8; 256];
        let mut lengths = [0usize; LOG_RING_CAPACITY];
        assert_eq!(ring.drain(&mut bytes, &mut lengths), LOG_RING_CAPACITY);
        assert_eq!(lengths[0], 1);
        assert_eq!(&bytes[..1], b"7");
        assert_eq!(lengths[3], 2);
        assert_eq!(&bytes[3..5], b"10");
        assert_eq!(lengths[LOG_RING_CAPACITY - 1], 2);
        assert_eq!(&bytes[123..125], b"70");
        assert_eq!(ring.drain(&mut bytes, &mut lengths), 0);

        let long = [b'x'; LOG_ENTRY_CAPACITY + 64];
        ring.push(&long);
        assert_eq!(ring.drain(&mut bytes, &mut lengths), 1);
        assert_eq!(lengths[0], LOG_ENTRY_CAPACITY);
        assert!(bytes[..LOG_ENTRY_CAPACITY].iter().all(|&b| b == b'x'));

        ring.push(b"ab");
        let mut short_bytes = [0u8; 1];
        let mut short_lengths = [0usize; 1];
        assert_eq!(ring.drain(&mut short_bytes, &mut short_lengths), 0);
        assert_eq!(ring.drain(&mut bytes[..2], &mut lengths[..0]), 0);
        assert_eq!(ring.drain(&mut bytes[..2], &mut short_lengths), 1);
        assert_eq!(short_lengths[0], 2);
        assert_eq!(&bytes[..2], b"ab");

        let mut other = LogRing::new();
        other.push(b"other");
        ring.push(b"mine");
        assert_eq!(ring.drain(&mut bytes, &mut lengths), 1);
        assert_eq!(&bytes[..4], b"mine");
        assert_eq!(other.drain(&mut bytes, &mut lengths), 1);
        assert_eq!(&bytes[..5], b"other");
    }
}
