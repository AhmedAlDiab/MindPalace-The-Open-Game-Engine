//! Fixed-argument operations that must not allocate mlua string references.
//! Only this module sees the callback pointer. String borrows are tied to a
//! local read-only stack view, never stored or returned to the VM.

use std::ffi::c_int;

use mlua::{Lua, Table, Value, ffi};
use mp_runtime::GameApp;

use super::args::{exact_id, scoped, strict_f32, unit_channel};
use super::{audio, scenes, storage};

#[derive(Clone, Copy)]
enum Op {
    PlaySfx,
    PlayNote,
    SceneLoad,
    ScenePush,
    ScenePop,
    StorageSet,
    StorageSave,
    StorageLoad,
    StorageDelete,
    Frame,
    CreateBadge,
    Remove,
    Text,
    Visible,
    Toggle,
    Slider,
    Disabled,
    Color,
    KeyDown,
    KeyJustPressed,
    WidgetId,
    PlaytestState,
}

impl Op {
    const fn verb_name(self) -> &'static str {
        match self {
            Self::PlaySfx => "play_sfx",
            Self::PlayNote => "play_note",
            Self::SceneLoad => "scene_load",
            Self::ScenePush => "scene_push",
            Self::ScenePop => "scene_pop",
            Self::StorageSet => "storage_set",
            Self::StorageSave => "storage_save",
            Self::StorageLoad => "storage_load",
            Self::StorageDelete => "storage_delete",
            Self::Frame => "set_frame",
            Self::CreateBadge => "ui_create_badge",
            Self::Remove => "ui_remove",
            Self::Text => "ui_text",
            Self::Visible => "ui_visible",
            Self::Toggle => "ui_toggle",
            Self::Slider => "ui_slider",
            Self::Disabled => "ui_disabled",
            Self::Color => "ui_color",
            Self::KeyDown => "key_down",
            Self::KeyJustPressed => "key_just_pressed",
            Self::WidgetId => "ui_widget_id",
            Self::PlaytestState => "playtest_state",
        }
    }
}

enum Reply {
    Bool(bool),
    Handle(Option<u64>),
}

pub(super) struct Stack(*mut ffi::lua_State);

impl Stack {
    pub(super) fn from_state(state: *mut ffi::lua_State) -> Self {
        Self(state)
    }

    pub(super) fn arity(&self) -> c_int {
        // SAFETY: the callback has not pushed any results yet.
        unsafe { ffi::lua_gettop(self.0) }
    }

    pub(super) fn omitted(&self, index: c_int) -> bool {
        // SAFETY: read-only tag check; missing and nil both request defaults.
        index > self.arity() || unsafe { ffi::lua_type(self.0, index) == ffi::LUA_TNIL }
    }

    pub(super) fn legacy_number(&self, index: c_int) -> Option<f64> {
        // SAFETY: Luau numeric conversion reads only the fixed argument slot
        // and never invokes metamethods, including for numeric strings.
        let mut valid = 0;
        let n = unsafe { ffi::lua_tonumberx(self.0, index, &mut valid) };
        (valid != 0).then_some(n)
    }

    pub(super) fn string(&self, index: c_int) -> Option<&str> {
        // SAFETY: only positive fixed argument slots are read. The exact
        // string check prevents coercion. Immutable bytes stay rooted until
        // the callback returns; no stack writes or Lua execution during use.
        unsafe {
            if ffi::lua_type(self.0, index) != ffi::LUA_TSTRING {
                return None;
            }
            let mut len = 0;
            let ptr = ffi::lua_tolstring(self.0, index, &mut len);
            if ptr.is_null() || len > isize::MAX as usize {
                return None;
            }
            std::str::from_utf8(std::slice::from_raw_parts(ptr.cast::<u8>(), len)).ok()
        }
    }

    pub(super) fn number(&self, index: c_int) -> Option<Value> {
        // SAFETY: exact type test, then a non-coercing read of the same slot.
        unsafe {
            (ffi::lua_type(self.0, index) == ffi::LUA_TNUMBER)
                .then(|| Value::Number(ffi::lua_tonumber(self.0, index)))
        }
    }

    fn boolean(&self) -> Option<bool> {
        // SAFETY: read-only type check on the second argument.
        (unsafe { ffi::lua_type(self.0, 2) } == ffi::LUA_TBOOLEAN).then(|| self.truthy())
    }

    fn truthy(&self) -> bool {
        // SAFETY: read-only Lua truthiness; missing and nil are both false.
        unsafe { ffi::lua_toboolean(self.0, 2) != 0 }
    }

