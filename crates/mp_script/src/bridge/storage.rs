//! Scoped flat access to the app's deterministic in-memory script storage.

use mlua::{Lua, Table};
use mp_platform::storage::validate_key;
use mp_runtime::GameApp;

use super::stack;

const PREFIX: &[u8] = b"script.";
pub(super) const MAX_VALUE_BYTES: usize = 4096;

/// Build a validated namespaced key without allocating.
fn storage_key<'a>(key: &str, bytes: &'a mut [u8; 64]) -> Option<&'a str> {
    if key.len() > bytes.len() - PREFIX.len() || validate_key(key).is_err() {
        return None;
    }
    let end = PREFIX.len() + key.len();
    bytes[..PREFIX.len()].copy_from_slice(PREFIX);
    bytes[PREFIX.len()..end].copy_from_slice(key.as_bytes());
    std::str::from_utf8(&bytes[..end]).ok()
}

pub(super) fn get(app: &GameApp, key: &str, out: &mut [u8; MAX_VALUE_BYTES]) -> Option<usize> {
    let mut bytes = [0; 64];
    let value = app.storage().get(storage_key(key, &mut bytes)?)?;
    let dst = out.get_mut(..value.len())?;
    std::str::from_utf8(value).ok()?;
    dst.copy_from_slice(value);
    Some(value.len())
}

pub(super) fn set(app: &mut GameApp, (key, value): (&str, &str)) -> bool {
    let mut bytes = [0; 64];
    let Some(key) = storage_key(key, &mut bytes) else {
        return false;
    };
    value.len() <= MAX_VALUE_BYTES && app.storage_mut().set(key, value.as_bytes()).is_ok()
}

/// Install app-scoped `mp.storage_get` and `mp.storage_set`.
pub(super) fn bind_storage(lua: &Lua, mp: &Table) -> mlua::Result<()> {
    // Capture the native reader before sandbox code can replace any globals.
    let buffer: Table = lua.globals().get("buffer")?;
    let reader: mlua::Function = buffer.get("readstring")?;
    let scratch = lua.create_buffer([0u8; MAX_VALUE_BYTES])?;
    stack::bind_storage_callbacks(lua, mp, reader, scratch)
}
