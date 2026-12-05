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

use std::collections::BTreeMap;

use mp_core::StableId;

pub use hecs::{Entity, World};

/// A world plus a deterministic `StableId` index.
pub struct MpWorld {
    world: World,
    by_id: BTreeMap<StableId, Entity>,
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
            next_id: 1,
        }
    }

    /// Spawn an entity with a caller-provided stable id.
    ///
    /// Returns `None` if the id is already in use. The allocator is bumped past
    /// `id` so later automatic ids cannot collide.
    pub fn spawn_with_id(&mut self, id: StableId) -> Option<Entity> {
        if self.by_id.contains_key(&id) {
            return None;
        }
        let entity = self.world.spawn(());
        self.by_id.insert(id, entity);
        self.reserve_through(id);
        Some(entity)
    }

    /// Spawn an entity with the next automatic id.
    pub fn spawn(&mut self) -> (StableId, Entity) {
        loop {
            let id = StableId(self.next_id);
            self.next_id = self.next_id.wrapping_add(1);
            if self.by_id.contains_key(&id) {
                continue;
            }
            let entity = self.world.spawn(());
            self.by_id.insert(id, entity);
            return (id, entity);
        }
    }

    /// Despawn by stable id, returning whether it existed.
    pub fn despawn(&mut self, id: StableId) -> bool {
        let Some(entity) = self.by_id.remove(&id) else {
            return false;
        };
        self.world.despawn(entity).is_ok()
    }

    pub fn entity(&self, id: StableId) -> Option<Entity> {
        self.by_id.get(&id).copied()
    }

    /// Stable id for an entity handle, if it belongs to this world.
    pub fn id_of(&self, entity: Entity) -> Option<StableId> {
        self.by_id
            .iter()
            .find_map(|(id, candidate)| (*candidate == entity).then_some(*id))
    }

    /// Ids in ascending order. This is the canonical iteration order.
    pub fn ids(&self) -> impl Iterator<Item = StableId> + '_ {
        self.by_id.keys().copied()
    }

    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    /// Move the automatic allocator past `id` (used after loading a scene).
    pub fn reserve_through(&mut self, id: StableId) {
        if id.raw() >= self.next_id {
            self.next_id = id.raw() + 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq)]
    struct Marker(u32);

    #[test]
    fn ids_are_stable_and_sorted() {
        let mut world = MpWorld::new();
        let (a, ea) = world.spawn();
        let (b, eb) = world.spawn();
        world.world_mut().insert_one(ea, Marker(1)).unwrap();
        world.world_mut().insert_one(eb, Marker(2)).unwrap();

        assert_eq!(world.ids().collect::<Vec<_>>(), vec![a, b]);
        assert_eq!(world.entity(a), Some(ea));
        assert_eq!(world.id_of(eb), Some(b));
        assert_eq!(world.world().get::<&Marker>(ea).unwrap().0, 1);
    }

    #[test]
    fn explicit_ids_cannot_collide_and_bump_allocator() {
        let mut world = MpWorld::new();
        assert!(world.spawn_with_id(StableId(10)).is_some());
        assert!(world.spawn_with_id(StableId(10)).is_none());
        let (auto, _) = world.spawn();
        assert_eq!(auto, StableId(11));
    }

    #[test]
    fn despawn_removes_index_entry() {
        let mut world = MpWorld::new();
        let (id, _) = world.spawn();
        assert!(world.despawn(id));
        assert!(!world.despawn(id));
        assert!(world.is_empty());
    }
}