    fn dispatch(&self, op: Op) -> mlua::Result<Reply> {
        // `scoped` checks the scope before any argument read, and hides the
        // app during host work. Only scalar results can outlive these borrows.
        let strings = || Some((self.string(1)?, self.string(2)?));
        let flag = || Some((self.string(1)?, self.boolean()?));
        let changed = match op {
            Op::PlaySfx => audio::play_sfx(self),
            Op::PlayNote => audio::play_note(self),
            Op::SceneLoad => scoped(|| scenes::path(self), GameApp::script_scene_load),
            Op::ScenePush => scoped(|| scenes::path(self), GameApp::script_scene_push),
            Op::ScenePop => scoped(
                || (self.arity() == 0).then_some(()),
                |app, ()| app.pop_scene(),
            ),
            Op::StorageSet => scoped(|| (self.arity() == 2).then(strings).flatten(), storage::set),
            Op::StorageSave => scoped(
                || (self.arity() == 2).then(strings).flatten(),
                storage::save,
            ),
            Op::StorageLoad => scoped(
                || (self.arity() == 1).then(|| self.string(1)).flatten(),
                storage::load,
            ),
            Op::StorageDelete => scoped(
                || (self.arity() == 1).then(|| self.string(1)).flatten(),
                storage::delete,
            ),
            Op::Frame => scoped(
                || Some((exact_id(self.number(1)?)?, self.string(2)?)),
                |app, (id, frame)| app.set_sprite_frame(id, frame),
            ),
            Op::CreateBadge => {
                return scoped(strings, |app, (name, label)| {
                    app.ui_create_badge(name, label)
                })
                .map(Reply::Handle);
            }
            Op::Remove => scoped(
                || exact_id(self.number(1)?),
                |app, handle| app.ui_remove(handle.0),
            ),
            Op::Text => scoped(strings, |app, (name, text)| {
                if !app.ui_has_widget(name) {
                    return false;
                }
                if text.len() > mp_schema::MAX_UI_LABEL_BYTES {
                    crate::bridge::warn_truncation_if_active(
                        b"warn: mp.ui_text truncated label (>96 bytes)",
                    );
                }
                app.ui_set_label(name, text)
            }),
            Op::Visible => scoped(flag, |app, (name, visible)| {
                app.ui_set_visible(name, visible)
            }),
            Op::Toggle => scoped(flag, |app, (name, on)| app.ui_set_toggle(name, on)),
            Op::Slider => scoped(
                || Some((self.string(1)?, strict_f32(self.number(2)?)?)),
                |app, (name, value)| app.ui_set_slider(name, value),
            ),
            Op::Disabled => scoped(flag, |app, (name, disabled)| {
                app.ui_set_disabled(name, disabled)
            }),
            Op::Color => scoped(
                || {
                    let rgba = [
                        unit_channel(self.number(2)?)?,
                        unit_channel(self.number(3)?)?,
                        unit_channel(self.number(4)?)?,
                        unit_channel(self.number(5)?)?,
                    ];
                    Some((self.string(1)?, rgba))
                },
                |app, (name, rgba)| {
                    if name.is_empty() || name.len() > mp_schema::MAX_WIDGET_NAME_BYTES {
                        return false;
                    }
                    let is_image = app
                        .scene()
                        .ui
                        .as_ref()
                        .is_some_and(|doc| widget_has_named_image(&doc.root, name));
                    if !is_image {
                        app.ui_mutations_mut().note_dropped();
                        return false;
                    }
                    app.ui_set_color(name, rgba)
                },
            ),
            Op::KeyDown => scoped(
                || (self.arity() == 1).then(|| self.string(1)).flatten(),
                |app, code| app.is_key_down(code),
            ),
            Op::KeyJustPressed => scoped(
                || (self.arity() == 1).then(|| self.string(1)).flatten(),
                |app, code| app.is_key_just_pressed(code),
            ),
            Op::WidgetId => {
                return scoped(
                    || self.string(1),
                    |app, name| app.ui_widget_id(name).map(u64::from),
                )
                .map(Reply::Handle);
            }
            Op::PlaytestState => scoped(
                || {
                    let outcome = self.string(1)?;
                    let metric = if self.omitted(2) {
                        None
                    } else {
                        Some(strict_f32(self.number(2)?)?)
                    };
                    Some((outcome, metric))
                },
                |app, (outcome, metric)| app.set_playtest_state(outcome, metric),
            ),
        }?;
        Ok(Reply::Bool(changed))
    }
}

