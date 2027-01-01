//! Encrypted storage wire protocol and key validation.
//!
//! The JVM owns the ciphertext (`StorageCrypto.java`: AES-256-GCM,
//! `AndroidKeyStore`, `AtomicFile`). Rust only sends commands and decodes the
//! results, which arrive as [`crate::PlatformEvent::StorageEvent`]:
//!
//! ```json
//! {"key":"slot1","hex":"00ff"}        // read: value present
//! {"key":"slot1","missing":true}      // read: no such key
//! {"key":"slot1","ok":true}           // write
//! {"key":"slot1","ok":true,"deleted":true}
//! {"keys":["a","b"]}                  // list
//! {"key":"slot1","error":"corrupted"} // decrypt/parse failure
//! {"error":"list_failed"}             // the directory could not be listed
//! {"error":"bad_payload","key":"slot1"} // rejected command (key only if known)
//! ```
//!
//! Values cross the bridge as lower-case hex, so no base64 dependency is
//! needed on either side.

use std::collections::BTreeSet;
use std::fmt;

pub mod browser;
mod limits;
pub use limits::{
    MAX_STORAGE_KEYS, MAX_TOTAL_BYTES, MAX_VALUE_BYTES, StorageLimits, check_storage_write,
};

/// Longest accepted key.
pub const MAX_KEY_LEN: usize = 64;

/// Why a storage key was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageKeyError {
    /// Zero-length key.
    Empty,
    /// Longer than [`MAX_KEY_LEN`].
    TooLong,
    /// Starts with `.` (hidden/traversal-ish names are rejected).
    LeadingDot,
    /// Contains `..` (path traversal).
    Traversal,
    /// Contains a character outside `[A-Za-z0-9._-]`.
    InvalidChar(char),
}

impl fmt::Display for StorageKeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("storage key is empty"),
            Self::TooLong => write!(f, "storage key is longer than {MAX_KEY_LEN}"),
            Self::LeadingDot => f.write_str("storage key starts with '.'"),
            Self::Traversal => f.write_str("storage key contains '..'"),
            Self::InvalidChar(ch) => write!(f, "storage key contains {ch:?}"),
        }
    }
}

/// Validate a key: 1..=64 bytes of `[A-Za-z0-9._-]`, no `..`, no leading `.`.
pub fn validate_key(key: &str) -> Result<(), StorageKeyError> {
    if key.is_empty() {
        return Err(StorageKeyError::Empty);
    }
    if key.len() > MAX_KEY_LEN {
        return Err(StorageKeyError::TooLong);
    }
    if key.starts_with('.') {
        return Err(StorageKeyError::LeadingDot);
    }
    if key.contains("..") {
        return Err(StorageKeyError::Traversal);
    }
    for ch in key.chars() {
        if !(ch.is_ascii_alphanumeric() || ch == '.' || ch == '_' || ch == '-') {
            return Err(StorageKeyError::InvalidChar(ch));
        }
    }
    Ok(())
}

/// Lower-case hex encoding.
pub fn to_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0F) as usize] as char);
    }
    out
}

/// Hex decoding. Returns `None` for odd length or non-hex characters.
pub fn from_hex(hex: &str) -> Option<Vec<u8>> {
    if !hex.len().is_multiple_of(2) {
        return None;
    }
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(hex.len() / 2);
    for pair in bytes.as_chunks::<2>().0 {
        let high = (pair[0] as char).to_digit(16)?;
        let low = (pair[1] as char).to_digit(16)?;
        out.push(((high << 4) | low) as u8);
    }
    Some(out)
}

/// Why a blocking storage call failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageError {
    /// The backend cannot store data (no app-internal directory).
    Unsupported,
    /// The key does not exist.
    NotFound,
    /// The value exists but cannot be decoded or decrypted.
    CorruptedOrInvalidated,
    /// The key was rejected by [`validate_key`].
    InvalidKey(String),
    /// A storage quota (key count, value size, or total bytes) was exceeded.
    QuotaExceeded(String),
    /// Any other I/O failure, with the message.
    Io(String),
}

impl fmt::Display for StorageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => f.write_str("storage is not available"),
            Self::NotFound => f.write_str("storage key not found"),
            Self::CorruptedOrInvalidated => f.write_str("storage value is corrupted"),
            Self::InvalidKey(reason) => write!(f, "invalid storage key: {reason}"),
            Self::QuotaExceeded(message) => write!(f, "storage quota exceeded: {message}"),
            Self::Io(message) => write!(f, "storage I/O failed: {message}"),
        }
    }
}

