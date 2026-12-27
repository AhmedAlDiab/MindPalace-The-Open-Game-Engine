//! Plain-file storage for the desktop preview and host tools.
//!
//! Saves are atomic: the value goes to `.<key>.tmp`, that file is synced, and
//! only then renamed over the target. A crash therefore leaves either the old
//! value or the new one, never a half-written file.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use mp_platform::storage::{StorageError, SyncStorage, validate_key};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn next_temp_id() -> (u32, u64) {
    (std::process::id(), TEMP_SEQ.fetch_add(1, Ordering::Relaxed))
}

/// One directory, one file per key.
#[derive(Clone, Debug)]
pub struct FileStorage {
    root: PathBuf,
}

impl FileStorage {
    /// Create a new instance.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Project-local persistent save directory: `<project_root>/.mindpalace/saves`.
    pub fn for_project(scene_path: &Path) -> Self {
        Self::new(mp_platform::assets::project_root(scene_path).join(".mindpalace/saves"))
    }

    /// Isolated per-app persistent save directory under `$XDG_DATA_HOME` /
    /// `$HOME/.local/share` (falling back to the OS temp directory).
    pub fn for_app_id(app_id: &str) -> Self {
        let sanitized: String = app_id
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() || ch == '.' || ch == '_' || ch == '-' {
                    ch
                } else {
                    '_'
                }
            })
            .collect();
        let folder = sanitized.trim_matches('.').trim_matches('_');
        let folder = if folder.is_empty() { "game" } else { folder };
        let base = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|v| !v.is_empty())
                    .map(|home| PathBuf::from(home).join(".local/share"))
            })
            .unwrap_or_else(std::env::temp_dir);
        Self::new(base.join("mindpalace").join(folder).join("saves"))
    }

    /// Root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Create the storage directory if it does not exist yet.
    pub fn ensure_dir(&self) -> Result<(), StorageError> {
        fs::create_dir_all(&self.root).map_err(io)
    }

    fn path_for(&self, key: &str) -> Result<PathBuf, StorageError> {
        check_key(key)?;
        Ok(self.root.join(key))
    }

    fn tmp_for(&self, key: &str) -> PathBuf {
        let (pid, seq) = next_temp_id();
        self.root.join(format!(".{key}.{pid}.{seq}.tmp"))
    }

    fn backup_for(&self, key: &str) -> PathBuf {
        let (pid, seq) = next_temp_id();
        self.root
            .join(format!(".{key}.{pid}.{seq}.pre_migrate.bak"))
    }

    /// Migrate a save slot on disk with a synced per-attempt pre-migration backup
    /// (`.<key>.<pid>.<seq>.pre_migrate.bak`) and atomic restore if `transform` or writing fails.
    /// If restoration fails, the synced backup is preserved on disk.
    pub fn migrate_slot_with_backup<E>(
        &self,
        key: &str,
        transform: impl FnOnce(&[u8]) -> Result<Vec<u8>, E>,
    ) -> Result<Vec<u8>, Result<E, StorageError>> {
        let raw = self.read(key).map_err(Err)?;
        let backup = self.backup_for(key);
        self.ensure_dir().map_err(Err)?;
        {
            let mut file = fs::File::create(&backup).map_err(|e| Err(io(e)))?;
            file.write_all(&raw).map_err(|e| Err(io(e)))?;
            file.sync_all().map_err(|e| Err(io(e)))?;
        }
        match transform(&raw) {
            Ok(encoded) => {
                if let Err(err) = self.save(key, &encoded) {
                    if self.save(key, &raw).is_ok() {
                        let _ = fs::remove_file(&backup);
                    }
                    return Err(Err(err));
                }
                let _ = fs::remove_file(&backup);
                Ok(encoded)
            }
            Err(err) => {
                let restore_bytes = fs::read(&backup).unwrap_or(raw);
                if self.save(key, &restore_bytes).is_ok() {
                    let _ = fs::remove_file(&backup);
                }
                Err(Ok(err))
            }
        }
    }
}

fn check_key(key: &str) -> Result<(), StorageError> {
    validate_key(key).map_err(|error| StorageError::InvalidKey(error.to_string()))
}

fn io(error: std::io::Error) -> StorageError {
    StorageError::Io(error.to_string())
}

impl SyncStorage for FileStorage {
    fn read(&self, key: &str) -> Result<Vec<u8>, StorageError> {
        let path = self.path_for(key)?;
        match fs::read(&path) {
            Ok(bytes) => Ok(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Err(StorageError::NotFound)
            }
            Err(error) => Err(io(error)),
        }
    }

