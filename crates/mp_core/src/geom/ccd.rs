//! Swept circle continuous collision detection (CCD) against circles, AABBs, and segments.

use crate::aabb::Aabb2d;
use crate::circle::{Circle2d, aabb_circle_mtv};
use crate::geom::polygon::finite2;
use crate::ray2d::{Ray2d, raycast_aabb, raycast_circle};

/// First impact of a swept circle against a static primitive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CircleSweepHit {
    /// Time-of-impact in `0.0..=max_t`.
    pub t: f32,
    /// Center of the moving circle at impact.
    pub center: [f32; 2],
    /// Contact point on the static surface.
    pub contact: [f32; 2],
    /// Outward unit surface normal pointing toward the moving circle.
    pub normal: [f32; 2],
}

fn validate_sweep(moving: Circle2d, vel: [f32; 2], max_t: f32) -> Option<(f32, [f32; 2])> {
    if !finite2(moving.center)
        || !moving.radius.is_finite()
        || moving.radius <= 0.0
        || !finite2(vel)
        || !max_t.is_finite()
        || max_t < 0.0
    {
        return None;
    }
    let len_sq = vel[0] * vel[0] + vel[1] * vel[1];
    if !len_sq.is_finite() || len_sq <= 1e-12 {
        return None;
    }
    let speed = len_sq.sqrt();
    Some((speed, [vel[0] / speed, vel[1] / speed]))
}

/// Swept circle against a static circle. Returns `None` for invalid/zero-velocity inputs.
pub fn sweep_circle_circle(
    moving: Circle2d,
    vel: [f32; 2],
    max_t: f32,
    target: Circle2d,
) -> Option<CircleSweepHit> {
    let (speed, unit_dir) = validate_sweep(moving, vel, max_t)?;
    if !finite2(target.center) || !target.radius.is_finite() || target.radius < 0.0 {
        return None;
    }
    let combined = Circle2d::new(target.center, moving.radius + target.radius);
    let ray = Ray2d::new(moving.center, unit_dir, speed * max_t);
    let hit = raycast_circle(&ray, &combined)?;
    let t = (hit.t / speed).clamp(0.0, max_t);
    let normal = unit_normal_or(hit.normal, [-unit_dir[0], -unit_dir[1]]);
    let center = [moving.center[0] + vel[0] * t, moving.center[1] + vel[1] * t];
    let contact = [
        center[0] - normal[0] * moving.radius,
        center[1] - normal[1] * moving.radius,
    ];
    Some(CircleSweepHit {
        t,
        center,
        contact,
        normal,
    })
}

/// Swept circle against a static AABB using exact rounded-rectangle Minkowski expansion.
pub fn sweep_circle_aabb(
    moving: Circle2d,
    vel: [f32; 2],
    max_t: f32,
    aabb: &Aabb2d,
) -> Option<CircleSweepHit> {
    let (speed, unit_dir) = validate_sweep(moving, vel, max_t)?;
    if !finite2(aabb.min)
        || !finite2(aabb.max)
        || aabb.max[0] < aabb.min[0]
        || aabb.max[1] < aabb.min[1]
    {
        return None;
    }
    // Initial overlap returns t = 0 with outward unit separation normal.
    if let Some(mtv) = aabb_circle_mtv(aabb, &moving) {
        let normal = unit_normal_or([-mtv[0], -mtv[1]], [-unit_dir[0], -unit_dir[1]]);
        let contact = [
            moving.center[0] - normal[0] * moving.radius,
            moving.center[1] - normal[1] * moving.radius,
        ];
        return Some(CircleSweepHit {
            t: 0.0,
            center: moving.center,
            contact,
            normal,
        });
    }

    let r = moving.radius;
    let dist = speed * max_t;
    let ray = Ray2d::new(moving.center, unit_dir, dist);
    let mut best: Option<(f32, [f32; 2])> = None;
    let mut consider = |t_dist: f32, n: [f32; 2]| {
        if t_dist.is_finite()
            && t_dist >= 0.0
            && t_dist <= dist
            && best.is_none_or(|(bt, _)| t_dist < bt)
        {
            best = Some((t_dist, unit_normal_or(n, [-unit_dir[0], -unit_dir[1]])));
        }
    };

    // Two expanded axis slabs covering all straight edges.
    let horiz = Aabb2d::new(
        [aabb.min[0] - r, aabb.min[1]],
        [aabb.max[0] + r, aabb.max[1]],
    );
    if let Some(h) = raycast_aabb(&ray, &horiz) {
        consider(h.t, h.normal);
    }
    let vert = Aabb2d::new(
        [aabb.min[0], aabb.min[1] - r],
        [aabb.max[0], aabb.max[1] + r],
    );
    if let Some(h) = raycast_aabb(&ray, &vert) {
        consider(h.t, h.normal);
    }
    // Four corner circles for exact rounded corners.
    for corner in [
        [aabb.min[0], aabb.min[1]],
        [aabb.max[0], aabb.min[1]],
        [aabb.max[0], aabb.max[1]],
        [aabb.min[0], aabb.max[1]],
    ] {
        let c = Circle2d::new(corner, r);
        if let Some(h) = raycast_circle(&ray, &c) {
            consider(h.t, h.normal);
        }
    }

    let (t_dist, normal) = best?;
    let t = (t_dist / speed).clamp(0.0, max_t);
    let center = [moving.center[0] + vel[0] * t, moving.center[1] + vel[1] * t];
    let contact = [center[0] - normal[0] * r, center[1] - normal[1] * r];
    Some(CircleSweepHit {
        t,
        center,
        contact,
        normal,
    })
}

