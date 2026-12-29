//! Scoped component accessors, world layer clarity aliases, and `"Custom"` data access.

use std::collections::BTreeMap;

use mp_core::StableId;
use mp_ecs::MpWorld;
use serde_json::Value;

use crate::GameApp;

impl GameApp {
    /// Read a single component inside a tight scope so callers never hold a
    /// `hecs::Ref` borrow across subsequent `app.*` calls.
    pub fn with_component<T: mp_ecs::Component, R>(
        &self,
        id: StableId,
        f: impl FnOnce(&T) -> R,
    ) -> Option<R> {
        let comp = self.world.get::<&T>(id).ok()?;
        Some(f(&comp))
    }

    /// Mutate a single component inside a tight scope so callers never hit
    /// borrow-checker conflicts when calling `app.*` immediately afterward.
    pub fn update_component<T: mp_ecs::Component, R>(
        &mut self,
        id: StableId,
        f: impl FnOnce(&mut T) -> R,
    ) -> Option<R> {
        let mut comp = self.world.get::<&mut T>(id).ok()?;
        Some(f(&mut comp))
    }

    /// Borrow the deterministic [`MpWorld`] layer (alias of [`Self::world`]).
    pub fn mp_world(&self) -> &MpWorld {
        &self.world
    }

    /// Mutably borrow the deterministic [`MpWorld`] layer (alias of [`Self::world_mut`]).
    pub fn mp_world_mut(&mut self) -> &mut MpWorld {
        &mut self.world
    }

    /// Borrow the underlying raw `hecs::World` component storage.
    pub fn ecs(&self) -> &mp_ecs::World {
        self.world.world()
    }

    /// Mutably borrow the underlying raw `hecs::World` for component edits.
    ///
    /// Spawning, despawning, or clearing directly here invalidates the
    /// [`StableId`] index; use [`Self::spawn`] and [`Self::despawn`] instead.
    pub fn ecs_mut(&mut self) -> &mut mp_ecs::World {
        self.world.world_mut()
    }

    /// Return the entity's extensible `"Custom"` JSON property map, if present.
    pub fn custom_data(&self, id: StableId) -> Option<&BTreeMap<String, Value>> {
        self.custom_data.get(&id).map(|d| &d.0)
    }
}
