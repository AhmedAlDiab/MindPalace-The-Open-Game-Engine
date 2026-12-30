//! Deterministic, allocation-free 3D axis-aligned bounding boxes and rays.
//!
//! Conventions match [`crate::ray2d`]: `dir` is normalized on entry, so `t` and
//! `max_distance` are world units and the hit point is `origin + unit_dir * t`.
//! Malformed rays or non-finite boxes never hit anything.

/// Smallest direction length treated as a real ray direction.
pub(crate) const MIN_DIR_3D: f32 = 1e-8;
/// Slab epsilon for a ray parallel to an axis.
const PARALLEL_3D: f32 = 1e-12;

/// Axis-aligned bounding box in 3D world or local space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Aabb3 {
    /// Minimum.
    pub min: [f32; 3],
    /// Maximum.
    pub max: [f32; 3],
}

impl Aabb3 {
    /// Creates a box from minimum and maximum corners.
    pub const fn new(min: [f32; 3], max: [f32; 3]) -> Self {
        Self { min, max }
    }

    /// Creates a degenerate box containing a single point.
    pub const fn from_point(p: [f32; 3]) -> Self {
        Self { min: p, max: p }
    }

    /// Computes the bounding box of `points`, or `None` if empty or non-finite.
    pub fn from_points(points: &[[f32; 3]]) -> Option<Self> {
        let &first = points.first()?;
        if !finite3(first) {
            return None;
        }
        let mut bounds = Self::from_point(first);
        for &p in &points[1..] {
            if !finite3(p) {
                return None;
            }
            bounds.expand_point(p);
        }
        Some(bounds)
    }

    /// Returns `true` when all corners are finite and `min <= max` per axis.
    pub fn is_valid(&self) -> bool {
        finite3(self.min)
            && finite3(self.max)
            && self.min[0] <= self.max[0]
            && self.min[1] <= self.max[1]
            && self.min[2] <= self.max[2]
    }

    /// Grows this box to include `p`.
    #[inline]
    pub fn expand_point(&mut self, p: [f32; 3]) {
        for (axis, &coord) in p.iter().enumerate() {
            if coord < self.min[axis] {
                self.min[axis] = coord;
            }
            if coord > self.max[axis] {
                self.max[axis] = coord;
            }
        }
    }

    /// Returns the smallest box expanded symmetrically by `margin` on every axis.
    #[inline]
    pub fn pad(&self, margin: f32) -> Self {
        Self {
            min: [
                self.min[0] - margin,
                self.min[1] - margin,
                self.min[2] - margin,
            ],
            max: [
                self.max[0] + margin,
                self.max[1] + margin,
                self.max[2] + margin,
            ],
        }
    }

    /// Returns the smallest box containing both `self` and `other`.
    #[inline]
    pub fn union(&self, other: &Self) -> Self {
        Self {
            min: [
                self.min[0].min(other.min[0]),
                self.min[1].min(other.min[1]),
                self.min[2].min(other.min[2]),
            ],
            max: [
                self.max[0].max(other.max[0]),
                self.max[1].max(other.max[1]),
                self.max[2].max(other.max[2]),
            ],
        }
    }

    /// Returns `true` if `self` and `other` overlap (inclusive on touching faces/edges).
    ///
    /// Note: unlike [`crate::Aabb2d::overlaps`], which is strict on touching
    /// edges, two 3D boxes that share a boundary face, edge, or corner return `true`.
    #[inline]
    pub fn intersects(&self, other: &Self) -> bool {
        self.min[0] <= other.max[0]
            && self.max[0] >= other.min[0]
            && self.min[1] <= other.max[1]
            && self.max[1] >= other.min[1]
            && self.min[2] <= other.max[2]
            && self.max[2] >= other.min[2]
    }

    /// Returns `true` if `p` lies inside or on the boundary of this box.
    #[inline]
    pub fn contains_point(&self, p: [f32; 3]) -> bool {
        p[0] >= self.min[0]
            && p[0] <= self.max[0]
            && p[1] >= self.min[1]
            && p[1] <= self.max[1]
            && p[2] >= self.min[2]
            && p[2] <= self.max[2]
    }

    /// Returns the box center.
    #[inline]
    pub fn center(&self) -> [f32; 3] {
        [
            (self.min[0] + self.max[0]) * 0.5,
            (self.min[1] + self.max[1]) * 0.5,
            (self.min[2] + self.max[2]) * 0.5,
        ]
    }

    /// Returns the full box dimensions `(max - min)`.
    #[inline]
    pub fn extents(&self) -> [f32; 3] {
        [
            self.max[0] - self.min[0],
            self.max[1] - self.min[1],
            self.max[2] - self.min[2],
        ]
    }

