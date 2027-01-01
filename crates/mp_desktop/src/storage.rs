//! Plain-file storage for the desktop preview and host tools.
//!
//! Saves are atomic: the value goes to `.<key>.tmp`, that file is synced, and
//! only then renamed over the target. A crash therefore leaves either the old
//! value or the new one, never a half-written file.

use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use mp_platform::storage::{
    MAX_VALUE_BYTES, StorageError, StorageLimits, SyncStorage, check_storage_write, validate_key,
};

/// Error returned by [`FileStorage::migrate_slot_with_backup`].
#[derive(Debug, PartialEq, Eq)]
pub enum MigrateSlotError<E> {
    /// Reading, backing up, or saving failed, and any restore succeeded.
    Storage(StorageError),
    /// The migration transform failed, and the original bytes were restored cleanly.
    Transform(E),
    /// Both migration and restoring the original bytes failed; the synced backup
    /// remains on disk at `backup_path`.
    RestoreFailed {
        /// Initial transform (`Ok`) or save (`Err`) error that triggered rollback.
        cause: Result<E, StorageError>,
        /// Error returned while attempting to restore the slot.
        restore_error: StorageError,
        /// Path to the preserved synced pre-migration backup file.
        backup_path: PathBuf,
    },
}

impl<E: fmt::Display> fmt::Display for MigrateSlotError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(err) => write!(f, "{err}"),
            Self::Transform(err) => write!(f, "{err}"),
            Self::RestoreFailed {
                cause,
                restore_error,
                backup_path,
            } => {
                match cause {
                    Ok(err) => write!(f, "migration failed ({err})"),
                    Err(err) => write!(f, "migration save failed ({err})"),
                }?;
                write!(
                    f,
                    " and restore failed ({restore_error}); backup preserved at {}",
                    backup_path.display()
                )
            }
        }
    }
}

impl<E: fmt::Display + fmt::Debug> std::error::Error for MigrateSlotError<E> {}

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

    fn open_slot(&self, key: &str) -> Result<(fs::File, usize), StorageError> {
        let path = self.path_for(key)?;
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(StorageError::NotFound);
            }
            Err(error) => return Err(io(error)),
        };
        if !metadata.is_file() {
            return Err(StorageError::Io(
                "storage slot is not a regular file".into(),
            ));
        }
        let file = fs::File::open(&path).map_err(io)?;
        let metadata = file.metadata().map_err(io)?;
        if !metadata.is_file() {
            return Err(StorageError::Io(
                "storage slot is not a regular file".into(),
            ));
        }
        let length = usize::try_from(metadata.len())
            .map_err(|_| StorageError::QuotaExceeded("storage value is too large".into()))?;
        check_storage_write(StorageLimits::default(), key, 0, 0, None, length)?;
        Ok((file, length))
    }

    fn inventory(&self) -> Result<Vec<(String, usize)>, StorageError> {
        let entries = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(io(error)),
        };
        let mut slots = Vec::new();
        let mut total = 0;
        for entry in entries {
            let entry = entry.map_err(io)?;
            let name = entry.file_name();
            if name.as_encoded_bytes().starts_with(b".") {
                continue;
            }
            let key = name
                .into_string()
                .map_err(|_| StorageError::InvalidKey("non-UTF-8 storage filename".into()))?;
            let (_, length) = self.open_slot(&key)?;
            check_storage_write(
                StorageLimits::default(),
                &key,
                slots.len(),
                total,
                None,
                length,
            )?;
            total += length;
            slots.push((key, length));
        }
        slots.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        Ok(slots)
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
    /// If restoration fails, returns [`MigrateSlotError::RestoreFailed`] and preserves the backup.
    pub fn migrate_slot_with_backup<E>(
        &self,
        key: &str,
        transform: impl FnOnce(&[u8]) -> Result<Vec<u8>, E>,
    ) -> Result<Vec<u8>, MigrateSlotError<E>> {
        let raw = self.read(key).map_err(MigrateSlotError::Storage)?;
        let backup = self.backup_for(key);
        self.ensure_dir().map_err(MigrateSlotError::Storage)?;
        let backup_result = (|| -> std::io::Result<()> {
            let mut file = fs::File::create(&backup)?;
            file.write_all(&raw)?;
            file.sync_all()?;
            Ok(())
        })();
        if let Err(err) = backup_result {
            let _ = fs::remove_file(&backup);
            return Err(MigrateSlotError::Storage(io(err)));
        }
        match transform(&raw) {
            Ok(encoded) => {
                if let Err(save_err) = self.save(key, &encoded) {
                    return match self.save(key, &raw) {
                        Ok(()) => {
                            let _ = fs::remove_file(&backup);
                            Err(MigrateSlotError::Storage(save_err))
                        }
                        Err(restore_error) => Err(MigrateSlotError::RestoreFailed {
                            cause: Err(save_err),
                            restore_error,
                            backup_path: backup,
                        }),
                    };
                }
                let _ = fs::remove_file(&backup);
                Ok(encoded)
            }
            Err(transform_err) => {
                let restore_bytes = fs::read(&backup).unwrap_or(raw);
                match self.save(key, &restore_bytes) {
                    Ok(()) => {
                        let _ = fs::remove_file(&backup);
                        Err(MigrateSlotError::Transform(transform_err))
                    }
                    Err(restore_error) => Err(MigrateSlotError::RestoreFailed {
                        cause: Ok(transform_err),
                        restore_error,
                        backup_path: backup,
                    }),
                }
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

fn read_bounded(file: fs::File, length: usize) -> Result<Vec<u8>, StorageError> {
    let mut bytes = Vec::with_capacity(length + 1);
    file.take(MAX_VALUE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() > MAX_VALUE_BYTES {
        return Err(StorageError::QuotaExceeded(
            "storage value grew past its limit".into(),
        ));
    }
    Ok(bytes)
}

impl SyncStorage for FileStorage {
    fn read(&self, key: &str) -> Result<Vec<u8>, StorageError> {
        let (file, length) = self.open_slot(key)?;
        read_bounded(file, length)
    }

    fn save(&self, key: &str, value: &[u8]) -> Result<(), StorageError> {
        let path = self.path_for(key)?;
        let limits = StorageLimits::default();
        check_storage_write(limits, key, 0, 0, None, value.len())?;
        let slots = self.inventory()?;
        let total = slots.iter().map(|(_, length)| length).sum();
        let previous = slots
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, length)| *length);
        check_storage_write(limits, key, slots.len(), total, previous, value.len())?;
        // shortcut: concurrent processes can race this inventory; add coordination if shared writers are required.
        self.ensure_dir()?;
        let tmp = self.tmp_for(key);
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(io)?;
        let result = (|| -> std::io::Result<()> {
            let mut file = file;
            file.write_all(value)?;
            file.sync_all()?;
            drop(file);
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
        Ok(self.inventory()?.into_iter().map(|(key, _)| key).collect())
    }

    fn flush(&self) -> Result<(), StorageError> {
        // Every save already calls `File::sync_all`; sync the parent directory on
        // Unix so renames are durable across power loss.
        #[cfg(unix)]
        {
            match fs::File::open(&self.root) {
                Ok(dir) => dir.sync_all().map_err(io)?,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(io(error)),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "storage_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "storage_persistence_tests.rs"]
mod persistence_tests;
