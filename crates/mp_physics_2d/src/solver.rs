//! Accumulated sequential impulse solver with live rotational position solve.

use crate::body::{BodyType, RigidBody2D};
use crate::material::{CombineRule, SharedMaterial};
use crate::narrowphase::Contact2D;
use crate::shape::{cross, dot, sub};

/// Minimum closing speed before restitution bounce applies (resting stability).
const RESTITUTION_THRESHOLD: f32 = 1.0;
/// Penetration allowance before positional correction separates bodies.
const POSITION_SLOP: f32 = 0.005;
/// Fraction of live penetration corrected per position iteration.
const POSITION_PERCENT: f32 = 0.25;
/// Maximum linear positional correction applied in one iteration.
const MAX_POSITION_CORRECTION: f32 = 0.2;

/// Applies cached normal and tangent impulses before sequential velocity solves (`SP2`).
pub fn warm_start_contact(a: &mut RigidBody2D, b: &mut RigidBody2D, c: &Contact2D) {
    if a.body_type != BodyType::Dynamic && b.body_type != BodyType::Dynamic {
        return;
    }
    let n = c.normal;
    if !n[0].is_finite()
        || !n[1].is_finite()
        || !c.normal_impulse.is_finite()
        || !c.tangent_impulse.is_finite()
    {
        return;
    }
    if c.normal_impulse == 0.0 && c.tangent_impulse == 0.0 {
        return;
    }
    let t = [-n[1], n[0]];
    let impulse = [
        n[0] * c.normal_impulse + t[0] * c.tangent_impulse,
        n[1] * c.normal_impulse + t[1] * c.tangent_impulse,
    ];
    if impulse[0].is_finite() && impulse[1].is_finite() {
        a.apply_impulse_at([-impulse[0], -impulse[1]], c.point);
        b.apply_impulse_at(impulse, c.point);
    }
}

/// Solves normal and Coulomb friction impulses using each body's inline material
/// with default combine rules (`Min` restitution, `GeometricMean` friction).
pub fn solve_contact_velocity(a: &mut RigidBody2D, b: &mut RigidBody2D, c: &mut Contact2D) {
    solve_contact_velocity_with_materials(
        a,
        b,
        c,
        SharedMaterial::from(a.material),
        SharedMaterial::from(b.material),
    );
}

/// Solves normal and Coulomb friction impulses using Erin Catto's accumulated
/// impulse clamping and explicit symmetric material combine rules (`P13`).
pub fn solve_contact_velocity_with_materials(
    a: &mut RigidBody2D,
    b: &mut RigidBody2D,
    c: &mut Contact2D,
    mat_a: SharedMaterial,
    mat_b: SharedMaterial,
) {
    if a.body_type != BodyType::Dynamic && b.body_type != BodyType::Dynamic {
        return;
    }
    let n = c.normal;
    if !n[0].is_finite() || !n[1].is_finite() {
        return;
    }
    let ra = sub(c.point, a.world_center_of_mass());
    let rb = sub(c.point, b.world_center_of_mass());
    let rv = sub(b.velocity_at(c.point), a.velocity_at(c.point));
    let vel_along_normal = dot(rv, n);
    if !vel_along_normal.is_finite() {
        return;
    }

    let ra_cn = cross(ra, n);
    let rb_cn = cross(rb, n);
    let inv_mass_n =
        a.inv_mass + b.inv_mass + ra_cn * ra_cn * a.inv_inertia + rb_cn * rb_cn * b.inv_inertia;
    if !inv_mass_n.is_finite() || inv_mass_n <= 1e-8 {
        return;
    }

    // Latch restitution bias once on initial impact so later solver iterations
    // do not pull a separating bouncy body back down to zero normal velocity.
    if c.bounce_bias == 0.0 && c.normal_impulse == 0.0 && vel_along_normal < -RESTITUTION_THRESHOLD
    {
        let e = CombineRule::resolve(mat_a.restitution_combine, mat_b.restitution_combine)
            .combine(mat_a.material.restitution, mat_b.material.restitution)
            .clamp(0.0, 1.0);
        c.bounce_bias = e * vel_along_normal;
    }
    let dj = -(vel_along_normal + c.bounce_bias) / inv_mass_n;
    let old_jn = c.normal_impulse;
    let next_jn = (old_jn + dj).max(0.0);
    let apply_n = next_jn - old_jn;
    if apply_n.is_finite() && apply_n.abs() > 0.0 {
        c.normal_impulse = next_jn;
        let impulse = [n[0] * apply_n, n[1] * apply_n];
        a.apply_impulse_at([-impulse[0], -impulse[1]], c.point);
        b.apply_impulse_at(impulse, c.point);
    }

    // Coulomb friction along fixed contact tangent, clamped by accumulated normal impulse.
    let t = [-n[1], n[0]];
    let rv2 = sub(b.velocity_at(c.point), a.velocity_at(c.point));
    let ra_ct = cross(ra, t);
    let rb_ct = cross(rb, t);
    let inv_mass_t =
        a.inv_mass + b.inv_mass + ra_ct * ra_ct * a.inv_inertia + rb_ct * rb_ct * b.inv_inertia;
    if !inv_mass_t.is_finite() || inv_mass_t <= 1e-8 {
        return;
    }
    let djt = -dot(rv2, t) / inv_mass_t;
    let mu = CombineRule::resolve(mat_a.friction_combine, mat_b.friction_combine)
        .combine(mat_a.material.friction, mat_b.material.friction);
    let max_jt = c.normal_impulse * mu;
    let old_jt = c.tangent_impulse;
    let next_jt = (old_jt + djt).clamp(-max_jt, max_jt);
    let apply_t = next_jt - old_jt;
    if apply_t.is_finite() && apply_t.abs() > 0.0 {
        c.tangent_impulse = next_jt;
        let f_imp = [t[0] * apply_t, t[1] * apply_t];
        a.apply_impulse_at([-f_imp[0], -f_imp[1]], c.point);
        b.apply_impulse_at(f_imp, c.point);
    }
}

