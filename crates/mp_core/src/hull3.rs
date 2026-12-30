//! Deterministic 3D collision primitive and convex hull fitters.
//!
//! All sorting uses `f32::total_cmp` and `Vec`-backed storage; zero `HashMap`
//! or `HashSet` iteration is performed.

use glam::Vec3;

use crate::aabb3::{Aabb3, finite3};

/// Bounding sphere in 3D space.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sphere3 {
    /// Center.
    pub center: [f32; 3],
    /// Radius.
    pub radius: f32,
}

/// Bounding capsule defined by segment `a..=b` and `radius`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Capsule3 {
    /// A.
    pub a: [f32; 3],
    /// B.
    pub b: [f32; 3],
    /// Radius.
    pub radius: f32,
}

/// Deterministic bounded convex hull mesh with outward-facing triangle winding.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConvexHull3 {
    /// Vertices.
    pub vertices: Vec<[f32; 3]>,
    /// Triangles.
    pub triangles: Vec<[u32; 3]>,
    /// Bounds computed from the final hull `vertices`.
    pub bounds: Aabb3,
    /// Whether expansion stopped at `max_verts` with input points still outside.
    pub truncated: bool,
}

/// Fits an axis-aligned bounding box to `points`.
pub fn fit_aabb3(points: &[[f32; 3]]) -> Option<Aabb3> {
    Aabb3::from_points(points)
}

/// Fits a deterministic bounding sphere using extreme-axis initialization and
/// Ritter expansion.
pub fn fit_sphere3(points: &[[f32; 3]]) -> Option<Sphere3> {
    let bounds = Aabb3::from_points(points)?;
    let axis = bounds.longest_axis();
    let mut min_p = points[0];
    let mut max_p = points[0];
    for &p in &points[1..] {
        if cmp_point(p, min_p, axis).is_lt() {
            min_p = p;
        }
        if cmp_point(p, max_p, axis).is_gt() {
            max_p = p;
        }
    }
    let mut center = (Vec3::from_array(min_p) + Vec3::from_array(max_p)) * 0.5;
    let mut radius = Vec3::from_array(min_p).distance(center);
    for &p in points {
        let vp = Vec3::from_array(p);
        let d = vp.distance(center);
        if d > radius {
            let new_r = (radius + d) * 0.5;
            center += (vp - center) * ((new_r - radius) / d);
            radius = new_r;
        }
    }
    Some(Sphere3 {
        center: center.to_array(),
        radius,
    })
}

/// Fits a deterministic capsule aligned to the longest AABB axis.
pub fn fit_capsule3(points: &[[f32; 3]]) -> Option<Capsule3> {
    let bounds = Aabb3::from_points(points)?;
    let axis = bounds.longest_axis();
    let center = bounds.center();
    let mut radius = 0.0_f32;
    for &p in points {
        let (dx, dy) = match axis {
            0 => (p[1] - center[1], p[2] - center[2]),
            1 => (p[0] - center[0], p[2] - center[2]),
            _ => (p[0] - center[0], p[1] - center[1]),
        };
        radius = radius.max((dx * dx + dy * dy).sqrt());
    }
    let mut a = center;
    let mut b = center;
    a[axis] = bounds.min[axis];
    b[axis] = bounds.max[axis];
    Some(Capsule3 { a, b, radius })
}

