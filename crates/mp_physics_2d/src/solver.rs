//! Sequential impulse contact solver with Coulomb friction and Baumgarte bias.

use crate::body::{BodyType, RigidBody2D};
use crate::narrowphase::Contact2D;
use crate::shape::{cross, dot, sub};

/// Minimum relative closing speed before restitution applies (resting stability).
const RESTITUTION_THRESHOLD: f32 = 1.0;
/// Penetration allowance before positional correction pushes bodies apart.
const POSITION_SLOP: f32 = 0.01;
/// Fraction of penetration resolved per position iteration.
const POSITION_PERCENT: f32 = 0.4;

/// Solves normal restitution and tangent Coulomb friction impulses for one contact.
pub fn solve_contact_velocity(a: &mut RigidBody2D, b: &mut RigidBody2D, c: &Contact2D) {
    if a.body_type != BodyType::Dynamic && b.body_type != BodyType::Dynamic {
        return;
    }
    let n = c.normal;
    if !n[0].is_finite() || !n[1].is_finite() {
        return;
    }
    let ra = sub(c.point, a.pos);
    let rb = sub(c.point, b.pos);
    let rv = sub(b.velocity_at(c.point), a.velocity_at(c.point));
    let vel_along_normal = dot(rv, n);
    if !vel_along_normal.is_finite() || vel_along_normal > 0.0 {
        return;
    }

    let ra_cn = cross(ra, n);
    let rb_cn = cross(rb, n);
    let inv_mass_sum =
        a.inv_mass + b.inv_mass + ra_cn * ra_cn * a.inv_inertia + rb_cn * rb_cn * b.inv_inertia;
    if !inv_mass_sum.is_finite() || inv_mass_sum <= 1e-8 {
        return;
    }

    let e = if vel_along_normal < -RESTITUTION_THRESHOLD {
        a.material.restitution.min(b.material.restitution)
    } else {
        0.0
    };
    let j = -(1.0 + e) * vel_along_normal / inv_mass_sum;
    if !j.is_finite() || j <= 0.0 {
        return;
    }
    let impulse = [n[0] * j, n[1] * j];
    a.apply_impulse_at([-impulse[0], -impulse[1]], c.point);
    b.apply_impulse_at(impulse, c.point);

    // Coulomb friction impulse along the contact tangent.
    let rv2 = sub(b.velocity_at(c.point), a.velocity_at(c.point));
    let vn2 = dot(rv2, n);
    let t_raw = [rv2[0] - n[0] * vn2, rv2[1] - n[1] * vn2];
    let t_len = libm::hypotf(t_raw[0], t_raw[1]);
    if !t_len.is_finite() || t_len <= 1e-6 {
        return;
    }
    let t = [t_raw[0] / t_len, t_raw[1] / t_len];
    let ra_ct = cross(ra, t);
    let rb_ct = cross(rb, t);
    let inv_mass_t =
        a.inv_mass + b.inv_mass + ra_ct * ra_ct * a.inv_inertia + rb_ct * rb_ct * b.inv_inertia;
    if !inv_mass_t.is_finite() || inv_mass_t <= 1e-8 {
        return;
    }
    let jt_raw = -dot(rv2, t) / inv_mass_t;
    let mu = libm::sqrtf((a.material.friction * b.material.friction).max(0.0));
    let max_jt = j * mu;
    let jt = jt_raw.clamp(-max_jt, max_jt);
    if !jt.is_finite() {
        return;
    }
    let f_imp = [t[0] * jt, t[1] * jt];
    a.apply_impulse_at([-f_imp[0], -f_imp[1]], c.point);
    b.apply_impulse_at(f_imp, c.point);
}

/// Applies Baumgarte positional correction to separate overlapping bodies.
pub fn solve_contact_position(a: &mut RigidBody2D, b: &mut RigidBody2D, c: &Contact2D) {
    let inv_mass_sum = a.inv_mass + b.inv_mass;
    if !inv_mass_sum.is_finite() || inv_mass_sum <= 1e-8 {
        return;
    }
    let depth = (c.penetration - POSITION_SLOP).max(0.0);
    if depth <= 0.0 || !depth.is_finite() {
        return;
    }
    let mag = depth / inv_mass_sum * POSITION_PERCENT;
    let corr = [c.normal[0] * mag, c.normal[1] * mag];
    if a.body_type == BodyType::Dynamic {
        a.pos[0] -= corr[0] * a.inv_mass;
        a.pos[1] -= corr[1] * a.inv_mass;
    }
    if b.body_type == BodyType::Dynamic {
        b.pos[0] += corr[0] * b.inv_mass;
        b.pos[1] += corr[1] * b.inv_mass;
    }
}

/// Deterministic sort key order `(a.0, b.0)` for contacts.
pub fn sort_contacts(contacts: &mut [Contact2D]) {
    contacts.sort_by_key(|c| (c.a.0, c.b.0));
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
        solve_contact_velocity(&mut floor, &mut ball, &buf[0]);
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
