//! Runtime-backed Lua bindings for keyboard edges, UI text lookup and raw
//! fixed-buffer bridge verbs.

use std::ffi::c_int;

use mlua::{Lua, Table, ffi};

use super::args::scoped;
use super::stack::Stack;
use super::stack_err::format_error;

pub(super) fn bind_script_api(lua: &Lua, mp: &Table) -> mlua::Result<()> {
    super::stack::bind_script_ops(lua, mp)?;
    bind_keys_just_pressed(lua, mp)?;
    bind_ui_get_text(lua, mp)
}

fn bind_keys_just_pressed(lua: &Lua, mp: &Table) -> mlua::Result<()> {
    let scratch = lua.create_table_with_capacity(mp_runtime::keyboard::MAX_KEYS, 0)?;
    // SAFETY: exec_raw protects closure creation; the scratch table becomes a
    // private upvalue so steady-state calls allocate zero Rust heap bytes.
    let keys_fn: mlua::Function = unsafe {
        lua.exec_raw(scratch, |state| {
            ffi::lua_pushcclosurek(
                state,
                keys_just_pressed,
                c"keys_just_pressed".as_ptr(),
                1,
                None,
            );
        })?
    };
    mp.set("keys_just_pressed", keys_fn)
}

fn bind_ui_get_text(lua: &Lua, mp: &Table) -> mlua::Result<()> {
    // SAFETY: the callback owns its fixed output buffer and cleans up errors
    // before calling `lua_error`.
    let get_text: mlua::Function = unsafe { lua.create_c_function(ui_get_text)? };
    mp.set("ui_get_text", get_text)
}

unsafe extern "C-unwind" fn keys_just_pressed(state: *mut ffi::lua_State) -> c_int {
    const MAX_KEYS: usize = mp_runtime::keyboard::MAX_KEYS;
    const MAX_KEY_LEN: usize = mp_runtime::keyboard::MAX_KEY_LEN;
    let mut bufs = [[0u8; MAX_KEY_LEN]; MAX_KEYS];
    let mut lens = [0usize; MAX_KEYS];
    let mut count = 0usize;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let stack = Stack::from_state(state);
        scoped(
            || (stack.arity() == 0).then_some(()),
            |app, ()| {
                for code in app.keys_just_pressed() {
                    if count >= MAX_KEYS {
                        break;
                    }
                    let bytes = code.as_bytes();
                    let n = bytes.len().min(MAX_KEY_LEN);
                    bufs[count][..n].copy_from_slice(&bytes[..n]);
                    lens[count] = n;
                    count += 1;
                }
            },
        )
    }))
    .map_err(|_| c"bridge host panic".to_owned())
    .and_then(|res| res.map_err(|err| format_error("keys_just_pressed", &err)));
    match result {
        Ok(()) => {
            // SAFETY: no host borrow remains live; upvalue 1 is our private
            // pre-sized scratch table. Clear trailing slots and fill 1..=count.
            unsafe {
                ffi::lua_pushvalue(state, ffi::lua_upvalueindex(1));
                let prev = ffi::lua_objlen(state, -1) as usize;
                for i in 0..count {
                    let bytes = &bufs[i][..lens[i]];
                    ffi::lua_pushlstring(state, bytes.as_ptr().cast(), bytes.len());
                    ffi::lua_rawseti(state, -2, (i + 1) as ffi::lua_Integer);
                }
                for i in count..prev {
                    ffi::lua_pushnil(state);
                    ffi::lua_rawseti(state, -2, (i + 1) as ffi::lua_Integer);
                }
            }
            1
        }
        Err(error) => {
            let bytes = error.as_bytes();
            // SAFETY: copy message and drop `error` before calling `lua_error`.
            unsafe {
                ffi::lua_pushlstring(state, bytes.as_ptr().cast(), bytes.len());
            }
            drop(error);
            unsafe { ffi::lua_error(state) }
        }
    }
}

unsafe extern "C-unwind" fn ui_get_text(state: *mut ffi::lua_State) -> c_int {
    let mut buf = [0u8; mp_schema::MAX_UI_LABEL_BYTES];
    let mut len = 0usize;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let stack = Stack::from_state(state);
        scoped(
            || stack.string(1),
            |app, name| {
                let Some(text) = app.ui_get_text(name) else {
                    return false;
                };
                let bytes = text.as_bytes();
                if bytes.len() > buf.len() {
                    return false;
                }
                buf[..bytes.len()].copy_from_slice(bytes);
                len = bytes.len();
                true
            },
        )
    }))
    .map_err(|_| c"bridge host panic".to_owned())
    .and_then(|res| res.map_err(|err| format_error("ui_get_text", &err)));
    let error = match result {
        Ok(true) => {
            // SAFETY: no host borrow remains live; copy the fixed buffer into
            // a new Lua string after the app scope has ended.
            unsafe {
                ffi::lua_pushlstring(state, buf.as_ptr().cast(), len);
            }
            return 1;
        }
        Ok(false) => {
            // SAFETY: one scalar nil result fits in the callback's reserved space.
            unsafe { ffi::lua_pushnil(state) };
            return 1;
        }
        Err(error) => error,
    };
    let bytes = error.as_bytes();
    // SAFETY: copy message and drop `error` before calling `lua_error`.
    unsafe {
        ffi::lua_pushlstring(state, bytes.as_ptr().cast(), bytes.len());
    }
    drop(error);
    unsafe { ffi::lua_error(state) }
}
