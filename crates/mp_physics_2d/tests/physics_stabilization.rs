//! Stabilization proofs for `mp_physics_2d` (`P1`, `P3`–`P6`, `P8`, `P11`, `P13`, `S5`, `SP1`–`SP4`).

use mp_physics_2d::{
    BodyId, ColliderShape, CombineRule, ConvexPolygon2D, Falloff, GravityWell2D, JointId,
    MAX_CONTACTS, Material2D, MaterialPiece, PhysicsConfig, PhysicsWorld2D, PinJoint2D,
    RigidBody2D, SharedMaterial, WellId, collide_bodies, composite_body_properties,
    polygon_density_properties,
};

#[test]
fn shared_material_density_updates_body_mass_and_inertia() {
    let mut world = PhysicsWorld2D::new(PhysicsConfig::default());
    let light = SharedMaterial {
        material: Material2D {
            density: 1.0,
            restitution: 0.2,
            friction: 0.4,
        },
        friction_combine: CombineRule::Average,
        restitution_combine: CombineRule::Min,
    };
    let heavy = SharedMaterial {
        material: Material2D {
            density: 4.0,
            restitution: 0.2,
            friction: 0.4,
        },
        ..light
    };
    let mat_id = world.add_material(light).unwrap();
    let shape = ColliderShape::Box {
        half_extents: [1.0, 1.0],
    };
    let b_id = world
        .add_body(
            RigidBody2D::new_dynamic(BodyId(0), shape, Material2D::default(), [0.0, 0.0], 0.0)
                .unwrap()
                .with_material_id(mat_id),
        )
        .unwrap();
    let (m1, i1) = {
        let b = world.body(b_id).unwrap();
        (b.mass, b.inertia)
    };
    assert!(world.set_material(mat_id, heavy));
    let (m2, i2) = {
        let b = world.body(b_id).unwrap();
        (b.mass, b.inertia)
    };
    assert!(
        (m2 - 4.0 * m1).abs() < 1e-4,
        "expected 4x mass: {m1} -> {m2}"
    );
    assert!(
        (i2 - 4.0 * i1).abs() < 1e-4,
        "expected 4x inertia: {i1} -> {i2}"
    );
}

#[test]
fn three_box_vertical_stack_settles_without_creep_or_explosion() {
    let mut world = PhysicsWorld2D::new(PhysicsConfig::default());
    let mat = Material2D {
        density: 1.0,
        restitution: 0.0,
        friction: 0.6,
    };
    world
        .add_body(
            RigidBody2D::new_static(
                BodyId(0),
                ColliderShape::Box {
                    half_extents: [20.0, 1.0],
                },
                mat,
                [0.0, -1.0],
                0.0,
            )
            .unwrap(),
        )
        .unwrap();

    let mut ids = Vec::new();
    for i in 0..3 {
        ids.push(
            world
                .add_body(
                    RigidBody2D::new_dynamic(
                        BodyId(0),
                        ColliderShape::Box {
                            half_extents: [0.5, 0.5],
                        },
                        mat,
                        [0.0, 0.5 + i as f32 * 1.0],
                        0.0,
                    )
                    .unwrap(),
                )
                .unwrap(),
        );
    }

    for _ in 0..300 {
        world.step(1.0 / 60.0);
    }

    for (i, id) in ids.iter().enumerate() {
        let b = world.body(*id).unwrap();
        let expected_y = 0.5 + i as f32 * 1.0;
        assert!(
            (b.pos[1] - expected_y).abs() < 0.08,
            "box {i} drifted vertically: {:?} vs {expected_y}",
            b.pos
        );
        assert!(
            b.pos[0].abs() < 0.05,
            "box {i} crept horizontally: {:?}",
            b.pos
        );
        assert!(
            b.vel[0].abs() < 0.05 && b.vel[1].abs() < 0.05,
            "box {i} velocity {:?}",
            b.vel
        );
        assert!(b.ang_vel.abs() < 0.05, "box {i} ang_vel {}", b.ang_vel);
    }
}

