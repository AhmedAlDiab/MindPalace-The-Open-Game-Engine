//! Impulse solver and warm-start helpers for [`DistanceJoint2D`] and [`WeldJoint2D`].

use crate::body::{BodyType, RigidBody2D};
use crate::joint_extra::{DistanceJoint2D, WeldJoint2D};
use crate::shape::{dot, sub};

/// Maximum absolute accumulated impulse component for distance/weld joints.
const MAX_JOINT_IMPULSE: f32 = 1e6;

/// Applies cached `joint.accumulated_impulse` before sequential velocity solves.
pub fn warm_start_distance_joint(
    a: &mut RigidBody2D,
    b: &mut RigidBody2D,
    joint: &mut DistanceJoint2D,
) {
    if (a.body_type != BodyType::Dynamic && b.body_type != BodyType::Dynamic)
        || !joint.accumulated_impulse.is_finite()
    {
        joint.accumulated_impulse = 0.0;
        return;
    }
    let imp = joint
        .accumulated_impulse
        .clamp(-MAX_JOINT_IMPULSE, MAX_JOINT_IMPULSE);
    joint.accumulated_impulse = imp;
    if imp == 0.0 {
        return;
    }
    let pa = a.world_point(joint.local_anchor_a);
    let pb = b.world_point(joint.local_anchor_b);
    let d = sub(pb, pa);
    let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
    if !len.is_finite() || len <= 1e-6 {
        return;
    }
    let n = [d[0] / len, d[1] / len];
    let j = [n[0] * imp, n[1] * imp];
    a.apply_impulse_at([-j[0], -j[1]], pa);
    b.apply_impulse_at(j, pb);
}

/// Solves one velocity + spring-bias iteration for `joint`.
/// Returns `Some(tension)` if `joint.max_tension` was exceeded.
pub fn solve_distance_joint(
    a: &mut RigidBody2D,
    b: &mut RigidBody2D,
    joint: &mut DistanceJoint2D,
    dt: f32,
) -> Option<f32> {
    if !dt.is_finite() || dt <= 1e-6 {
        return None;
    }
    if a.body_type != BodyType::Dynamic && b.body_type != BodyType::Dynamic {
        joint.accumulated_impulse = 0.0;
        return None;
    }
    let pa = a.world_point(joint.local_anchor_a);
    let pb = b.world_point(joint.local_anchor_b);
    let d = sub(pb, pa);
    let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
    if !len.is_finite() || len <= 1e-6 {
        return None;
    }
    let n = [d[0] / len, d[1] / len];
    let ra = sub(pa, a.world_center_of_mass());
    let rb = sub(pb, b.world_center_of_mass());
    let rcn_a = ra[0] * n[1] - ra[1] * n[0];
    let rcn_b = rb[0] * n[1] - rb[1] * n[0];
    let eff_mass_inv =
        a.inv_mass + b.inv_mass + a.inv_inertia * rcn_a * rcn_a + b.inv_inertia * rcn_b * rcn_b;
    if !eff_mass_inv.is_finite() || eff_mass_inv <= 1e-8 {
        return None;
    }
    let va = a.velocity_at(pa);
    let vb = b.velocity_at(pb);
    let rv = dot(sub(vb, va), n);
    let rest = if joint.rest_length.is_finite() {
        joint.rest_length.max(0.0)
    } else {
        0.0
    };
    let stiffness = if joint.stiffness.is_finite() {
        joint.stiffness.clamp(0.0, 1.0)
    } else {
        0.2
    };
    let damping = if joint.damping.is_finite() {
        joint.damping.clamp(0.0, 1.0)
    } else {
        0.1
    };
    let bias = (len - rest) * (stiffness / dt);
    let dj = -(rv * (1.0 + damping) + bias) / eff_mass_inv;
    if !dj.is_finite() {
        return None;
    }
    let old = joint.accumulated_impulse;
    let next = (old + dj).clamp(-MAX_JOINT_IMPULSE, MAX_JOINT_IMPULSE);
    let apply = next - old;
    joint.accumulated_impulse = next;
    if apply.is_finite() && apply != 0.0 {
        let j = [n[0] * apply, n[1] * apply];
        a.apply_impulse_at([-j[0], -j[1]], pa);
        b.apply_impulse_at(j, pb);
    }
    if let Some(max_t) = joint.max_tension
        && max_t.is_finite()
        && max_t >= 0.0
    {
        let tension = (joint.accumulated_impulse / dt).abs();
        if tension > max_t {
            return Some(tension);
        }
    }
    None
}

