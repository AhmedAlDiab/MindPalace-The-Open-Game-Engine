//! Disk-backed `mp_platform::StorageService` for desktop hosts.
//!
//! Wraps [`FileStorage`] (atomic temp-fsync-rename) and queues wire-compatible
//! [`PlatformEvent::StorageEvent`] JSON replies matching
//! `mp_platform::storage::decode_reply` without adding external dependencies.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Mutex;

use mp_platform::storage::{StorageError, SyncStorage, to_hex};
use mp_platform::{PlatformEvent, StorageService};
use mp_runtime::host_requests::MAX_STORAGE_REPLIES;

use crate::storage::FileStorage;

/// Asynchronous-shaped desktop `StorageService` backed by [`FileStorage`].
pub struct DesktopStorageService {
    storage: FileStorage,
    events: Mutex<VecDeque<PlatformEvent>>,
}

impl DesktopStorageService {
    /// Create a new instance.
    pub fn new(storage: FileStorage) -> Self {
        Self {
            storage,
            events: Mutex::new(VecDeque::new()),
        }
    }

    /// File storage.
    pub fn file_storage(&self) -> &FileStorage {
        &self.storage
    }

    /// Pop the oldest queued storage reply event, if any.
    pub fn poll_event(&self) -> Option<PlatformEvent> {
        self.events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .pop_front()
    }

    /// Completions already owed app reply slots before dispatching new requests.
    pub(crate) fn pending_event_count(&self) -> usize {
        self.events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .len()
    }

    /// Remove one fixed-size FIFO snapshot without consuming later completions.
    pub(crate) fn take_event_batch(
        &self,
        limit: usize,
    ) -> [Option<PlatformEvent>; MAX_STORAGE_REPLIES] {
        let mut events = self
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let count = limit.min(events.len());
        std::array::from_fn(|index| {
            if index < count {
                events.pop_front()
            } else {
                None
            }
        })
    }

    fn push_raw(&self, json: String) {
        self.events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .push_back(PlatformEvent::StorageEvent(json.into_bytes()));
    }

    fn push_error(&self, key: Option<&str>, error: StorageError) {
        let payload = match error {
            StorageError::NotFound => format!(
                r#"{{"key":{},"missing":true}}"#,
                json_str(key.unwrap_or_default())
            ),
            StorageError::InvalidKey(_) => match key {
                Some(k) => format!(r#"{{"error":"bad_payload","key":{}}}"#, json_str(k)),
                None => r#"{"error":"bad_payload"}"#.to_owned(),
            },
            StorageError::CorruptedOrInvalidated => format!(
                r#"{{"key":{},"error":"corrupted"}}"#,
                json_str(key.unwrap_or_default())
            ),
            StorageError::Unsupported => match key {
                Some(k) => format!(r#"{{"error":"unsupported","key":{}}}"#, json_str(k)),
                None => r#"{"error":"unsupported"}"#.to_owned(),
            },
            StorageError::QuotaExceeded(detail) => match key {
                Some(k) => format!(
                    r#"{{"error":"quota_exceeded","key":{},"detail":{}}}"#,
                    json_str(k),
                    json_str(&detail)
                ),
                None => format!(
                    r#"{{"error":"quota_exceeded","detail":{}}}"#,
                    json_str(&detail)
                ),
            },
            StorageError::Io(detail) => match key {
                Some(k) => format!(
                    r#"{{"error":"io","key":{},"detail":{}}}"#,
                    json_str(k),
                    json_str(&detail)
                ),
                None => format!(r#"{{"error":"io","detail":{}}}"#, json_str(&detail)),
            },
        };
        self.push_raw(payload);
    }
}

fn json_str(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 2);
    out.push('"');
    for ch in input.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

impl StorageService for DesktopStorageService {
    fn internal_data_dir(&self) -> Option<PathBuf> {
        Some(self.storage.root().to_path_buf())
    }

    fn read(&self, key: &str) {
        match self.storage.read(key) {
            Ok(bytes) => self.push_raw(format!(
                r#"{{"key":{},"hex":"{}"}}"#,
                json_str(key),
                to_hex(&bytes)
            )),
            Err(error) => self.push_error(Some(key), error),
        }
    }

    fn save(&self, key: &str, value: &[u8]) {
        match self.storage.save(key, value) {
            Ok(()) => self.push_raw(format!(r#"{{"key":{},"ok":true}}"#, json_str(key))),
            Err(error) => self.push_error(Some(key), error),
        }
    }

    fn delete(&self, key: &str) {
        match self.storage.delete(key) {
            Ok(()) => self.push_raw(format!(
                r#"{{"key":{},"ok":true,"deleted":true}}"#,
                json_str(key)
            )),
            Err(error) => self.push_error(Some(key), error),
        }
    }

    fn list(&self) {
        match self.storage.list() {
            Ok(keys) => {
                let joined = keys
                    .iter()
                    .map(|k| json_str(k))
                    .collect::<Vec<_>>()
                    .join(",");
                self.push_raw(format!(r#"{{"keys":[{joined}]}}"#));
            }
            Err(_) => self.push_raw(r#"{"error":"list_failed"}"#.to_owned()),
        }
    }

    fn flush(&self) {
        match self.storage.flush() {
            Ok(()) => self.push_raw(r#"{"flushed":true}"#.to_owned()),
            Err(error) => self.push_error(None, error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mp_platform::storage::{StorageReply, decode_reply};

    fn next_reply(service: &DesktopStorageService) -> StorageReply {
        let Some(PlatformEvent::StorageEvent(payload)) = service.poll_event() else {
            panic!("expected StorageEvent");
        };
        decode_reply(&payload)
    }

    #[test]
    fn persists_across_service_instances_with_wire_compatible_replies() {
        let dir =
            std::env::temp_dir().join(format!("mp-desktop-storage-service-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let writer = DesktopStorageService::new(FileStorage::new(&dir));
        assert_eq!(writer.internal_data_dir().as_deref(), Some(dir.as_path()));
        writer.save("script.slot", b"persisted");
        assert_eq!(
            next_reply(&writer),
            StorageReply::Written {
                key: "script.slot".into()
            }
        );
        writer.flush();
        assert_eq!(next_reply(&writer), StorageReply::Flushed);

        let reader = DesktopStorageService::new(FileStorage::new(&dir));
        reader.read("script.slot");
        assert_eq!(
            next_reply(&reader),
            StorageReply::Value {
                key: "script.slot".into(),
                value: b"persisted".to_vec(),
            }
        );
        reader.list();
        assert_eq!(
            next_reply(&reader),
            StorageReply::Keys(vec!["script.slot".into()])
        );
        reader.delete("script.slot");
        assert_eq!(
            next_reply(&reader),
            StorageReply::Deleted {
                key: "script.slot".into()
            }
        );
        reader.read("script.slot");
        assert_eq!(
            next_reply(&reader),
            StorageReply::Missing {
                key: "script.slot".into()
            }
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn list_emits_list_failed_when_save_root_is_not_a_directory() {
        let dir = std::env::temp_dir().join(format!(
            "mp-desktop-storage-service-badroot-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file_root = dir.join("not_a_dir");
        std::fs::write(&file_root, b"x").unwrap();
        let service = DesktopStorageService::new(FileStorage::new(&file_root));
        service.list();
        assert_eq!(next_reply(&service), StorageReply::ListFailed);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
