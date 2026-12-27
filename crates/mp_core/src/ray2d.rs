//! Deterministic, allocation-free 2D raycasts.
//!
//! A [`Ray2d`] always works in world distance units: `dir` is normalized on
//! entry, so `t` and `max_distance` are pixels and the hit point is
//! `origin + unit_dir * t`. Malformed rays (non-finite fields, a negative
//! `max_distance`, or a direction shorter than `1e-8`) never hit anything.

use crate::aabb::Aabb2d;
use crate::circle::Circle2d;

/// Smallest direction length that is treated as a real direction.
const MIN_DIR: f32 = 1e-8;
/// Slab test epsilon for a ray parallel to an axis.
const PARALLEL: f32 = 1e-12;

/// A ray with a maximum travel distance.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ray2d {
    /// Origin.
    pub origin: [f32; 2],
    /// Direction; normalized internally.
    pub dir: [f32; 2],
    /// Furthest distance the ray may travel, in world units.
    pub max_distance: f32,
}

impl Ray2d {
    /// Create a new instance.
    pub fn new(origin: [f32; 2], dir: [f32; 2], max_distance: f32) -> Self {
        Self {
            origin,
            dir,
            max_distance,
        }
    }

    /// Normalized direction, or `None` for a malformed ray.
    pub fn unit_dir(&self) -> Option<[f32; 2]> {
        if !finite2(self.origin) || !finite2(self.dir) || !self.max_distance.is_finite() {
            return None;
        }
        if self.max_distance < 0.0 {
            return None;
        }
        let length = (self.dir[0] * self.dir[0] + self.dir[1] * self.dir[1]).sqrt();
        if !length.is_finite() || length <= MIN_DIR {
            return None;
        }
        Some([self.dir[0] / length, self.dir[1] / length])
    }
}

/// Where a ray first met a shape.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RayHit2d {
    /// Distance along the normalized direction, `0.0..=max_distance`.
    pub t: f32,
    /// Point.
    pub point: [f32; 2],
    /// Outward surface normal of the shape at `point`.
    pub normal: [f32; 2],
}

/// First hit of `ray` against `aabb`, using the slab method.
///
/// An origin inside the box returns `t = 0` with `normal = -unit_dir`.
pub fn raycast_aabb(ray: &Ray2d, aabb: &Aabb2d) -> Option<RayHit2d> {
    let unit = ray.unit_dir()?;
    if !aabb.is_valid() {
        return None;
    }
    let mut near = 0.0f32;
    let mut far = ray.max_distance;
    let mut entry: Option<(usize, f32)> = None;
    let slabs = [
        (unit[0], ray.origin[0], aabb.min[0], aabb.max[0]),
        (unit[1], ray.origin[1], aabb.min[1], aabb.max[1]),
    ];
    for (axis, (d, o, lo, hi)) in slabs.into_iter().enumerate() {
        if d.abs() <= PARALLEL {
            if o < lo || o > hi {
                return None;
            }
            continue;
        }
        let inv = 1.0 / d;
        let (mut t1, mut t2) = ((lo - o) * inv, (hi - o) * inv);
        let mut sign = -1.0;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
            sign = 1.0;
        }
        if t1 > near {
            near = t1;
            entry = Some((axis, sign));
        }
        if t2 < far {
            far = t2;
        }
        if near > far {
            return None;
        }
    }
    let normal = match entry {
        Some((axis, sign)) => {
            let mut normal = [0.0, 0.0];
            normal[axis] = sign;
            normal
        }
        None => [-unit[0], -unit[1]],
    };
    Some(RayHit2d {
        t: near,
        point: [
            ray.origin[0] + unit[0] * near,
            ray.origin[1] + unit[1] * near,
        ],
        normal,
    })
}

/// First hit of `ray` against `circle`.
pub fn raycast_circle(ray: &Ray2d, circle: &Circle2d) -> Option<RayHit2d> {
    let unit = ray.unit_dir()?;
    if !finite2(circle.center) || !circle.radius.is_finite() || circle.radius < 0.0 {
        return None;
    }
    let offset = [
        ray.origin[0] - circle.center[0],
        ray.origin[1] - circle.center[1],
    ];
    let b = offset[0] * unit[0] + offset[1] * unit[1];
    let c = offset[0] * offset[0] + offset[1] * offset[1] - circle.radius * circle.radius;
    if c > 0.0 && b > 0.0 {
        return None;
    }
    let disc = b * b - c;
    if !disc.is_finite() || disc < 0.0 {
        return None;
    }
    let mut t = -b - disc.sqrt();
    if t < 0.0 {
        // Origin inside: the ray starts on the surface.
        t = 0.0;
    }
    if t > ray.max_distance {
        return None;
    }
    let point = [ray.origin[0] + unit[0] * t, ray.origin[1] + unit[1] * t];
    let outward = [point[0] - circle.center[0], point[1] - circle.center[1]];
    let length = (outward[0] * outward[0] + outward[1] * outward[1]).sqrt();
    let normal = if length > MIN_DIR {
        [outward[0] / length, outward[1] / length]
    } else {
        [-unit[0], -unit[1]]
    };
    Some(RayHit2d { t, point, normal })
}

fn finite2(value: [f32; 2]) -> bool {
    value[0].is_finite() && value[1].is_finite()
}

#[cfg(test)]
#[path = "ray2d_tests.rs"]
mod tests;