#[test]
fn off_center_composite_and_polygon_density_properties_match_analytical() {
    let offset_tri = ConvexPolygon2D::new(&[[2.0, 0.0], [5.0, 0.0], [2.0, 3.0]]).unwrap();
    let tri_c = offset_tri.centroid();
    assert!((tri_c[0] - 3.0).abs() < 1e-5 && (tri_c[1] - 1.0).abs() < 1e-5);

    let p = MaterialPiece {
        shape: ColliderShape::ConvexPolygon(offset_tri),
        offset: [0.0, 0.0],
        density: 2.0,
    };
    let props = composite_body_properties(&[p]).unwrap();
    assert!((props.mass - 9.0).abs() < 1e-4);
    assert!((props.centroid[0] - 3.0).abs() < 1e-4);
    assert!((props.centroid[1] - 1.0).abs() < 1e-4);

    let uniform = polygon_density_properties(&offset_tri, &[2.0, 2.0, 2.0]).unwrap();
    assert!((uniform.mass - props.mass).abs() < 1e-4);
    assert!((uniform.inertia - props.inertia).abs() < 1e-3);
}

#[test]
fn concentric_polygons_push_apart_along_outward_reference_normal() {
    let mat = Material2D::default();
    let box_shape = ColliderShape::Box {
        half_extents: [1.0, 1.0],
    };
    let a = RigidBody2D::new_dynamic(BodyId(1), box_shape, mat, [0.0, 0.0], 0.0).unwrap();
    let b = RigidBody2D::new_dynamic(BodyId(2), box_shape, mat, [0.0, 0.0], 0.0).unwrap();
    let m = collide_bodies(&a, &b).expect("concentric overlap");
    assert!(m.count >= 1);
    let nlen = libm::hypotf(m.normal[0], m.normal[1]);
    assert!((nlen - 1.0).abs() < 1e-5);
    assert!(m.penetrations[0] > 0.0);
}

#[test]
fn dense_contact_overflow_counts_dropped_without_half_manifolds() {
    let mut world = PhysicsWorld2D::new(PhysicsConfig {
        gravity: [0.0, 0.0],
        debug_assert_on_overflow: false,
        ..Default::default()
    });
    let mat = Material2D::default();
    for i in 0..50 {
        world
            .add_body(
                RigidBody2D::new_dynamic(
                    BodyId(0),
                    ColliderShape::Circle { radius: 2.0 },
                    mat,
                    [(i % 5) as f32 * 0.1, (i / 5) as f32 * 0.1],
                    0.0,
                )
                .unwrap(),
            )
            .unwrap();
    }
    world.step(1.0 / 60.0);
    assert!(world.contacts().len() <= MAX_CONTACTS);
    assert!(
        world.dropped_contacts() > 0,
        "50 overlapping circles (1225 pairs) must exceed MAX_CONTACTS=1024"
    );
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "contact buffer overflow")]
fn dense_contact_overflow_triggers_debug_assert_by_default() {
    let mut world = PhysicsWorld2D::new(PhysicsConfig {
        gravity: [0.0, 0.0],
        ..Default::default()
    });
    let mat = Material2D::default();
    for i in 0..50 {
        world
            .add_body(
                RigidBody2D::new_dynamic(
                    BodyId(0),
                    ColliderShape::Circle { radius: 2.0 },
                    mat,
                    [(i % 5) as f32 * 0.1, (i / 5) as f32 * 0.1],
                    0.0,
                )
                .unwrap(),
            )
            .unwrap();
    }
    world.step(1.0 / 60.0);
}

