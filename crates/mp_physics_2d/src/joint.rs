//! Pin / revolute fulcrum joints solved via guarded 2x2 effective mass matrix.

use crate::body::{BodyId, BodyType, RigidBody2D};
use crate::shape::sub;

/// Stable handle referencing a joint inside a [`crate::PhysicsWorld2D`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JointId(pub u32);

/// Maximum absolute accumulated pin-joint impulse component (`P11`).
const MAX_JOINT_IMPULSE: f32 = 1e6;

/// Revolute fulcrum joint pinning `local_anchor_a` on `body_a` to
/// `local_anchor_b` on `body_b`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PinJoint2D {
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
    /// Baumgarte positional correction gain (`0.0..=1.0`, default `0.2`).
    pub bias_factor: f32,
    /// Accumulated impulse carried across iterations and steps for warm starting.
    pub accumulated_impulse: [f32; 2],
}

impl PinJoint2D {
    /// Create a new instance.
    pub fn new(
        id: JointId,
        body_a: BodyId,
        body_b: BodyId,
        local_anchor_a: [f32; 2],
        local_anchor_b: [f32; 2],
    ) -> Self {
        Self {
            id,
            body_a,
            body_b,
            local_anchor_a,
            local_anchor_b,
            bias_factor: 0.2,
            accumulated_impulse: [0.0, 0.0],
        }
    }
}

/// Applies cached `joint.accumulated_impulse` before sequential velocity solves.
pub fn warm_start_pin_joint(a: &mut RigidBody2D, b: &mut RigidBody2D, joint: &mut PinJoint2D) {
    if (a.body_type != BodyType::Dynamic && b.body_type != BodyType::Dynamic)
        || !joint.accumulated_impulse[0].is_finite()
        || !joint.accumulated_impulse[1].is_finite()
    {
        joint.accumulated_impulse = [0.0, 0.0];
        return;
    }
    let ix = joint.accumulated_impulse[0].clamp(-MAX_JOINT_IMPULSE, MAX_JOINT_IMPULSE);
    let iy = joint.accumulated_impulse[1].clamp(-MAX_JOINT_IMPULSE, MAX_JOINT_IMPULSE);
    joint.accumulated_impulse = [ix, iy];
    if ix == 0.0 && iy == 0.0 {
        return;
    }
    let pa = a.world_point(joint.local_anchor_a);
    let pb = b.world_point(joint.local_anchor_b);
    a.apply_impulse_at([-ix, -iy], pa);
    b.apply_impulse_at([ix, iy], pb);
}

/// Applies one accumulated sequential-impulse velocity + bias solve for `joint`.
/// Guards against zero mass, degenerate determinants, and non-finite inputs.
pub fn solve_pin_joint(a: &mut RigidBody2D, b: &mut RigidBody2D, joint: &mut PinJoint2D, dt: f32) {
    if !dt.is_finite() || dt <= 1e-6 {
        return;
    }
    if a.body_type != BodyType::Dynamic && b.body_type != BodyType::Dynamic {
        joint.accumulated_impulse = [0.0, 0.0];
        return;
    }
    let pa = a.world_point(joint.local_anchor_a);
    let pb = b.world_point(joint.local_anchor_b);
    let ra = sub(pa, a.world_center_of_mass());
    let rb = sub(pb, b.world_center_of_mass());

    let im_sum = a.inv_mass + b.inv_mass;
    let k00 = im_sum + a.inv_inertia * ra[1] * ra[1] + b.inv_inertia * rb[1] * rb[1];
    let k01 = -a.inv_inertia * ra[0] * ra[1] - b.inv_inertia * rb[0] * rb[1];
    let k11 = im_sum + a.inv_inertia * ra[0] * ra[0] + b.inv_inertia * rb[0] * rb[0];
    let det = k00 * k11 - k01 * k01;
    if !det.is_finite() || det.abs() <= 1e-8 {
        joint.accumulated_impulse = [0.0, 0.0];
        return;
    }
    let inv_det = 1.0 / det;

    let va = a.velocity_at(pa);
    let vb = b.velocity_at(pb);
    let err = sub(pb, pa);
    let bias_gain = if joint.bias_factor.is_finite() {
        joint.bias_factor.clamp(0.0, 0.8)
    } else {
        0.2
    };
    let cdot = [
        (vb[0] - va[0]) + err[0] * (bias_gain / dt),
        (vb[1] - va[1]) + err[1] * (bias_gain / dt),
    ];
    let dx = -inv_det * (k11 * cdot[0] - k01 * cdot[1]);
    let dy = -inv_det * (-k01 * cdot[0] + k00 * cdot[1]);
    if !dx.is_finite() || !dy.is_finite() {
        return;
    }
    let old = joint.accumulated_impulse;
    let next_x = (old[0] + dx).clamp(-MAX_JOINT_IMPULSE, MAX_JOINT_IMPULSE);
    let next_y = (old[1] + dy).clamp(-MAX_JOINT_IMPULSE, MAX_JOINT_IMPULSE);
    let apply_x = next_x - old[0];
    let apply_y = next_y - old[1];
    joint.accumulated_impulse = [next_x, next_y];
    if apply_x.is_finite() && apply_y.is_finite() && (apply_x != 0.0 || apply_y != 0.0) {
        a.apply_impulse_at([-apply_x, -apply_y], pa);
        b.apply_impulse_at([apply_x, apply_y], pb);
    }
}
