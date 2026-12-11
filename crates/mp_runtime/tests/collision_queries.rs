//! Collision broadphase: brute-force equivalence, determinism and overflow.

use mp_core::circle::aabb_circle_overlaps;
use mp_core::{Aabb2d, Circle2d, Ray2d, StableId};
use mp_ecs::MpWorld;
use mp_runtime::collision::{CollisionWorld, OverlapPair};
use mp_schema::{Collider2d, ColliderShape2d, Transform};

struct Spec {
    id: u64,
    at: [f32; 2],
    shape: ColliderShape2d,
}

fn build(specs: &[Spec], reverse: bool) -> MpWorld {
    let mut world = MpWorld::new();
    let order: Vec<&Spec> = if reverse {
        specs.iter().rev().collect()
    } else {
        specs.iter().collect()
    };
    for spec in order {
        let entity = world.spawn_with_id(StableId::new(spec.id)).unwrap();
        let transform = Transform {
            x: spec.at[0],
            y: spec.at[1],
            ..Transform::default()
        };
        world.world_mut().insert_one(entity, transform).unwrap();
        world
            .world_mut()
            .insert_one(entity, Collider2d::new(spec.shape))
            .unwrap();
    }
    world
}

fn world_shape(spec: &Spec) -> (Aabb2d, Option<Circle2d>) {
    match spec.shape {
        ColliderShape2d::Aabb { half_extents } => {
            (Aabb2d::from_center_half(spec.at, half_extents), None)
        }
        ColliderShape2d::Circle { radius } => (
            Aabb2d::from_center_half(spec.at, [radius, radius]),
            Some(Circle2d::new(spec.at, radius)),
        ),
    }
}

/// Independent O(n^2) reference for `overlap_pairs`.
fn brute_pairs(specs: &[Spec]) -> Vec<(u64, u64)> {
    let mut pairs = Vec::new();
    for (index, a) in specs.iter().enumerate() {
        for b in &specs[index + 1..] {
            let (aabb_a, circle_a) = world_shape(a);
            let (aabb_b, circle_b) = world_shape(b);
            let hit = match (circle_a, circle_b) {
                (None, None) => aabb_a.overlaps(&aabb_b),
                (Some(left), Some(right)) => left.overlaps(&right),
                (None, Some(right)) => aabb_circle_overlaps(&aabb_a, &right),
                (Some(left), None) => aabb_circle_overlaps(&aabb_b, &left),
            };
            if hit {
                let (first, second) = if a.id < b.id {
                    (a.id, b.id)
                } else {
                    (b.id, a.id)
                };
                pairs.push((first, second));
            }
        }
    }
    pairs.sort_unstable();
    pairs
}

fn seeded_specs() -> Vec<Spec> {
    let mut rng = mp_core::DeterministicRng::new(0xC011_1D10);
    let mut specs = Vec::new();
    for id in 1..=60u64 {
        let x = rng.next_below(900) as f32 - 450.0;
        let y = rng.next_below(900) as f32 - 450.0;
        let shape = if id % 3 == 0 {
            ColliderShape2d::Circle {
                radius: 8.0 + (id % 5) as f32 * 3.0,
            }
        } else {
            ColliderShape2d::Aabb {
                half_extents: [10.0 + (id % 4) as f32 * 2.0, 12.0],
            }
        };
        specs.push(Spec {
            id,
            at: [x, y],
            shape,
        });
    }
    specs
}

#[test]
fn overlap_pairs_match_the_brute_force_reference() {
    let specs = seeded_specs();
    let world = build(&specs, false);
    let mut collisions = CollisionWorld::new();
    collisions.rebuild(&world);
    assert_eq!(collisions.len(), specs.len());
    assert_eq!(collisions.dropped(), 0);

    let mut pairs: Vec<OverlapPair> = Vec::new();
    collisions.overlap_pairs(&mut pairs);
    let found: Vec<(u64, u64)> = pairs.iter().map(|p| (p.a.raw(), p.b.raw())).collect();
    assert_eq!(found, brute_pairs(&specs));
    assert!(
        pairs
            .windows(2)
            .all(|w| (w[0].a, w[0].b) < (w[1].a, w[1].b))
    );
}

