//! Deterministic in-memory storage.
//!
//! [`GameApp`](crate::GameApp) owns one [`MemoryStorage`] by default, so a
//! headless run can exercise save/load code without touching the disk and
//! without making the simulation depend on host state. Two runs with the same
//! seed therefore still produce the same snapshot.

use std::collections::BTreeMap;

use mp_platform::storage::{StorageError, SyncStorage, validate_key};

/// Ordered key/value store held in RAM.
#[derive(Clone, Debug, Default)]
pub struct MemoryStorage {
    entries: BTreeMap<String, Vec<u8>>,
}

impl MemoryStorage {
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of stored keys.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Remove every key (used by tests and by a fresh game session).
    pub fn clear(&mut self) {
        self.entries.clear();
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
    pub fn set(&mut self, key: &str, value: &[u8]) -> Result<(), StorageError> {
        check_key(key)?;
        self.entries.insert(key.to_owned(), value.to_vec());
        Ok(())
    }

    /// Delete a value; a missing key is not an error.
    pub fn remove(&mut self, key: &str) -> Result<(), StorageError> {
        check_key(key)?;
        self.entries.remove(key);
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
}