/// Fits a deterministic convex hull with at most `max_verts` vertices (min 4).
///
/// Uses canonical sorting and incremental expansion so shuffled input arrays
/// produce bit-identical vertex lists and outward-facing triangles.
pub fn fit_convex_hull3(points: &[[f32; 3]], max_verts: usize) -> Option<ConvexHull3> {
    if max_verts < 4 || points.is_empty() {
        return None;
    }
    let mut unique: Vec<[f32; 3]> = Vec::with_capacity(points.len());
    for &p in points {
        if !finite3(p) {
            return None;
        }
        unique.push(p);
    }
    unique.sort_by(cmp_lex);
    unique.dedup_by(|a, b| {
        a[0].to_bits() == b[0].to_bits()
            && a[1].to_bits() == b[1].to_bits()
            && a[2].to_bits() == b[2].to_bits()
    });
    if unique.len() < 4 {
        return None;
    }
    let input_bounds = Aabb3::from_points(&unique)?;
    let max_extent = (input_bounds.max[0] - input_bounds.min[0])
        .max(input_bounds.max[1] - input_bounds.min[1])
        .max(input_bounds.max[2] - input_bounds.min[2]);
    let eps = (1e-6_f32 * max_extent).max(1e-12);
    let (i0, i1, i2, i3) = initial_simplex(&unique, max_extent)?;
    let mut verts = vec![unique[i0], unique[i1], unique[i2], unique[i3]];
    let interior = verts
        .iter()
        .fold(Vec3::ZERO, |acc, &v| acc + Vec3::from_array(v))
        * 0.25;
    let mut tris = vec![
        orient_outward(&verts, [0, 1, 2], interior),
        orient_outward(&verts, [0, 1, 3], interior),
        orient_outward(&verts, [0, 2, 3], interior),
        orient_outward(&verts, [1, 2, 3], interior),
    ];
    let mut used = vec![false; unique.len()];
    for idx in [i0, i1, i2, i3] {
        used[idx] = true;
    }

    let mut visible: Vec<bool> = Vec::new();
    let mut horizon: Vec<[u32; 2]> = Vec::new();
    let mut next_tris: Vec<[u32; 3]> = Vec::new();

    while verts.len() < max_verts {
        let mut best_idx: Option<usize> = None;
        let mut best_dist = eps;
        for (pi, &p) in unique.iter().enumerate() {
            if used[pi] {
                continue;
            }
            let vp = Vec3::from_array(p);
            let max_plane = tris
                .iter()
                .map(|&tri| plane_signed_distance(&verts, tri, vp))
                .fold(f32::NEG_INFINITY, f32::max);
            if max_plane.total_cmp(&best_dist).is_gt() {
                best_dist = max_plane;
                best_idx = Some(pi);
            }
        }
        let Some(pick) = best_idx else {
            break;
        };
        let p = unique[pick];
        let vp = Vec3::from_array(p);
        used[pick] = true;
        visible.clear();
        visible.extend(
            tris.iter()
                .map(|&tri| plane_signed_distance(&verts, tri, vp) > eps),
        );
        if !visible.iter().any(|&v| v) {
            continue;
        }
        horizon.clear();
        for (ti, &tri) in tris.iter().enumerate() {
            if !visible[ti] {
                continue;
            }
            for edge in [[tri[0], tri[1]], [tri[1], tri[2]], [tri[2], tri[0]]] {
                let rev = [edge[1], edge[0]];
                let on_horizon = tris.iter().enumerate().any(|(oi, &t)| {
                    !visible[oi]
                        && ((t[0] == rev[0] && t[1] == rev[1])
                            || (t[1] == rev[0] && t[2] == rev[1])
                            || (t[2] == rev[0] && t[0] == rev[1]))
                });
                if on_horizon {
                    horizon.push(edge);
                }
            }
        }
        let new_v = verts.len() as u32;
        verts.push(p);
        next_tris.clear();
        for (ti, &tri) in tris.iter().enumerate() {
            if !visible[ti] {
                next_tris.push(tri);
            }
        }
        for &edge in &horizon {
            next_tris.push(orient_outward(&verts, [edge[0], edge[1], new_v], interior));
        }
        core::mem::swap(&mut tris, &mut next_tris);
    }

    let truncated = verts.len() == max_verts
        && unique.iter().enumerate().any(|(pi, &p)| {
            !used[pi] && {
                let vp = Vec3::from_array(p);
                tris.iter()
                    .any(|&tri| plane_signed_distance(&verts, tri, vp) > eps)
            }
        });
    let bounds = Aabb3::from_points(&verts).unwrap_or(input_bounds);
    tris.sort_unstable();
    Some(ConvexHull3 {
        vertices: verts,
        triangles: tris,
        bounds,
        truncated,
    })
}

fn initial_simplex(unique: &[[f32; 3]], max_extent: f32) -> Option<(usize, usize, usize, usize)> {
    let scale = max_extent.max(1e-6);
    let len_sq_eps = (1e-6_f32 * scale) * (1e-6_f32 * scale);
    let area_sq_eps = (1e-6_f32 * scale * scale) * (1e-6_f32 * scale * scale);
    let vol_eps = 1e-9_f32 * scale * scale * scale;
    let i0 = 0usize;
    let p0 = Vec3::from_array(unique[i0]);
    let i1 = argmax_tie(unique.len(), |i| {
        Vec3::from_array(unique[i]).distance_squared(p0)
    })?;
    let p1 = Vec3::from_array(unique[i1]);
    if p1.distance_squared(p0) <= len_sq_eps {
        return None;
    }
    let e01 = p1 - p0;
    let i2 = argmax_tie(unique.len(), |i| {
        e01.cross(Vec3::from_array(unique[i]) - p0).length_squared()
    })?;
    let base_n = e01.cross(Vec3::from_array(unique[i2]) - p0);
    if base_n.length_squared() <= area_sq_eps {
        return None;
    }
    let i3 = argmax_tie(unique.len(), |i| {
        base_n.dot(Vec3::from_array(unique[i]) - p0).abs()
    })?;
    if base_n.dot(Vec3::from_array(unique[i3]) - p0).abs() <= vol_eps {
        return None;
    }
    Some((i0, i1, i2, i3))
}

fn argmax_tie(len: usize, score: impl Fn(usize) -> f32) -> Option<usize> {
    (0..len).max_by(|&a, &b| score(a).total_cmp(&score(b)).then_with(|| b.cmp(&a)))
}

fn orient_outward(verts: &[[f32; 3]], mut tri: [u32; 3], interior: Vec3) -> [u32; 3] {
    if plane_signed_distance(verts, tri, interior) > 0.0 {
        tri.swap(1, 2);
    }
    tri
}

fn plane_signed_distance(verts: &[[f32; 3]], tri: [u32; 3], p: Vec3) -> f32 {
    let a = Vec3::from_array(verts[tri[0] as usize]);
    let b = Vec3::from_array(verts[tri[1] as usize]);
    let c = Vec3::from_array(verts[tri[2] as usize]);
    let n = (b - a).cross(c - a);
    let len = n.length();
    if len <= 1e-12 {
        return 0.0;
    }
    n.dot(p - a) / len
}

fn cmp_point(a: [f32; 3], b: [f32; 3], axis: usize) -> core::cmp::Ordering {
    a[axis].total_cmp(&b[axis]).then_with(|| cmp_lex(&a, &b))
}

fn cmp_lex(a: &[f32; 3], b: &[f32; 3]) -> core::cmp::Ordering {
    a[0].total_cmp(&b[0])
        .then_with(|| a[1].total_cmp(&b[1]))
        .then_with(|| a[2].total_cmp(&b[2]))
}