#[test]
fn state_hash_is_invariant_under_slot_reuse() {
    let mat = Material2D::default();
    let circle = ColliderShape::Circle { radius: 0.5 };

    let mut w1 = PhysicsWorld2D::new(PhysicsConfig::default());
    let a = w1
        .add_body(RigidBody2D::new_dynamic(BodyId(0), circle, mat, [0.0, 0.0], 0.0).unwrap())
        .unwrap();
    let b = w1
        .add_body(RigidBody2D::new_dynamic(BodyId(0), circle, mat, [2.0, 0.0], 0.0).unwrap())
        .unwrap();
    w1.remove_body(a);
    let c = w1
        .add_body(RigidBody2D::new_dynamic(BodyId(0), circle, mat, [5.0, 0.0], 0.0).unwrap())
        .unwrap();

    let mut w2 = PhysicsWorld2D::new(PhysicsConfig::default());
    let dummy = w2
        .add_body(RigidBody2D::new_dynamic(BodyId(0), circle, mat, [0.0, 0.0], 0.0).unwrap())
        .unwrap();
    let b2 = w2
        .add_body(RigidBody2D::new_dynamic(BodyId(0), circle, mat, [2.0, 0.0], 0.0).unwrap())
        .unwrap();
    let c2 = w2
        .add_body(RigidBody2D::new_dynamic(BodyId(0), circle, mat, [5.0, 0.0], 0.0).unwrap())
        .unwrap();
    w2.remove_body(dummy);

    assert_eq!((b, c), (b2, c2));
    assert_eq!(w1.state_hash(), w2.state_hash());
}

#[test]
fn world_hash_canonicalizes_negative_zero() {
    let mut w_pos = PhysicsWorld2D::new(PhysicsConfig::default());
    let mut w_neg = PhysicsWorld2D::new(PhysicsConfig::default());
    let shape = ColliderShape::Box {
        half_extents: [0.5, 0.5],
    };
    let mat = Material2D::default();

    let mut b_pos = RigidBody2D::new_dynamic(BodyId(0), shape, mat, [0.0, 0.0], 0.0).expect("pos");
    b_pos.vel = [0.0, 0.0];
    b_pos.ang_vel = 0.0;
    let mut b_neg =
        RigidBody2D::new_dynamic(BodyId(0), shape, mat, [-0.0, -0.0], -0.0).expect("neg");
    b_neg.vel = [-0.0, -0.0];
    b_neg.ang_vel = -0.0;

    w_pos.add_body(b_pos).expect("add pos");
    w_neg.add_body(b_neg).expect("add neg");
    assert_eq!(w_pos.state_hash(), w_neg.state_hash());
}

#[test]
fn adjacent_sliding_boxes_with_exact_touch_do_not_collide() {
    let mut world = PhysicsWorld2D::new(PhysicsConfig {
        gravity: [0.0, 0.0],
        ..PhysicsConfig::default()
    });
    let shape = ColliderShape::Box {
        half_extents: [0.5, 0.5],
    };
    let mat = Material2D::default();
    let left = RigidBody2D::new_dynamic(BodyId(0), shape, mat, [0.0, 0.0], 0.0).expect("left");
    let mut right =
        RigidBody2D::new_dynamic(BodyId(0), shape, mat, [1.0, 0.0], 0.0).expect("right");
    right.vel = [0.0, 1.0];
    world.add_body(left).expect("add left");
    world.add_body(right).expect("add right");

    world.step(1.0 / 60.0);
    assert!(
        world.contacts().is_empty(),
        "flush touching boxes with sep == 0.0 must not generate a contact: {:?}",
        world.contacts()
    );
}

