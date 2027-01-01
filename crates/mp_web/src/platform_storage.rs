//! Reacquired localStorage handles over the portable bounded storage core.

use std::path::PathBuf;

use mp_platform::storage::browser::{
    BrowserStorage, BrowserStorageBacking, classify_browser_storage_error, encode_storage_reply,
};
use mp_platform::storage::{StorageError, StorageReply, SyncStorage};
use mp_platform::{PlatformEvent, StorageService};
use mp_runtime::StorageRequest;

use crate::host_storage;
use crate::platform::BrowserPlatform;

/// No JS handles cross service trait boundaries or survive an operation.
struct LocalStorageBacking;

impl BrowserStorageBacking for LocalStorageBacking {
    fn length(&self) -> Result<u32, StorageError> {
        local_storage()?.length().map_err(js_storage_error)
    }

    fn key(&self, index: u32) -> Result<Option<String>, StorageError> {
        local_storage()?.key(index).map_err(js_storage_error)
    }

    fn get_item(&self, key: &str) -> Result<Option<String>, StorageError> {
        local_storage()?.get_item(key).map_err(js_storage_error)
    }

    fn set_item(&self, key: &str, value: &str) -> Result<(), StorageError> {
        local_storage()?
            .set_item(key, value)
            .map_err(js_storage_error)
    }

    fn remove_item(&self, key: &str) -> Result<(), StorageError> {
        local_storage()?.remove_item(key).map_err(js_storage_error)
    }
}

/// Inspect only accessor availability; namespace validation belongs to hydration.
pub(crate) fn probe_storage() -> Result<bool, StorageError> {
    match local_storage() {
        Ok(_) => Ok(true),
        Err(StorageError::Unsupported) => Ok(false),
        Err(error) => Err(error),
    }
}

fn local_storage() -> Result<web_sys::Storage, StorageError> {
    web_sys::window()
        .ok_or(StorageError::Unsupported)?
        .local_storage()
        .map_err(js_storage_error)?
        .ok_or(StorageError::Unsupported)
}

fn js_storage_error(error: wasm_bindgen::JsValue) -> StorageError {
    let field = |name: &str| {
        js_sys::Reflect::get(&error, &wasm_bindgen::JsValue::from_str(name))
            .ok()
            .and_then(|value| value.as_string())
            .unwrap_or_default()
    };
    let name = field("name");
    let message = field("message");
    let text = error.as_string().unwrap_or_default();
    classify_browser_storage_error(&name, &format!("{message} {text}"))
}

impl BrowserPlatform {
    /// Hydrate before registration/init; only an unavailable startup accessor uses RAM.
    pub(crate) fn hydrate_storage(&self) -> Result<mp_runtime::MemoryStorage, StorageError> {
        host_storage::hydrate_browser_storage(
            self.namespace(),
            &self.storage_probe,
            LocalStorageBacking,
        )
    }

    /// Whether this session selected persistence at startup, without retrying the probe.
    pub(crate) fn storage_is_persistent(&self) -> bool {
        matches!(self.storage_probe, Ok(true))
    }

    /// Flush the backing store directly without enqueueing an unsolicited reply.
    pub(crate) fn sync_flush_storage(&self) -> Result<(), StorageError> {
        if !self.storage_probe.clone()? {
            return Err(StorageError::Unsupported);
        }
        BrowserStorage::new(self.namespace(), LocalStorageBacking).flush()
    }

    fn enqueue_reply(&self, reply: StorageReply) {
        self.enqueue(PlatformEvent::StorageEvent(encode_storage_reply(&reply)));
    }

    fn execute_request(&self, request: StorageRequest) {
        self.enqueue_reply(host_storage::execute_browser_storage_request(
            self.namespace(),
            &self.storage_probe,
            || LocalStorageBacking,
            request,
        ));
    }
}

impl StorageService for BrowserPlatform {
    fn internal_data_dir(&self) -> Option<PathBuf> {
        None
    }

    fn read(&self, key: &str) {
        self.execute_request(StorageRequest::Read {
            key: key.to_owned(),
        });
    }

    fn save(&self, key: &str, value: &[u8]) {
        self.execute_request(StorageRequest::Save {
            key: key.to_owned(),
            value: value.to_vec(),
        });
    }

    fn delete(&self, key: &str) {
        self.execute_request(StorageRequest::Delete {
            key: key.to_owned(),
        });
    }

    fn list(&self) {
        self.execute_request(StorageRequest::List);
    }

    fn flush(&self) {
        self.execute_request(StorageRequest::Flush);
    }
}