/// Blocking storage backend for desktop tools, `mp sim` and tests.
///
/// Android stays asynchronous (`StorageService`) because each call hops to the
/// JVM; this trait is for backends that can answer immediately, so callers get
/// values and errors instead of events.
pub trait SyncStorage {
    /// Read.
    fn read(&self, key: &str) -> Result<Vec<u8>, StorageError>;
    /// Save.
    fn save(&self, key: &str, value: &[u8]) -> Result<(), StorageError>;
    /// Delete.
    fn delete(&self, key: &str) -> Result<(), StorageError>;
    /// List.
    fn list(&self) -> Result<Vec<String>, StorageError>;

    /// Force pending writes to disk. In-memory backends do nothing.
    fn flush(&self) -> Result<(), StorageError>;

    /// Serialize `value` as JSON and save it.
    fn save_json<T: serde::Serialize + ?Sized>(
        &self,
        key: &str,
        value: &T,
    ) -> Result<(), StorageError> {
        let bytes =
            serde_json::to_vec(value).map_err(|error| StorageError::Io(error.to_string()))?;
        self.save(key, &bytes)
    }

    /// Read a JSON value. Invalid JSON is reported as
    /// [`StorageError::CorruptedOrInvalidated`].
    fn load_json<T: serde::de::DeserializeOwned>(&self, key: &str) -> Result<T, StorageError> {
        let bytes = self.read(key)?;
        serde_json::from_slice(&bytes).map_err(|_| StorageError::CorruptedOrInvalidated)
    }
}

/// A decoded storage result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageReply {
    /// A value read back from the encrypted store.
    Value {
        /// Key.
        key: String,
        /// Value.
        value: Vec<u8>,
    },
    /// The key does not exist.
    Missing {
        /// Key.
        key: String,
    },
    /// A write succeeded.
    Written {
        /// Key.
        key: String,
    },
    /// A delete succeeded.
    Deleted {
        /// Key.
        key: String,
    },
    /// Every stored key.
    Keys(Vec<String>),
    /// The value exists but cannot be decrypted.
    Corrupted {
        /// Key.
        key: String,
    },
    /// Every earlier write reached the disk.
    Flushed,
    /// The command was rejected before it reached the store (missing key,
    /// missing/odd `hex`, …). Carries the key when the command named one.
    BadPayload {
        /// Key.
        key: Option<String>,
    },
    /// The directory could not be listed. Distinct from [`Self::Corrupted`]:
    /// no single key failed to decrypt.
    ListFailed,
    /// A storage backend error distinct from malformed commands and damaged data.
    Failed {
        /// Key.
        key: Option<String>,
        /// Reason.
        reason: String,
    },
    /// The payload is not a storage reply.
    Invalid,
}

impl StorageReply {
    /// Key this reply refers to, when it names exactly one.
    pub fn key(&self) -> Option<&str> {
        match self {
            Self::Value { key, .. }
            | Self::Missing { key }
            | Self::Written { key }
            | Self::Deleted { key }
            | Self::Corrupted { key } => Some(key),
            Self::BadPayload { key } | Self::Failed { key, .. } => key.as_deref(),
            Self::Keys(_) | Self::Flushed | Self::ListFailed | Self::Invalid => None,
        }
    }
}

