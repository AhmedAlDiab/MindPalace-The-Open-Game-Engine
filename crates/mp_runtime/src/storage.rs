//! Deterministic in-memory storage.
//!
//! [`GameApp`](crate::GameApp) owns a RAM view and lazily snapshots an independent
//! memory backend on its first accepted non-flush request by default, so a
//! headless run can exercise save/load code without touching the disk and
//! without making the simulation depend on host state. Two runs with the same
//! seed therefore still produce the same snapshot.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

use mp_platform::storage::{StorageError, SyncStorage, check_storage_write, validate_key};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub use crate::save::{SaveError, VersionedSave};
pub use mp_platform::storage::{MAX_STORAGE_KEYS, MAX_TOTAL_BYTES, MAX_VALUE_BYTES, StorageLimits};

mod hydration;

static NEXT_PENDING_STAMP: AtomicU64 = AtomicU64::new(1);

// Stamps identify edits; they do not publish storage contents.
fn next_pending_stamp(counter: &AtomicU64) -> Option<u64> {
    let mut current = counter.load(Ordering::Relaxed);
    loop {
        let next = current.checked_add(1)?;
        match counter.compare_exchange_weak(current, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(previous) => return Some(previous),
            Err(observed) => current = observed,
        }
    }
}

/// Ordered key/value store held in RAM.
///
/// Borrowed reads need no interior mutability. Immutable [`SyncStorage::save`]
/// and [`SyncStorage::delete`] return [`StorageError::Unsupported`]; use
/// [`Self::set`] and [`Self::remove`] through a mutable handle instead.
#[derive(Debug)]
pub struct MemoryStorage {
    entries: BTreeMap<String, Vec<u8>>,
    total_bytes: usize,
    rejected_writes: u32,
    limits: StorageLimits,
    pending_stamps: BTreeMap<String, Option<u64>>,
}

impl Clone for MemoryStorage {
    fn clone(&self) -> Self {
        Self {
            entries: self.entries.clone(),
            total_bytes: self.total_bytes,
            rejected_writes: self.rejected_writes,
            limits: self.limits,
            // A replacement store must never inherit an active watch's identity.
            pending_stamps: BTreeMap::new(),
        }
    }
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
            pending_stamps: BTreeMap::new(),
            limits: StorageLimits {
                max_keys,
                max_value_bytes,
                max_total_bytes,
            },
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

    /// Count one rejected quota attempt without changing values or edit stamps.
    pub(crate) fn record_quota_rejection(&mut self) {
        self.rejected_writes = self.rejected_writes.saturating_add(1);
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
        for stamp in self.pending_stamps.values_mut() {
            *stamp = stamp.and_then(|_| next_pending_stamp(&NEXT_PENDING_STAMP));
        }
    }

    /// Borrow a stored value.
    pub fn get(&self, key: &str) -> Option<&[u8]> {
        self.entries.get(key).map(Vec::as_slice)
    }

    pub(crate) fn watch_pending_key(&mut self, key: &str) {
        if self.pending_stamps.len() < 64 && !self.pending_stamps.contains_key(key) {
            self.pending_stamps
                .insert(key.to_owned(), next_pending_stamp(&NEXT_PENDING_STAMP));
        }
    }

    pub(crate) fn pending_key_stamp(&self, key: &str) -> Option<u64> {
        self.pending_stamps.get(key).copied().flatten()
    }

    pub(crate) fn unwatch_pending_key(&mut self, key: &str) {
        self.pending_stamps.remove(key);
    }

    fn advance_pending_stamp(&mut self, key: &str) {
        if let Some(stamp) = self.pending_stamps.get_mut(key) {
            *stamp = stamp.and_then(|_| next_pending_stamp(&NEXT_PENDING_STAMP));
        }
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
    /// Copy a value into owned RAM, allocating its key and value as needed.
    /// Borrowed reads remain allocation-free; writes belong outside hot paths.
    ///
    /// Quotas are enforced before the write lands: an oversized value, a new
    /// key at the key cap, or a total above the byte budget is rejected and
    /// counted in [`MemoryStorage::rejected_writes`]. Overwriting an existing
    /// key at the cap is allowed because it does not increase the key count.
    pub fn set(&mut self, key: &str, value: &[u8]) -> Result<(), StorageError> {
        self.set_from_reply(key, value)?;
        self.advance_pending_stamp(key);
        Ok(())
    }

    pub(crate) fn set_from_reply(&mut self, key: &str, value: &[u8]) -> Result<(), StorageError> {
        let new_len = value.len();
        self.check_write(key, new_len)?;
        let old_len = self.entries.get(key).map_or(0, Vec::len);
        self.total_bytes = self.total_bytes - old_len + new_len;
        self.entries.insert(key.to_owned(), value.to_vec());
        Ok(())
    }

    /// Validate a write before mutation and count rejected quota attempts.
    pub(crate) fn check_write(&mut self, key: &str, new_len: usize) -> Result<(), StorageError> {
        let old_len = self.entries.get(key).map(Vec::len);
        if let Err(error) = check_storage_write(
            self.limits,
            key,
            self.entries.len(),
            self.total_bytes,
            old_len,
            new_len,
        ) {
            if matches!(error, StorageError::QuotaExceeded(_)) {
                self.record_quota_rejection();
            }
            return Err(error);
        }
        Ok(())
    }

    /// Delete a value; a missing key is not an error.
    pub fn remove(&mut self, key: &str) -> Result<(), StorageError> {
        self.remove_from_reply(key)?;
        self.advance_pending_stamp(key);
        Ok(())
    }

    pub(crate) fn remove_from_reply(&mut self, key: &str) -> Result<(), StorageError> {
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
    fn pending_stamps_advance_and_exhaust_without_wrapping() {
        let counter = AtomicU64::new(1);
        assert_eq!(next_pending_stamp(&counter), Some(1));
        assert_eq!(next_pending_stamp(&counter), Some(2));
        assert_eq!(counter.load(Ordering::Relaxed), 3);
        let exhausted = AtomicU64::new(u64::MAX - 1);
        assert_eq!(next_pending_stamp(&exhausted), Some(u64::MAX - 1));
        assert_eq!(exhausted.load(Ordering::Relaxed), u64::MAX);
        for _ in 0..3 {
            assert_eq!(next_pending_stamp(&exhausted), None);
            assert_eq!(exhausted.load(Ordering::Relaxed), u64::MAX);
        }
    }

    #[test]
    fn concurrent_pending_stamps_are_unique_and_contiguous() {
        let counter = AtomicU64::new(1);
        let mut stamps = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        (0..128)
                            .map(|_| next_pending_stamp(&counter).unwrap())
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            workers
                .into_iter()
                .flat_map(|worker| worker.join().unwrap())
                .collect::<Vec<_>>()
        });
        stamps.sort_unstable();
        assert_eq!(stamps, (1..=512).collect::<Vec<_>>());
        assert_eq!(counter.load(Ordering::Relaxed), 513);
    }

    #[test]
    fn invalid_pending_watches_stay_invalid_after_ram_mutations() {
        let mut storage = MemoryStorage::new();
        storage.pending_stamps.insert("slot".into(), None);
        storage.set("slot", b"value").unwrap();
        assert_eq!(storage.pending_stamps.get("slot"), Some(&None));
        storage.remove("slot").unwrap();
        assert_eq!(storage.pending_stamps.get("slot"), Some(&None));
        storage.clear();
        assert_eq!(storage.pending_stamps.get("slot"), Some(&None));
    }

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
