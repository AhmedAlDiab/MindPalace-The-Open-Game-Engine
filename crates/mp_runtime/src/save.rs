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

/// Failure to read or write a [`VersionedSave`].
#[derive(Debug)]
pub enum SaveError {
    /// The backing store failed (missing key, corrupted bytes, ...).
    Storage(StorageError),
    /// The JSON envelope or payload is malformed.
    Json(serde_json::Error),
    /// The save was written by a different format version.
    VersionMismatch { found: u32, expected: u32 },
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Storage(error) => write!(f, "{error}"),
            Self::Json(error) => write!(f, "save is not valid JSON: {error}"),
            Self::VersionMismatch { found, expected } => {
                write!(f, "save version {found} does not match {expected}")
            }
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

/// A JSON envelope that stamps the format `version` beside the payload.
///
/// Adding a field to a save struct is backward compatible; changing its
/// meaning is not. Bumping `version` and rejecting a mismatch at load time is
/// how a game migrates old slots instead of silently misreading them.
#[derive(Clone, Debug, PartialEq)]
pub struct VersionedSave<T> {
    pub version: u32,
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

impl<T> VersionedSave<T> {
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
    pub fn from_json_expecting(text: &str, expected: u32) -> Result<T, SaveError> {
        Self::from_json(text)?.into_checked(expected)
    }
}
