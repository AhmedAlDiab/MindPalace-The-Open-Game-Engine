//! Panic-free Luau instruction watchdog backed by the raw interrupt callback.
//!
//! The Lua registry anchors an `Arc<Watchdog>` clone under a private
//! lightuserdata key and stores the watchdog pointer under a second key. The
//! callback resolves that pointer without touching `lua_Callbacks::userdata`,
//! which mlua uses for its own state, and performs no registry lock or heap
//! allocation on the interpreter hot path.

use std::ffi::{c_int, c_void};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use mlua::{Lua, Value, ffi};

use crate::INSTRUCTION_BUDGET_ERROR;

// Distinct values prevent any linker constant-merging of the registry keys.
static WATCHDOG_ANCHOR_KEY: u8 = 1;
static WATCHDOG_PTR_KEY: u8 = 2;

/// Bounded number of callbacks allowed after the budget trips so a caught
/// error can unwind out of `pcall`. The recovery window never replenishes the
/// instruction budget and is consumed only once per reset.
const RECOVERY_WINDOW: u32 = 16;

fn key_ptr(key: &'static u8) -> *mut c_void {
    std::ptr::from_ref(key).cast_mut().cast::<c_void>()
}

struct Watchdog {
    limit: u32,
    count: AtomicU32,
    tripped: AtomicBool,
    recovery: AtomicU32,
}

impl Watchdog {
    fn new(limit: u32) -> Self {
        Self {
            limit,
            count: AtomicU32::new(0),
            tripped: AtomicBool::new(false),
            recovery: AtomicU32::new(0),
        }
    }

    fn reset(&self) {
        self.count.store(0, Ordering::Relaxed);
        self.tripped.store(false, Ordering::Relaxed);
        self.recovery.store(0, Ordering::Relaxed);
    }

    fn last(&self) -> u32 {
        self.count.load(Ordering::Relaxed)
    }
}

/// Raw Luau interrupt callback.
///
/// GC callbacks (`gc >= 0`) return before touching the Lua stack or registry:
/// garbage collection cannot survive a Lua exception. Runtime interrupts look
/// up the watchdog pointer by a private lightuserdata registry key, preserve
/// the stack, and raise a static error string only after all Rust locals are
/// plain scalars.
unsafe extern "C-unwind" fn interrupt(state: *mut ffi::lua_State, gc: c_int) {
    if gc >= 0 {
        return;
    }
    // Guard stack capacity before pushing so deep recursion cannot trigger a
    // Luau `L->top < L->stack_last` assertion abort.
    if unsafe { ffi::lua_checkstack(state, 2) } == 0 {
        return;
    }
    let top = unsafe { ffi::lua_gettop(state) };
    unsafe {
        ffi::lua_pushlightuserdata(state, key_ptr(&WATCHDOG_PTR_KEY));
        ffi::lua_rawget(state, ffi::LUA_REGISTRYINDEX);
        let ptr = ffi::lua_touserdata(state, -1) as *const Watchdog;
        ffi::lua_settop(state, top);
        if ptr.is_null() {
            return;
        }
        // SAFETY: the registry anchor keeps the owning `Arc<Watchdog>` alive
        // for the lifetime of the Lua state, including all cloned threads.
        let watchdog = &*ptr;
        let total = watchdog
            .count
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1);
        let should_raise = if watchdog.tripped.load(Ordering::Relaxed) {
            let remaining = watchdog.recovery.load(Ordering::Relaxed);
            if remaining == 0 {
                true
            } else {
                watchdog.recovery.fetch_sub(1, Ordering::Relaxed);
                false
            }
        } else if total > watchdog.limit {
            watchdog.tripped.store(true, Ordering::Relaxed);
            watchdog.recovery.store(RECOVERY_WINDOW, Ordering::Relaxed);
            true
        } else {
            false
        };
        if !should_raise {
            return;
        }
        let message = INSTRUCTION_BUDGET_ERROR;
        ffi::lua_pushlstring(state, message.as_ptr().cast(), message.len());
        ffi::lua_error(state);
    }
}

/// Owns the Rust handle to the per-state watchdog anchor.
pub(crate) struct WatchdogGuard {
    watchdog: Arc<Watchdog>,
}

impl WatchdogGuard {
    /// Attach a raw Luau interrupt callback that aborts after `limit` callbacks.
    pub(crate) fn attach(lua: &Lua, limit: u32) -> mlua::Result<Self> {
        let watchdog = Arc::new(Watchdog::new(limit));
        let ptr = Arc::as_ptr(&watchdog).cast_mut().cast::<c_void>();
        let keep_alive = Arc::clone(&watchdog);
        let anchor_function = lua.create_function(move |_, ()| -> mlua::Result<()> {
            let _ = keep_alive.limit;
            Ok(())
        })?;
        let mut installed = false;
        // SAFETY: `exec_raw` holds the Lua lock while exposing the raw state.
        // Its argument is the anchor function on the stack; the registry
        // entries keep the Arc alive and map the private key to its pointer.
        // A nil result is pushed for `exec_raw` to pop into `Value`.
        let _: Value = unsafe {
            lua.exec_raw(anchor_function, |state| {
                let base = ffi::lua_gettop(state);
                // Stack: [..., anchor_function].
                ffi::lua_pushlightuserdata(state, key_ptr(&WATCHDOG_ANCHOR_KEY));
                ffi::lua_pushvalue(state, -2);
                ffi::lua_rawset(state, ffi::LUA_REGISTRYINDEX);
                // Stack: [..., anchor_function].
                ffi::lua_pushlightuserdata(state, key_ptr(&WATCHDOG_PTR_KEY));
                ffi::lua_pushlightuserdata(state, ptr);
                ffi::lua_rawset(state, ffi::LUA_REGISTRYINDEX);
                let callbacks = ffi::lua_callbacks(state);
                if !callbacks.is_null() {
                    (*callbacks).interrupt = Some(interrupt);
                    installed = true;
                }
                ffi::lua_settop(state, base - 1);
                ffi::lua_pushnil(state);
            })
        }?;
        if !installed {
            return Err(mlua::Error::RuntimeError(
                "instruction watchdog callbacks unavailable".to_owned(),
            ));
        }
        Ok(Self { watchdog })
    }

    /// Reset the per-invocation instruction callback counter to zero.
    pub(crate) fn reset(&self) {
        self.watchdog.reset();
    }

    /// Number of interrupt callbacks consumed by the most recent invocation.
    pub(crate) fn last_instructions(&self) -> u32 {
        self.watchdog.last()
    }
}
