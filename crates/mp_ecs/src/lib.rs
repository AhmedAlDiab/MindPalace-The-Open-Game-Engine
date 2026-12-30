//! Entity storage with stable, sortable identifiers.
//!
//! `hecs` entity handles are generational indices: fast, but not guaranteed to
//! be identical between two processes. Snapshots and the deterministic
//! simulation sort by [`StableId`] instead, so this crate keeps a `BTreeMap`
//! from stable id to `hecs::Entity` and allocates ids monotonically.
//!
//! The wrapper stays deliberately thin. Game code still talks to
//! `hecs::World` directly for queries and mutation; only spawning and the
//! id→entity lookup go through [`MpWorld`].
//!
//! Primary types: [`MpWorld`] and [`StableId`].
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

use std::collections::BTreeMap;

pub use mp_core::StableId;

pub use hecs::{Component, Entity, NoSuchEntity, Ref, RefMut, World};

/// A failed stable-id component operation.
///
/// A plain engine error: no `hecs` type leaks into the public API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComponentError {
    /// The stable id is not in this world (never spawned, or already despawned).
    NoSuchId(StableId),
    /// The entity exists but carries no component of that type.
    Missing {
        /// Identifier.
        id: StableId,
        /// Component.
        component: &'static str,
    },
}

impl std::fmt::Display for ComponentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSuchId(id) => write!(f, "entity {} does not exist", id.raw()),
            Self::Missing { id, component } => {
                write!(f, "entity {} has no `{component}` component", id.raw())
            }
        }
    }
}

impl std::error::Error for ComponentError {}

/// A world plus a deterministic `StableId` index.
pub struct MpWorld {
    world: World,
    by_id: BTreeMap<StableId, Entity>,
    by_entity: BTreeMap<Entity, StableId>,
    next_id: u64,
}

impl Default for MpWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl MpWorld {
    /// Empty world whose first automatically allocated id is `1`.
    pub fn new() -> Self {
        Self {
            world: World::new(),
            by_id: BTreeMap::new(),
            by_entity: BTreeMap::new(),
            next_id: 1,
        }
    }

    /// Spawn an entity with a caller-provided stable id.
    ///
    /// Returns `None` if the id is already in use. The allocator is bumped past
    /// `id` so later automatic ids cannot collide.
    pub fn spawn_with_id(&mut self, id: StableId) -> Option<Entity> {
        if id.raw() == u64::MAX || self.by_id.contains_key(&id) {
            return None;
        }
        let entity = self.world.spawn(());
        self.by_id.insert(id, entity);
        self.by_entity.insert(entity, id);
        self.reserve_through(id);
        Some(entity)
    }

    /// Spawn an entity with the next automatic id.
    pub fn spawn(&mut self) -> (StableId, Entity) {
        self.try_spawn().expect("stable id space exhausted")
    }

    /// Spawn unless the monotonic allocator has reached reserved u64::MAX.
    pub fn try_spawn(&mut self) -> Option<(StableId, Entity)> {
        self.try_spawn_bounded(u64::MAX)
    }

    /// Spawn with the next automatic ID only if it is at most `max_id`.
    /// Rejection leaves both indexes and the allocator unchanged. `u64::MAX`
    /// remains reserved even when the caller supplies it as the bound.
    pub fn try_spawn_bounded(&mut self, max_id: u64) -> Option<(StableId, Entity)> {
        let mut candidate = self.next_id;
        while candidate <= max_id {
            let id = StableId(candidate);
            if let Some(entity) = self.spawn_with_id(id) {
                return Some((id, entity));
            }
            candidate = candidate.checked_add(1)?;
        }
        None
    }

    /// Despawn by stable id, returning whether it existed.
    pub fn despawn(&mut self, id: StableId) -> bool {
        let Some(entity) = self.by_id.remove(&id) else {
            return false;
        };
        self.by_entity.remove(&entity);
        self.world.despawn(entity).is_ok()
    }

