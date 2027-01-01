//! Legacy physical mapping, binary persistence and malformed namespace regressions.

use super::test_support::Backing;
use super::*;

#[test]
fn recreated_browser_namespace_preserves_legacy_hex_and_isolation() {
    let backing = Backing::default();
    backing.insert("mp_web:Game._-9:legacy", "00FFa0");
    backing.insert("mp_web:Game._-90:slot", "other namespace untouched");
    backing.insert("mp_web:Game._-9x:bad key", "not hex");
    backing.insert("unrelated", "not hex");
    let storage = BrowserStorage::new(" G/ame._-9😀", backing.clone());
    assert_eq!(storage.namespace(), "Game._-9");
    assert_eq!(storage.read("legacy").unwrap(), [0, 255, 160]);
    storage.save("z", &[0, 255, 128]).unwrap();
    storage.save("empty", b"").unwrap();
    storage.flush().unwrap();
    assert_eq!(backing.snapshot()["mp_web:Game._-9:z"], "00ff80");
    let reopened = BrowserStorage::new("Game._-9", backing.clone());
    assert_eq!(reopened.list().unwrap(), ["empty", "legacy", "z"]);
    assert!(reopened.read("empty").unwrap().is_empty());
    reopened.save("z", b"").unwrap();
    reopened.save("empty", &[255, 0]).unwrap();
    assert!(reopened.read("z").unwrap().is_empty());
    assert_eq!(reopened.read("empty").unwrap(), [255, 0]);
    reopened.delete("legacy").unwrap();
    reopened.delete("legacy").unwrap();
    assert_eq!(reopened.read("legacy"), Err(StorageError::NotFound));
    assert_eq!(
        backing.snapshot()["mp_web:Game._-90:slot"],
        "other namespace untouched"
    );
    assert_eq!(backing.snapshot()["unrelated"], "not hex");
    assert_eq!(sanitize_browser_namespace("/😀:"), "default");
    assert_eq!(
        sanitize_browser_namespace(&"a/".repeat(140)),
        "a".repeat(128)
    );
    assert!(
        BrowserStorage::new("absent", backing)
            .list()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn invalid_keys_precede_all_backing_access() {
    let backing = Backing::default();
    backing.0.lock().unwrap().fail = Some("get");
    let storage = BrowserStorage::new("test", backing.clone());
    for key in ["", "../bad", ".hidden", "bad key", &"k".repeat(65)] {
        assert!(matches!(
            storage.read(key),
            Err(StorageError::InvalidKey(_))
        ));
        assert!(matches!(
            storage.save(key, b""),
            Err(StorageError::InvalidKey(_))
        ));
        assert!(matches!(
            storage.delete(key),
            Err(StorageError::InvalidKey(_))
        ));
    }
    assert_eq!(backing.0.lock().unwrap().calls, 0);
}

#[test]
fn malformed_own_keys_and_hex_fail_closed_without_mutation() {
    let backing = Backing::default();
    backing.insert("mp_web:test:good", "ff");
    let storage = BrowserStorage::new("test", backing.clone());
    for suffix in ["", "bad key", ".hidden", "a..b", &"k".repeat(65)] {
        let raw = format!("mp_web:test:{suffix}");
        backing.insert(&raw, "00");
        let before = backing.snapshot();
        assert!(matches!(storage.list(), Err(StorageError::InvalidKey(_))));
        assert!(matches!(
            storage.save("good", b"new"),
            Err(StorageError::InvalidKey(_))
        ));
        assert_eq!(backing.snapshot(), before);
        backing.0.lock().unwrap().values.remove(&raw);
    }
    for hex in ["0", "xy", "00é", "ＦＦ"] {
        backing.insert("mp_web:test:bad", hex);
        let before = backing.snapshot();
        assert_eq!(
            storage.read("bad"),
            Err(StorageError::CorruptedOrInvalidated)
        );
        assert_eq!(storage.list(), Err(StorageError::CorruptedOrInvalidated));
        assert_eq!(
            storage.save("good", b"new"),
            Err(StorageError::CorruptedOrInvalidated)
        );
        assert_eq!(backing.snapshot(), before);
    }
    backing.insert("mp_web:test:bad", &"z".repeat(2 * MAX_VALUE_BYTES + 1));
    // Length wins over invalid hex, proving rejection precedes decoded allocation.
    assert!(matches!(
        storage.read("bad"),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert!(matches!(
        storage.list(),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert!(matches!(
        storage.save("good", b"new"),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert_eq!(backing.0.lock().unwrap().sets, 0);
}
