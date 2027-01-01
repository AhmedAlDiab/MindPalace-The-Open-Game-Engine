//! Reacquired localStorage handles over the portable bounded storage core.

use std::path::PathBuf;

use mp_platform::storage::browser::{
    BrowserStorage, BrowserStorageBacking, classify_browser_storage_error, encode_storage_reply,
};
use mp_platform::storage::{StorageError, StorageReply, SyncStorage, validate_key};
use mp_platform::{PlatformEvent, StorageService};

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
        if self.storage_probe.clone()? {
            mp_runtime::MemoryStorage::from_backend(&BrowserStorage::new(
                self.namespace(),
                LocalStorageBacking,
            ))
        } else {
            Ok(mp_runtime::MemoryStorage::new())
        }
    }

    /// Whether this session selected persistence at startup, without retrying the probe.
    pub(crate) fn storage_is_persistent(&self) -> bool {
        matches!(self.storage_probe, Ok(true))
    }

    fn storage_backend(
        &self,
        key: Option<&str>,
    ) -> Result<BrowserStorage<LocalStorageBacking>, StorageError> {
        if let Some(key) = key {
            validate_key(key).map_err(|error| StorageError::InvalidKey(error.to_string()))?;
        }
        if !self.storage_probe.clone()? {
            return Err(StorageError::Unsupported);
        }
        Ok(BrowserStorage::new(self.namespace(), LocalStorageBacking))
    }

    fn enqueue_reply(&self, reply: StorageReply) {
        self.enqueue(PlatformEvent::StorageEvent(encode_storage_reply(&reply)));
    }

    fn fail(&self, key: Option<&str>, error: StorageError) {
        let key = key.map(str::to_owned);
        let reply = match error {
            StorageError::InvalidKey(_) => StorageReply::BadPayload { key },
            StorageError::CorruptedOrInvalidated if key.is_some() => StorageReply::Corrupted {
                key: key.unwrap_or_default(),
            },
            error => StorageReply::Failed {
                key,
                reason: match error {
                    StorageError::Unsupported => "unsupported".into(),
                    StorageError::QuotaExceeded(detail) => format!("quota_exceeded: {detail}"),
                    other => format!("io: {other}"),
                },
            },
        };
        self.enqueue_reply(reply);
    }
}

impl StorageService for BrowserPlatform {
    fn internal_data_dir(&self) -> Option<PathBuf> {
        None
    }

    fn read(&self, key: &str) {
        match self
            .storage_backend(Some(key))
            .and_then(|storage| storage.read(key))
        {
            Ok(value) => self.enqueue_reply(StorageReply::Value {
                key: key.into(),
                value,
            }),
            Err(StorageError::NotFound) => {
                self.enqueue_reply(StorageReply::Missing { key: key.into() })
            }
            Err(error) => self.fail(Some(key), error),
        }
    }

    fn save(&self, key: &str, value: &[u8]) {
        match self
            .storage_backend(Some(key))
            .and_then(|storage| storage.save(key, value))
        {
            Ok(()) => self.enqueue_reply(StorageReply::Written { key: key.into() }),
            Err(error) => self.fail(Some(key), error),
        }
    }

    fn delete(&self, key: &str) {
        match self
            .storage_backend(Some(key))
            .and_then(|storage| storage.delete(key))
        {
            Ok(()) => self.enqueue_reply(StorageReply::Deleted { key: key.into() }),
            Err(error) => self.fail(Some(key), error),
        }
    }

    fn list(&self) {
        match self
            .storage_backend(None)
            .and_then(|storage| storage.list())
        {
            Ok(keys) => self.enqueue_reply(StorageReply::Keys(keys)),
            Err(error) => self.fail(None, error),
        }
    }

    fn flush(&self) {
        match self
            .storage_backend(None)
            .and_then(|storage| storage.flush())
        {
            Ok(()) => self.enqueue_reply(StorageReply::Flushed),
            Err(error) => self.fail(None, error),
        }
    }
}