/// Applies one iteration of live rotational positional correction by recomputing
/// separation from `local_a` / `local_b` instead of reusing stale `penetration`.
pub fn solve_contact_position(a: &mut RigidBody2D, b: &mut RigidBody2D, c: &Contact2D) {
    if a.body_type != BodyType::Dynamic && b.body_type != BodyType::Dynamic {
        return;
    }
    let n = c.normal;
    if !n[0].is_finite() || !n[1].is_finite() {
        return;
    }
    let pa = a.world_point(c.local_a);
    let pb = b.world_point(c.local_b);
    let live_pen = dot(sub(pa, pb), n);
    if !live_pen.is_finite() {
        return;
    }
    let depth =
        ((live_pen - POSITION_SLOP).max(0.0) * POSITION_PERCENT).min(MAX_POSITION_CORRECTION);
    if depth <= 0.0 {
        return;
    }
    let ra = sub(pa, a.world_center_of_mass());
    let rb = sub(pb, b.world_center_of_mass());
    let ra_cn = cross(ra, n);
    let rb_cn = cross(rb, n);
    let k = a.inv_mass + b.inv_mass + ra_cn * ra_cn * a.inv_inertia + rb_cn * rb_cn * b.inv_inertia;
    if !k.is_finite() || k <= 1e-8 {
        return;
    }
    let p = depth / k;
    if !p.is_finite() {
        return;
    }
    if a.body_type == BodyType::Dynamic {
        a.apply_position_correction(
            [-n[0] * p * a.inv_mass, -n[1] * p * a.inv_mass],
            -ra_cn * p * a.inv_inertia,
        );
    }
    if b.body_type == BodyType::Dynamic {
        b.apply_position_correction(
            [n[0] * p * b.inv_mass, n[1] * p * b.inv_mass],
            rb_cn * p * b.inv_inertia,
        );
    }
}

/// Deterministic, stable, zero-allocation sort order `(a.0, b.0)` for contacts.
pub fn sort_contacts(contacts: &mut [Contact2D]) {
    for i in 1..contacts.len() {
        let key = (contacts[i].a.0, contacts[i].b.0);
        let mut j = i;
        while j > 0 && (contacts[j - 1].a.0, contacts[j - 1].b.0) > key {
            contacts.swap(j - 1, j);
            j -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::BodyId;
    use crate::material::Material2D;
    use crate::narrowphase::collide_bodies;
    use crate::shape::{ColliderShape, ConvexPolygon2D};

    #[test]
    fn circle_box_and_convex_sat_produce_valid_contacts() {
        let mat = Material2D {
            density: 1.0,
            restitution: 1.0,
            friction: 0.5,
        };
        let mut floor = RigidBody2D::new_static(
            BodyId(1),
            ColliderShape::Box {
                half_extents: [10.0, 1.0],
            },
            mat,
            [0.0, 0.0],
            0.0,
        )
        .unwrap();
        let mut ball = RigidBody2D::new_dynamic(
            BodyId(2),
            ColliderShape::Circle { radius: 1.0 },
            mat,
            [0.0, 1.8],
            0.0,
        )
        .unwrap();
        ball.vel = [0.0, -5.0];
        let m = collide_bodies(&floor, &ball).expect("overlap");
        let mut buf = [Contact2D::default(); 2];
        assert!(m.push_into(&mut buf) >= 1);
        solve_contact_velocity(&mut floor, &mut ball, &mut buf[0]);
        assert!(ball.vel[1] > 4.5, "elastic bounce: {:?}", ball.vel);

        let poly = ConvexPolygon2D::from_box(1.0, 1.0).unwrap();
        let a = RigidBody2D::new_dynamic(
            BodyId(3),
            ColliderShape::ConvexPolygon(poly),
            mat,
            [0.0, 0.0],
            0.0,
        )
        .unwrap();
        let b = RigidBody2D::new_dynamic(
            BodyId(4),
            ColliderShape::ConvexPolygon(poly),
            mat,
            [1.5, 0.0],
            0.25,
        )
        .unwrap();
        assert!(collide_bodies(&a, &b).is_some());
    }
}
