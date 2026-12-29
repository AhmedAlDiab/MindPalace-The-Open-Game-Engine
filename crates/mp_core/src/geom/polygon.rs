//! Segment intersections, winding tests, centroids, halfplane slicing, and overlap checks.

use crate::aabb::Aabb2d;

/// Intersection point between two finite 2D line segments.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SegmentHit {
    /// T.
    pub t: f32,
    /// U.
    pub u: f32,
    /// Point.
    pub point: [f32; 2],
}

#[inline]
pub(crate) fn finite2(p: [f32; 2]) -> bool {
    p[0].is_finite() && p[1].is_finite()
}

#[inline]
pub(crate) fn all_finite(poly: &[[f32; 2]]) -> bool {
    poly.iter().all(|&p| finite2(p))
}

#[inline]
pub(crate) fn cross(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[1] - a[1] * b[0]
}

#[inline]
pub(crate) fn sub(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

/// Parametric segment-segment intersection. Returns `None` for parallel,
/// collinear, disjoint, or non-finite inputs.
pub fn segment_intersection(
    a0: [f32; 2],
    a1: [f32; 2],
    b0: [f32; 2],
    b1: [f32; 2],
) -> Option<SegmentHit> {
    if !finite2(a0) || !finite2(a1) || !finite2(b0) || !finite2(b1) {
        return None;
    }
    let r = sub(a1, a0);
    let s = sub(b1, b0);
    let denom = cross(r, s);
    if !denom.is_finite() || denom.abs() <= 1e-8 {
        return None;
    }
    let qp = sub(b0, a0);
    let t = cross(qp, s) / denom;
    let u = cross(qp, r) / denom;
    if !t.is_finite() || !u.is_finite() || !(0.0..=1.0).contains(&t) || !(0.0..=1.0).contains(&u) {
        return None;
    }
    Some(SegmentHit {
        t,
        u,
        point: [a0[0] + r[0] * t, a0[1] + r[1] * t],
    })
}

/// Exact winding-number point-in-polygon test supporting concave polygons.
pub fn point_in_polygon(point: [f32; 2], poly: &[[f32; 2]]) -> bool {
    if poly.len() < 3 || !finite2(point) || !all_finite(poly) {
        return false;
    }
    let mut winding = 0i32;
    let n = poly.len();
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        if a[1] <= point[1] {
            if b[1] > point[1] && cross(sub(b, a), sub(point, a)) > 0.0 {
                winding += 1;
            }
        } else if b[1] <= point[1] && cross(sub(b, a), sub(point, a)) < 0.0 {
            winding -= 1;
        }
    }
    winding != 0
}

/// Twice the signed area divided by 2 (positive for CCW in standard +Y-up math).
/// Returns `0.0` for `< 3` vertices or non-finite inputs.
pub fn signed_area(poly: &[[f32; 2]]) -> f32 {
    if poly.len() < 3 || !all_finite(poly) {
        return 0.0;
    }
    let mut sum = 0.0_f32;
    let n = poly.len();
    for i in 0..n {
        sum += cross(poly[i], poly[(i + 1) % n]);
    }
    let area = 0.5 * sum;
    if area.is_finite() { area } else { 0.0 }
}

/// Area-weighted centroid of a simple polygon. Returns `None` if `< 3` vertices,
/// non-finite, or degenerate (`|area| <= 1e-8`).
pub fn polygon_centroid(poly: &[[f32; 2]]) -> Option<[f32; 2]> {
    if poly.len() < 3 || !all_finite(poly) {
        return None;
    }
    let (mut area2, mut cx, mut cy) = (0.0_f32, 0.0_f32, 0.0_f32);
    let n = poly.len();
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let c = cross(a, b);
        area2 += c;
        cx += (a[0] + b[0]) * c;
        cy += (a[1] + b[1]) * c;
    }
    if !area2.is_finite() || (0.5 * area2).abs() <= 1e-8 {
        return None;
    }
    let inv = 1.0 / (3.0 * area2);
    let out = [cx * inv, cy * inv];
    finite2(out).then_some(out)
}

/// Density-weighted centroid using non-negative per-vertex weights.
pub fn density_weighted_centroid(poly: &[[f32; 2]], weights: &[f32]) -> Option<[f32; 2]> {
    if poly.len() < 3
        || weights.len() != poly.len()
        || !all_finite(poly)
        || weights.iter().any(|w| !w.is_finite() || *w < 0.0)
    {
        return None;
    }
    let p0 = poly[0];
    let w0 = weights[0];
    let (mut total_mass, mut mx, mut my) = (0.0_f32, 0.0_f32, 0.0_f32);
    for i in 1..(poly.len() - 1) {
        let (p1, p2) = (poly[i], poly[i + 1]);
        let tri_area = 0.5 * cross(sub(p1, p0), sub(p2, p0)).abs();
        let avg_density = (w0 + weights[i] + weights[i + 1]) / 3.0;
        let mass = tri_area * avg_density;
        total_mass += mass;
        mx += mass * ((p0[0] + p1[0] + p2[0]) / 3.0);
        my += mass * ((p0[1] + p1[1] + p2[1]) / 3.0);
    }
    if !total_mass.is_finite() || total_mass <= 1e-8 {
        return None;
    }
    let out = [mx / total_mass, my / total_mass];
    finite2(out).then_some(out)
}

