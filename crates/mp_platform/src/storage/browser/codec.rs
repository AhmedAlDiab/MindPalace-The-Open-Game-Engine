//! Existing storage reply JSON, shared by the portable tests and wasm adapter.

use crate::storage::{StorageReply, to_hex};

/// Encode a storage completion using existing wire codes, including quota aliases.
/// Runtime `quota:` reasons normalize to the wire's `quota_exceeded:` spelling.
pub fn encode_storage_reply(reply: &StorageReply) -> Vec<u8> {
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
        StorageReply::Corrupted { key } => serde_json::json!({"key": key, "error": "corrupted"}),
        StorageReply::Flushed => serde_json::json!({"flushed": true}),
        StorageReply::BadPayload { key } => match key {
            Some(key) => serde_json::json!({"error": "bad_payload", "key": key}),
            None => serde_json::json!({"error": "bad_payload"}),
        },
        StorageReply::ListFailed => serde_json::json!({"error": "list_failed"}),
        StorageReply::Failed { key, reason } => {
            let (code, detail) = if reason == "unsupported" {
                ("unsupported", None)
            } else if reason == "quota" || reason == "quota_exceeded" {
                ("quota_exceeded", None)
            } else if let Some(detail) = reason
                .strip_prefix("quota: ")
                .or_else(|| reason.strip_prefix("quota_exceeded: "))
            {
                ("quota_exceeded", Some(detail))
            } else if reason == "value_too_large" {
                ("value_too_large", None)
            } else if reason == "io" {
                ("io", None)
            } else {
                ("io", Some(reason.strip_prefix("io: ").unwrap_or(reason)))
            };
            let mut object = serde_json::Map::new();
            object.insert("error".into(), code.into());
            if let Some(detail) = detail {
                object.insert("detail".into(), detail.into());
            }
            if let Some(key) = key {
                object.insert("key".into(), key.as_str().into());
            }
            serde_json::Value::Object(object)
        }
        StorageReply::Invalid => serde_json::json!({"error": "invalid"}),
    };
    serde_json::to_vec(&value).unwrap_or_else(|_| br#"{"error":"invalid"}"#.to_vec())
}