#[test]
fn results_ignore_insertion_order() {
    let specs = seeded_specs();
    let forward = build(&specs, false);
    let reverse = build(&specs, true);
    let mut one = CollisionWorld::new();
    let mut two = CollisionWorld::new();
    one.rebuild(&forward);
    two.rebuild(&reverse);

    let mut pairs_one = Vec::new();
    let mut pairs_two = Vec::new();
    one.overlap_pairs(&mut pairs_one);
    two.overlap_pairs(&mut pairs_two);
    assert_eq!(pairs_one, pairs_two);

    let probe = Aabb2d::new([-100.0, -100.0], [100.0, 100.0]);
    let (mut left, mut right) = (Vec::new(), Vec::new());
    one.query_aabb(&probe, u32::MAX, &mut left);
    two.query_aabb(&probe, u32::MAX, &mut right);
    assert_eq!(left, right);
    assert!(
        left.windows(2).all(|w| w[0] < w[1]),
        "ascending, deduplicated"
    );
}

#[test]
fn an_equal_distance_tie_picks_the_lowest_id() {
    let specs = vec![
        Spec {
            id: 9,
            at: [200.0, 0.0],
            shape: ColliderShape2d::Circle { radius: 20.0 },
        },
        Spec {
            id: 5,
            at: [200.0, 0.0],
            shape: ColliderShape2d::Circle { radius: 20.0 },
        },
    ];
    let world = build(&specs, true);
    let mut collisions = CollisionWorld::new();
    collisions.rebuild(&world);
    let ray = Ray2d::new([0.0, 0.0], [1.0, 0.0], 1000.0);
    let hit = collisions
        .raycast(&ray, u32::MAX)
        .expect("both circles are hit");
    assert_eq!(hit.entity.raw(), 5);
    assert!((hit.hit.t - 180.0).abs() < 1e-3, "t = {}", hit.hit.t);
}

#[test]
fn an_oversized_collider_stays_queryable() {
    // A box spanning far more than `MAX_CELLS_PER_COLLIDER` cells lands in the
    // overflow list and must still answer every query.
    let big = Spec {
        id: 1,
        at: [0.0, 0.0],
        shape: ColliderShape2d::Aabb {
            half_extents: [2100.0, 2100.0],
        },
    };
    let near = Spec {
        id: 2,
        at: [100.0, 0.0],
        shape: ColliderShape2d::Circle { radius: 30.0 },
    };
    let far = Spec {
        id: 3,
        at: [3000.0, 3000.0],
        shape: ColliderShape2d::Circle { radius: 30.0 },
    };
    let specs = vec![big, near, far];
    let world = build(&specs, false);
    let mut collisions = CollisionWorld::new();
    collisions.rebuild(&world);
    assert_eq!(collisions.dropped(), 0);

    let mut hits = Vec::new();
    collisions.query_aabb(
        &Aabb2d::new([-10.0, -10.0], [10.0, 10.0]),
        u32::MAX,
        &mut hits,
    );
    assert_eq!(hits, vec![StableId::new(1)], "the overflow box is found");

    let ray = Ray2d::new([-2500.0, 0.0], [1.0, 0.0], 5000.0);
    let hit = collisions
        .raycast(&ray, u32::MAX)
        .expect("overflow box is hit");
    assert_eq!(hit.entity.raw(), 1);

    let mut pairs = Vec::new();
    collisions.overlap_pairs(&mut pairs);
    let ids: Vec<(u64, u64)> = pairs.iter().map(|p| (p.a.raw(), p.b.raw())).collect();
    assert_eq!(ids, vec![(1, 2)], "the distant circle does not overlap");
}

#[test]
fn masks_filter_queries_and_pairs() {
    let mut first = Spec {
        id: 1,
        at: [0.0, 0.0],
        shape: ColliderShape2d::Circle { radius: 20.0 },
    };
    let mut second = Spec {
        id: 2,
        at: [10.0, 0.0],
        shape: ColliderShape2d::Circle { radius: 20.0 },
    };
    first.at = [0.0, 0.0];
    second.at = [10.0, 0.0];
    let specs = vec![first, second];
    let mut world = MpWorld::new();
    for spec in &specs {
        let entity = world.spawn_with_id(StableId::new(spec.id)).unwrap();
        let transform = Transform {
            x: spec.at[0],
            y: spec.at[1],
            ..Transform::default()
        };
        world.world_mut().insert_one(entity, transform).unwrap();
        let collider = Collider2d {
            layer: spec.id as u32,
            mask: if spec.id == 1 { 2 } else { 1 },
            ..Collider2d::new(spec.shape)
        };
        world.world_mut().insert_one(entity, collider).unwrap();
    }
    let mut collisions = CollisionWorld::new();
    collisions.rebuild(&world);

    let mut pairs = Vec::new();
    collisions.overlap_pairs(&mut pairs);
    assert_eq!(pairs.len(), 1, "both masks accept each other");

    let mut hits = Vec::new();
    collisions.query_point([0.0, 0.0], 4, &mut hits);
    assert!(hits.is_empty(), "no collider lives on layer 4");
}
