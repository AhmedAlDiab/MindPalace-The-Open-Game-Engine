//! Scoped flat access to the app's deterministic in-memory script storage.

use mlua::{Lua, Table};
use mp_platform::storage::{MAX_KEY_LEN, validate_key};
use mp_runtime::{GameApp, StorageRequest};

use super::stack;

const PREFIX: &[u8] = b"script.";
/// Maximum user-facing script storage key length (`MAX_KEY_LEN - "script.".len()` = 57 bytes)
/// so the namespaced `"script.<key>"` key always fits within `mp_platform::storage::MAX_KEY_LEN`.
pub(super) const MAX_SCRIPT_KEY_LEN: usize = MAX_KEY_LEN - PREFIX.len();
pub(super) const MAX_VALUE_BYTES: usize = 4096;

/// Build a validated namespaced key without allocating.
fn storage_key<'a>(key: &str, bytes: &'a mut [u8; MAX_KEY_LEN]) -> Option<&'a str> {
    if key.len() > MAX_SCRIPT_KEY_LEN || validate_key(key).is_err() {
        return None;
    }
    let end = PREFIX.len() + key.len();
    bytes[..PREFIX.len()].copy_from_slice(PREFIX);
    bytes[PREFIX.len()..end].copy_from_slice(key.as_bytes());
    let full = std::str::from_utf8(&bytes[..end]).ok()?;
    validate_key(full).ok()?;
    Some(full)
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

/// Write to session RAM and enqueue a persistent host `Save` request.
/// Rolls back the optimistic RAM write if the host request queue is full.
pub(super) fn save(app: &mut GameApp, (key, value): (&str, &str)) -> bool {
    let mut bytes = [0; 64];
    let Some(key) = storage_key(key, &mut bytes) else {
        return false;
    };
    if value.len() > MAX_VALUE_BYTES {
        return false;
    }
    let prev = app.storage().get(key).map(|v| v.to_vec());
    if app.storage_mut().set(key, value.as_bytes()).is_err() {
        return false;
    }
    if app.request_storage(StorageRequest::Save {
        key: key.to_owned(),
        value: value.as_bytes().to_vec(),
    }) {
        true
    } else {
        match prev {
            Some(old) => {
                let _ = app.storage_mut().set(key, &old);
            }
            None => {
                let _ = app.storage_mut().remove(key);
            }
        }
        false
    }
}

/// Enqueue a persistent host `Read` request; replies populate `mp.storage_get`.
pub(super) fn load(app: &mut GameApp, key: &str) -> bool {
    let mut bytes = [0; 64];
    let Some(key) = storage_key(key, &mut bytes) else {
        return false;
    };
    app.request_storage(StorageRequest::Read {
        key: key.to_owned(),
    })
}

/// Remove from session RAM and enqueue a persistent host `Delete` request.
/// Rolls back the optimistic RAM removal if the host request queue is full.
pub(super) fn delete(app: &mut GameApp, key: &str) -> bool {
    let mut bytes = [0; 64];
    let Some(key) = storage_key(key, &mut bytes) else {
        return false;
    };
    let prev = app.storage().get(key).map(|v| v.to_vec());
    if app.storage_mut().remove(key).is_err() {
        return false;
    }
    if app.request_storage(StorageRequest::Delete {
        key: key.to_owned(),
    }) {
        true
    } else {
        if let Some(old) = prev {
            let _ = app.storage_mut().set(key, &old);
        }
        false
    }
}

/// Drain the next script-keyed or script-flush reply as `(status, key, detail)`.
pub(super) fn poll(app: &mut GameApp) -> Option<(&'static str, String, Option<String>)> {
    use mp_platform::storage::StorageReply;
    let strip = |key: &str| key.strip_prefix("script.").unwrap_or(key).to_owned();
    app.take_script_storage_reply().map(|reply| match reply {
        StorageReply::Written { key } => ("written", strip(&key), None),
        StorageReply::Value { key, .. } => ("value", strip(&key), None),
        StorageReply::Missing { key } => ("missing", strip(&key), None),
        StorageReply::Deleted { key } => ("deleted", strip(&key), None),
        StorageReply::Corrupted { key } => ("corrupted", strip(&key), None),
        StorageReply::BadPayload { key } => (
            "bad_payload",
            key.as_deref().map(strip).unwrap_or_default(),
            None,
        ),
        StorageReply::Failed { key, reason } => (
            "failed",
            key.as_deref().map(strip).unwrap_or_default(),
            Some(reason),
        ),
        StorageReply::Flushed => ("flushed", String::new(), None),
        StorageReply::Keys(_) | StorageReply::ListFailed | StorageReply::Invalid => {
            ("invalid", String::new(), None)
        }
    })
}

/// Install app-scoped `mp.storage_get`, `mp.storage_set`, `mp.storage_save`,
/// `mp.storage_load`, `mp.storage_delete`, `mp.storage_flush`, and `mp.storage_poll`.
pub(super) fn bind_storage(lua: &Lua, mp: &Table) -> mlua::Result<()> {
    // Capture the native reader before sandbox code can replace any globals.
    let buffer: Table = lua.globals().get("buffer")?;
    let reader: mlua::Function = buffer.get("readstring")?;
    let scratch = lua.create_buffer([0u8; MAX_VALUE_BYTES])?;
    stack::bind_storage_callbacks(lua, mp, reader, scratch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_key_budget_matches_platform_max_key_len() {
        assert_eq!(MAX_SCRIPT_KEY_LEN, MAX_KEY_LEN - PREFIX.len());
        let mut buf = [0u8; MAX_KEY_LEN];
        let max_key = "a".repeat(MAX_SCRIPT_KEY_LEN);
        let full = storage_key(&max_key, &mut buf).expect("max script key must fit");
        assert_eq!(full.len(), MAX_KEY_LEN);
        assert!(full.starts_with("script."));
        assert_eq!(validate_key(full), Ok(()));

        let too_long = "a".repeat(MAX_SCRIPT_KEY_LEN + 1);
        assert_eq!(storage_key(&too_long, &mut buf), None);
    }
}
