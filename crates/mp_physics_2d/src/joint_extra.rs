//! Zero-allocation distance (spring-damper / breakable) and weld joints.

use crate::body::BodyId;
use crate::joint::JointId;

#[path = "joint_extra_solve.rs"]
mod solve;

pub use solve::{
    solve_distance_joint, solve_weld_joint, warm_start_distance_joint, warm_start_weld_joint,
};

/// Event emitted deterministically when a [`DistanceJoint2D`] exceeds `max_tension`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct JointBreakEvent {
    /// Identifier of the broken joint.
    pub joint_id: JointId,
    /// First connected body.
    pub body_a: BodyId,
    /// Second connected body.
    pub body_b: BodyId,
    /// Tension magnitude (absolute impulse / `dt`) that triggered the break.
    pub tension: f32,
}

/// Spring-damper distance constraint between `local_anchor_a` on `body_a` and
/// `local_anchor_b` on `body_b`. When `max_tension` is exceeded, the joint
/// breaks deterministically and emits a [`JointBreakEvent`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DistanceJoint2D {
    /// Identifier.
    pub id: JointId,
    /// Body a.
    pub body_a: BodyId,
    /// Body b.
    pub body_b: BodyId,
    /// Local anchor a.
    pub local_anchor_a: [f32; 2],
    /// Local anchor b.
    pub local_anchor_b: [f32; 2],
    /// Target separation distance between the world anchors.
    pub rest_length: f32,
    /// Positional correction gain (`0.0..=1.0`, default `0.2`).
    pub stiffness: f32,
    /// Velocity damping gain along the joint axis (`0.0..=1.0`, default `0.1`).
    pub damping: f32,
    /// Optional break tension threshold (`impulse / dt`).
    pub max_tension: Option<f32>,
    /// Accumulated scalar impulse along the `a -> b` axis for warm starting.
    pub accumulated_impulse: f32,
}

impl DistanceJoint2D {
    /// Create a new distance joint with default stiffness `0.2` and damping `0.1`.
    pub fn new(
        id: JointId,
        body_a: BodyId,
        body_b: BodyId,
        local_anchor_a: [f32; 2],
        local_anchor_b: [f32; 2],
        rest_length: f32,
    ) -> Self {
        Self {
            id,
            body_a,
            body_b,
            local_anchor_a,
            local_anchor_b,
            rest_length: if rest_length.is_finite() {
                rest_length.max(0.0)
            } else {
                0.0
            },
            stiffness: 0.2,
            damping: 0.1,
            max_tension: None,
            accumulated_impulse: 0.0,
        }
    }
}

/// Rigid weld joint locking both relative anchor position and relative angle
/// between `body_a` and `body_b`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeldJoint2D {
    /// Identifier.
    pub id: JointId,
    /// Body a.
    pub body_a: BodyId,
    /// Body b.
    pub body_b: BodyId,
    /// Local anchor a.
    pub local_anchor_a: [f32; 2],
    /// Local anchor b.
    pub local_anchor_b: [f32; 2],
    /// Target angle `body_b.rot - body_a.rot` in radians.
    pub reference_angle: f32,
    /// Baumgarte positional/angular correction gain (`0.0..=0.8`, default `0.2`).
    pub bias_factor: f32,
    /// Accumulated linear impulse for warm starting.
    pub accumulated_impulse: [f32; 2],
    /// Accumulated angular impulse for warm starting.
    pub accumulated_angular_impulse: f32,
}

impl WeldJoint2D {
    /// Create a new weld joint with default `bias_factor = 0.2`.
    pub fn new(
        id: JointId,
        body_a: BodyId,
        body_b: BodyId,
        local_anchor_a: [f32; 2],
        local_anchor_b: [f32; 2],
        reference_angle: f32,
    ) -> Self {
        Self {
            id,
            body_a,
            body_b,
            local_anchor_a,
            local_anchor_b,
            reference_angle: if reference_angle.is_finite() {
                reference_angle
            } else {
                0.0
            },
            bias_factor: 0.2,
            accumulated_impulse: [0.0, 0.0],
            accumulated_angular_impulse: 0.0,
        }
    }
}
