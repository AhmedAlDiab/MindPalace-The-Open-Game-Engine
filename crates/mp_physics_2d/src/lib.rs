//! Opt-in deterministic zero-allocation 2D rigid-body physics (`0 KB` when disabled).
//!
//! Primary types: [`PhysicsWorld2D`], [`RigidBody2D`], [`ColliderShape`],
//! [`Material2D`], and [`PinJoint2D`].
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

pub mod body;
mod ccd_sleep;
mod clip;
pub mod joint;
pub mod joint_extra;
pub mod material;
pub mod narrowphase;
mod queries_geom;
pub mod queries_into;
pub mod sensor;
pub mod shape;
pub mod solver;
pub mod sweep;
mod vec2;
mod warm_start;
pub mod well;
pub mod world;
mod world_hash;

pub use body::{BodyId, BodyType, RigidBody2D};
pub use joint::{JointId, PinJoint2D, solve_pin_joint, warm_start_pin_joint};
pub use joint_extra::{
    DistanceJoint2D, JointBreakEvent, WeldJoint2D, solve_distance_joint, solve_weld_joint,
    warm_start_distance_joint, warm_start_weld_joint,
};
pub use material::{
    CombineRule, CompositeProperties, MAX_MATERIALS, Material2D, MaterialId, MaterialPiece,
    MaterialTable, SharedMaterial, composite_body_properties, polygon_density_properties,
};
pub use narrowphase::{Contact2D, ContactManifold, collide_bodies};
pub use queries_into::{ContactEvent2D, RaycastHit2D, SweepHit2D};
pub use sensor::{MAX_SENSOR_PAIRS, MAX_TRIGGER_EVENTS, TriggerEvent, TriggerEventKind};
pub use shape::{ColliderShape, ConvexPolygon2D, MAX_POLY_VERTS, ShapeError};
pub use solver::{
    solve_contact_position, solve_contact_velocity, solve_contact_velocity_with_materials,
    sort_contacts, warm_start_contact,
};
pub use sweep::{Aabb2, SlideResult, move_and_slide};
pub use well::{Falloff, GravityWell2D, MIN_SOFTENING_EPS, WellId, apply_gravity_well};
pub use world::{
    MAX_BODIES, MAX_CONTACTS, MAX_JOINTS, MAX_POSITION_ITERATIONS, MAX_VELOCITY_ITERATIONS,
    MAX_WELLS, PhysicsConfig, PhysicsWorld2D,
};

#[cfg(test)]
mod joint_extra_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_shapes_canonicalizes_ccw_and_rejects_bad_inputs() {
        assert!(matches!(
            ColliderShape::Circle { radius: 0.0 }.validate(),
            Err(ShapeError::NonPositive)
        ));
        assert!(matches!(
            ColliderShape::Circle { radius: f32::NAN }.validate(),
            Err(ShapeError::NonFinite)
        ));
        assert!(matches!(
            ConvexPolygon2D::new(&[[0.0, 0.0], [1.0, 0.0]]),
            Err(ShapeError::TooFewVertices)
        ));
        // CW triangle canonicalizes to CCW.
        let tri = ConvexPolygon2D::new(&[[0.0, 0.0], [0.0, 2.0], [2.0, 0.0]]).unwrap();
        assert!(mp_core::geom::signed_area(tri.vertices()) > 0.0);
        // Concave L-shape is rejected.
        let concave = [
            [0.0, 0.0],
            [4.0, 0.0],
            [4.0, 1.0],
            [1.0, 1.0],
            [1.0, 4.0],
            [0.0, 4.0],
        ];
        assert!(matches!(
            ConvexPolygon2D::new(&concave),
            Err(ShapeError::NonConvex)
        ));
    }

    #[test]
    fn composite_and_vertex_density_properties_compute_weighted_centroid() {
        let heavy = MaterialPiece {
            shape: ColliderShape::Box {
                half_extents: [1.0, 1.0],
            },
            offset: [3.0, 0.0],
            density: 3.0,
        };
        let light = MaterialPiece {
            shape: ColliderShape::Box {
                half_extents: [1.0, 1.0],
            },
            offset: [-1.0, 0.0],
            density: 1.0,
        };
        let props = composite_body_properties(&[heavy, light]).unwrap();
        assert!((props.mass - 16.0).abs() < 1e-4);
        assert!((props.centroid[0] - 2.0).abs() < 1e-4);
        assert!(props.inertia > 0.0);

        let poly = ConvexPolygon2D::from_box(2.0, 1.0).unwrap();
        let dp = polygon_density_properties(&poly, &[1.0, 4.0, 4.0, 1.0]).unwrap();
        assert!(
            dp.centroid[0] > 0.1 && dp.centroid[0] < 0.2,
            "centroid shifts toward denser side: {:?}",
            dp.centroid
        );
    }

    #[test]
    fn translated_square_inertia_matches_origin_square_and_composite_parallel_axis() {
        let centered = ConvexPolygon2D::from_box(0.5, 0.5).unwrap();
        let translated =
            ConvexPolygon2D::new(&[[9.5, -0.5], [10.5, -0.5], [10.5, 0.5], [9.5, 0.5]]).unwrap();
        assert!((translated.centroid()[0] - 10.0).abs() < 1e-5);
        assert!((translated.centroid()[1]).abs() < 1e-5);
        assert!((centered.unit_inertia() - (1.0 / 6.0)).abs() < 1e-5);
        assert!((translated.unit_inertia() - (1.0 / 6.0)).abs() < 1e-4);

        let p1 = MaterialPiece {
            shape: ColliderShape::ConvexPolygon(translated),
            offset: [-10.0, 0.0], // brings piece CoM to (0, 0)
            density: 2.0,
        };
        let p2 = MaterialPiece {
            shape: ColliderShape::Box {
                half_extents: [0.5, 0.5],
            },
            offset: [4.0, 0.0],
            density: 2.0,
        };
        let props = composite_body_properties(&[p1, p2]).unwrap();
        assert!((props.mass - 4.0).abs() < 1e-5);
        assert!((props.centroid[0] - 2.0).abs() < 1e-5);
        let expected_i = 2.0 * ((1.0 / 6.0) + 4.0) * 2.0;
        assert!(
            (props.inertia - expected_i).abs() < 1e-3,
            "got {} expected {expected_i}",
            props.inertia
        );
        let body = RigidBody2D::from_composite(
            BodyId(1),
            ColliderShape::Box {
                half_extents: [0.5, 0.5],
            },
            Material2D::default(),
            props,
            [1.0, 2.0],
            0.0,
        )
        .unwrap();
        assert_eq!(body.local_centroid, props.centroid);
        assert!((body.world_center_of_mass()[0] - 3.0).abs() < 1e-5);
    }
}
