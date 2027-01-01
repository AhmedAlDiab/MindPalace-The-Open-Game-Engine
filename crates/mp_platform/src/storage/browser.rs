//! Portable, quota-bounded browser storage using the legacy namespaced hex format.

use super::{
    MAX_VALUE_BYTES, StorageError, StorageLimits, SyncStorage, check_storage_write, from_hex,
    to_hex, validate_key,
};

mod codec;
pub use codec::encode_storage_reply;

/// String storage operations, reacquiring browser handles in the wasm adapter.
pub trait BrowserStorageBacking: Send + Sync {
    /// Number of physical keys, including unrelated namespaces.
    fn length(&self) -> Result<u32, StorageError>;
    /// Physical key at an enumeration index; disappearance must remain visible.
    fn key(&self, index: u32) -> Result<Option<String>, StorageError>;
    /// Read a physical string value without changing it.
    fn get_item(&self, key: &str) -> Result<Option<String>, StorageError>;
    /// Replace one physical string value atomically or return an error.
    fn set_item(&self, key: &str, value: &str) -> Result<(), StorageError>;
    /// Remove a physical key, succeeding if it is already absent.
    fn remove_item(&self, key: &str) -> Result<(), StorageError>;
}

/// One browser namespace with canonical decoded-byte quotas and no inventory cache.
pub struct BrowserStorage<B: BrowserStorageBacking> {
    namespace: String,
    prefix: String,
    limits: StorageLimits,
    backing: B,
}

impl<B: BrowserStorageBacking> BrowserStorage<B> {
    /// Use `mp_web:<sanitized namespace>:<logical key>` without migrating old data.
    pub fn new(namespace: &str, backing: B) -> Self {
        let namespace = sanitize_browser_namespace(namespace);
        let prefix = format!("mp_web:{namespace}:");
        Self {
            namespace,
            prefix,
            limits: StorageLimits::default(),
            backing,
        }
    }

    /// Sanitized namespace, excluding the physical `mp_web:` prefix.
    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    fn storage_key(&self, key: &str) -> Result<String, StorageError> {
        validate_key(key).map_err(|error| StorageError::InvalidKey(error.to_string()))?;
        Ok(format!("{}{key}", self.prefix))
    }

    fn inventory(&self) -> Result<Vec<(String, usize)>, StorageError> {
        let count = self.backing.length()?;
        let mut slots: Vec<(String, usize)> = Vec::new();
        let mut total = 0usize;
        for index in 0..count {
            let raw = self.backing.key(index)?.ok_or_else(|| {
                StorageError::Io("browser storage key disappeared during enumeration".into())
            })?;
            let Some(key) = raw.strip_prefix(&self.prefix) else {
                continue;
            };
            validate_key(key).map_err(|error| StorageError::InvalidKey(error.to_string()))?;
            if slots.iter().any(|(name, _)| name == key) {
                return Err(StorageError::Io("duplicate browser storage key".into()));
            }
            // Check the key budget before reading or collecting another own value.
            check_storage_write(self.limits, key, slots.len(), total, None, 0)?;
            let hex = self.backing.get_item(&raw)?.ok_or_else(|| {
                StorageError::Io("browser storage value disappeared during enumeration".into())
            })?;
            let length = encoded_value_len(&hex)?;
            check_storage_write(self.limits, key, slots.len(), total, None, length)?;
            total = total.checked_add(length).ok_or_else(|| {
                StorageError::QuotaExceeded("browser storage byte total overflow".into())
            })?;
            slots.push((key.to_owned(), length));
        }
        slots.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        Ok(slots)
    }
}

fn encoded_value_len(hex: &str) -> Result<usize, StorageError> {
    // Reject oversize before hex decoding can allocate a decoded value.
    if hex.len() > 2 * MAX_VALUE_BYTES {
        return Err(StorageError::QuotaExceeded(
            "browser storage value is too large".into(),
        ));
    }
    if !hex.len().is_multiple_of(2) || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(StorageError::CorruptedOrInvalidated);
    }
    Ok(hex.len() / 2)
}

impl<B: BrowserStorageBacking> SyncStorage for BrowserStorage<B> {
    fn read(&self, key: &str) -> Result<Vec<u8>, StorageError> {
        let raw = self.storage_key(key)?;
        let hex = self.backing.get_item(&raw)?.ok_or(StorageError::NotFound)?;
        encoded_value_len(&hex)?;
        from_hex(&hex).ok_or(StorageError::CorruptedOrInvalidated)
    }

    fn save(&self, key: &str, value: &[u8]) -> Result<(), StorageError> {
        let raw = self.storage_key(key)?;
        check_storage_write(self.limits, key, 0, 0, None, value.len())?;
        let slots = self.inventory()?;
        let total = slots.iter().map(|(_, length)| length).sum();
        let previous = slots
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, length)| *length);
        check_storage_write(self.limits, key, slots.len(), total, previous, value.len())?;
        // shortcut: other tabs can race the inventory; coordinate writers if shared quotas are needed.
        self.backing.set_item(&raw, &to_hex(value))
    }

    fn delete(&self, key: &str) -> Result<(), StorageError> {
        self.backing.remove_item(&self.storage_key(key)?)
    }

    fn list(&self) -> Result<Vec<String>, StorageError> {
        Ok(self.inventory()?.into_iter().map(|(key, _)| key).collect())
    }

    fn flush(&self) -> Result<(), StorageError> {
        // localStorage acknowledges synchronously; this is not an OS power-loss guarantee.
        self.backing.length().map(|_| ())
    }
}

/// Preserve legacy ASCII alphanumerics and `._-`, capped at 128 retained characters.
/// An empty filtered namespace becomes `default`.
pub fn sanitize_browser_namespace(namespace: &str) -> String {
    let cleaned: String = namespace
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
        .take(128)
        .collect();
    if cleaned.is_empty() {
        "default".into()
    } else {
        cleaned
    }
}

/// Classify browser exception text, prioritizing quota over security/denial wording.
/// Unknown exceptions remain visible I/O errors rather than disabling persistence.
pub fn classify_browser_storage_error(name: &str, message: &str) -> StorageError {
    let text = format!("{name} {message}").to_ascii_lowercase();
    if text.contains("quota") {
        StorageError::QuotaExceeded("browser storage quota exceeded".into())
    } else if ["security", "blocked", "denied", "disabled"]
        .iter()
        .any(|word| text.contains(word))
    {
        StorageError::Unsupported
    } else {
        StorageError::Io("browser storage error".into())
    }
}

#[cfg(test)]
mod error_tests;
#[cfg(test)]
mod quota_tests;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;