// SAFETY: called only by the registered callbacks with their current state.
unsafe fn invoke(state: *mut ffi::lua_State, op: Op) -> c_int {
    let verb = op.verb_name();
    let error = match std::panic::catch_unwind(|| Stack(state).dispatch(op)) {
        Ok(Ok(reply)) => {
            // SAFETY: the stack view and app borrow have ended. The callback
            // has space for one scalar result; handles are exact Luau numbers.
            unsafe {
                match reply {
                    Reply::Bool(value) => ffi::lua_pushboolean(state, c_int::from(value)),
                    Reply::Handle(Some(id)) => ffi::lua_pushnumber(state, id as f64),
                    Reply::Handle(None) => ffi::lua_pushnil(state),
                }
            }
            return 1;
        }
        Ok(Err(err)) => super::stack_err::format_error(verb, &err),
        Err(_) => c"bridge host panic".to_owned(),
    };
    // SAFETY: copy the message into Luau and drop `error` before raising so no
    // Rust heap allocation, string reference, or host borrow crosses `lua_error`.
    let bytes = error.as_bytes();
    unsafe {
        ffi::lua_pushlstring(state, bytes.as_ptr().cast(), bytes.len());
    }
    drop(error);
    unsafe { ffi::lua_error(state) }
}

macro_rules! bind {
    ($lua:ident, $mp:ident, $name:literal, $op:ident) => {{
        unsafe extern "C-unwind" fn callback(state: *mut ffi::lua_State) -> c_int {
            // SAFETY: Luau supplies the active stack for this invocation only.
            unsafe { invoke(state, Op::$op) }
        }
        // SAFETY: each callback pushes one scalar or raises after cleanup.
        $mp.set($name, unsafe { $lua.create_c_function(callback) }?)?;
    }};
}

pub(crate) fn bind_audio(lua: &Lua, mp: &Table) -> mlua::Result<()> {
    bind!(lua, mp, "play_sfx", PlaySfx);
    bind!(lua, mp, "play_note", PlayNote);
    Ok(())
}

pub(super) fn bind_frame(lua: &Lua, mp: &Table) -> mlua::Result<()> {
    bind!(lua, mp, "set_frame", Frame);
    Ok(())
}

pub(super) fn bind_scenes(lua: &Lua, mp: &Table) -> mlua::Result<()> {
    bind!(lua, mp, "scene_load", SceneLoad);
    bind!(lua, mp, "scene_push", ScenePush);
    bind!(lua, mp, "scene_pop", ScenePop);
    Ok(())
}

pub(super) fn bind_storage_callbacks(
    lua: &Lua,
    mp: &Table,
    reader: mlua::Function,
    scratch: mlua::Buffer,
) -> mlua::Result<()> {
    // SAFETY: exec_raw protects closure allocation. Its two arguments become
    // private upvalues, not globals or pointers into a Rust stack frame.
    let get: mlua::Function = unsafe {
        lua.exec_raw((reader, scratch), |state| {
            ffi::lua_pushcclosurek(state, storage_get, c"storage_get".as_ptr(), 2, None);
        })?
    };
    mp.set("storage_get", get)?;
    let flushed = lua.create_string("flushed")?;
    let empty = lua.create_string("")?;
    let storage_poll_fn = lua.create_function(move |lua, args: mlua::MultiValue| {
        let reply = scoped(
            || args.is_empty().then_some(()),
            |app, ()| storage::poll(app),
        )?;
        Ok(match reply {
            Some((status, key, detail)) => (
                Some(if status == "flushed" {
                    flushed.clone()
                } else {
                    lua.create_string(status)?
                }),
                Some(if key.is_empty() {
                    empty.clone()
                } else {
                    lua.create_string(key)?
                }),
                detail,
            ),
            None => (None, None, None),
        })
    })?;
    mp.set("storage_poll", storage_poll_fn)?;
    mp.set(
        "storage_flush",
        lua.create_function(|_, args: mlua::MultiValue| {
            scoped(
                || args.is_empty().then_some(()),
                |app, ()| app.request_script_storage_flush(),
            )
        })?,
    )?;
    bind!(lua, mp, "storage_set", StorageSet);
    bind!(lua, mp, "storage_save", StorageSave);
    bind!(lua, mp, "storage_load", StorageLoad);
    bind!(lua, mp, "storage_delete", StorageDelete);
    Ok(())
}

