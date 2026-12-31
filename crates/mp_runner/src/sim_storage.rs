//! Headless storage directory loading, seeding, draining, and JSON dumping
//! for `game sim` (`--storage-dir`, `--storage-seed`, `--dump-storage`).

use std::path::Path;

use mp_platform::storage::StorageReply;
use mp_runtime::host_requests::drain_memory_storage;
use mp_runtime::{GameApp, StorageRequest};
use serde_json::{Map, Value};

use crate::host::RunnerError;

/// Parse repeatable `--storage-seed key=value` pairs.
pub(crate) fn parse_seeds(raw: &[&str]) -> Result<Vec<(String, Vec<u8>)>, RunnerError> {
    let mut out = Vec::with_capacity(raw.len());
    for entry in raw {
        let Some((key, val)) = entry.split_once('=') else {
            return Err(RunnerError::validation(format!(
                "invalid --storage-seed `{entry}`: expected key=value"
            )));
        };
        if key.is_empty() {
            return Err(RunnerError::validation(format!(
                "invalid --storage-seed `{entry}`: key must not be empty"
            )));
        }
        mp_platform::storage::validate_key(key)
            .map_err(|e| RunnerError::validation(format!("invalid storage key `{key}`: {e}")))?;
        out.push((key.to_owned(), val.as_bytes().to_vec()));
    }
    Ok(out)
}

/// Load existing slot files from `dir` (sorted deterministically, skipping
/// hidden and temporary files) into `app`'s in-memory storage, then apply
/// `seeds` as overrides.
pub(crate) fn load_into_app(
    app: &mut GameApp,
    dir: Option<&Path>,
    seeds: &[(String, Vec<u8>)],
) -> Result<(), RunnerError> {
    if let Some(dir) = dir
        && dir.exists()
    {
        if !dir.is_dir() {
            return Err(RunnerError::validation(format!(
                "--storage-dir `{}` is not a directory",
                dir.display()
            )));
        }
        let mut names = Vec::new();
        let entries = std::fs::read_dir(dir).map_err(|e| {
            RunnerError::asset(format!("could not read storage dir {}: {e}", dir.display()))
        })?;
        for entry in entries {
            let entry = entry.map_err(|e| {
                RunnerError::asset(format!(
                    "could not read storage entry in {}: {e}",
                    dir.display()
                ))
            })?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.') || name.ends_with(".tmp") {
                continue;
            }
            if mp_platform::storage::validate_key(name).is_ok() {
                names.push(name.to_owned());
            }
        }
        names.sort();
        for key in names {
            let path = dir.join(&key);
            let bytes = std::fs::read(&path).map_err(|e| {
                RunnerError::asset(format!(
                    "could not read storage slot {}: {e}",
                    path.display()
                ))
            })?;
            app.storage_mut().set(&key, &bytes).map_err(|e| {
                RunnerError::asset(format!("could not load storage slot `{key}`: {e}"))
            })?;
        }
    }
    for (key, value) in seeds {
        app.storage_mut().set(key, value).map_err(|e| {
            RunnerError::validation(format!("could not seed storage key `{key}`: {e}"))
        })?;
    }
    Ok(())
}

/// Drain pending [`StorageRequest`]s into `app.storage_mut()` and persist
/// mutations atomically to `dir` when provided.
pub(crate) fn drain_and_persist(app: &mut GameApp, dir: Option<&Path>) -> Result<(), RunnerError> {
    let Some(dir) = dir else {
        drain_memory_storage(app);
        return Ok(());
    };
    let pending: Vec<StorageRequest> = app.take_storage_requests().collect();
    if pending.is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(dir).map_err(|e| {
        RunnerError::asset(format!(
            "could not create storage dir {}: {e}",
            dir.display()
        ))
    })?;
    for req in pending {
        let reply = match req {
            StorageRequest::Read { key } => match app.storage().read(&key) {
                Ok(value) => StorageReply::Value { key, value },
                Err(error) => error_reply(Some(key), error),
            },
            StorageRequest::Save { key, value } => match app.storage_mut().set(&key, &value) {
                Ok(()) => {
                    write_atomic(dir, &key, &value)?;
                    StorageReply::Written { key }
                }
                Err(error) => error_reply(Some(key), error),
            },
            StorageRequest::Delete { key } => match app.storage_mut().remove(&key) {
                Ok(()) => {
                    let target = dir.join(&key);
                    if target.exists() {
                        std::fs::remove_file(&target).map_err(|e| {
                            RunnerError::asset(format!(
                                "could not delete storage slot {}: {e}",
                                target.display()
                            ))
                        })?;
                    }
                    StorageReply::Deleted { key }
                }
                Err(error) => error_reply(Some(key), error),
            },
            StorageRequest::List => StorageReply::Keys(app.storage().keys()),
            StorageRequest::Flush => StorageReply::Flushed,
        };
        app.apply_storage_reply(reply);
    }
    Ok(())
}

/// Write a storage slot atomically using a sibling temporary file + rename.
pub(crate) fn write_atomic(dir: &Path, key: &str, value: &[u8]) -> Result<(), RunnerError> {
    let target = dir.join(key);
    let tmp = dir.join(format!(".{key}.{}.tmp", std::process::id()));
    std::fs::write(&tmp, value).map_err(|e| {
        RunnerError::asset(format!("could not write temp slot {}: {e}", tmp.display()))
    })?;
    std::fs::rename(&tmp, &target).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        RunnerError::asset(format!(
            "could not rename storage slot {} -> {}: {e}",
            tmp.display(),
            target.display()
        ))
    })
}

/// Serialize `app`'s storage into a deterministically ordered JSON object.
pub(crate) fn dump_json(app: &GameApp) -> Value {
    let mut map = Map::new();
    let mut keys = app.storage().keys();
    keys.sort();
    for key in keys {
        if let Some(bytes) = app.storage().get(&key) {
            let text = String::from_utf8_lossy(bytes).into_owned();
            map.insert(key, Value::String(text));
        }
    }
    Value::Object(map)
}

fn error_reply(key: Option<String>, error: mp_platform::storage::StorageError) -> StorageReply {
    match error {
        mp_platform::storage::StorageError::NotFound => {
            key.map_or(StorageReply::Invalid, |key| StorageReply::Missing { key })
        }
        other => StorageReply::Failed {
            key,
            reason: other.to_string(),
        },
    }
}
