//! Fixed-capacity ear-clipping triangulation for simple (possibly concave) polygons.

use super::polygon::{all_finite, cross, signed_area, sub};

fn point_in_triangle_inclusive(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> bool {
    let c1 = cross(sub(b, a), sub(p, a));
    let c2 = cross(sub(c, b), sub(p, b));
    let c3 = cross(sub(a, c), sub(p, c));
    c1 >= -1e-6 && c2 >= -1e-6 && c3 >= -1e-6
}

/// Triangulate a simple polygon into `(n - 2)` CCW triangles using caller-owned slices.
///
/// Returns the number of triangles written, or `0` on invalid/degenerate inputs or
/// insufficient slice capacity. The loop is strictly bounded so self-intersecting
/// or degenerate polygons always terminate deterministically.
pub fn triangulate_ear_clip(
    poly: &[[f32; 2]],
    work_indices: &mut [usize],
    out_triangles: &mut [[usize; 3]],
) -> usize {
    let n = poly.len();
    if n < 3 || work_indices.len() < n || out_triangles.len() < n - 2 || !all_finite(poly) {
        return 0;
    }
    let area = signed_area(poly);
    if area.abs() <= 1e-8 {
        return 0;
    }
    if area > 0.0 {
        for (i, slot) in work_indices.iter_mut().take(n).enumerate() {
            *slot = i;
        }
    } else {
        for (i, slot) in work_indices.iter_mut().take(n).enumerate() {
            *slot = n - 1 - i;
        }
    }

    let mut remaining = n;
    let mut written = 0usize;
    let mut cursor = 0usize;
    let max_iters = n.saturating_mul(n).saturating_add(n);
    let mut iters = 0usize;

    while remaining > 3 && iters < max_iters {
        iters += 1;
        let idx = cursor % remaining;
        let prev = work_indices[(idx + remaining - 1) % remaining];
        let curr = work_indices[idx];
        let next = work_indices[(idx + 1) % remaining];
        let (a, b, c) = (poly[prev], poly[curr], poly[next]);
        let orient = cross(sub(b, a), sub(c, a));
        let is_ear = orient > 1e-6
            && (0..remaining).all(|k| {
                let candidate = work_indices[k];
                candidate == prev
                    || candidate == curr
                    || candidate == next
                    || !point_in_triangle_inclusive(poly[candidate], a, b, c)
            });
        if is_ear {
            out_triangles[written] = [prev, curr, next];
            written += 1;
            work_indices.copy_within((idx + 1)..remaining, idx);
            remaining -= 1;
            cursor = idx % remaining;
        } else {
            cursor += 1;
        }
    }
    if remaining == 3 {
        let (i0, i1, i2) = (work_indices[0], work_indices[1], work_indices[2]);
        if cross(sub(poly[i1], poly[i0]), sub(poly[i2], poly[i0])).abs() > 1e-8 {
            out_triangles[written] = [i0, i1, i2];
            written += 1;
        }
    }
    written
}
