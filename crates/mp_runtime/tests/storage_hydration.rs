//! Transactional namespace hydration precedes every startup callback.

use std::collections::BTreeMap;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use mp_platform::storage::{MAX_STORAGE_KEYS, MAX_VALUE_BYTES, StorageError, SyncStorage};
use mp_runtime::{GameApp, GamePlugin, MemoryStorage, RuntimeHook};
use mp_schema::Scene;

struct Backend {
    keys: Result<Vec<String>, StorageError>,
    values: BTreeMap<String, Result<Vec<u8>, StorageError>>,
    reads: Mutex<Vec<String>>,
}

impl Backend {
    fn new(keys: &[&str]) -> Self {
        Self {
            keys: Ok(keys.iter().map(|key| (*key).to_owned()).collect()),
            values: keys
                .iter()
                .map(|key| ((*key).to_owned(), Ok(b"data".to_vec())))
                .collect(),
            reads: Mutex::new(Vec::new()),
        }
    }
}

impl SyncStorage for Backend {
    fn read(&self, key: &str) -> Result<Vec<u8>, StorageError> {
        self.reads.lock().unwrap().push(key.to_owned());
        self.values
            .get(key)
            .cloned()
            .unwrap_or(Err(StorageError::NotFound))
    }
    fn list(&self) -> Result<Vec<String>, StorageError> {
        self.keys.clone()
    }
    fn save(&self, _: &str, _: &[u8]) -> Result<(), StorageError> {
        Err(StorageError::Unsupported)
    }
    fn delete(&self, _: &str) -> Result<(), StorageError> {
        Err(StorageError::Unsupported)
    }
    fn flush(&self) -> Result<(), StorageError> {
        Ok(())
    }
}

fn scene() -> Scene {
    serde_json::from_str(
        r#"{"name":"preload","canvas":{"width":64,"height":64},
        "root_entities":[{"id":7,"name":"player","components":{}}]}"#,
    )
    .unwrap()
}

struct Observe(Arc<AtomicUsize>);

impl GamePlugin for Observe {
    fn register(&self, app: &mut GameApp) {
        assert_eq!(app.storage().get("script.slot"), Some(b"data".as_slice()));
        assert!(app.find("player").is_none());
        self.0.fetch_add(1, Ordering::SeqCst);
        app.set_runtime_hook(Box::new(Observe(self.0.clone())));
    }
    fn on_scene_loaded(&self, app: &mut GameApp) {
        assert_eq!(app.storage().get("script.slot"), Some(b"data".as_slice()));
        assert!(app.find("player").is_some());
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

impl RuntimeHook for Observe {
    fn on_init(&mut self, app: &mut GameApp) {
        assert_eq!(app.storage().get("script.slot"), Some(b"data".as_slice()));
        self.0.fetch_add(1, Ordering::SeqCst);
    }
    fn on_fixed_tick(&mut self, _: &mut GameApp) {
        panic!("hydration must not add ticks");
    }
}

#[test]
fn sorted_preload_is_installed_before_registration_entities_and_init() {
    let backend = Backend::new(&["z", "script.slot", "a"]);
    let initial = MemoryStorage::from_backend(&backend).unwrap();
    assert_eq!(*backend.reads.lock().unwrap(), ["a", "script.slot", "z"]);
    let calls = Arc::new(AtomicUsize::new(0));
    let mut app = GameApp::from_scene_with_initial_storage(
        scene(),
        7,
        None,
        "scenes/main.scene.json",
        Some(&Observe(calls.clone())),
        initial,
    )
    .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(app.take_storage_reply_batch().iter().all(Option::is_none));
    app.prepare_initial_frame();
    app.prepare_initial_frame();
    assert_eq!(calls.load(Ordering::SeqCst), 3);
    assert_eq!(app.tick(), 0);
}

#[test]
fn missing_namespace_is_empty_but_listed_missing_values_abort() {
    let mut backend = Backend::new(&[]);
    assert!(MemoryStorage::from_backend(&backend).unwrap().is_empty());
    backend.keys = Err(StorageError::NotFound);
    assert!(MemoryStorage::from_backend(&backend).unwrap().is_empty());
    for error in [StorageError::Unsupported, StorageError::Io("list".into())] {
        backend.keys = Err(error.clone());
        assert_eq!(MemoryStorage::from_backend(&backend).unwrap_err(), error);
    }
    let mut backend = Backend::new(&["a", "b"]);
    for error in [
        StorageError::NotFound,
        StorageError::CorruptedOrInvalidated,
        StorageError::Io("read".into()),
    ] {
        backend.values.insert("b".into(), Err(error.clone()));
        assert_eq!(MemoryStorage::from_backend(&backend).unwrap_err(), error);
    }
}

#[test]
fn invalid_duplicate_and_over_quota_preloads_never_reach_callbacks() {
    let calls = Arc::new(AtomicUsize::new(0));
    let plugin = Observe(calls.clone());
    let mut oversized = Backend::new(&["script.slot"]);
    oversized
        .values
        .insert("script.slot".into(), Ok(vec![0; MAX_VALUE_BYTES + 1]));
    let keys: Vec<_> = (0..=MAX_STORAGE_KEYS).map(|i| format!("k{i}")).collect();
    let key_refs: Vec<_> = keys.iter().map(String::as_str).collect();
    let mut total = Backend::new(&[]);
    total.keys = Ok((0..17).map(|i| format!("k{i}")).collect());
    total.values = (0..17)
        .map(|i| (format!("k{i}"), Ok(vec![0; MAX_VALUE_BYTES])))
        .collect();
    for backend in [
        Backend::new(&["script.slot", "../bad"]),
        Backend::new(&["script.slot", "script.slot"]),
        oversized,
        Backend::new(&key_refs),
        total,
    ] {
        let result = MemoryStorage::from_backend(&backend).map(|initial| {
            GameApp::from_scene_with_initial_storage(
                scene(),
                7,
                None,
                "scenes/main.scene.json",
                Some(&plugin),
                initial,
            )
            .unwrap()
        });
        assert!(result.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
    for backend in [
        Backend::new(&["script.slot", "../bad"]),
        Backend::new(&["script.slot", "script.slot"]),
    ] {
        assert!(MemoryStorage::from_backend(&backend).is_err());
        assert!(backend.reads.lock().unwrap().is_empty());
    }
}

#[test]
fn default_constructor_and_explicit_empty_storage_match_without_io() {
    let ordinary = GameApp::from_scene(scene(), 42).unwrap();
    let explicit = GameApp::from_scene_with_initial_storage(
        scene(),
        42,
        None,
        "scenes/main.scene.json",
        None,
        MemoryStorage::new(),
    )
    .unwrap();
    assert_eq!(
        ordinary.snapshot().state_hash,
        explicit.snapshot().state_hash
    );
    assert!(ordinary.storage().is_empty() && explicit.storage().is_empty());
}
