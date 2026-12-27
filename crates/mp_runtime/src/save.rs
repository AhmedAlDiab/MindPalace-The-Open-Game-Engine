//! Versioned JSON save envelopes.
//!
//! Game saves evolve. [`VersionedSave`] stamps a `version` beside the payload so
//! a loader can reject (or migrate) an old slot instead of silently
//! misinterpreting it. The helpers are payload-agnostic: any `Serialize` value
//! works, and `MemoryStorage::save_versioned` / `load_versioned` wire them to
//! the deterministic in-memory store.

use std::fmt;

use mp_platform::storage::StorageError;
use serde::Serialize;
use serde::de::DeserializeOwned;

pub use crate::save_migrate::{
    MAX_MIGRATION_HOPS, MigrationError, MigrationFn, MigrationStep, MigrationTable,
};

/// Failure to read or write a [`VersionedSave`].
#[derive(Debug)]
pub enum SaveError {
    /// The backing store failed (missing key, corrupted bytes, ...).
    Storage(StorageError),
    /// The JSON envelope or payload is malformed.
    Json(serde_json::Error),
    /// The save was written by a different format version.
    VersionMismatch {
        /// Found.
        found: u32,
        /// Expected.
        expected: u32,
    },
    /// A declarative migration failed validation or execution.
    Migration(MigrationError),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(error) => write!(f, "{error}"),
            Self::Json(error) => write!(f, "save is not valid JSON: {error}"),
            Self::VersionMismatch { found, expected } => {
                write!(f, "save version {found} does not match {expected}")
            }
            Self::Migration(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for SaveError {}

impl From<StorageError> for SaveError {
    fn from(error: StorageError) -> Self {
        Self::Storage(error)
    }
}

impl From<serde_json::Error> for SaveError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<MigrationError> for SaveError {
    fn from(error: MigrationError) -> Self {
        Self::Migration(error)
    }
}

/// A JSON envelope that stamps the format `version` beside the payload.
///
/// Adding a field to a save struct is backward compatible; changing its
/// meaning is not. Bumping `version` and rejecting a mismatch at load time is
/// how a game migrates old slots instead of silently misreading them.
#[derive(Clone, Debug, PartialEq)]
pub struct VersionedSave<T> {
    /// Version.
    pub version: u32,
    /// Data.
    pub data: T,
}

#[derive(Serialize)]
struct EnvelopeRef<'a, T> {
    version: u32,
    data: &'a T,
}

#[derive(serde::Deserialize)]
struct Envelope<T> {
    version: u32,
    data: T,
}

/// Header-only view used to read the version before the payload.
#[derive(serde::Deserialize)]
struct EnvelopeHeader {
    version: u32,
}

impl<T> VersionedSave<T> {
    /// Create a new instance.
    pub const fn new(version: u32, data: T) -> Self {
        Self { version, data }
    }

    /// Consume the envelope, requiring exactly `expected`.
    pub fn into_checked(self, expected: u32) -> Result<T, SaveError> {
        if self.version != expected {
            return Err(SaveError::VersionMismatch {
                found: self.version,
                expected,
            });
        }
        Ok(self.data)
    }
}

impl<T: Serialize> VersionedSave<T> {
    /// Encode as `{"version":N,"data":...}`.
    pub fn to_json(&self) -> Result<String, SaveError> {
        Ok(serde_json::to_string(&EnvelopeRef {
            version: self.version,
            data: &self.data,
        })?)
    }

    /// Encode into UTF-8 bytes for a binary store.
    pub fn to_bytes(&self) -> Result<Vec<u8>, SaveError> {
        Ok(self.to_json()?.into_bytes())
    }
}

impl<T: DeserializeOwned> VersionedSave<T> {
    /// Decode an envelope, keeping its stated version.
    pub fn from_json(text: &str) -> Result<Self, SaveError> {
        let envelope: Envelope<T> = serde_json::from_str(text)?;
        Ok(Self {
            version: envelope.version,
            data: envelope.data,
        })
    }

    /// Decode an envelope from bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, SaveError> {
        let envelope: Envelope<T> = serde_json::from_slice(bytes)?;
        Ok(Self {
            version: envelope.version,
            data: envelope.data,
        })
    }