    /// Returns the box surface area.
    #[inline]
    pub fn surface_area(&self) -> f32 {
        let e = self.extents();
        2.0 * (e[0] * e[1] + e[1] * e[2] + e[2] * e[0])
    }

    /// Returns the axis (`0 = X`, `1 = Y`, `2 = Z`) with the largest extent.
    /// Ties break deterministically to the lowest axis index.
    #[inline]
    pub fn longest_axis(&self) -> usize {
        let e = self.extents();
        if e[1].total_cmp(&e[0]).is_gt() && e[1].total_cmp(&e[2]).is_ge() {
            1
        } else if e[2].total_cmp(&e[0]).is_gt() && e[2].total_cmp(&e[1]).is_gt() {
            2
        } else {
            0
        }
    }
}

/// A 3D ray with a finite maximum travel distance.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ray3 {
    /// Origin.
    pub origin: [f32; 3],
    /// Direction vector; normalized internally when queried.
    pub dir: [f32; 3],
    /// Maximum hit distance along the normalized direction.
    pub max_distance: f32,
}

impl Ray3 {
    /// Constructs a new ray, normalizing `dir` if valid (otherwise leaves `dir`
    /// as given so `unit_dir()` rejects malformed inputs cleanly).
    pub fn new(origin: [f32; 3], dir: [f32; 3], max_distance: f32) -> Self {
        let normalized = normalize_checked(dir).unwrap_or(dir);
        Self {
            origin,
            dir: normalized,
            max_distance,
        }
    }

    /// Returns the normalized direction, or `None` for malformed rays.
    #[inline]
    pub fn unit_dir(&self) -> Option<[f32; 3]> {
        if !finite3(self.origin) || !finite3(self.dir) || !self.max_distance.is_finite() {
            return None;
        }
        if self.max_distance < 0.0 {
            return None;
        }
        normalize_checked(self.dir)
    }
}

/// First intersection of a [`Ray3`] with a volume.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RayHit3 {
    /// Distance along the normalized ray direction, `0.0..=max_distance`.
    pub t: f32,
    /// Point.
    pub point: [f32; 3],
    /// Outward surface normal at `point`.
    pub normal: [f32; 3],
}

/// First hit of `ray` against `aabb` using the deterministic slab method.
///
/// An origin inside the box returns `t = 0.0` with `normal = -unit_dir`.
pub fn ray_aabb(ray: &Ray3, aabb: &Aabb3) -> Option<RayHit3> {
    let unit = ray.unit_dir()?;
    if !aabb.is_valid() {
        return None;
    }
    let (near, entry) = slab_interval(ray.origin, unit, ray.max_distance, aabb)?;
    let normal = match entry {
        Some((axis, sign)) => {
            let mut n = [0.0; 3];
            n[axis] = sign;
            n
        }
        None => [-unit[0], -unit[1], -unit[2]],
    };
    Some(RayHit3 {
        t: near,
        point: [
            ray.origin[0] + unit[0] * near,
            ray.origin[1] + unit[1] * near,
            ray.origin[2] + unit[2] * near,
        ],
        normal,
    })
}

/// Fast slab distance test used by BVH traversal; returns entry `t` in `[0, max_t]`.
#[inline]
pub(crate) fn ray_aabb_distance(
    origin: [f32; 3],
    unit: [f32; 3],
    max_t: f32,
    aabb: &Aabb3,
) -> Option<f32> {
    slab_interval(origin, unit, max_t, aabb).map(|(t, _)| t)
}

#[inline]
fn slab_interval(
    origin: [f32; 3],
    unit: [f32; 3],
    max_t: f32,
    aabb: &Aabb3,
) -> Option<(f32, Option<(usize, f32)>)> {
    let mut near = 0.0_f32;
    let mut far = max_t;
    let mut entry: Option<(usize, f32)> = None;
    for axis in 0..3 {
        let d = unit[axis];
        let o = origin[axis];
        let lo = aabb.min[axis];
        let hi = aabb.max[axis];
        if d.abs() <= PARALLEL_3D {
            if o < lo || o > hi {
                return None;
            }
            continue;
        }
        let inv = 1.0 / d;
        let mut t1 = (lo - o) * inv;
        let mut t2 = (hi - o) * inv;
        let mut sign = -1.0;
        if t1 > t2 {
            core::mem::swap(&mut t1, &mut t2);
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
    Some((near, entry))
}

#[inline]
pub(crate) fn finite3(v: [f32; 3]) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite()
}

#[inline]
pub(crate) fn normalize_checked(v: [f32; 3]) -> Option<[f32; 3]> {
    let len_sq = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    let len = len_sq.sqrt();
    if !len.is_finite() || len <= MIN_DIR_3D {
        return None;
    }
    Some([v[0] / len, v[1] / len, v[2] / len])
}
