use mp_platform::storage::{StorageError, StorageReply, SyncStorage};
use mp_runtime::host_requests::drain_storage;
use mp_runtime::{GameApp, StorageRequest};
use mp_schema::Scene;

struct Unsupported;
impl SyncStorage for Unsupported {
    fn read(&self, _: &str) -> Result<Vec<u8>, StorageError> {
        Err(StorageError::Unsupported)
    }
    fn save(&self, _: &str, _: &[u8]) -> Result<(), StorageError> {
        Err(StorageError::Unsupported)
    }
    fn delete(&self, _: &str) -> Result<(), StorageError> {
        Err(StorageError::Unsupported)
    }
    fn list(&self) -> Result<Vec<String>, StorageError> {
        Err(StorageError::Unsupported)
    }
    fn flush(&self) -> Result<(), StorageError> {
        Err(StorageError::Unsupported)
    }
}

#[test]
fn unsupported_storage_is_not_reported_as_bad_payload_or_success() {
    let scene: Scene = serde_json::from_str(
        r#"{"version":1,"name":"storage","canvas":{"width":10,"height":10},"root_entities":[]}"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene, 1).unwrap();
    app.request_storage(StorageRequest::Save {
        key: "slot".into(),
        value: vec![1],
    });
    drain_storage(&mut app, &Unsupported);
    assert_eq!(
        app.take_storage_reply(),
        Some(StorageReply::Failed {
            key: Some("slot".into()),
            reason: "unsupported".into()
        })
    );
}

#[test]
fn oversized_cached_value_delivers_host_value_instead_of_failed() {
    let scene: Scene = serde_json::from_str(
        r#"{"version":1,"name":"storage","canvas":{"width":10,"height":10},"root_entities":[]}"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene, 1).unwrap();
    let oversized = vec![b'x'; mp_runtime::storage::MAX_VALUE_BYTES + 1];
    app.apply_storage_reply(StorageReply::Value {
        key: "big".into(),
        value: oversized.clone(),
    });
    assert_eq!(
        app.take_storage_reply(),
        Some(StorageReply::Value {
            key: "big".into(),
            value: oversized
        })
    );
    assert_eq!(app.storage().get("big"), None);
    assert_eq!(app.storage().rejected_writes(), 1);
}
