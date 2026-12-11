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

/// A failed stable-id component operation.
///
/// A plain engine error: no `hecs` type leaks into the public API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComponentError {
    /// The stable id is not in this world (never spawned, or already despawned).
    NoSuchId(StableId),
    /// The entity exists but carries no component of that type.
    Missing {
        id: StableId,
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
        self.world
            .get::<T>(entity)
            .map_err(|_| ComponentError::Missing {
                id,
                component: std::any::type_name::<T::Component>(),
            })
    }

    /// Remove and return a component from a stable id.
    pub fn remove<T: hecs::Component>(&mut self, id: StableId) -> Result<T, ComponentError> {
        let entity = self.entity(id).ok_or(ComponentError::NoSuchId(id))?;
        self.world
            .remove_one::<T>(entity)
            .map_err(|_| ComponentError::Missing {
                id,
                component: std::any::type_name::<T>(),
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

    #[test]
    fn stable_index_stays_in_step_with_raw_hecs_world() {
        let mut world = MpWorld::new();
        world.spawn();
        world.spawn_with_id(StableId(9));
        assert_eq!(world.len(), world.world().len() as usize);
        let (id, _) = world.spawn();
        world.despawn(id);
        assert_eq!(world.len(), world.world().len() as usize);
    }

    #[test]
    fn insert_and_get_never_panic_on_a_despawned_id() {
        let mut world = MpWorld::new();
        let (id, _) = world.spawn();
        assert!(world.despawn(id));
        let err = ComponentError::NoSuchId(id);
        assert_eq!(world.insert(id, Marker(1)), Err(err));
        assert_eq!(world.get::<&Marker>(id).err(), Some(err));
        assert_eq!(world.remove::<Marker>(id), Err(err));
        assert!(!world.has::<Marker>(id));
    }

    #[test]
    fn missing_component_reports_the_type_name() {
        let mut world = MpWorld::new();
        let (id, _) = world.spawn();
        match world.get::<&Marker>(id) {
            Err(ComponentError::Missing {
                id: found,
                component,
            }) => {
                assert_eq!(found, id);
                assert!(
                    component.contains("Marker"),
                    "type name must name the component, got {component}"
                );
            }
            other => panic!("expected Missing, got {other:?}"),
        }
    }

    #[test]
    fn component_round_trip_through_stable_ids() {
        let mut world = MpWorld::new();
        let (id, _) = world.spawn();
        assert!(!world.has::<Marker>(id));

        world.insert(id, Marker(7)).expect("insert live id");
        assert!(world.has::<Marker>(id));
        assert_eq!(world.get::<&Marker>(id).expect("present").0, 7);

        *world.get::<&mut Marker>(id).expect("mutable") = Marker(9);
        assert_eq!(world.get::<&Marker>(id).expect("updated").0, 9);

        assert_eq!(world.remove::<Marker>(id), Ok(Marker(9)));
        assert!(!world.has::<Marker>(id));
    }
}
