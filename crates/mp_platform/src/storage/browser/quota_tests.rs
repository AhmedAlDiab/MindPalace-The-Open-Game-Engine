//! Canonical raw-payload quotas against actual shared backing, not cached state.

use super::test_support::Backing;
use super::*;
use crate::storage::{MAX_STORAGE_KEYS, MAX_TOTAL_BYTES};

#[test]
fn browser_key_and_value_limits_count_empty_replacements_atomically() {
    let backing = Backing::default();
    let storage = BrowserStorage::new("quota", backing.clone());
    let oversized = vec![255; MAX_VALUE_BYTES + 1];
    assert!(matches!(
        storage.save("../bad", &oversized),
        Err(StorageError::InvalidKey(_))
    ));
    assert!(matches!(
        storage.save("slot", &oversized),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert_eq!(backing.0.lock().unwrap().calls, 0);
    for index in 0..MAX_STORAGE_KEYS {
        backing.insert(&format!("mp_web:quota:k{index:03}"), "");
    }
    backing.insert("mp_web:another:extra", "not hex");
    storage.save("k000", &oversized[..MAX_VALUE_BYTES]).unwrap();
    assert_eq!(storage.read("k000").unwrap().len(), MAX_VALUE_BYTES);
    let before = backing.snapshot();
    assert!(matches!(
        storage.save("extra", b""),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert!(matches!(
        storage.save("k000", &oversized),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert_eq!(backing.snapshot(), before);
    storage.save("k000", b"").unwrap();
    storage.delete("k001").unwrap();
    storage.save("extra", b"").unwrap();
    assert_eq!(storage.list().unwrap().len(), MAX_STORAGE_KEYS);
    assert_eq!(backing.snapshot()["mp_web:another:extra"], "not hex");
    backing.insert("mp_web:quota:overflow", "");
    let reads = backing.0.lock().unwrap().reads;
    assert!(matches!(
        storage.list(),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert_eq!(backing.0.lock().unwrap().reads - reads, MAX_STORAGE_KEYS);
}

#[test]
fn browser_raw_total_limit_allows_replacement_and_delete_but_not_growth() {
    let backing = Backing::default();
    let bytes = vec![170; MAX_VALUE_BYTES];
    let hex = to_hex(&bytes);
    for index in 0..MAX_TOTAL_BYTES / MAX_VALUE_BYTES {
        backing.insert(&format!("mp_web:total:k{index}"), &hex);
    }
    let storage = BrowserStorage::new("total", backing.clone());
    storage.save("k0", &bytes).unwrap();
    let sets = backing.0.lock().unwrap().sets;
    assert!(matches!(
        storage.save("extra", &[1]),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert_eq!(backing.0.lock().unwrap().sets, sets);
    assert_eq!(storage.read("k0").unwrap(), bytes);
    assert_eq!(storage.read("extra"), Err(StorageError::NotFound));
    storage.save("k0", &bytes[1..]).unwrap();
    storage.save("extra", &[1]).unwrap();
    assert!(matches!(
        storage.save("extra", &[1, 2]),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert_eq!(storage.read("extra").unwrap(), [1]);
    storage.delete("k1").unwrap();
    storage.save("extra", &bytes).unwrap();
    storage.flush().unwrap();
    assert_eq!(
        BrowserStorage::new("total", backing.clone())
            .read("extra")
            .unwrap(),
        bytes
    );
    backing.insert("mp_web:total:overflow", &hex);
    let sets = backing.0.lock().unwrap().sets;
    assert!(matches!(
        storage.list(),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert!(matches!(
        storage.save("k0", b""),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert_eq!(backing.0.lock().unwrap().sets, sets);
}