unsafe extern "C-unwind" fn storage_get(state: *mut ffi::lua_State) -> c_int {
    let mut out = [0; storage::MAX_VALUE_BYTES];
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let stack = Stack(state);
        scoped(
            || (stack.arity() == 1).then(|| stack.string(1)).flatten(),
            |app, key| storage::get(app, key, &mut out),
        )
    }))
    .map_err(|_| c"bridge host panic".to_owned())
    .and_then(|read| read.map_err(|err| super::stack_err::format_error("storage_get", &err)));
    let error = match result {
        Ok(Some(len)) => {
            // SAFETY: no host borrow or stack argument remains live. Copy into
            // the rooted, fixed-size private buffer before calling Luau. Only
            // the native reader allocates the string, inside lua_pcall, so OOM
            // never unwinds through the Rust copy or the dispatch closure.
            unsafe {
                ffi::lua_pushvalue(state, ffi::lua_upvalueindex(1));
                ffi::lua_pushvalue(state, ffi::lua_upvalueindex(2));
                let mut capacity = 0;
                let dst = ffi::lua_tobuffer(state, -1, &mut capacity);
                if dst.is_null() || capacity < len {
                    ffi::lua_pushnil(state);
                    return 1;
                }
                std::ptr::copy_nonoverlapping(out.as_ptr(), dst.cast(), len);
                ffi::lua_pushnumber(state, 0.0);
                ffi::lua_pushnumber(state, len as f64);
                if ffi::lua_pcall(state, 3, 1, 0) != ffi::LUA_OK {
                    ffi::lua_error(state);
                }
            }
            return 1;
        }
        Ok(None) => {
            // SAFETY: one scalar result fits in the callback's reserved space.
            unsafe { ffi::lua_pushnil(state) };
            return 1;
        }
        Err(error) => error,
    };
    // SAFETY: copy message and drop `error` before transferring control to Lua.
    let bytes = error.as_bytes();
    unsafe {
        ffi::lua_pushlstring(state, bytes.as_ptr().cast(), bytes.len());
    }
    drop(error);
    unsafe { ffi::lua_error(state) }
}

pub(super) fn bind_script_ops(lua: &Lua, mp: &Table) -> mlua::Result<()> {
    bind!(lua, mp, "is_key_just_pressed", KeyJustPressed);
    bind!(lua, mp, "ui_widget_id", WidgetId);
    bind!(lua, mp, "playtest_state", PlaytestState);
    Ok(())
}

pub(crate) fn bind_hud(lua: &Lua, mp: &Table) -> mlua::Result<()> {
    bind!(lua, mp, "ui_create_badge", CreateBadge);
    bind!(lua, mp, "ui_remove", Remove);
    bind!(lua, mp, "ui_text", Text);
    bind!(lua, mp, "ui_visible", Visible);
    bind!(lua, mp, "ui_toggle", Toggle);
    bind!(lua, mp, "ui_slider", Slider);
    bind!(lua, mp, "ui_disabled", Disabled);
    bind!(lua, mp, "ui_color", Color);
    bind!(lua, mp, "key_down", KeyDown);
    bind!(lua, mp, "key_just_pressed", KeyJustPressed);
    let scratch = lua.create_table_with_capacity(mp_runtime::keyboard::MAX_KEYS, 0)?;
    // SAFETY: exec_raw protects closure creation; the scratch table becomes
    // a private upvalue so steady-state calls allocate zero Rust heap bytes.
    let keys_fn: mlua::Function = unsafe {
        lua.exec_raw(scratch, |state| {
            ffi::lua_pushcclosurek(state, keys_pressed, c"keys_pressed".as_ptr(), 1, None);
        })?
    };
    mp.set("keys_pressed", keys_fn)?;
    Ok(())
}

unsafe extern "C-unwind" fn keys_pressed(state: *mut ffi::lua_State) -> c_int {
    let mut bufs = [[0u8; mp_runtime::keyboard::MAX_KEY_LEN]; mp_runtime::keyboard::MAX_KEYS];
    let mut lens = [0usize; mp_runtime::keyboard::MAX_KEYS];
    let mut count = 0usize;
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let stack = Stack(state);
        scoped(
            || (stack.arity() == 0).then_some(()),
            |app, ()| {
                for code in app.keys_pressed() {
                    if count >= mp_runtime::keyboard::MAX_KEYS {
                        break;
                    }
                    let n = code.len().min(mp_runtime::keyboard::MAX_KEY_LEN);
                    bufs[count][..n].copy_from_slice(&code.as_bytes()[..n]);
                    lens[count] = n;
                    count += 1;
                }
            },
        )
    }))
    .map_err(|_| c"bridge host panic".to_owned())
    .and_then(|res| res.map_err(|err| super::stack_err::format_error("keys_pressed", &err)));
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

fn widget_has_named_image(widget: &mp_schema::WidgetDef, name: &str) -> bool {
    use mp_schema::WidgetDef;
    match widget {
        WidgetDef::Image(img) => img.name.as_deref() == Some(name),
        WidgetDef::Stack(s) => s.children.iter().any(|c| widget_has_named_image(c, name)),
        WidgetDef::GridLayout(g) => g.children.iter().any(|c| widget_has_named_image(c, name)),
        WidgetDef::Scroll(s) => s.children.iter().any(|c| widget_has_named_image(c, name)),
        WidgetDef::Modal(m) => m.children.iter().any(|c| widget_has_named_image(c, name)),
        _ => false,
    }
}