/// Decode the UTF-8 JSON payload of a `STORAGE_EVENT`.
pub fn decode_reply(payload: &[u8]) -> StorageReply {
    let Ok(text) = std::str::from_utf8(payload) else {
        return StorageReply::Invalid;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return StorageReply::Invalid;
    };
    if let Some(keys) = value.get("keys").and_then(|keys| keys.as_array()) {
        let keys = keys
            .iter()
            .filter_map(|key| key.as_str().map(str::to_owned))
            .collect();
        return StorageReply::Keys(keys);
    }
    if value
        .get("flushed")
        .and_then(|flushed| flushed.as_bool())
        .unwrap_or(false)
    {
        return StorageReply::Flushed;
    }
    // Errors are decoded before the key requirement: `bad_payload` may not
    // name a key at all (the command itself was unparseable).
    let key = value.get("key").and_then(|key| key.as_str());
    if let Some(error) = value.get("error").and_then(|error| error.as_str()) {
        return match (error, key) {
            ("corrupted", Some(key)) => StorageReply::Corrupted {
                key: key.to_owned(),
            },
            ("list_failed", _) => StorageReply::ListFailed,
            ("unsupported", _) => StorageReply::Failed {
                key: key.map(str::to_owned),
                reason: "unsupported".to_owned(),
            },
            ("io", _) => StorageReply::Failed {
                key: key.map(str::to_owned),
                reason: value
                    .get("detail")
                    .and_then(|detail| detail.as_str())
                    .map_or_else(|| "io".to_owned(), |detail| format!("io: {detail}")),
            },
            ("quota_exceeded", _) => StorageReply::Failed {
                key: key.map(str::to_owned),
                reason: value
                    .get("detail")
                    .and_then(|detail| detail.as_str())
                    .map_or_else(
                        || "quota_exceeded".to_owned(),
                        |detail| format!("quota_exceeded: {detail}"),
                    ),
            },
            ("value_too_large", _) => StorageReply::Failed {
                key: key.map(str::to_owned),
                reason: "value_too_large".to_owned(),
            },
            ("bad_payload", _) => StorageReply::BadPayload {
                key: key.map(str::to_owned),
            },
            _ => StorageReply::Invalid,
        };
    }
    let Some(key) = key else {
        return StorageReply::Invalid;
    };
    if let Some(hex) = value.get("hex").and_then(|hex| hex.as_str()) {
        return match from_hex(hex) {
            Some(bytes) => StorageReply::Value {
                key: key.to_owned(),
                value: bytes,
            },
            None => StorageReply::Corrupted {
                key: key.to_owned(),
            },
        };
    }
    if value
        .get("missing")
        .and_then(|missing| missing.as_bool())
        .unwrap_or(false)
    {
        return StorageReply::Missing {
            key: key.to_owned(),
        };
    }
    if value
        .get("deleted")
        .and_then(|deleted| deleted.as_bool())
        .unwrap_or(false)
    {
        return StorageReply::Deleted {
            key: key.to_owned(),
        };
    }
    if value.get("ok").and_then(|ok| ok.as_bool()).unwrap_or(false) {
        return StorageReply::Written {
            key: key.to_owned(),
        };
    }
    StorageReply::Invalid
}

/// Tracks keys whose ciphertext cannot be decrypted.
///
/// A later `save` or `delete` for the same key clears the flag, so the game
/// recovers by writing a fresh value instead of retrying the broken one.
#[derive(Clone, Debug, Default)]
pub struct StorageState {
    corrupted: BTreeSet<String>,
}

impl StorageState {
    /// Create a new instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Record that `key` failed to decrypt.
    pub fn mark_corrupted(&mut self, key: &str) {
        self.corrupted.insert(key.to_owned());
    }

    /// Clear the flag after a successful write or delete.
    pub fn clear(&mut self, key: &str) {
        self.corrupted.remove(key);
    }

    /// Return `true` if corrupted.
    pub fn is_corrupted(&self, key: &str) -> bool {
        self.corrupted.contains(key)
    }

    /// Corrupted keys.
    pub fn corrupted_keys(&self) -> impl Iterator<Item = &str> {
        self.corrupted.iter().map(String::as_str)
    }