/// Applies cached linear and angular impulses for a [`WeldJoint2D`].
pub fn warm_start_weld_joint(a: &mut RigidBody2D, b: &mut RigidBody2D, joint: &mut WeldJoint2D) {
    if a.body_type != BodyType::Dynamic && b.body_type != BodyType::Dynamic {
        joint.accumulated_impulse = [0.0, 0.0];
        joint.accumulated_angular_impulse = 0.0;
        return;
    }
    if joint.accumulated_impulse[0].is_finite() && joint.accumulated_impulse[1].is_finite() {
        let ix = joint.accumulated_impulse[0].clamp(-MAX_JOINT_IMPULSE, MAX_JOINT_IMPULSE);
        let iy = joint.accumulated_impulse[1].clamp(-MAX_JOINT_IMPULSE, MAX_JOINT_IMPULSE);
        joint.accumulated_impulse = [ix, iy];
        if ix != 0.0 || iy != 0.0 {
            let pa = a.world_point(joint.local_anchor_a);
            let pb = b.world_point(joint.local_anchor_b);
            a.apply_impulse_at([-ix, -iy], pa);
            b.apply_impulse_at([ix, iy], pb);
        }
    } else {
        joint.accumulated_impulse = [0.0, 0.0];
    }
    if joint.accumulated_angular_impulse.is_finite() {
        let ai = joint
            .accumulated_angular_impulse
            .clamp(-MAX_JOINT_IMPULSE, MAX_JOINT_IMPULSE);
        joint.accumulated_angular_impulse = ai;
        if ai != 0.0 {
            if a.body_type == BodyType::Dynamic {
                a.ang_vel -= ai * a.inv_inertia;
            }
            if b.body_type == BodyType::Dynamic {
                b.ang_vel += ai * b.inv_inertia;
            }
        }
    } else {
        joint.accumulated_angular_impulse = 0.0;
    }
}

/// Solves one linear + angular sequential-impulse iteration for `joint`.
pub fn solve_weld_joint(
    a: &mut RigidBody2D,
    b: &mut RigidBody2D,
    joint: &mut WeldJoint2D,
    dt: f32,
) {
    if !dt.is_finite() || dt <= 1e-6 {
        return;
    }
    if a.body_type != BodyType::Dynamic && b.body_type != BodyType::Dynamic {
        joint.accumulated_impulse = [0.0, 0.0];
        joint.accumulated_angular_impulse = 0.0;
        return;
    }
    let bias_gain = if joint.bias_factor.is_finite() {
        joint.bias_factor.clamp(0.0, 0.8)
    } else {
        0.2
    };
    // 1. Linear anchor constraint (same guarded 2x2 effective mass as PinJoint2D).
    let pa = a.world_point(joint.local_anchor_a);
    let pb = b.world_point(joint.local_anchor_b);
    let ra = sub(pa, a.world_center_of_mass());
    let rb = sub(pb, b.world_center_of_mass());
    let im_sum = a.inv_mass + b.inv_mass;
    let k00 = im_sum + a.inv_inertia * ra[1] * ra[1] + b.inv_inertia * rb[1] * rb[1];
    let k01 = -a.inv_inertia * ra[0] * ra[1] - b.inv_inertia * rb[0] * rb[1];
    let k11 = im_sum + a.inv_inertia * ra[0] * ra[0] + b.inv_inertia * rb[0] * rb[0];
    let det = k00 * k11 - k01 * k01;
    if det.is_finite() && det.abs() > 1e-8 {
        let inv_det = 1.0 / det;
        let va = a.velocity_at(pa);
        let vb = b.velocity_at(pb);
        let err = sub(pb, pa);
        let cdot = [
            (vb[0] - va[0]) + err[0] * (bias_gain / dt),
            (vb[1] - va[1]) + err[1] * (bias_gain / dt),
        ];
        let dx = -inv_det * (k11 * cdot[0] - k01 * cdot[1]);
        let dy = -inv_det * (-k01 * cdot[0] + k00 * cdot[1]);
        if dx.is_finite() && dy.is_finite() {
            let old = joint.accumulated_impulse;
            let next_x = (old[0] + dx).clamp(-MAX_JOINT_IMPULSE, MAX_JOINT_IMPULSE);
            let next_y = (old[1] + dy).clamp(-MAX_JOINT_IMPULSE, MAX_JOINT_IMPULSE);
            let ax = next_x - old[0];
            let ay = next_y - old[1];
            joint.accumulated_impulse = [next_x, next_y];
            if ax != 0.0 || ay != 0.0 {
                a.apply_impulse_at([-ax, -ay], pa);
                b.apply_impulse_at([ax, ay], pb);
            }
        }
    }
    // 2. Angular constraint locking relative rotation.
    let inv_i_sum = a.inv_inertia + b.inv_inertia;
    if inv_i_sum.is_finite() && inv_i_sum > 1e-8 {
        let ang_err = (b.rot - a.rot) - joint.reference_angle;
        let ang_cdot = (b.ang_vel - a.ang_vel) + ang_err * (bias_gain / dt);
        let dai = -ang_cdot / inv_i_sum;
        if dai.is_finite() {
            let old = joint.accumulated_angular_impulse;
            let next = (old + dai).clamp(-MAX_JOINT_IMPULSE, MAX_JOINT_IMPULSE);
            let apply = next - old;
            joint.accumulated_angular_impulse = next;
            if apply != 0.0 {
                if a.body_type == BodyType::Dynamic {
                    a.ang_vel -= apply * a.inv_inertia;
                }
                if b.body_type == BodyType::Dynamic {
                    b.ang_vel += apply * b.inv_inertia;
                }
            }
        }
    }
}