fn build_indexed_world() -> (PhysicsWorld2D, BodyId) {
    let mut w = PhysicsWorld2D::new(PhysicsConfig {
        gravity: [0.0, -1.0],
        ..Default::default()
    });
    let mat = Material2D::default();
    let boxed = ColliderShape::Box {
        half_extents: [0.8, 0.8],
    };
    let dynamic =
        |pos: [f32; 2]| RigidBody2D::new_dynamic(BodyId(0), boxed, mat, pos, 0.0).unwrap();
    let anchor_body = RigidBody2D::new_static(BodyId(0), boxed, mat, [0.0, 0.0], 0.0).unwrap();
    let anchor = w.add_body(anchor_body).unwrap();
    let early = w.add_body(dynamic([0.3, 0.3])).unwrap();
    // Advance next_body_id so the next live id probe-collides with `_early`.
    for _ in 0..1023 {
        let dummy = w.add_body(dynamic([50.0, 50.0])).unwrap();
        w.remove_body(dummy);
    }
    let target = w.add_body(dynamic([0.6, 0.1])).unwrap();
    let bucket = |id: BodyId| (id.0.wrapping_mul(0x9E37_79B1) as usize) & 1023;
    assert_eq!(bucket(early), bucket(target), "ids must share a bucket");
    for i in 0..8 {
        let pos = [(i % 4) as f32 * 0.35, (i / 4) as f32 * 0.35];
        w.add_body(dynamic(pos)).unwrap();
    }
    let bob_shape = ColliderShape::Circle { radius: 0.4 };
    let bob_body = RigidBody2D::new_dynamic(BodyId(0), bob_shape, mat, [0.8, 1.5], 0.0).unwrap();
    let bob = w.add_body(bob_body).unwrap();
    w.add_pin_joint(PinJoint2D::new(
        JointId(0),
        anchor,
        bob,
        [0.0, 0.0],
        [-0.8, -1.5],
    ))
    .unwrap();
    (w, target)
}

