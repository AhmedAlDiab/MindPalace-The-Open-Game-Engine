//! Fail-closed enumeration, exception classification and existing wire replies.

use super::test_support::Backing;
use super::*;
use crate::storage::{StorageReply, decode_reply};

#[test]
fn browser_backing_errors_disappearance_and_duplicates_are_visible() {
    let backing = Backing::default();
    backing.insert("mp_web:test:slot", "00");
    let storage = BrowserStorage::new("test", backing.clone());
    for operation in ["length", "key", "get", "set"] {
        backing.0.lock().unwrap().fail = Some(operation);
        let before = backing.snapshot();
        assert!(matches!(
            storage.save("slot", b"new"),
            Err(StorageError::Io(_))
        ));
        if operation != "set" {
            assert!(matches!(storage.list(), Err(StorageError::Io(_))));
        }
        assert_eq!(backing.snapshot(), before);
    }
    backing.0.lock().unwrap().fail = Some("get");
    assert!(matches!(storage.read("slot"), Err(StorageError::Io(_))));
    backing.0.lock().unwrap().fail = Some("remove");
    assert!(matches!(storage.delete("slot"), Err(StorageError::Io(_))));
    backing.0.lock().unwrap().fail = Some("length");
    assert!(matches!(storage.flush(), Err(StorageError::Io(_))));
    backing.0.lock().unwrap().fail = None;
    for keys in [
        vec![None],
        vec![
            Some("mp_web:test:slot".into()),
            Some("mp_web:test:slot".into()),
        ],
    ] {
        backing.0.lock().unwrap().enumeration = Some(keys);
        assert!(matches!(storage.list(), Err(StorageError::Io(_))));
        assert!(matches!(
            storage.save("slot", b"new"),
            Err(StorageError::Io(_))
        ));
    }
    backing.0.lock().unwrap().enumeration = None;
    backing.0.lock().unwrap().missing = Some("mp_web:test:slot".into());
    assert!(matches!(storage.list(), Err(StorageError::Io(_))));
    assert_eq!(storage.read("slot"), Err(StorageError::NotFound));
    assert_eq!(backing.snapshot()["mp_web:test:slot"], "00");
    assert_eq!(backing.0.lock().unwrap().sets, 0);
}

#[test]
fn browser_exception_quota_precedes_generic_denial() {
    for (name, message) in [
        ("QuotaExceededError", "security blocked"),
        ("NS_ERROR_DOM_QUOTA_REACHED", "disabled"),
        ("SecurityError", "QUOTA denied"),
    ] {
        assert_eq!(
            classify_browser_storage_error(name, message),
            StorageError::QuotaExceeded("browser storage quota exceeded".into())
        );
    }
    for text in ["SecurityError", "blocked", "denied", "disabled"] {
        assert_eq!(
            classify_browser_storage_error(text, ""),
            StorageError::Unsupported
        );
        assert_eq!(
            classify_browser_storage_error("", text),
            StorageError::Unsupported
        );
    }
    assert!(matches!(
        classify_browser_storage_error("UnknownError", "boom"),
        StorageError::Io(_)
    ));
}

#[test]
fn browser_reply_codec_round_trips_existing_codes_and_quota_aliases() {
    let replies = [
        StorageReply::Value {
            key: "slot".into(),
            value: vec![0, 255],
        },
        StorageReply::Missing { key: "slot".into() },
        StorageReply::Written { key: "slot".into() },
        StorageReply::Deleted { key: "slot".into() },
        StorageReply::Keys(vec!["a".into(), "b".into()]),
        StorageReply::Corrupted { key: "slot".into() },
        StorageReply::Flushed,
        StorageReply::BadPayload {
            key: Some("bad key".into()),
        },
        StorageReply::BadPayload { key: None },
        StorageReply::ListFailed,
        StorageReply::Invalid,
    ];
    for reply in replies {
        assert_eq!(decode_reply(&encode_storage_reply(&reply)), reply);
    }
    for key in [None, Some("slot\"\\\n".to_owned())] {
        for reason in [
            "unsupported",
            "io",
            "io: failure",
            "quota_exceeded",
            "quota_exceeded: browser storage quota exceeded",
            "value_too_large",
        ] {
            let reply = StorageReply::Failed {
                key: key.clone(),
                reason: reason.into(),
            };
            assert_eq!(decode_reply(&encode_storage_reply(&reply)), reply);
        }
        for reason in ["quota: reached", "quota_exceeded: reached"] {
            let reply = StorageReply::Failed {
                key: key.clone(),
                reason: reason.into(),
            };
            let encoded = encode_storage_reply(&reply);
            let value: serde_json::Value = serde_json::from_slice(&encoded).unwrap();
            assert_eq!(value["error"], "quota_exceeded");
            assert_eq!(
                decode_reply(&encoded),
                StorageReply::Failed {
                    key: key.clone(),
                    reason: "quota_exceeded: reached".into(),
                }
            );
        }
        assert_eq!(
            decode_reply(&encode_storage_reply(&StorageReply::Failed {
                key: key.clone(),
                reason: "quota".into(),
            })),
            StorageReply::Failed {
                key,
                reason: "quota_exceeded".into(),
            }
        );
    }
}