    /// Decode and require exactly `expected`, returning just the payload.
    ///
    /// The `version` header is read **before** the payload, so a save written
    /// by another format version reports [`SaveError::VersionMismatch`] even
    /// when the old payload no longer deserializes into `T`.
    pub fn from_json_expecting(text: &str, expected: u32) -> Result<T, SaveError> {
        let found = peek_version_json(text)?;
        if found != expected {
            return Err(SaveError::VersionMismatch { found, expected });
        }
        Self::from_json(text)?.into_checked(expected)
    }

    /// Decode from bytes and require exactly `expected` (header first).
    pub fn from_bytes_expecting(bytes: &[u8], expected: u32) -> Result<T, SaveError> {
        let found = peek_version_bytes(bytes)?;
        if found != expected {
            return Err(SaveError::VersionMismatch { found, expected });
        }
        Self::from_bytes(bytes)?.into_checked(expected)
    }

    /// Decode a JSON save envelope, migrating forward through `table` when older than `target`.
    pub fn from_json_migrated(
        text: &str,
        target: u32,
        table: &MigrationTable<'_>,
    ) -> Result<T, SaveError> {
        table.validate()?;
        let found = peek_version_json(text)?;
        if found == target {
            return Self::from_json(text)?.into_checked(target);
        }
        let envelope: Envelope<serde_json::Value> = serde_json::from_str(text)?;
        let migrated = table.migrate_value(found, target, envelope.data)?;
        Ok(serde_json::from_value(migrated)?)
    }

    /// Decode save bytes, migrating forward through `table` when older than `target`.
    pub fn from_bytes_migrated(
        bytes: &[u8],
        target: u32,
        table: &MigrationTable<'_>,
    ) -> Result<T, SaveError> {
        table.validate()?;
        let found = peek_version_bytes(bytes)?;
        if found == target {
            return Self::from_bytes(bytes)?.into_checked(target);
        }
        let envelope: Envelope<serde_json::Value> = serde_json::from_slice(bytes)?;
        let migrated = table.migrate_value(found, target, envelope.data)?;
        Ok(serde_json::from_value(migrated)?)
    }
}

/// Read only the `version` field of a JSON save envelope.
///
/// Use this to triage a slot without deserializing a payload that may belong to
/// a different format version.
pub fn peek_version_json(text: &str) -> Result<u32, SaveError> {
    Ok(serde_json::from_str::<EnvelopeHeader>(text)?.version)
}

/// Read only the `version` field from envelope bytes.
pub fn peek_version_bytes(bytes: &[u8]) -> Result<u32, SaveError> {
    Ok(serde_json::from_slice::<EnvelopeHeader>(bytes)?.version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq, serde::Deserialize, serde::Serialize)]
    struct Settings {
        score: u32,
    }

    /// The v1 payload deliberately does **not** deserialize into the current
    /// `Settings`. Checking the header first must still report the version
    /// mismatch instead of a misleading JSON error.
    const V1_STALE_PAYLOAD: &str = r#"{"version":1,"data":{"score":"not-a-number"}}"#;

    #[test]
    fn version_is_reported_before_the_payload_is_decoded() {
        assert!(matches!(
            VersionedSave::<Settings>::from_json_expecting(V1_STALE_PAYLOAD, 2),
            Err(SaveError::VersionMismatch {
                found: 1,
                expected: 2
            })
        ));
        assert!(matches!(
            VersionedSave::<Settings>::from_bytes_expecting(V1_STALE_PAYLOAD.as_bytes(), 2),
            Err(SaveError::VersionMismatch {
                found: 1,
                expected: 2
            })
        ));
    }

    #[test]
    fn matching_version_still_surfaces_a_bad_payload() {
        assert!(matches!(
            VersionedSave::<Settings>::from_json_expecting(V1_STALE_PAYLOAD, 1),
            Err(SaveError::Json(_))
        ));
    }

    #[test]
    fn peek_reads_only_the_header() {
        assert_eq!(peek_version_json(V1_STALE_PAYLOAD).unwrap(), 1);
        assert_eq!(peek_version_bytes(V1_STALE_PAYLOAD.as_bytes()).unwrap(), 1);
        assert!(peek_version_json("not json").is_err());
    }

    #[test]
    fn round_trip_preserves_payload() {
        let save = VersionedSave::new(4, Settings { score: 7 });
        let json = save.to_json().unwrap();
        assert_eq!(json, r#"{"version":4,"data":{"score":7}}"#);
        assert_eq!(
            VersionedSave::<Settings>::from_json_expecting(&json, 4).unwrap(),
            Settings { score: 7 }
        );
    }
}