fn contact_hash(world: &PhysicsWorld2D) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for c in world.contacts() {
        let fields = [
            u64::from(c.a.0),
            u64::from(c.b.0),
            u64::from(c.point[0].to_bits()),
            u64::from(c.point[1].to_bits()),
            u64::from(c.normal[0].to_bits()),
            u64::from(c.normal[1].to_bits()),
            u64::from(c.penetration.to_bits()),
        ];
        for f in fields {
            h = (h ^ f).wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

#[test]
fn fixed_body_index_matches_deterministic_dense_world() {
    let (mut a, target_a) = build_indexed_world();
    let (mut b, target_b) = build_indexed_world();
    assert_eq!(target_a, target_b);
    let mut saw_contacts = false;
    for tick in 0..30 {
        if tick == 10 {
            assert!(a.remove_body(target_a));
            assert!(b.remove_body(target_b));
            let circle = ColliderShape::Circle { radius: 0.4 };
            let mat = Material2D::default();
            let body = RigidBody2D::new_dynamic(BodyId(0), circle, mat, [0.1, 0.2], 0.0).unwrap();
            a.add_body(body).unwrap();
            b.add_body(body).unwrap();
        }
        a.step(1.0 / 60.0);
        b.step(1.0 / 60.0);
        assert_eq!(a.state_hash(), b.state_hash());
        assert_eq!(a.contacts().len(), b.contacts().len());
        assert_eq!(contact_hash(&a), contact_hash(&b));
        saw_contacts |= !a.contacts().is_empty();
    }
    assert!(
        saw_contacts,
        "dense overlapping bodies must generate contacts"
    );
}

#[test]
fn polygon_poly_contacts_stay_unique_and_finite() {
    let shape = ColliderShape::ConvexPolygon(ConvexPolygon2D::from_box(1.0, 1.0).unwrap());
    let mat = Material2D::default();
    for pos in [[1.5, 0.0], [1.95, 1.95], [1.95, 0.0]] {
        let a = RigidBody2D::new_dynamic(BodyId(1), shape, mat, [0.0, 0.0], 0.0).unwrap();
        let b = RigidBody2D::new_dynamic(BodyId(2), shape, mat, pos, 0.0).unwrap();
        let m = collide_bodies(&a, &b).expect("overlap manifold");
        assert!((1..=2).contains(&m.count));
        let nlen = libm::hypotf(m.normal[0], m.normal[1]);
        assert!(nlen.is_finite() && (nlen - 1.0).abs() < 1e-5);
        for (i, point) in m.points[..m.count as usize].iter().enumerate() {
            assert!(m.penetrations[i].is_finite() && m.penetrations[i] > 0.0);
            assert!(point[0].is_finite() && point[1].is_finite());
            assert!(m.points[..i].iter().all(|prev| {
                (point[0] - prev[0]).abs() > 1e-5 || (point[1] - prev[1]).abs() > 1e-5
            }));
        }
    }
}

#[test]
fn overlapping_rotated_boxes_always_produce_a_contact_s5() {
    let shape = ColliderShape::Box {
        half_extents: [1.0, 0.5],
    };
    let mat = Material2D::default();
    let a = RigidBody2D::new_dynamic(BodyId(1), shape, mat, [0.0, 0.0], 0.0).unwrap();
    for rot_deg in [0.0_f32, 15.0, 30.0, 45.0, 75.0, 90.0] {
        for offset in [[0.0, 0.0], [0.25, 0.1], [0.95, 0.0], [0.0, 0.49]] {
            let b = RigidBody2D::new_dynamic(BodyId(2), shape, mat, offset, rot_deg.to_radians())
                .unwrap();
            let m = collide_bodies(&a, &b).unwrap_or_else(|| {
                panic!("overlapping boxes at offset={offset:?} rot={rot_deg} deg must collide")
            });
            assert!((1..=2).contains(&m.count));
            assert!(m.penetrations[0].is_finite() && m.penetrations[0] > 0.0);
        }
    }
}

#[test]
fn warm_starting_and_pin_joint_accumulate_impulses_across_steps() {
    let mut world = PhysicsWorld2D::new(PhysicsConfig::default());
    let mat = Material2D {
        density: 1.0,
        restitution: 0.0,
        friction: 0.5,
    };
    let floor = world
        .add_body(
            RigidBody2D::new_static(
                BodyId(0),
                ColliderShape::Box {
                    half_extents: [10.0, 1.0],
                },
                mat,
                [0.0, -1.0],
                0.0,
            )
            .unwrap(),
        )
        .unwrap();
    world
        .add_body(
            RigidBody2D::new_dynamic(
                BodyId(0),
                ColliderShape::Box {
                    half_extents: [0.5, 0.5],
                },
                mat,
                [0.0, 0.49],
                0.0,
            )
            .unwrap(),
        )
        .unwrap();
    let bob = world
        .add_body(
            RigidBody2D::new_dynamic(
                BodyId(0),
                ColliderShape::Circle { radius: 0.3 },
                mat,
                [5.0, 2.0],
                0.0,
            )
            .unwrap(),
        )
        .unwrap();
    let jid = world
        .add_pin_joint(PinJoint2D::new(
            JointId(0),
            floor,
            bob,
            [3.0, 3.0],
            [-2.0, 0.0],
        ))
        .unwrap();

    for _ in 0..10 {
        world.step(1.0 / 60.0);
    }
    assert!(
        world
            .contacts()
            .iter()
            .any(|c| c.normal_impulse.is_finite() && c.normal_impulse > 0.0)
    );
    let j = world.pin_joint(jid).unwrap();
    assert!(j.accumulated_impulse[0].is_finite() && j.accumulated_impulse[1].is_finite());
    assert!(j.accumulated_impulse[0].abs() + j.accumulated_impulse[1].abs() > 0.0);
}

#[test]
fn shared_materials_and_combine_rules_are_symmetric_and_live() {
    let rules = [
        CombineRule::Average,
        CombineRule::Min,
        CombineRule::Max,
        CombineRule::Multiply,
        CombineRule::GeometricMean,
    ];
    for &a in &rules {
        for &b in &rules {
            assert_eq!(CombineRule::resolve(a, b), CombineRule::resolve(b, a));
        }
    }
    assert!((CombineRule::Average.combine(0.2, 0.8) - 0.5).abs() < 1e-6);
    assert!((CombineRule::Min.combine(0.2, 0.8) - 0.2).abs() < 1e-6);
    assert!((CombineRule::Max.combine(0.2, 0.8) - 0.8).abs() < 1e-6);
    assert!((CombineRule::Multiply.combine(0.2, 0.8) - 0.16).abs() < 1e-6);
    assert!((CombineRule::GeometricMean.combine(0.2, 0.8) - 0.4).abs() < 1e-6);

    let mut world = PhysicsWorld2D::new(PhysicsConfig::default());
    let bouncy = world
        .add_material(SharedMaterial {
            material: Material2D {
                density: 1.0,
                restitution: 0.9,
                friction: 0.1,
            },
            friction_combine: CombineRule::Min,
            restitution_combine: CombineRule::Max,
        })
        .unwrap();
    let dead = world
        .add_material(SharedMaterial {
            material: Material2D {
                density: 1.0,
                restitution: 0.0,
                friction: 0.9,
            },
            friction_combine: CombineRule::Average,
            restitution_combine: CombineRule::Min,
        })
        .unwrap();
    world
        .add_body(
            RigidBody2D::new_static(
                BodyId(0),
                ColliderShape::Box {
                    half_extents: [10.0, 1.0],
                },
                Material2D::default(),
                [0.0, -1.0],
                0.0,
            )
            .unwrap()
            .with_material_id(dead),
        )
        .unwrap();
    let mut ball = RigidBody2D::new_dynamic(
        BodyId(0),
        ColliderShape::Circle { radius: 0.5 },
        Material2D::default(),
        [0.0, 0.45],
        0.0,
    )
    .unwrap()
    .with_material_id(bouncy);
    ball.vel = [0.0, -5.0];
    let bid = world.add_body(ball).unwrap();
    world.step(1.0 / 60.0);
    // Max(0.9, 0.0) == 0.9 -> strong upward bounce despite dead floor.
    assert!(world.body(bid).unwrap().vel[1] > 3.0);
}

#[test]
fn linear_falloff_nonpositive_radius_and_iteration_clamp_stay_finite() {
    let mut world = PhysicsWorld2D::new(PhysicsConfig {
        gravity: [0.0, 0.0],
        velocity_iterations: u8::MAX,
        position_iterations: u8::MAX,
        ..Default::default()
    });
    world
        .add_gravity_well(GravityWell2D::new(
            WellId(0),
            [0.0, 0.0],
            10.0,
            0.1,
            0.0,
            Falloff::Linear,
        ))
        .unwrap();
    world
        .add_gravity_well(GravityWell2D::new(
            WellId(0),
            [0.0, 0.0],
            10.0,
            0.1,
            f32::NAN,
            Falloff::Linear,
        ))
        .unwrap();
    let id = world
        .add_body(
            RigidBody2D::new_dynamic(
                BodyId(0),
                ColliderShape::Circle { radius: 0.5 },
                Material2D::default(),
                [3.0, 0.0],
                0.0,
            )
            .unwrap(),
        )
        .unwrap();
    world.step(1.0 / 60.0);
    let b = world.body(id).unwrap();
    assert!(b.pos[0].is_finite() && b.vel[0].is_finite() && b.vel[0] < 0.0);
}

#[test]
fn convex_polygon_rejects_star_and_double_wound_rings() {
    use mp_physics_2d::ShapeError;
    let mut star = [[0.0_f32; 2]; 5];
    for (i, v) in star.iter_mut().enumerate() {
        let a = (i * 2) as f32 * core::f32::consts::TAU / 5.0;
        *v = [a.cos(), a.sin()];
    }
    assert_eq!(ConvexPolygon2D::new(&star), Err(ShapeError::NonConvex));
    let tri = [[0.0, 0.0], [2.0, 0.0], [1.0, 2.0]];
    let wound = [tri[0], tri[1], tri[2], tri[0], tri[1], tri[2]];
    assert!(ConvexPolygon2D::new(&wound).is_err());
}
