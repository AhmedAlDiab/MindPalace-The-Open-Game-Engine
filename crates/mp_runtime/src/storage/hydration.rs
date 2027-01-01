//! Cold transactional hydration; never called by a simulation step.

use std::path::PathBuf;
use std::sync::Arc;

use mp_platform::assets::AssetSource;
use mp_platform::storage::{StorageError, SyncStorage};
use mp_schema::Scene;

use super::{MemoryStorage, check_key};
use crate::{BuildError, GameApp, GamePlugin};

impl MemoryStorage {
    /// Read and validate a complete backend namespace into a local candidate.
    ///
    /// Missing namespaces are empty. Duplicate/invalid keys, vanished listed
    /// values, read errors and default quota violations abort without publishing
    /// any partial state or invoking app callbacks.
    pub fn from_backend<S: SyncStorage + ?Sized>(backend: &S) -> Result<Self, StorageError> {
        let mut keys = match backend.list() {
            Ok(keys) => keys,
            Err(StorageError::NotFound) => Vec::new(),
            Err(error) => return Err(error),
        };
        for key in &keys {
            check_key(key)?;
        }
        keys.sort_unstable();
        if keys.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(StorageError::Io(
                "duplicate storage key in namespace".to_owned(),
            ));
        }
        let mut candidate = Self::new();
        for key in keys {
            let value = backend.read(&key)?;
            candidate.set(&key, &value)?;
        }
        Ok(candidate)
    }
}

impl GameApp {
    /// Install prevalidated session storage before registration and loading.
    ///
    /// Hosts may hydrate with [`MemoryStorage::from_backend`] before calling
    /// this constructor. Construction itself performs no storage backend I/O.
    pub fn from_scene_with_initial_storage(
        scene: Scene,
        seed: u64,
        source: Option<Arc<dyn AssetSource>>,
        scene_path: impl Into<PathBuf>,
        plugin: Option<&dyn GamePlugin>,
        initial_storage: MemoryStorage,
    ) -> Result<Self, BuildError> {
        Self::build(
            scene,
            seed,
            source,
            scene_path.into(),
            plugin,
            initial_storage,
            false,
        )
    }

    /// Install prevalidated RAM for an externally serviced storage session.
    ///
    /// External-only responsibility is fixed before registration and loading
    /// callbacks. The host must service requests through its external provider
    /// path and deliver each completion with [`Self::apply_storage_reply`]. This
    /// constructor performs no storage I/O or validation and owns no provider.
    /// Accidental [`drain_memory_storage`](crate::host_requests::drain_memory_storage)
    /// calls leave queued work untouched, including after RAM replacement.
    pub fn from_scene_with_external_storage(
        scene: Scene,
        seed: u64,
        source: Option<Arc<dyn AssetSource>>,
        scene_path: impl Into<PathBuf>,
        plugin: Option<&dyn GamePlugin>,
        initial_storage: MemoryStorage,
    ) -> Result<Self, BuildError> {
        Self::build(
            scene,
            seed,
            source,
            scene_path.into(),
            plugin,
            initial_storage,
            true,
        )
    }
}
