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
fn find_incident_edge(inc: &[[f32; 2]], ref_n: [f32; 2]) -> Option<([f32; 2], [f32; 2])> {
    let n = inc.len();
    if n < 2 {
        return None;
    }
    let mut best_dot = f32::INFINITY;
    let mut best = None;
    for i in 0..n {
        let p0 = inc[i];
        let p1 = inc[(i + 1) % n];
        if let Some(en) = edge_normal_ccw(p0, p1) {
            let d = dot(en, ref_n);
            if d < best_dot {
                best_dot = d;
                best = Some((p0, p1));
            }
        }
    }
    best
}

#[inline]
fn push_unique(out: &mut [[f32; 2]; 2], count: &mut usize, point: [f32; 2]) {
    if *count >= 2 || !point[0].is_finite() || !point[1].is_finite() {
        return;
    }
    for existing in &out[..*count] {
        if (existing[0] - point[0]).abs() <= 1e-6 && (existing[1] - point[1]).abs() <= 1e-6 {
            return;
        }
    }
    out[*count] = point;
    *count += 1;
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
    if in_len == 0 {
        return (out, 0);
    }
    let d0 = dot(normal, input[0]) - offset;
    if in_len == 1 {
        if d0 >= 0.0 {
            push_unique(&mut out, &mut count, input[0]);
        }
        return (out, count);
    }
    let d1 = dot(normal, input[1]) - offset;
    let in0 = d0 >= 0.0;
    let in1 = d1 >= 0.0;
    if in0 && in1 {
        push_unique(&mut out, &mut count, input[0]);
        push_unique(&mut out, &mut count, input[1]);
        return (out, count);
    }
    if !in0 && !in1 {
        return (out, 0);
    }
    let denom = d0 - d1;
    let mut intersection = None;
    if denom.is_finite() && denom.abs() > 1e-8 {
        let alpha = (d0 / denom).clamp(0.0, 1.0);
        let p = [
            input[0][0] + alpha * (input[1][0] - input[0][0]),
            input[0][1] + alpha * (input[1][1] - input[0][1]),
        ];
        if p[0].is_finite() && p[1].is_finite() {
            intersection = Some(p);
        }
    }
    if in0 && !in1 {
        push_unique(&mut out, &mut count, input[0]);
        if let Some(p) = intersection {
            push_unique(&mut out, &mut count, p);
        }
    } else {
        if let Some(p) = intersection {
            push_unique(&mut out, &mut count, p);
        }
        push_unique(&mut out, &mut count, input[1]);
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

    let (inc0, inc1) = find_incident_edge(inc_verts, ref_n)?;
    let (c1, n1) = clip_segment_to_plane(&[inc0, inc1], 2, tangent, dot(tangent, v1));
    if n1 == 0 {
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
            if count >= 2 {
                break;
            }
            let duplicate = pts[..count].iter().any(|existing| {
                (existing.pt_a[0] - pt_a[0]).abs() <= 1e-5
                    && (existing.pt_a[1] - pt_a[1]).abs() <= 1e-5
                    && (existing.pt_b[0] - pt_b[0]).abs() <= 1e-5
                    && (existing.pt_b[1] - pt_b[1]).abs() <= 1e-5
            });
            if !duplicate {
                pts[count] = ClippedPoint { pt_a, pt_b, pen };
                count += 1;
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_unique(pts: &[[f32; 2]], n: usize) {
        for (i, point) in pts.iter().take(n).enumerate() {
            assert!(point[0].is_finite() && point[1].is_finite());
            for prev in &pts[..i] {
                let dup = (point[0] - prev[0]).abs() <= 1e-6 && (point[1] - prev[1]).abs() <= 1e-6;
                assert!(!dup, "duplicate clipped point");
            }
        }
    }

    #[test]
    fn segment_clipping_orders_points_and_dedups_boundaries() {
        let n = [1.0, 0.0];
        let (out, count) = clip_segment_to_plane(&[[1.0, 1.0], [-3.0, 5.0]], 2, n, 0.0);
        assert_eq!((count, out[0]), (2, [1.0, 1.0]));
        assert!(out[1][0].abs() < 1e-6 && (out[1][1] - 2.0).abs() < 1e-6);
        let (out, count) = clip_segment_to_plane(&[[-2.0, 0.0], [2.0, 0.0]], 2, n, 0.0);
        assert_eq!((count, out[1]), (2, [2.0, 0.0]));
        assert!(out[0][0].abs() < 1e-6 && out[0][1].abs() < 1e-6);
        let boundary = [[0.0, 0.0], [-1.0, 0.0]];
        assert_eq!(
            clip_segment_to_plane(&boundary, 2, n, 0.0),
            ([[0.0, 0.0], [0.0, 0.0]], 1)
        );
        let ending = [[-1.0, 0.0], [0.0, 0.0]];
        assert_eq!(
            clip_segment_to_plane(&ending, 2, n, 0.0),
            ([[0.0, 0.0], [0.0, 0.0]], 1)
        );
        let single_in = [[2.0, 3.0], [0.0, 0.0]];
        assert_eq!(clip_segment_to_plane(&single_in, 1, n, 0.0).1, 1);
        let single_out = [[-2.0, 3.0], [0.0, 0.0]];
        assert_eq!(clip_segment_to_plane(&single_out, 1, n, 0.0).1, 0);
        let both_out = [[-1.0, 0.0], [-2.0, 0.0]];
        assert_eq!(clip_segment_to_plane(&both_out, 2, n, 0.0).1, 0);
        let dup = [[1.0, 1.0], [1.0, 1.0]];
        assert_eq!(
            clip_segment_to_plane(&dup, 2, n, 0.0),
            ([[1.0, 1.0], [0.0, 0.0]], 1)
        );
        assert_eq!(clip_segment_to_plane(&dup, 0, n, 0.0).1, 0);
    }

    #[test]
    fn polygon_clipping_produces_unique_finite_contacts() {
        let va = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
        let vb = [[0.5, -1.0], [2.5, -1.0], [2.5, 1.0], [0.5, 1.0]];
        let (normal, pts, count) = clip_poly_poly(&va, &vb, 1, [1.0, 0.0], true).unwrap();
        assert_eq!((count, normal), (2, [1.0, 0.0]));
        assert!((pts[0].pen - 0.5).abs() < 1e-5 && (pts[1].pen - 0.5).abs() < 1e-5);
        assert_eq!((pts[0].pt_b, pts[1].pt_b), ([0.5, 1.0], [0.5, -1.0]));
        assert_unique(&[pts[0].pt_a, pts[1].pt_a], 2);

        let diamond = [[-0.2, 0.0], [0.8, -0.8], [1.8, 0.0], [0.8, 0.8]];
        let (_, pts, count) = clip_poly_poly(&va, &diamond, 1, [1.0, 0.0], true).unwrap();
        assert_eq!(count, 2);
        assert!(pts[0].pen >= pts[1].pen && pts[1].pen > 0.0);
        assert_unique(&[pts[0].pt_a, pts[1].pt_a], 2);

        let tri = [[0.5, -0.5], [2.5, -0.5], [1.5, 1.5]];
        let (_, pts, count) = clip_poly_poly(&va, &tri, 1, [1.0, 0.0], true).unwrap();
        assert_eq!(count, 1);
        assert!(pts[0].pen > 0.0 && pts[0].pt_a[0].is_finite() && pts[0].pt_b[1].is_finite());
    }

    #[test]
    fn polygon_clipping_rejects_degenerate_and_collinear_edges() {
        let va = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];
        let degenerate_ref = [[0.0, 0.0], [0.0, 0.0], [1.0, 0.0]];
        assert!(clip_poly_poly(&degenerate_ref, &va, 0, [0.0, -1.0], true).is_none());
        let degenerate_inc = [[0.5, 0.5], [0.5, 0.5], [0.5, 0.5]];
        assert!(clip_poly_poly(&va, &degenerate_inc, 1, [1.0, 0.0], true).is_none());
        let touching = [[1.0, -1.0], [3.0, -1.0], [3.0, 1.0], [1.0, 1.0]];
        assert!(clip_poly_poly(&va, &touching, 1, [1.0, 0.0], true).is_none());
        let above = [[0.5, 2.0], [2.5, 2.0], [2.5, 3.0], [0.5, 3.0]];
        assert!(clip_poly_poly(&va, &above, 1, [1.0, 0.0], true).is_none());
    }
}
