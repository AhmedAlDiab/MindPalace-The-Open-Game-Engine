//! Shared quotas count decoded payload bytes, never keys or wire encoding.

use super::{StorageError, validate_key};

/// Default maximum number of distinct keys.
pub const MAX_STORAGE_KEYS: usize = 256;
/// Default maximum size of one decoded value (1 MiB).
pub const MAX_VALUE_BYTES: usize = 1_048_576;
/// Default maximum size of all decoded values combined (16 MiB).
pub const MAX_TOTAL_BYTES: usize = 16_777_216;

/// Quotas shared by memory and persistent storage backends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StorageLimits {
    /// Maximum number of distinct keys, including empty values.
    pub max_keys: usize,
    /// Maximum decoded bytes in one value.
    pub max_value_bytes: usize,
    /// Maximum decoded bytes across all values.
    pub max_total_bytes: usize,
}

impl Default for StorageLimits {
    fn default() -> Self {
        Self {
            max_keys: MAX_STORAGE_KEYS,
            max_value_bytes: MAX_VALUE_BYTES,
            max_total_bytes: MAX_TOTAL_BYTES,
        }
    }
}

/// Validate a write before mutation using decoded value lengths.
///
/// `previous_len` is `Some(0)` for an existing empty value, not `None`.
/// Inconsistent replacement totals and arithmetic overflow are rejected.
pub fn check_storage_write(
    limits: StorageLimits,
    key: &str,
    key_count: usize,
    total_bytes: usize,
    previous_len: Option<usize>,
    value_len: usize,
) -> Result<(), StorageError> {
    validate_key(key).map_err(|error| StorageError::InvalidKey(error.to_string()))?;
    let rejection = if value_len > limits.max_value_bytes {
        Some(format!(
            "value for `{key}` is {value_len} bytes, limit is {}",
            limits.max_value_bytes
        ))
    } else if previous_len.is_none() && key_count >= limits.max_keys {
        Some(format!(
            "storage holds {key_count} keys, limit is {}",
            limits.max_keys
        ))
    } else {
        let base = total_bytes.checked_sub(previous_len.unwrap_or(0));
        match base.and_then(|base| base.checked_add(value_len)) {
            Some(total) if total <= limits.max_total_bytes => None,
            _ => Some(format!(
                "storage would hold {} bytes, limit is {}",
                base.unwrap_or(0).saturating_add(value_len),
                limits.max_total_bytes
            )),
        }
    };
    match rejection {
        Some(message) => Err(StorageError::QuotaExceeded(message)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoded_limits_replacements_and_checked_totals() {
        let limits = StorageLimits {
            max_keys: 1,
            max_value_bytes: 4,
            max_total_bytes: 4,
        };
        assert_eq!(check_storage_write(limits, "a", 1, 0, Some(0), 4), Ok(()));
        assert_eq!(check_storage_write(limits, "a", 1, 4, Some(4), 1), Ok(()));
        for (count, total, old, len) in [
            (1, 0, None, 0),
            (0, 0, None, 5),
            (1, 4, Some(1), 2),
            (1, 0, Some(1), 0),
        ] {
            assert!(matches!(
                check_storage_write(limits, "a", count, total, old, len),
                Err(StorageError::QuotaExceeded(_))
            ));
        }
        let unlimited = StorageLimits {
            max_keys: usize::MAX,
            max_value_bytes: usize::MAX,
            max_total_bytes: usize::MAX,
        };
        assert!(check_storage_write(unlimited, "a", 1, usize::MAX, Some(0), 1).is_err());
        assert!(matches!(
            check_storage_write(limits, "../bad", 0, 0, None, 0),
            Err(StorageError::InvalidKey(_))
        ));
        assert_eq!(StorageLimits::default().max_total_bytes, MAX_TOTAL_BYTES);
    }
}