    fn save(&self, key: &str, value: &[u8]) -> Result<(), StorageError> {
        let path = self.path_for(key)?;
        self.ensure_dir()?;
        let tmp = self.tmp_for(key);
        let result = (|| -> std::io::Result<()> {
            let mut file = fs::File::create(&tmp)?;
            file.write_all(value)?;
            file.sync_all()?;
            fs::rename(&tmp, &path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result.map_err(io)
    }

    fn delete(&self, key: &str) -> Result<(), StorageError> {
        let path = self.path_for(key)?;
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(io(error)),
        }
    }

    fn list(&self) -> Result<Vec<String>, StorageError> {
        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(io(error)),
        };
        let mut keys = Vec::new();
        for entry in entries {
            let entry = entry.map_err(io)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || validate_key(&name).is_err() {
                continue;
            }
            keys.push(name);
        }
        keys.sort();
        Ok(keys)
    }

    fn flush(&self) -> Result<(), StorageError> {
        // Every save already called `File::sync_all`; directory fsync is not
        // available on Windows, so there is nothing left to force.
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> (FileStorage, PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("mp-filestorage-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        (FileStorage::new(&dir), dir)
    }

    #[test]
    fn round_trip_overwrite_and_delete() {
        let (storage, dir) = scratch("roundtrip");
        storage.save("slot1", b"one").unwrap();
        assert_eq!(storage.read("slot1").unwrap(), b"one");
        storage.save("slot1", b"two").unwrap();
        assert_eq!(storage.read("slot1").unwrap(), b"two");
        storage.delete("slot1").unwrap();
        assert_eq!(storage.read("slot1"), Err(StorageError::NotFound));
        storage.delete("slot1").unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_keys_are_rejected() {
        let (storage, dir) = scratch("keys");
        for key in ["../escape", "a/b", ".hidden", "a..b", ""] {
            assert!(
                matches!(storage.read(key), Err(StorageError::InvalidKey(_))),
                "read {key:?}"
            );
            assert!(
                matches!(storage.save(key, b"x"), Err(StorageError::InvalidKey(_))),
                "save {key:?}"
            );
            assert!(
                matches!(storage.delete(key), Err(StorageError::InvalidKey(_))),
                "delete {key:?}"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn json_round_trips_and_reports_corruption() {
        let (storage, dir) = scratch("json");
        storage.save_json("cfg", &vec![1u32, 2, 3]).unwrap();
        assert_eq!(storage.load_json::<Vec<u32>>("cfg").unwrap(), vec![1, 2, 3]);
        storage.save("bad", b"{not json").unwrap();
        assert_eq!(
            storage.load_json::<Vec<u32>>("bad"),
            Err(StorageError::CorruptedOrInvalidated)
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn list_is_sorted_and_skips_temporaries() {
        let (storage, dir) = scratch("list");
        storage.save("b", b"2").unwrap();
        storage.save("a", b"1").unwrap();
        assert_eq!(
            storage.list().unwrap(),
            vec!["a".to_owned(), "b".to_owned()]
        );
        assert!(storage.flush().is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_temporary_file_survives_a_save() {
        let (storage, dir) = scratch("tmp");
        storage.save("slot", b"value").unwrap();
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with('.'))
            .collect();
        assert!(leftovers.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn host_queue_round_trips_through_files_into_game_storage() {
        use mp_runtime::{GameApp, StorageRequest};
        let (storage, dir) = scratch("host-queue");
        let scene = mp_schema::Scene {
            version: mp_schema::SCENE_VERSION,
            name: "storage".into(),
            demo_motion: false,
            canvas: mp_schema::Canvas {
                width: 64,
                height: 64,
                background: [0.; 4],
            },
            root_entities: Vec::new(),
            ui: None,
            tweens: Vec::new(),
            transitions: Vec::new(),
            particle_emitters: Vec::new(),
            flipbooks: Vec::new(),
            prefabs: Default::default(),
            instances: Vec::new(),
        };
        let mut app = GameApp::from_scene(scene, 42).unwrap();
        app.request_storage(StorageRequest::Save {
            key: "slot".into(),
            value: b"data".to_vec(),
        });
        app.request_storage(StorageRequest::Read { key: "slot".into() });
        mp_runtime::host_requests::drain_storage(&mut app, &storage);
        assert_eq!(app.storage().get("slot"), Some(b"data".as_slice()));
        app.request_storage(StorageRequest::Delete { key: "slot".into() });
        mp_runtime::host_requests::drain_storage(&mut app, &storage);
        assert!(app.storage().get("slot").is_none());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn migrate_slot_restores_original_bytes_on_injected_step_failure() {
        let (storage, dir) = scratch("migrate-fail");
        let original = br#"{"version":1,"data":{"score":41}}"#;
        storage.save("slot1", original).unwrap();

        let err = storage
            .migrate_slot_with_backup("slot1", |_raw| -> Result<Vec<u8>, &'static str> {
                Err("injected failure")
            })
            .unwrap_err();
        assert_eq!(err, Ok("injected failure"));
        assert_eq!(storage.read("slot1").unwrap(), original);
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with('.'))
            .collect();
        assert!(
            leftovers.is_empty(),
            "leftover temp/bak files: {leftovers:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_saves_on_same_key_leave_no_temp_files() {
        let (storage, dir) = scratch("concurrent-save");
        let handles: Vec<_> = (0..4)
            .map(|t| {
                let st = storage.clone();
                std::thread::spawn(move || {
                    for i in 0..25 {
                        let payload = format!("thread-{t}-iter-{i}");
                        st.save("shared", payload.as_bytes()).unwrap();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let final_val = storage.read("shared").unwrap();
        assert!(
            std::str::from_utf8(&final_val)
                .unwrap()
                .starts_with("thread-")
        );
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with('.'))
            .collect();
        assert!(leftovers.is_empty(), "leftover tmp files: {leftovers:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_preserves_backup_when_restore_fails_even_as_root() {
        let (storage, dir) = scratch("migrate-restore-fail");
        let original = br#"{"version":1,"data":{"score":99}}"#;
        storage.save("slot1", original).unwrap();
        let target = dir.join("slot1");
        let err = storage
            .migrate_slot_with_backup("slot1", |_raw| -> Result<Vec<u8>, &'static str> {
                // Replace the target file with a non-empty directory so fs::rename fails even as root.
                fs::remove_file(&target).unwrap();
                fs::create_dir_all(target.join("block")).unwrap();
                fs::write(target.join("block/keep"), b"x").unwrap();
                Err("transform boom")
            })
            .unwrap_err();
        assert_eq!(err, Ok("transform boom"));
        let backups: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .ends_with(".pre_migrate.bak")
            })
            .collect();
        assert_eq!(backups.len(), 1, "expected synced backup to be preserved");
        assert_eq!(fs::read(backups[0].path()).unwrap(), original);
        let _ = fs::remove_dir_all(&dir);
    }
}