/// Swept circle against a finite line segment (capsule Minkowski sum).
pub fn sweep_circle_segment(
    moving: Circle2d,
    vel: [f32; 2],
    max_t: f32,
    seg_a: [f32; 2],
    seg_b: [f32; 2],
) -> Option<CircleSweepHit> {
    let (speed, unit_dir) = validate_sweep(moving, vel, max_t)?;
    if !finite2(seg_a) || !finite2(seg_b) {
        return None;
    }
    let (ex, ey) = (seg_b[0] - seg_a[0], seg_b[1] - seg_a[1]);
    let seg_len_sq = ex * ex + ey * ey;
    if seg_len_sq <= 1e-12 {
        return sweep_circle_circle(moving, vel, max_t, Circle2d::new(seg_a, 0.0));
    }
    let r = moving.radius;
    let dist = speed * max_t;
    let seg_len = seg_len_sq.sqrt();
    let (tx, ty) = (ex / seg_len, ey / seg_len);
    let (nx, ny) = (-ty, tx);

    let mut best: Option<(f32, [f32; 2])> = None;
    let mut consider = |hit_t: f32, n: [f32; 2]| {
        if hit_t.is_finite()
            && hit_t >= 0.0
            && hit_t <= dist
            && best.is_none_or(|(bt, _)| hit_t < bt)
        {
            best = Some((hit_t, unit_normal_or(n, [-unit_dir[0], -unit_dir[1]])));
        }
    };

    // Test both offset parallel edges.
    for sign in [-1.0_f32, 1.0_f32] {
        let on = [nx * sign, ny * sign];
        let denom = unit_dir[0] * on[0] + unit_dir[1] * on[1];
        if denom < -1e-8 {
            let p0 = [seg_a[0] + on[0] * r, seg_a[1] + on[1] * r];
            let d = (p0[0] - moving.center[0]) * on[0] + (p0[1] - moving.center[1]) * on[1];
            let t_dist = d / denom;
            if (0.0..=dist).contains(&t_dist) {
                let hit_c = [
                    moving.center[0] + unit_dir[0] * t_dist,
                    moving.center[1] + unit_dir[1] * t_dist,
                ];
                let proj = (hit_c[0] - p0[0]) * tx + (hit_c[1] - p0[1]) * ty;
                if proj >= 0.0 && proj <= seg_len {
                    consider(t_dist, on);
                }
            }
        }
    }
    // Test endpoint circles.
    for end in [seg_a, seg_b] {
        if let Some(h) = sweep_circle_circle(moving, vel, max_t, Circle2d::new(end, 0.0)) {
            consider(h.t * speed, h.normal);
        }
    }

    let (t_dist, normal) = best?;
    let t = (t_dist / speed).clamp(0.0, max_t);
    let center = [moving.center[0] + vel[0] * t, moving.center[1] + vel[1] * t];
    let contact = [center[0] - normal[0] * r, center[1] - normal[1] * r];
    Some(CircleSweepHit {
        t,
        center,
        contact,
        normal,
    })
}

fn unit_normal_or(n: [f32; 2], fallback: [f32; 2]) -> [f32; 2] {
    let len_sq = n[0] * n[0] + n[1] * n[1];
    if len_sq.is_finite() && len_sq > 1e-12 {
        let inv = len_sq.sqrt().recip();
        [n[0] * inv, n[1] * inv]
    } else {
        fallback
    }
}
