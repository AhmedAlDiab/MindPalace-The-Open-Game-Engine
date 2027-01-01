//! Shared mock backing, storage port, and manifest fixtures for `host_loop` tests.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

use mp_platform::assets::MemoryAssetSource;
use mp_platform::storage::browser::{BrowserStorage, BrowserStorageBacking, encode_storage_reply};
use mp_platform::storage::{StorageError, StorageReply, SyncStorage};
use mp_platform::{AssetSource, PlatformEvent};
use mp_runtime::StorageRequest;
use mp_runtime::host_requests::MAX_STORAGE_REPLIES;
use mp_schema::Scene;

use crate::bundle::BundleManifest;
use crate::host_storage::{WebStoragePort, execute_browser_storage_request};

#[derive(Clone, Default)]
pub(super) struct MockBrowserBacking {
    values: Arc<Mutex<BTreeMap<String, String>>>,
    flushes: Arc<Mutex<u32>>,
}

impl MockBrowserBacking {
    pub(super) fn insert_raw(&self, key: &str, value: &str) {
        self.values
            .lock()
            .unwrap()
            .insert(key.to_owned(), value.to_owned());
    }

    pub(super) fn flush_count(&self) -> u32 {
        *self.flushes.lock().unwrap()
    }
}

impl BrowserStorageBacking for MockBrowserBacking {
    fn length(&self) -> Result<u32, StorageError> {
        Ok(self.values.lock().unwrap().len() as u32)
    }

    fn key(&self, index: u32) -> Result<Option<String>, StorageError> {
        Ok(self
            .values
            .lock()
            .unwrap()
            .keys()
            .nth(index as usize)
            .cloned())
    }

    fn get_item(&self, key: &str) -> Result<Option<String>, StorageError> {
        Ok(self.values.lock().unwrap().get(key).cloned())
    }

    fn set_item(&self, key: &str, value: &str) -> Result<(), StorageError> {
        self.values
            .lock()
            .unwrap()
            .insert(key.to_owned(), value.to_owned());
        Ok(())
    }

    fn remove_item(&self, key: &str) -> Result<(), StorageError> {
        self.values.lock().unwrap().remove(key);
        Ok(())
    }
}

pub(super) struct MockStoragePort {
    pub(super) namespace: String,
    pub(super) probe: Result<bool, StorageError>,
    pub(super) backing: MockBrowserBacking,
    events: Mutex<VecDeque<PlatformEvent>>,
}

impl MockStoragePort {
    pub(super) fn new(
        namespace: &str,
        probe: Result<bool, StorageError>,
        backing: MockBrowserBacking,
    ) -> Self {
        Self {
            namespace: namespace.to_owned(),
            probe,
            backing,
            events: Mutex::new(VecDeque::new()),
        }
    }

    pub(super) fn enqueue_raw(&self, reply: StorageReply) {
        self.events
            .lock()
            .unwrap()
            .push_back(PlatformEvent::StorageEvent(encode_storage_reply(&reply)));
    }
}

impl WebStoragePort for MockStoragePort {
    fn storage_probe(&self) -> Result<bool, StorageError> {
        self.probe.clone()
    }

    fn pending_storage_events(&self) -> usize {
        self.events.lock().unwrap().len()
    }

    fn dispatch_storage_request(&self, request: StorageRequest) {
        let reply = execute_browser_storage_request(
            &self.namespace,
            &self.probe,
            || self.backing.clone(),
            request,
        );
        self.enqueue_raw(reply);
    }

    fn take_storage_events(&self, limit: usize) -> [Option<PlatformEvent>; MAX_STORAGE_REPLIES] {
        let mut events = self.events.lock().unwrap();
        let count = limit.min(MAX_STORAGE_REPLIES);
        std::array::from_fn(|index| {
            if index < count {
                events.pop_front()
            } else {
                None
            }
        })
    }

    fn sync_flush_storage(&self) -> Result<(), StorageError> {
        if !self.probe.clone()? {
            return Err(StorageError::Unsupported);
        }
        BrowserStorage::new(&self.namespace, self.backing.clone()).flush()?;
        *self.backing.flushes.lock().unwrap() += 1;
        Ok(())
    }
}

pub(super) fn test_scene() -> Scene {
    serde_json::from_str(r#"{"name":"hybrid","canvas":{"width":64,"height":64}}"#).unwrap()
}

pub(super) fn test_manifest(scripting: bool) -> BundleManifest {
    let mut assets = vec!["scenes/main.scene.json".to_owned()];
    if scripting {
        assets.push("scripts/main.luau".to_owned());
    }
    BundleManifest {
        format: 1,
        project_id: "hybrid.test".to_owned(),
        scene: "scenes/main.scene.json".to_owned(),
        seed: 42,
        scripting,
        script_entry: scripting.then(|| "scripts/main.luau".to_owned()),
        ads: false,
        billing: false,
        play_games: false,
        backend: crate::WebBackend::Auto,
        max_ticks_per_frame: None,
        catch_up: false,
        assets,
    }
}

pub(super) fn empty_source() -> Arc<dyn AssetSource> {
    Arc::new(MemoryAssetSource::new(64 * 1024, 16))
}
