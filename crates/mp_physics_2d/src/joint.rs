//! Pin / revolute fulcrum joints solved via guarded 2x2 effective mass matrix.

use mp_core::sin_cos_rad;

use crate::body::{BodyId, BodyType, RigidBody2D};
use crate::shape::{rotate, sub};

/// Stable handle referencing a joint inside a [`crate::PhysicsWorld2D`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JointId(pub u32);

/// Revolute fulcrum joint pinning `local_anchor_a` on `body_a` to
/// `local_anchor_b` on `body_b`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PinJoint2D {
    pub id: JointId,
    pub body_a: BodyId,
    pub body_b: BodyId,
    pub local_anchor_a: [f32; 2],
    pub local_anchor_b: [f32; 2],
    /// Baumgarte positional correction gain (`0.0..=1.0`, default `0.2`).
    pub bias_factor: f32,
}

impl PinJoint2D {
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
        }
    }
}

/// Applies one sequential-impulse velocity + bias solve for `joint`.
/// Guards against zero mass, degenerate determinants, and non-finite inputs.
pub fn solve_pin_joint(a: &mut RigidBody2D, b: &mut RigidBody2D, joint: &PinJoint2D, dt: f32) {
    if !dt.is_finite() || dt <= 1e-6 {
        return;
    }
    if a.body_type != BodyType::Dynamic && b.body_type != BodyType::Dynamic {
        return;
    }
    let (sa, ca) = sin_cos_rad(a.rot);
    let (sb, cb) = sin_cos_rad(b.rot);
    let ra = rotate(joint.local_anchor_a, ca, sa);
    let rb = rotate(joint.local_anchor_b, cb, sb);
    let pa = [a.pos[0] + ra[0], a.pos[1] + ra[1]];
    let pb = [b.pos[0] + rb[0], b.pos[1] + rb[1]];

    let im_sum = a.inv_mass + b.inv_mass;
    let k00 = im_sum + a.inv_inertia * ra[1] * ra[1] + b.inv_inertia * rb[1] * rb[1];
    let k01 = -a.inv_inertia * ra[0] * ra[1] - b.inv_inertia * rb[0] * rb[1];
    let k11 = im_sum + a.inv_inertia * ra[0] * ra[0] + b.inv_inertia * rb[0] * rb[0];
    let det = k00 * k11 - k01 * k01;
    if !det.is_finite() || det.abs() <= 1e-8 {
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
    let ix = -inv_det * (k11 * cdot[0] - k01 * cdot[1]);
    let iy = -inv_det * (-k01 * cdot[0] + k00 * cdot[1]);
    if !ix.is_finite() || !iy.is_finite() {
        return;
    }
    a.apply_impulse_at([-ix, -iy], pa);
    b.apply_impulse_at([ix, iy], pb);
}
