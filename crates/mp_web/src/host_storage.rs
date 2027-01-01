//! Portable browser storage hydration, request execution, turn pumping, and flushes.

use mp_platform::PlatformEvent;
use mp_platform::storage::browser::{BrowserStorage, BrowserStorageBacking};
use mp_platform::storage::{StorageError, StorageReply, SyncStorage, validate_key};
use mp_runtime::host_requests::MAX_STORAGE_REPLIES;
use mp_runtime::{GameApp, MemoryStorage, StorageRequest};

use crate::error::WebError;

/// Hydrate before registration/init; only an unavailable startup accessor uses RAM.
pub(crate) fn hydrate_browser_storage<B: BrowserStorageBacking>(
    namespace: &str,
    probe: &Result<bool, StorageError>,
    backing: B,
) -> Result<MemoryStorage, StorageError> {
    if probe.clone()? {
        MemoryStorage::from_backend(&BrowserStorage::new(namespace, backing))
    } else {
        Ok(MemoryStorage::new())
    }
}

pub(crate) fn storage_error_to_reply(key: Option<&str>, error: StorageError) -> StorageReply {
    let key = key.map(str::to_owned);
    match error {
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
    }
}

/// Execute one storage request against a fresh browser storage backing.
pub(crate) fn execute_browser_storage_request<B: BrowserStorageBacking>(
    namespace: &str,
    probe: &Result<bool, StorageError>,
    backing: impl Fn() -> B,
    request: StorageRequest,
) -> StorageReply {
    let key = match &request {
        StorageRequest::Read { key }
        | StorageRequest::Save { key, .. }
        | StorageRequest::Delete { key } => Some(key.clone()),
        StorageRequest::List | StorageRequest::Flush => None,
    };
    let result = (|| -> Result<StorageReply, StorageError> {
        if let Some(ref k) = key {
            validate_key(k).map_err(|error| StorageError::InvalidKey(error.to_string()))?;
        }
        if !probe.clone()? {
            return Err(StorageError::Unsupported);
        }
        let storage = BrowserStorage::new(namespace, backing());
        Ok(match request {
            StorageRequest::Read { key } => match storage.read(&key) {
                Ok(value) => StorageReply::Value { key, value },
                Err(StorageError::NotFound) => StorageReply::Missing { key },
                Err(error) => return Err(error),
            },
            StorageRequest::Save { key, value } => {
                storage.save(&key, &value)?;
                StorageReply::Written { key }
            }
            StorageRequest::Delete { key } => {
                storage.delete(&key)?;
                StorageReply::Deleted { key }
            }
            StorageRequest::List => StorageReply::Keys(storage.list()?),
            StorageRequest::Flush => {
                storage.flush()?;
                StorageReply::Flushed
            }
        })
    })();
    match result {
        Ok(reply) => reply,
        Err(error) => storage_error_to_reply(key.as_deref(), error),
    }
}

/// Storage transport seam shared by the wasm `BrowserPlatform` and host tests.
pub(crate) trait WebStoragePort {
    fn storage_probe(&self) -> Result<bool, StorageError>;
    fn pending_storage_events(&self) -> usize;
    fn dispatch_storage_request(&self, request: StorageRequest);
    fn take_storage_events(&self, limit: usize) -> [Option<PlatformEvent>; MAX_STORAGE_REPLIES];
    fn sync_flush_storage(&self) -> Result<(), StorageError>;
}

/// Service one capacity-bounded storage request/completion turn.
pub(crate) fn pump_storage_turn(
    app: &mut GameApp,
    port: &impl WebStoragePort,
) -> Result<(), WebError> {
    let pending = port.pending_storage_events();
    match port.storage_probe() {
        Ok(true) => {
            let budget = app.storage_reply_slots_remaining().saturating_sub(pending);
            let requests = app.take_storage_request_batch(budget);
            for request in requests.into_iter().flatten() {
                port.dispatch_storage_request(request);
            }
        }
        Ok(false) => {
            if pending != 0 {
                return Err(WebError::new(
                    "unexpected storage completion in nonpersistent session",
                ));
            }
            mp_runtime::host_requests::drain_memory_storage(app);
        }
        Err(error) => {
            return Err(WebError::new(format!(
                "browser storage startup failed: {error}"
            )));
        }
    }
    let completions = port.take_storage_events(app.storage_reply_slots_remaining());
    for event in completions.into_iter().flatten() {
        if let PlatformEvent::StorageEvent(payload) = event {
            app.apply_storage_reply(mp_platform::decode_reply(&payload));
        }
    }
    Ok(())
}

pub(crate) fn warn_storage(message: &str) {
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    web_sys::console::warn_1(&wasm_bindgen::JsValue::from_str(message));
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    eprintln!("{message}");
}

/// Flush on hide/bfcache without discarding unread replies or forging `Flushed`.
pub(crate) fn flush_storage_hidden(
    app: &mut GameApp,
    port: &impl WebStoragePort,
) -> Result<(), WebError> {
    pump_storage_turn(app, port)?;
    if matches!(port.storage_probe(), Ok(true))
        && let Err(err) = port.sync_flush_storage()
    {
        warn_storage(&format!("browser storage sync flush failed: {err}"));
    }
    Ok(())
}

/// Drain pending storage in two bounded turns on terminal unload, then flush.
pub(crate) fn flush_storage_unload(
    app: &mut GameApp,
    port: &impl WebStoragePort,
) -> Result<(), WebError> {
    if matches!(port.storage_probe(), Ok(true)) {
        if app.storage_reply_slots_remaining() == 0 {
            let _ = app.take_storage_reply_batch();
        }
        pump_storage_turn(app, port)?;
        let _ = app.take_storage_reply_batch();
        pump_storage_turn(app, port)?;
        if let Err(err) = port.sync_flush_storage() {
            warn_storage(&format!("browser storage sync flush failed: {err}"));
        }
        Ok(())
    } else {
        pump_storage_turn(app, port)
    }
}