    /// Entity.
    pub fn entity(&self, id: StableId) -> Option<Entity> {
        self.by_id
            .get(&id)
            .copied()
            .filter(|&entity| self.world.contains(entity))
    }

    /// Stable id for an entity handle, if it belongs to this world.
    pub fn id_of(&self, entity: Entity) -> Option<StableId> {
        self.by_entity
            .get(&entity)
            .copied()
            .filter(|_| self.world.contains(entity))
    }

    /// Ids in ascending order. This is the canonical iteration order.
    pub fn ids(&self) -> impl Iterator<Item = StableId> + '_ {
        self.debug_assert_consistent();
        self.by_id.keys().copied()
    }

    /// Return the number of items.
    pub fn len(&self) -> usize {
        self.debug_assert_consistent();
        self.by_id.len()
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    /// World.
    pub fn world(&self) -> &World {
        &self.world
    }

    /// Raw access for component queries and edits only. Spawning, despawning or
    /// clearing here invalidates the stable indexes; use MpWorld methods instead.
    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    /// Remove all entities and both indexes; allocated ids are never recycled.
    pub fn clear(&mut self) {
        self.world.clear();
        self.by_id.clear();
        self.by_entity.clear();
    }

    /// Catch raw structural edits even when they preserve the entity count.
    pub fn debug_assert_consistent(&self) {
        debug_assert!(
            self.by_id.len() == self.world.len() as usize
                && self.by_id.values().all(|&e| self.world.contains(e))
        );
        debug_assert!(
            self.by_entity.len() == self.by_id.len()
                && self
                    .by_id
                    .iter()
                    .all(|(id, entity)| self.by_entity.get(entity) == Some(id))
        );
    }

    /// Insert a component on a stable id.
    ///
    /// Returns [`ComponentError::NoSuchId`] instead of panicking when the
    /// entity is gone, so a stale system cannot crash the tick.
    pub fn insert<T: hecs::Component>(
        &mut self,
        id: StableId,
        component: T,
    ) -> Result<(), ComponentError> {
        let entity = self.entity(id).ok_or(ComponentError::NoSuchId(id))?;
        self.world
            .insert_one(entity, component)
            .map_err(|_| ComponentError::NoSuchId(id))
    }

    /// Borrow a component of a stable id.
    ///
    /// `T` is a `hecs` component reference such as `&Health` or `&mut Health`.
    pub fn get<'a, T: hecs::ComponentRef<'a>>(
        &'a self,
        id: StableId,
    ) -> Result<T::Ref, ComponentError> {
        let entity = self.entity(id).ok_or(ComponentError::NoSuchId(id))?;
        self.world.get::<T>(entity).map_err(|err| match err {
            hecs::ComponentError::NoSuchEntity => ComponentError::NoSuchId(id),
            hecs::ComponentError::MissingComponent(_) => ComponentError::Missing {
                id,
                component: std::any::type_name::<T::Component>(),
            },
        })
    }

    /// Remove and return a component from a stable id.
    pub fn remove<T: hecs::Component>(&mut self, id: StableId) -> Result<T, ComponentError> {
        let entity = self.entity(id).ok_or(ComponentError::NoSuchId(id))?;
        self.world.remove_one::<T>(entity).map_err(|err| match err {
            hecs::ComponentError::NoSuchEntity => ComponentError::NoSuchId(id),
            hecs::ComponentError::MissingComponent(_) => ComponentError::Missing {
                id,
                component: std::any::type_name::<T>(),
            },
        })
    }

    /// Whether the stable id exists and currently carries `T`.
    pub fn has<T: hecs::Component>(&self, id: StableId) -> bool {
        self.get::<&T>(id).is_ok()
    }

    /// Move the automatic allocator past `id` (used after loading a scene).
    ///
    /// Saturates at `u64::MAX`: `id.raw() + 1` would wrap to `0` and hand the
    /// reserved id back out on the next [`spawn`](Self::spawn).
    pub fn reserve_through(&mut self, id: StableId) {
        if id.raw() >= self.next_id {
            self.next_id = id.raw().saturating_add(1);
        }
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
