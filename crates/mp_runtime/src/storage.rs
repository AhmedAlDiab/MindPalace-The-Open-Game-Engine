//! Deterministic in-memory storage.
//!
//! [`GameApp`](crate::GameApp) owns one [`MemoryStorage`] by default, so a
//! headless run can exercise save/load code without touching the disk and
//! without making the simulation depend on host state. Two runs with the same
//! seed therefore still produce the same snapshot.

use std::collections::BTreeMap;

use mp_platform::storage::{StorageError, SyncStorage, validate_key};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub use crate::save::{SaveError, VersionedSave};

/// Default maximum number of distinct keys.
pub const MAX_STORAGE_KEYS: usize = 256;
/// Default maximum size of one value (1 MiB).
pub const MAX_VALUE_BYTES: usize = 1_048_576;
/// Default maximum size of every value combined (16 MiB).
pub const MAX_TOTAL_BYTES: usize = 16_777_216;

/// Ordered key/value store held in RAM.
#[derive(Clone, Debug)]
pub struct MemoryStorage {
    entries: BTreeMap<String, Vec<u8>>,
    total_bytes: usize,
    rejected_writes: u32,
    max_keys: usize,
    max_value_bytes: usize,
    max_total_bytes: usize,
}

impl Default for MemoryStorage {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryStorage {
    /// Create a new instance.
    pub fn new() -> Self {
        Self::with_limits(MAX_STORAGE_KEYS, MAX_VALUE_BYTES, MAX_TOTAL_BYTES)
    }

    /// Build a store with explicit quotas (used by tests and constrained hosts).
    pub fn with_limits(max_keys: usize, max_value_bytes: usize, max_total_bytes: usize) -> Self {
        Self {
            entries: BTreeMap::new(),
            total_bytes: 0,
            rejected_writes: 0,
            max_keys,
            max_value_bytes,
            max_total_bytes,
        }
    }

    /// Bytes held by every stored value combined.
    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    /// Writes rejected by a quota since this store was created.
    pub fn rejected_writes(&self) -> u32 {
        self.rejected_writes
    }

    /// Number of stored keys.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Remove every key (used by tests and by a fresh game session).
    pub fn clear(&mut self) {
        self.entries.clear();
        self.total_bytes = 0;
    }

    /// Borrow a stored value.
    pub fn get(&self, key: &str) -> Option<&[u8]> {
        self.entries.get(key).map(Vec::as_slice)
    }
}

fn check_key(key: &str) -> Result<(), StorageError> {
    validate_key(key).map_err(|error| StorageError::InvalidKey(error.to_string()))
}

impl SyncStorage for MemoryStorage {
    fn read(&self, key: &str) -> Result<Vec<u8>, StorageError> {
        check_key(key)?;
        self.entries.get(key).cloned().ok_or(StorageError::NotFound)
    }

    fn save(&self, _key: &str, _value: &[u8]) -> Result<(), StorageError> {
        // `SyncStorage::save` takes `&self`; the game uses `GameApp`'s mutable
        // accessor instead. Direct writes through the shared reference are not
        // possible, so report it instead of silently dropping the value.
        Err(StorageError::Unsupported)
    }

    fn delete(&self, _key: &str) -> Result<(), StorageError> {
        Err(StorageError::Unsupported)
    }

    fn list(&self) -> Result<Vec<String>, StorageError> {
        Ok(self.entries.keys().cloned().collect())
    }

    fn flush(&self) -> Result<(), StorageError> {
        Ok(())
    }
}

impl MemoryStorage {
    /// Write a value. The only mutating entry point, so `&self` reads stay
    /// cheap and the store never allocates in the simulation loop.
    ///
    /// Quotas are enforced before the write lands: an oversized value, a new
    /// key at the key cap, or a total above the byte budget is rejected and
    /// counted in [`MemoryStorage::rejected_writes`]. Overwriting an existing
    /// key at the cap is allowed because `drain_memory_storage` re-writes keys
    /// it just read.
    pub fn set(&mut self, key: &str, value: &[u8]) -> Result<(), StorageError> {
        check_key(key)?;
        let new_len = value.len();
        let old_len = self.entries.get(key).map_or(0, Vec::len);
        let rejection = if new_len > self.max_value_bytes {
            Some(format!(
                "value for `{key}` is {new_len} bytes, limit is {}",
                self.max_value_bytes
            ))
        } else if !self.entries.contains_key(key) && self.entries.len() >= self.max_keys {
            // An overwrite at the key cap is allowed: `drain_memory_storage`
            // re-writes keys it just read. Presence is checked, not `old_len`,
            // because a stored zero-length value is a legal existing key.
            Some(format!(
                "storage holds {} keys, limit is {}",
                self.entries.len(),
                self.max_keys
            ))
        } else {
            let base = self.total_bytes.saturating_sub(old_len);
            match base.checked_add(new_len) {
                Some(total) if total <= self.max_total_bytes => None,
                // `saturating_add` keeps the diagnostic number finite when the
                // real sum would overflow `usize`.
                _ => Some(format!(
                    "storage would hold {} bytes, limit is {}",
                    base.saturating_add(new_len),
                    self.max_total_bytes
                )),
            }
        };
        if let Some(message) = rejection {
            self.rejected_writes = self.rejected_writes.saturating_add(1);
            return Err(StorageError::QuotaExceeded(message));
        }
        self.total_bytes = self
            .total_bytes
            .saturating_sub(old_len)
            .saturating_add(new_len);
        self.entries.insert(key.to_owned(), value.to_vec());
        Ok(())
    }

