//! Deterministic 3D ray-triangle and BVH-accelerated mesh picking.
//!
//! Uses Möller–Trumbore with deterministic `(t, triangle_index)` tie-breaking
//! and reusable [`MeshBvh3`] storage so repeated picks allocate zero heap bytes.

use crate::aabb3::{Aabb3, Ray3, finite3, normalize_checked};
use crate::bvh3::Bvh3;

const TRI_EPSILON: f32 = 1e-7;

/// Intersection of a [`Ray3`] with a single triangle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TriangleHit3 {
    /// Distance along the normalized ray direction, `0.0..=max_distance`.
    pub t: f32,
    /// Barycentric `(u, v)` coordinates (`w = 1 - u - v`).
    pub barycentric: [f32; 2],
    /// Point.
    pub point: [f32; 3],
    /// Normalized geometric normal facing against the ray direction.
    pub normal: [f32; 3],
}

/// Closest hit returned by picking against an indexed triangle mesh.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MeshPickHit {
    /// Zero-based triangle index (`indices[3*i .. 3*i+3]`).
    pub triangle_index: u32,
    /// Hit.
    pub hit: TriangleHit3,
}

/// Deterministic Möller–Trumbore ray-triangle intersection (two-sided).
pub fn ray_triangle(ray: &Ray3, a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> Option<TriangleHit3> {
    let unit = ray.unit_dir()?;
    if !finite3(a) || !finite3(b) || !finite3(c) {
        return None;
    }
    ray_triangle_unit(ray.origin, unit, ray.max_distance, a, b, c)
}

#[inline]
fn ray_triangle_unit(
    origin: [f32; 3],
    unit: [f32; 3],
    max_distance: f32,
    a: [f32; 3],
    b: [f32; 3],
    c: [f32; 3],
) -> Option<TriangleHit3> {
    let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let pvec = cross(unit, e2);
    let det = dot(e1, pvec);
    if !det.is_finite() || det.abs() <= TRI_EPSILON {
        return None;
    }
    let inv_det = 1.0 / det;
    let tvec = [origin[0] - a[0], origin[1] - a[1], origin[2] - a[2]];
    let u = dot(tvec, pvec) * inv_det;
    if !u.is_finite() || !(-TRI_EPSILON..=1.0 + TRI_EPSILON).contains(&u) {
        return None;
    }
    let qvec = cross(tvec, e1);
    let v = dot(unit, qvec) * inv_det;
    if !v.is_finite() || v < -TRI_EPSILON || u + v > 1.0 + TRI_EPSILON {
        return None;
    }
    let t = dot(e2, qvec) * inv_det;
    if !t.is_finite() || t < 0.0 || t > max_distance {
        return None;
    }
    let mut normal = normalize_checked(cross(e1, e2))?;
    if dot(normal, unit) > 0.0 {
        normal = [-normal[0], -normal[1], -normal[2]];
    }
    Some(TriangleHit3 {
        t,
        barycentric: [u.clamp(0.0, 1.0), v.clamp(0.0, 1.0)],
        point: [
            origin[0] + unit[0] * t,
            origin[1] + unit[1] * t,
            origin[2] + unit[2] * t,
        ],
        normal,
    })
}

/// Brute-force deterministic mesh pick. Ties break by smallest `t`, then
/// lowest `triangle_index`.
pub fn pick_mesh_triangles(
    ray: &Ray3,
    positions: &[[f32; 3]],
    indices: &[u32],
) -> Option<MeshPickHit> {
    let unit = ray.unit_dir()?;
    let tri_count = indices.len() / 3;
    let mut best: Option<MeshPickHit> = None;
    let mut best_t = ray.max_distance;
    for ti in 0..tri_count {
        let base = ti * 3;
        let (Some(&a), Some(&b), Some(&c)) = (
            positions.get(indices[base] as usize),
            positions.get(indices[base + 1] as usize),
            positions.get(indices[base + 2] as usize),
        ) else {
            continue;
        };
        let Some(hit) = ray_triangle_unit(ray.origin, unit, best_t, a, b, c) else {
            continue;
        };
        if is_better_pick(ti as u32, hit.t, best) {
            best_t = hit.t;
            best = Some(MeshPickHit {
                triangle_index: ti as u32,
                hit,
            });
        }
    }
    best
}

/// Reusable BVH-accelerated mesh picker. Warmed `rebuild` and `pick` calls
/// perform zero heap allocations.
#[derive(Clone, Debug, Default)]
pub struct MeshBvh3 {
    bvh: Bvh3,
    tri_bounds: Vec<(u32, Aabb3)>,
}

impl MeshBvh3 {
    /// Creates an empty mesh BVH.
    pub const fn new() -> Self {
        Self {
            bvh: Bvh3::new(),
            tri_bounds: Vec::new(),
        }
    }

    /// Rebuilds the triangle BVH in place, reusing internal allocations.
    pub fn rebuild(&mut self, positions: &[[f32; 3]], indices: &[u32]) {
        self.tri_bounds.clear();
        let tri_count = indices.len() / 3;
        for ti in 0..tri_count {
            let base = ti * 3;
            let (Some(&a), Some(&b), Some(&c)) = (
                positions.get(indices[base] as usize),
                positions.get(indices[base + 1] as usize),
                positions.get(indices[base + 2] as usize),
            ) else {
                continue;
            };
            if !finite3(a) || !finite3(b) || !finite3(c) {
                continue;
            }
            let mut box3 = Aabb3::from_point(a);
            box3.expand_point(b);
            box3.expand_point(c);
            let e = box3.extents();
            let max_extent = e[0].max(e[1]).max(e[2]);
            let margin = TRI_EPSILON * (1.0 + max_extent);
            self.tri_bounds.push((ti as u32, box3.pad(margin)));
        }
        self.bvh.rebuild(&self.tri_bounds);
    }

    /// Picks the closest triangle hit along `ray` with zero heap allocations.
    pub fn pick(&self, ray: &Ray3, positions: &[[f32; 3]], indices: &[u32]) -> Option<MeshPickHit> {
        let unit = ray.unit_dir()?;
        let mut best: Option<MeshPickHit> = None;
        let mut best_t = ray.max_distance;
        self.bvh
            .visit_ray_leaves(ray.origin, unit, &mut best_t, |item_idx, max_t| {
                let tri_idx = self.tri_bounds[item_idx as usize].0;
                let base = tri_idx as usize * 3;
                let (Some(&a), Some(&b), Some(&c)) = (
                    positions.get(indices[base] as usize),
                    positions.get(indices[base + 1] as usize),
                    positions.get(indices[base + 2] as usize),
                ) else {
                    return;
                };
                let Some(hit) = ray_triangle_unit(ray.origin, unit, *max_t, a, b, c) else {
                    return;
                };
                if is_better_pick(tri_idx, hit.t, best) {
                    *max_t = hit.t;
                    best = Some(MeshPickHit {
                        triangle_index: tri_idx,
                        hit,
                    });
                }
            });
        best
    }
}

#[inline]
fn is_better_pick(tri_idx: u32, t: f32, current: Option<MeshPickHit>) -> bool {
    match current {
        None => true,
        Some(best) => match t.total_cmp(&best.hit.t) {
            core::cmp::Ordering::Less => true,
            core::cmp::Ordering::Equal => tri_idx < best.triangle_index,
            core::cmp::Ordering::Greater => false,
        },
    }
}

#[inline]
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