/// Clip `poly` against the half-plane `dot(p - plane_origin, plane_normal) >= 0`.
/// Returns vertex count written to `out`, or `0` on invalid inputs or overflow.
pub fn slice_polygon_halfplane(
    poly: &[[f32; 2]],
    plane_origin: [f32; 2],
    plane_normal: [f32; 2],
    out: &mut [[f32; 2]],
) -> usize {
    if poly.len() < 3
        || out.is_empty()
        || !all_finite(poly)
        || !finite2(plane_origin)
        || !finite2(plane_normal)
    {
        return 0;
    }
    let n_len_sq = plane_normal[0] * plane_normal[0] + plane_normal[1] * plane_normal[1];
    if !n_len_sq.is_finite() || n_len_sq <= 1e-12 {
        return 0;
    }
    let dist = |p: [f32; 2]| {
        (p[0] - plane_origin[0]) * plane_normal[0] + (p[1] - plane_origin[1]) * plane_normal[1]
    };
    let mut written = 0usize;
    let mut push = |p: [f32; 2]| -> bool {
        if written >= out.len() {
            return false;
        }
        out[written] = p;
        written += 1;
        true
    };
    let n = poly.len();
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let da = dist(a);
        let db = dist(b);
        let in_a = da >= 0.0;
        let in_b = db >= 0.0;
        if in_a && in_b {
            if !push(b) {
                return 0;
            }
        } else if in_a != in_b {
            let denom = da - db;
            let t = if denom.abs() > 1e-12 {
                (da / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let hit = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            if !push(hit) {
                return 0;
            }
            if in_b && !push(b) {
                return 0;
            }
        }
    }
    if written < 3 { 0 } else { written }
}

/// Zero-allocation Sutherland-Hodgman clip of `subject` against a CCW convex `clip`.
/// Both `scratch_a` and `scratch_b` must hold at least `subject.len() + clip_ccw.len()` vertices.
/// Result vertices are left in `scratch_a[..returned_len]`.
pub fn clip_polygon_sutherland_hodgman(
    subject: &[[f32; 2]],
    clip_ccw: &[[f32; 2]],
    scratch_a: &mut [[f32; 2]],
    scratch_b: &mut [[f32; 2]],
) -> usize {
    if subject.len() < 3 || clip_ccw.len() < 3 || !all_finite(subject) || !all_finite(clip_ccw) {
        return 0;
    }
    let required = subject.len().saturating_add(clip_ccw.len());
    debug_assert!(
        scratch_a.len() >= required && scratch_b.len() >= required,
        "scratch buffers must hold at least subject.len() + clip_ccw.len() vertices"
    );
    if scratch_a.len() < required || scratch_b.len() < required {
        return 0;
    }
    let sign = if signed_area(clip_ccw) >= 0.0 {
        1.0
    } else {
        -1.0
    };
    scratch_a[..subject.len()].copy_from_slice(subject);
    let mut len = subject.len();
    let cn = clip_ccw.len();
    for i in 0..cn {
        let e0 = clip_ccw[i];
        let e1 = clip_ccw[(i + 1) % cn];
        let edge = sub(e1, e0);
        let normal = [-edge[1] * sign, edge[0] * sign];
        let next_len = slice_polygon_halfplane(&scratch_a[..len], e0, normal, scratch_b);
        if next_len < 3 {
            return 0;
        }
        if next_len > scratch_a.len() {
            return 0;
        }
        scratch_a[..next_len].copy_from_slice(&scratch_b[..next_len]);
        len = next_len;
    }
    len
}

/// Exact overlap check between an axis-aligned rectangle and a simple (possibly concave) polygon.
pub fn rect_polygon_overlaps(rect: &Aabb2d, poly: &[[f32; 2]]) -> bool {
    if !finite2(rect.min) || !finite2(rect.max) || poly.len() < 3 || !all_finite(poly) {
        return false;
    }
    let corners = [
        [rect.min[0], rect.min[1]],
        [rect.max[0], rect.min[1]],
        [rect.max[0], rect.max[1]],
        [rect.min[0], rect.max[1]],
    ];
    polygons_overlap(&corners, poly)
}

/// Exact overlap check between two simple (possibly concave) polygons.
pub fn polygons_overlap(a: &[[f32; 2]], b: &[[f32; 2]]) -> bool {
    if a.len() < 3 || b.len() < 3 || !all_finite(a) || !all_finite(b) {
        return false;
    }
    if a.iter().any(|&p| point_in_polygon(p, b)) || b.iter().any(|&p| point_in_polygon(p, a)) {
        return true;
    }
    let (na, nb) = (a.len(), b.len());
    for i in 0..na {
        let (a0, a1) = (a[i], a[(i + 1) % na]);
        for j in 0..nb {
            if segment_intersection(a0, a1, b[j], b[(j + 1) % nb]).is_some() {
                return true;
            }
        }
    }
    false
}
