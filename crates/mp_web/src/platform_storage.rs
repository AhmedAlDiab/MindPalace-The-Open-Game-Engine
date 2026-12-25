//! Browser `localStorage` storage service and storage reply encoding.

use std::collections::BTreeSet;
use std::path::PathBuf;

use mp_platform::storage::{StorageReply, from_hex, to_hex, validate_key};
use mp_platform::{PlatformEvent, StorageService};

use crate::platform::BrowserPlatform;

const PREFIX: &str = "mp_web";

impl BrowserPlatform {
    fn prefix(&self) -> String {
        format!("{PREFIX}:{}:", self.namespace())
    }

    fn storage_key(&self, key: &str) -> String {
        format!("{}{key}", self.prefix())
    }

    fn enqueue_reply(&self, reply: StorageReply) {
        self.enqueue(PlatformEvent::StorageEvent(encode_reply(&reply)));
    }

    fn fail(&self, key: Option<&str>, reason: &str) {
        self.enqueue_reply(StorageReply::Failed {
            key: key.map(str::to_owned),
            reason: reason.to_owned(),
        });
    }

    fn invalid_key(&self, key: &str) {
        self.enqueue_reply(StorageReply::BadPayload {
            key: Some(key.to_owned()),
        });
    }
}

fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

fn js_error_text(error: &wasm_bindgen::JsValue) -> String {
    let mut parts = Vec::new();
    if let Some(text) = error.as_string() {
        parts.push(text);
    }
    for name in ["name", "message"] {
        let key = wasm_bindgen::JsValue::from_str(name);
        if let Ok(value) = js_sys::Reflect::get(error, &key)
            && let Some(text) = value.as_string()
        {
            parts.push(text);
        }
    }
    parts.join(" ").to_ascii_lowercase()
}

fn error_reason(error: &wasm_bindgen::JsValue, quota: bool) -> String {
    let text = js_error_text(error);
    if quota && text.contains("quota") {
        "io: quota exceeded".to_owned()
    } else if text.contains("security")
        || text.contains("blocked")
        || text.contains("denied")
        || text.contains("disabled")
    {
        "unsupported".to_owned()
    } else {
        "io: storage error".to_owned()
    }
}

impl StorageService for BrowserPlatform {
    fn internal_data_dir(&self) -> Option<PathBuf> {
        None
    }

    fn read(&self, key: &str) {
        if validate_key(key).is_err() {
            self.invalid_key(key);
            return;
        }
        let Some(storage) = local_storage() else {
            self.fail(Some(key), "unsupported");
            return;
        };
        match storage.get_item(&self.storage_key(key)) {
            Ok(Some(hex)) => match from_hex(&hex) {
                Some(value) => self.enqueue_reply(StorageReply::Value {
                    key: key.to_owned(),
                    value,
                }),
                None => self.enqueue_reply(StorageReply::Corrupted {
                    key: key.to_owned(),
                }),
            },
            Ok(None) => self.enqueue_reply(StorageReply::Missing {
                key: key.to_owned(),
            }),
            Err(error) => self.fail(Some(key), &error_reason(&error, false)),
        }
    }

    fn save(&self, key: &str, value: &[u8]) {
        if validate_key(key).is_err() {
            self.invalid_key(key);
            return;
        }
        let Some(storage) = local_storage() else {
            self.fail(Some(key), "unsupported");
            return;
        };
        match storage.set_item(&self.storage_key(key), &to_hex(value)) {
            Ok(()) => self.enqueue_reply(StorageReply::Written {
                key: key.to_owned(),
            }),
            Err(error) => self.fail(Some(key), &error_reason(&error, true)),
        }
    }

    fn delete(&self, key: &str) {
        if validate_key(key).is_err() {
            self.invalid_key(key);
            return;
        }
        let Some(storage) = local_storage() else {
            self.fail(Some(key), "unsupported");
            return;
        };
        match storage.remove_item(&self.storage_key(key)) {
            Ok(()) => self.enqueue_reply(StorageReply::Deleted {
                key: key.to_owned(),
            }),
            Err(error) => self.fail(Some(key), &error_reason(&error, false)),
        }
    }

    fn list(&self) {
        let Some(storage) = local_storage() else {
            self.fail(None, "unsupported");
            return;
        };
        let Ok(length) = storage.length() else {
            self.enqueue_reply(StorageReply::ListFailed);
            return;
        };
        let prefix = self.prefix();
        let mut keys = BTreeSet::new();
        for index in 0..length {
            match storage.key(index) {
                Ok(Some(raw)) => {
                    if let Some(logical) = raw.strip_prefix(&prefix)
                        && validate_key(logical).is_ok()
                    {
                        keys.insert(logical.to_owned());
                    }
                }
                Ok(None) => {}
                Err(_) => {
                    self.enqueue_reply(StorageReply::ListFailed);
                    return;
                }
            }
        }
        self.enqueue_reply(StorageReply::Keys(keys.into_iter().collect()));
    }

    fn flush(&self) {
        if local_storage().is_some() {
            self.enqueue_reply(StorageReply::Flushed);
        } else {
            self.fail(None, "unsupported");
        }
    }
}

fn encode_reply(reply: &StorageReply) -> Vec<u8> {
    let value = match reply {
        StorageReply::Value { key, value } => {
            serde_json::json!({"key": key, "hex": to_hex(value)})
        }
        StorageReply::Missing { key } => serde_json::json!({"key": key, "missing": true}),
        StorageReply::Written { key } => serde_json::json!({"key": key, "ok": true}),
        StorageReply::Deleted { key } => {
            serde_json::json!({"key": key, "ok": true, "deleted": true})
        }
        StorageReply::Keys(keys) => serde_json::json!({"keys": keys}),
        StorageReply::Corrupted { key } => {
            serde_json::json!({"key": key, "error": "corrupted"})
        }
        StorageReply::Flushed => serde_json::json!({"flushed": true}),
        StorageReply::BadPayload { key } => match key {
            Some(key) => serde_json::json!({"error": "bad_payload", "key": key}),
            None => serde_json::json!({"error": "bad_payload"}),
        },
        StorageReply::ListFailed => serde_json::json!({"error": "list_failed"}),
        StorageReply::Failed { key, reason } => {
            let (code, detail) = if reason.as_str() == "unsupported" {
                ("unsupported", None)
            } else if let Some(detail) = reason.strip_prefix("io: ") {
                ("io", Some(detail))
            } else if reason.as_str() == "io" {
                ("io", None)
            } else {
                ("io", Some(reason.as_str()))
            };
            let mut object = serde_json::Map::new();
            object.insert("error".to_owned(), code.into());
            if let Some(detail) = detail {
                object.insert("detail".to_owned(), detail.into());
            }
            if let Some(key) = key {
                object.insert("key".to_owned(), key.as_str().into());
            }
            serde_json::Value::Object(object)
        }
        StorageReply::Invalid => serde_json::json!({"error": "invalid"}),
    };
    serde_json::to_vec(&value).unwrap_or_else(|_| br#"{"error":"invalid"}"#.to_vec())
}
