//! Sutherland-Hodgman 2-plane reference-face clipping for SAT manifolds.

use crate::shape::{dot, sub};

/// One clipped contact point between `a` and `b` (`pt_a - pt_b == normal * pen`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct ClippedPoint {
    pub(crate) pt_a: [f32; 2],
    pub(crate) pt_b: [f32; 2],
    pub(crate) pen: f32,
}

fn edge_normal_ccw(p0: [f32; 2], p1: [f32; 2]) -> Option<[f32; 2]> {
    let e = sub(p1, p0);
    let len = libm::hypotf(e[0], e[1]);
    if !len.is_finite() || len <= 1e-6 {
        return None;
    }
    Some([e[1] / len, -e[0] / len])
}

/// Find the edge on `inc` whose outward normal is most anti-parallel to `ref_n`.
fn find_incident_edge(inc: &[[f32; 2]], ref_n: [f32; 2]) -> ([f32; 2], [f32; 2]) {
    let n = inc.len();
    let mut best_dot = f32::INFINITY;
    let mut best = (inc[0], inc[1 % n]);
    for i in 0..n {
        let p0 = inc[i];
        let p1 = inc[(i + 1) % n];
        if let Some(en) = edge_normal_ccw(p0, p1) {
            let d = dot(en, ref_n);
            if d < best_dot {
                best_dot = d;
                best = (p0, p1);
            }
        }
    }
    best
}

/// Clip segment `(v0, v1)` against half-plane `dot(p, normal) >= offset`.
fn clip_segment_to_plane(
    input: &[[f32; 2]; 2],
    in_len: usize,
    normal: [f32; 2],
    offset: f32,
) -> ([[f32; 2]; 2], usize) {
    let mut out = [[0.0_f32; 2]; 2];
    let mut count = 0usize;
    if in_len < 2 {
        return (out, 0);
    }
    let d0 = dot(normal, input[0]) - offset;
    let d1 = dot(normal, input[1]) - offset;
    if d0 >= 0.0 {
        out[count] = input[0];
        count += 1;
    }
    if d1 >= 0.0 && count < 2 {
        out[count] = input[1];
        count += 1;
    }
    if d0 * d1 < 0.0 && count < 2 {
        let denom = d0 - d1;
        if denom.abs() > 1e-8 && denom.is_finite() {
            let alpha = (d0 / denom).clamp(0.0, 1.0);
            out[count] = [
                input[0][0] + alpha * (input[1][0] - input[0][0]),
                input[0][1] + alpha * (input[1][1] - input[0][1]),
            ];
            count += 1;
        }
    }
    (out, count)
}

/// Clip the most anti-parallel incident edge against the SAT reference face's
/// two side planes and return up to 2 points with normal oriented `a -> b`.
pub(crate) fn clip_poly_poly(
    va: &[[f32; 2]],
    vb: &[[f32; 2]],
    ref_idx: usize,
    ref_n: [f32; 2],
    ref_is_a: bool,
) -> Option<([f32; 2], [ClippedPoint; 2], u8)> {
    let (ref_verts, inc_verts) = if ref_is_a { (va, vb) } else { (vb, va) };
    let v1 = ref_verts[ref_idx];
    let v2 = ref_verts[(ref_idx + 1) % ref_verts.len()];
    let edge = sub(v2, v1);
    let edge_len = libm::hypotf(edge[0], edge[1]);
    if !edge_len.is_finite() || edge_len <= 1e-6 {
        return None;
    }
    let tangent = [edge[0] / edge_len, edge[1] / edge_len];

    let (inc0, inc1) = find_incident_edge(inc_verts, ref_n);
    let (c1, n1) = clip_segment_to_plane(&[inc0, inc1], 2, tangent, dot(tangent, v1));
    if n1 < 2 {
        return None;
    }
    let neg_t = [-tangent[0], -tangent[1]];
    let (c2, n2) = clip_segment_to_plane(&c1, n1, neg_t, dot(neg_t, v2));
    if n2 == 0 {
        return None;
    }

    // Normal always points a -> b (outward from A, inward into B).
    let normal = if ref_is_a {
        ref_n
    } else {
        [-ref_n[0], -ref_n[1]]
    };
    let ref_offset = dot(ref_n, v1);
    let mut pts = [ClippedPoint::default(); 2];
    let mut count = 0usize;
    for &p in &c2[..n2] {
        let sep = dot(ref_n, p) - ref_offset;
        if sep <= 1e-5 {
            let pen = (-sep).max(0.0);
            if !pen.is_finite() || pen <= 0.0 || !p[0].is_finite() || !p[1].is_finite() {
                continue;
            }
            let (pt_a, pt_b) = if ref_is_a {
                // `p` lies on B's incident face; push along +normal to A's ref face.
                ([p[0] + normal[0] * pen, p[1] + normal[1] * pen], p)
            } else {
                // `p` lies on A's incident face; push along -normal to B's ref face.
                (p, [p[0] - normal[0] * pen, p[1] - normal[1] * pen])
            };
            pts[count] = ClippedPoint { pt_a, pt_b, pen };
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }
    if count == 2 && pts[1].pen > pts[0].pen {
        pts.swap(0, 1);
    }
    Some((normal, pts, count as u8))
}
