//! Deterministic, allocation-free building blocks shared by every MindPalace
//! crate.
//!
//! Nothing in this crate may depend on the platform, the renderer or the
//! operating system clock. Game simulation is driven by explicit tick counts so
//! `mp sim` can replay a session exactly.
//!
//! Primary types: [`FixedClock`], [`DeterministicRng`], [`StableId`], [`Color`],
//! [`Aabb2d`], [`Aabb3`], [`Bvh3`], and [`Easing`].
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

pub mod aabb;
pub mod aabb3;
pub mod bvh3;
pub mod circle;
pub mod color;
pub mod easing;
pub mod geom;
pub mod hull3;
pub mod id;
pub mod pick3;
pub mod ray2d;
pub mod rng;
pub mod serde_array;
pub mod spring;
pub mod spring2d;
pub mod sweep3;
pub mod time;

pub use aabb::Aabb2d;
pub use aabb3::{Aabb3, Ray3, RayHit3, ray_aabb};
pub use bvh3::Bvh3;
pub use circle::Circle2d;
pub use color::Color;
pub use easing::Easing;
pub use hull3::{
    Capsule3, ConvexHull3, Sphere3, fit_aabb3, fit_capsule3, fit_convex_hull3, fit_sphere3,
};
pub use id::{MAX_EXACT_SCRIPT_ID, StableId};
pub use pick3::{MeshBvh3, MeshPickHit, TriangleHit3, pick_mesh_triangles, ray_triangle};
pub use ray2d::{Ray2d, RayHit2d, raycast_aabb, raycast_circle};
pub use rng::DeterministicRng;
pub use spring::{Spring1d, SpringConfig, SpringError};
pub use spring2d::Spring2d;
pub use sweep3::{SlideResult3, move_and_slide_3d};
pub use time::{FIXED_TIMESTEP_SECS, FixedClock, MAX_ACCUMULATED_FRAMES};

/// Re-exported math types so game crates do not need a direct `glam`
/// dependency (and cannot accidentally pick a different version).
pub use glam::{Mat3, Mat4, Quat, Vec2, Vec3, Vec4};

/// Portable scalar rotation basis for deterministic camera and hierarchy math.
pub fn sin_cos_rad(angle: f32) -> (f32, f32) {
    libm::sincosf(angle)
}

/// Portable scalar sine for deterministic per-frame math.
pub fn sinf(angle: f32) -> f32 {
    libm::sinf(angle)
}