    /// Fold one reply into the state. Returns the reply unchanged so callers
    /// can act on it.
    pub fn apply(&mut self, reply: StorageReply) -> StorageReply {
        match &reply {
            StorageReply::Corrupted { key } => self.mark_corrupted(key),
            StorageReply::Written { key } | StorageReply::Deleted { key } => self.clear(key),
            _ => {}
        }
        reply
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_strictly_validated() {
        for key in ["slot1", "save.1", "a_b-c", &"a".repeat(MAX_KEY_LEN)] {
            assert_eq!(validate_key(key), Ok(()), "{key}");
        }
        assert_eq!(validate_key(""), Err(StorageKeyError::Empty));
        assert_eq!(
            validate_key(&"a".repeat(MAX_KEY_LEN + 1)),
            Err(StorageKeyError::TooLong)
        );
        assert_eq!(validate_key(".hidden"), Err(StorageKeyError::LeadingDot));
        assert_eq!(validate_key("a..b"), Err(StorageKeyError::Traversal));
        assert_eq!(validate_key("a/b"), Err(StorageKeyError::InvalidChar('/')));
        assert_eq!(
            validate_key("a\\b"),
            Err(StorageKeyError::InvalidChar('\\'))
        );
        assert_eq!(validate_key("a b"), Err(StorageKeyError::InvalidChar(' ')));
    }

    #[test]
    fn hex_round_trips() {
        assert_eq!(to_hex(&[0x00, 0x0f, 0xff]), "000fff");
        assert_eq!(from_hex("000fff"), Some(vec![0x00, 0x0f, 0xff]));
        assert_eq!(from_hex("abc"), None);
        assert_eq!(from_hex("zz"), None);
    }

    #[test]
    fn replies_decode() {
        assert_eq!(
            decode_reply(br#"{"key":"a","hex":"01ff"}"#),
            StorageReply::Value {
                key: "a".into(),
                value: vec![1, 255]
            }
        );
        assert_eq!(
            decode_reply(br#"{"key":"a","missing":true}"#),
            StorageReply::Missing { key: "a".into() }
        );
        assert_eq!(
            decode_reply(br#"{"key":"a","ok":true}"#),
            StorageReply::Written { key: "a".into() }
        );
        assert_eq!(
            decode_reply(br#"{"key":"a","ok":true,"deleted":true}"#),
            StorageReply::Deleted { key: "a".into() }
        );
        assert_eq!(
            decode_reply(br#"{"keys":["a","b"]}"#),
            StorageReply::Keys(vec!["a".into(), "b".into()])
        );
        assert_eq!(
            decode_reply(br#"{"key":"a","error":"corrupted"}"#),
            StorageReply::Corrupted { key: "a".into() }
        );
        assert_eq!(
            decode_reply(br#"{"error":"bad_payload","key":"a"}"#),
            StorageReply::BadPayload {
                key: Some("a".into())
            }
        );
        assert_eq!(
            decode_reply(br#"{"error":"bad_payload"}"#),
            StorageReply::BadPayload { key: None }
        );
        assert_eq!(
            decode_reply(br#"{"error":"list_failed"}"#),
            StorageReply::ListFailed
        );
        assert_eq!(
            decode_reply(br#"{"key":"a","error":"list_failed"}"#),
            StorageReply::ListFailed,
            "list_failed names no key, even when one is echoed"
        );
        assert_eq!(
            decode_reply(br#"{"key":"a","error":"other"}"#),
            StorageReply::Invalid
        );
        assert_eq!(decode_reply(br#"{"flushed":true}"#), StorageReply::Flushed);
        assert_eq!(decode_reply(b"not json"), StorageReply::Invalid);
        assert_eq!(decode_reply(b"\xff"), StorageReply::Invalid);
    }

    #[test]
    fn corrupted_flag_clears_on_recovery() {
        let mut state = StorageState::new();
        state.apply(StorageReply::Corrupted {
            key: "slot1".into(),
        });
        assert!(state.is_corrupted("slot1"));

        state.apply(StorageReply::Written {
            key: "slot1".into(),
        });
        assert!(!state.is_corrupted("slot1"));

        state.apply(StorageReply::Corrupted {
            key: "slot2".into(),
        });
        state.apply(StorageReply::Deleted {
            key: "slot2".into(),
        });
        assert!(!state.is_corrupted("slot2"));
        assert_eq!(state.corrupted_keys().count(), 0);
    }
}

#[test]
fn value_too_large_decodes_as_keyed_failure() {
    assert_eq!(
        decode_reply(br#"{"key":"save1","error":"value_too_large"}"#),
        StorageReply::Failed {
            key: Some("save1".to_owned()),
            reason: "value_too_large".to_owned(),
        }
    );
}

#[test]
fn storage_io_failure_is_not_corruption() {
    assert!(
        matches!(decode_reply(br#"{"key":"a","error":"io","detail":"disk full"}"#),StorageReply::Failed{key:Some(key),..} if key=="a")
    );
    let crypto =
        include_str!("../../mp_cli/templates/android/app/src/main/java/StorageCrypto.java");
    assert_eq!(crypto.matches("synchronized (FILE_LOCK)").count(), 4);
    assert!(crypto.contains("synchronized (FILE_LOCK)"));
    assert!(crypto.contains("error instanceof Corrupted"));
}

#[test]
fn quota_exceeded_decodes_as_failed_with_key_and_detail() {
    assert_eq!(
        decode_reply(br#"{"key":"save1","error":"quota_exceeded","detail":"limit reached"}"#),
        StorageReply::Failed {
            key: Some("save1".to_owned()),
            reason: "quota_exceeded: limit reached".to_owned(),
        }
    );
    assert_eq!(
        decode_reply(br#"{"error":"quota_exceeded"}"#),
        StorageReply::Failed {
            key: None,
            reason: "quota_exceeded".to_owned(),
        }
    );
}
