//! Geometry intersection helpers for zero-allocation `_into` physics queries.

use mp_core::geom::point_in_polygon;

use crate::body::RigidBody2D;
use crate::shape::{ColliderShape, MAX_POLY_VERTS};

pub(crate) fn ray_body(
    origin: [f32; 2],
    dir: [f32; 2],
    max_dist: f32,
    body: &RigidBody2D,
) -> Option<(f32, [f32; 2])> {
    match body.shape {
        ColliderShape::Circle { radius } => ray_circle(origin, dir, max_dist, body.pos, radius),
        _ => {
            let aabb = body.shape.aabb(body.pos, body.rot);
            ray_aabb(origin, dir, max_dist, aabb.min, aabb.max)
        }
    }
}

pub(crate) fn ray_circle(
    origin: [f32; 2],
    dir: [f32; 2],
    max_dist: f32,
    center: [f32; 2],
    radius: f32,
) -> Option<(f32, [f32; 2])> {
    let oc = [origin[0] - center[0], origin[1] - center[1]];
    let b = oc[0] * dir[0] + oc[1] * dir[1];
    let c = oc[0] * oc[0] + oc[1] * oc[1] - radius * radius;
    let disc = b * b - c;
    if disc < 0.0 || !disc.is_finite() {
        return None;
    }
    let t = if c <= 0.0 {
        0.0
    } else {
        let root = libm::sqrtf(disc);
        -b - root
    };
    if !t.is_finite() || t < 0.0 || t > max_dist {
        return None;
    }
    let px = origin[0] + dir[0] * t - center[0];
    let py = origin[1] + dir[1] * t - center[1];
    let plen = libm::hypotf(px, py);
    let normal = if plen > 1e-6 && plen.is_finite() {
        [px / plen, py / plen]
    } else {
        [-dir[0], -dir[1]]
    };
    Some((t, normal))
}

pub(crate) fn ray_aabb(
    origin: [f32; 2],
    dir: [f32; 2],
    max_t: f32,
    min: [f32; 2],
    max: [f32; 2],
) -> Option<(f32, [f32; 2])> {
    let mut tmin = 0.0_f32;
    let mut tmax = max_t;
    let mut normal = [0.0_f32; 2];
    for axis in 0..2 {
        if dir[axis].abs() <= 1e-8 {
            if origin[axis] < min[axis] || origin[axis] > max[axis] {
                return None;
            }
            continue;
        }
        let inv = 1.0 / dir[axis];
        let mut t1 = (min[axis] - origin[axis]) * inv;
        let mut t2 = (max[axis] - origin[axis]) * inv;
        let mut n_sign = -1.0_f32;
        if t1 > t2 {
            core::mem::swap(&mut t1, &mut t2);
            n_sign = 1.0;
        }
        if t1 > tmin {
            tmin = t1;
            normal = [0.0, 0.0];
            normal[axis] = n_sign;
        }
        tmax = tmax.min(t2);
        if tmin > tmax {
            return None;
        }
    }
    (tmin >= 0.0 && tmin <= max_t && tmin.is_finite()).then_some((tmin, normal))
}

pub(crate) fn point_in_body(point: [f32; 2], body: &RigidBody2D) -> bool {
    match body.shape {
        ColliderShape::Circle { radius } => {
            let dx = point[0] - body.pos[0];
            let dy = point[1] - body.pos[1];
            dx * dx + dy * dy <= radius * radius
        }
        _ => {
            let mut verts = [[0.0_f32; 2]; MAX_POLY_VERTS];
            let n = body
                .shape
                .world_polygon_into(body.pos, body.rot, &mut verts);
            n >= 3 && point_in_polygon(point, &verts[..n])
        }
    }
}
