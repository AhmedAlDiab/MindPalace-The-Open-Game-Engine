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
    assert_eq!(world.spawn().0, StableId(11));
}

#[test]
fn despawn_removes_index_entry() {
    let mut world = MpWorld::new();
    let (id, entity) = world.spawn();
    assert!(world.despawn(id));
    assert!(!world.despawn(id));
    assert!(world.is_empty());
    assert_eq!(world.id_of(entity), None);
}

#[test]
fn stable_index_stays_in_step_with_raw_hecs_world() {
    let mut world = MpWorld::new();
    world.spawn();
    world.spawn_with_id(StableId(9));
    world.debug_assert_consistent();
    let (id, _) = world.spawn();
    world.despawn(id);
    world.debug_assert_consistent();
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
            assert!(component.contains("Marker"));
        }
        other => panic!("expected Missing, got {other:?}"),
    }
}

#[test]
fn component_round_trip_through_stable_ids() {
    let mut world = MpWorld::new();
    let (id, _) = world.spawn();
    assert!(!world.has::<Marker>(id));
    world.insert(id, Marker(7)).unwrap();
    assert!(world.has::<Marker>(id));
    assert_eq!(world.get::<&Marker>(id).unwrap().0, 7);
    *world.get::<&mut Marker>(id).unwrap() = Marker(9);
    assert_eq!(world.get::<&Marker>(id).unwrap().0, 9);
    assert_eq!(world.remove::<Marker>(id), Ok(Marker(9)));
    assert!(!world.has::<Marker>(id));
}

#[test]
fn bounded_spawn_uses_the_monotonic_cursor_without_consuming_rejected_ids() {
    let mut world = MpWorld::new();
    assert!(world.try_spawn_bounded(0).is_none());
    assert_eq!(world.try_spawn_bounded(1).unwrap().0, StableId(1));
    world.spawn_with_id(StableId(50)).unwrap();
    assert!(world.despawn(StableId(50)));
    assert!(world.try_spawn_bounded(50).is_none());
    assert_eq!(world.len(), 1);
    let (id, entity) = world.try_spawn_bounded(51).unwrap();
    assert_eq!(id, StableId(51));
    assert_eq!(world.id_of(entity), Some(id));
    world.clear();
    assert!(world.try_spawn_bounded(51).is_none());
    assert_eq!(world.spawn().0, StableId(52));
    world.reserve_through(StableId(u64::MAX - 1));
    assert!(world.try_spawn_bounded(u64::MAX).is_none());
    world.debug_assert_consistent();
}

#[test]
fn exhaustion_and_clear_never_recycle_ids() {
    let mut world = MpWorld::new();
    assert!(world.spawn_with_id(StableId(u64::MAX)).is_none());
    world.reserve_through(StableId(u64::MAX - 2));
    assert_eq!(world.try_spawn().unwrap().0, StableId(u64::MAX - 1));
    assert!(world.try_spawn().is_none());
    world.clear();
    assert!(world.try_spawn().is_none());
    world.debug_assert_consistent();
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| world.spawn())).is_err());
}

#[test]
fn stale_raw_despawned_entity_reports_no_such_id_consistently() {
    let mut world = MpWorld::new();
    let (stale_id, raw_entity) = world.spawn();
    world.insert(stale_id, Marker(1)).unwrap();
    world.world_mut().despawn(raw_entity).unwrap();

    assert_eq!(world.entity(stale_id), None);
    let expected = ComponentError::NoSuchId(stale_id);
    assert_eq!(world.get::<&Marker>(stale_id).err(), Some(expected));
    assert_eq!(world.remove::<Marker>(stale_id), Err(expected));
    assert_eq!(world.insert(stale_id, Marker(2)), Err(expected));

    let (fresh_id, _) = world.spawn();
    assert_ne!(fresh_id, stale_id);
    world.insert(fresh_id, Marker(3)).unwrap();
    assert_eq!(world.entity(stale_id), None);
    assert_eq!(world.get::<&Marker>(stale_id).err(), Some(expected));
    assert_eq!(world.get::<&Marker>(fresh_id).unwrap().0, 3);
}

#[test]
#[cfg(debug_assertions)]
#[should_panic]
fn same_count_raw_structural_edit_is_detected() {
    let mut world = MpWorld::new();
    let (_, entity) = world.spawn();
    world.world_mut().despawn(entity).unwrap();
    world.world_mut().spawn(());
    world.debug_assert_consistent();
}