    /// Delete a value; a missing key is not an error.
    pub fn remove(&mut self, key: &str) -> Result<(), StorageError> {
        check_key(key)?;
        if let Some(previous) = self.entries.remove(key) {
            self.total_bytes = self.total_bytes.saturating_sub(previous.len());
        }
        Ok(())
    }

    /// Read a key through the mutable handle.
    pub fn read(&self, key: &str) -> Result<Vec<u8>, StorageError> {
        <Self as SyncStorage>::read(self, key)
    }

    /// List keys through the mutable handle.
    pub fn keys(&self) -> Vec<String> {
        self.entries.keys().cloned().collect()
    }

    /// Save a JSON payload stamped with `version`.
    pub fn save_versioned<T: Serialize>(
        &mut self,
        key: &str,
        version: u32,
        data: &T,
    ) -> Result<(), SaveError> {
        let bytes = VersionedSave::new(version, data).to_bytes()?;
        self.set(key, &bytes)?;
        Ok(())
    }

    /// Load a versioned payload, rejecting a different `expected` version.
    pub fn load_versioned<T: DeserializeOwned>(
        &self,
        key: &str,
        expected: u32,
    ) -> Result<T, SaveError> {
        let bytes = self.read(key)?;
        VersionedSave::from_bytes_expecting(&bytes, expected)
    }

    /// Load a versioned payload, migrating older saves forward through `table`.
    pub fn load_versioned_migrated<T: DeserializeOwned>(
        &self,
        key: &str,
        target: u32,
        table: &crate::save::MigrationTable<'_>,
    ) -> Result<T, SaveError> {
        let bytes = self.read(key)?;
        VersionedSave::from_bytes_migrated(&bytes, target, table)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_round_trip() {
        let mut storage = MemoryStorage::new();
        storage.set("slot1", b"hi").unwrap();
        assert_eq!(storage.read("slot1").unwrap(), b"hi");
        assert_eq!(storage.len(), 1);
        storage.remove("slot1").unwrap();
        assert!(storage.is_empty());
        assert_eq!(storage.read("slot1"), Err(StorageError::NotFound));
    }

    #[test]
    fn invalid_keys_are_rejected() {
        let mut storage = MemoryStorage::new();
        for key in ["../escape", "a/b"] {
            assert!(matches!(
                storage.set(key, b"x"),
                Err(StorageError::InvalidKey(_))
            ));
            assert!(matches!(
                storage.remove(key),
                Err(StorageError::InvalidKey(_))
            ));
        }
    }

    #[test]
    fn json_helpers_use_the_shared_trait() {
        let mut storage = MemoryStorage::new();
        storage.set("cfg", b"[1,2]").unwrap();
        assert_eq!(storage.load_json::<Vec<u8>>("cfg").unwrap(), vec![1, 2]);
        assert_eq!(
            storage.load_json::<Vec<u8>>("missing"),
            Err(StorageError::NotFound)
        );
    }

    #[test]
    fn versioned_saves_round_trip_and_reject_other_versions() {
        #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
        struct Settings {
            coins: u32,
            level: u8,
        }
        let settings = Settings {
            coins: 42,
            level: 3,
        };
        let encoded = VersionedSave::new(2, &settings).to_json().unwrap();
        assert!(encoded.contains("\"version\":2"));
        assert!(encoded.contains("\"coins\":42"));

        let decoded: VersionedSave<Settings> = VersionedSave::from_json(&encoded).unwrap();
        assert_eq!(decoded.version, 2);
        assert_eq!(decoded.data, settings);

        let payload = VersionedSave::<Settings>::from_json_expecting(&encoded, 2).unwrap();
        assert_eq!(payload, settings);
        assert!(matches!(
            VersionedSave::<Settings>::from_json_expecting(&encoded, 3),
            Err(SaveError::VersionMismatch {
                found: 2,
                expected: 3
            })
        ));

        let mut storage = MemoryStorage::new();
        storage.save_versioned("slot", 2, &settings).unwrap();
        assert_eq!(
            storage.load_versioned::<Settings>("slot", 2).unwrap(),
            settings
        );
        assert!(matches!(
            storage.load_versioned::<Settings>("slot", 1),
            Err(SaveError::VersionMismatch { .. })
        ));
        assert!(matches!(
            storage.load_versioned::<Settings>("missing", 2),
            Err(SaveError::Storage(StorageError::NotFound))
        ));
    }
}
