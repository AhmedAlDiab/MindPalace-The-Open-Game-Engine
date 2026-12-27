//! Deterministic Cubic Bezier & Catmull-Rom splines with arc-length parameterization.

use super::polygon::finite2;

/// Evaluate a cubic Bezier curve at parameter `t`.
pub fn cubic_bezier_eval(
    p0: [f32; 2],
    p1: [f32; 2],
    p2: [f32; 2],
    p3: [f32; 2],
    t: f32,
) -> [f32; 2] {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let u = 1.0 - t;
    let (u2, t2) = (u * u, t * t);
    let (b0, b1, b2, b3) = (u2 * u, 3.0 * u2 * t, 3.0 * u * t2, t2 * t);
    [
        b0 * p0[0] + b1 * p1[0] + b2 * p2[0] + b3 * p3[0],
        b0 * p0[1] + b1 * p1[1] + b2 * p2[1] + b3 * p3[1],
    ]
}

/// Evaluate a uniform Catmull-Rom segment between `p1` and `p2` at `t`.
pub fn catmull_rom_eval(
    p0: [f32; 2],
    p1: [f32; 2],
    p2: [f32; 2],
    p3: [f32; 2],
    t: f32,
) -> [f32; 2] {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let t2 = t * t;
    let t3 = t2 * t;
    let eval = |v0: f32, v1: f32, v2: f32, v3: f32| {
        0.5 * ((2.0 * v1)
            + (-v0 + v2) * t
            + (2.0 * v0 - 5.0 * v1 + 4.0 * v2 - v3) * t2
            + (-v0 + 3.0 * v1 - 3.0 * v2 + v3) * t3)
    };
    [
        eval(p0[0], p1[0], p2[0], p3[0]),
        eval(p0[1], p1[1], p2[1], p3[1]),
    ]
}

/// Fixed-capacity arc-length lookup table for constant-speed curve sampling.
#[derive(Clone, Debug)]
pub struct ArcLengthTable<const SAMPLES: usize> {
    points: [[f32; 2]; SAMPLES],
    lengths: [f32; SAMPLES],
    len: usize,
    total_length: f32,
}

impl<const SAMPLES: usize> ArcLengthTable<SAMPLES> {
    fn empty() -> Self {
        Self {
            points: [[0.0, 0.0]; SAMPLES],
            lengths: [0.0; SAMPLES],
            len: 0,
            total_length: 0.0,
        }
    }

    /// Build a uniformly indexed lookup table over a cubic Bezier curve.
    pub fn build_cubic_bezier(p0: [f32; 2], p1: [f32; 2], p2: [f32; 2], p3: [f32; 2]) -> Self {
        if SAMPLES < 2 || !finite2(p0) || !finite2(p1) || !finite2(p2) || !finite2(p3) {
            return Self::empty();
        }
        let mut table = Self::empty();
        let mut accum = 0.0_f32;
        for i in 0..SAMPLES {
            let t = i as f32 / (SAMPLES - 1) as f32;
            let pt = cubic_bezier_eval(p0, p1, p2, p3, t);
            if !finite2(pt) {
                return Self::empty();
            }
            if i > 0 {
                let prev = table.points[i - 1];
                let (dx, dy) = (pt[0] - prev[0], pt[1] - prev[1]);
                accum += (dx * dx + dy * dy).sqrt();
                if !accum.is_finite() {
                    return Self::empty();
                }
            }
            table.points[i] = pt;
            table.lengths[i] = accum;
        }
        table.len = SAMPLES;
        table.total_length = accum;
        table
    }

    /// Build a lookup table over a Catmull-Rom polyline with clamped endpoints.
    pub fn build_catmull_rom(control_points: &[[f32; 2]]) -> Self {
        let n = control_points.len();
        if SAMPLES < 2 || n < 2 || control_points.iter().any(|&p| !finite2(p)) {
            return Self::empty();
        }
        let seg_count = n - 1;
        let mut table = Self::empty();
        let mut accum = 0.0_f32;
        for i in 0..SAMPLES {
            let u = (i as f32 / (SAMPLES - 1) as f32) * seg_count as f32;
            let seg = (u.floor() as usize).min(seg_count - 1);
            let local_t = (u - seg as f32).clamp(0.0, 1.0);
            let p0 = control_points[seg.saturating_sub(1)];
            let p1 = control_points[seg];
            let p2 = control_points[(seg + 1).min(n - 1)];
            let p3 = control_points[(seg + 2).min(n - 1)];
            let pt = catmull_rom_eval(p0, p1, p2, p3, local_t);
            if !finite2(pt) {
                return Self::empty();
            }
            if i > 0 {
                let prev = table.points[i - 1];
                let (dx, dy) = (pt[0] - prev[0], pt[1] - prev[1]);
                accum += (dx * dx + dy * dy).sqrt();
                if !accum.is_finite() {
                    return Self::empty();
                }
            }
            table.points[i] = pt;
            table.lengths[i] = accum;
        }
        table.len = SAMPLES;
        table.total_length = accum;
        table
    }

    /// Total length.
    pub fn total_length(&self) -> f32 {
        self.total_length
    }

    /// Return the number of items.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Sample a point at arc-length distance `dist` (clamped to `[0, total_length]`).
    pub fn sample_distance(&self, dist: f32) -> Option<[f32; 2]> {
        if self.len == 0 || !dist.is_finite() || !self.total_length.is_finite() {
            return None;
        }
        let d = dist.clamp(0.0, self.total_length);
        if d <= 0.0 || self.len == 1 {
            return Some(self.points[0]);
        }
        if d >= self.total_length {
            return Some(self.points[self.len - 1]);
        }
        let (mut lo, mut hi) = (0usize, self.len - 1);
        while lo + 1 < hi {
            let mid = (lo + hi) / 2;
            if self.lengths[mid] <= d {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let seg_len = self.lengths[hi] - self.lengths[lo];
        let alpha = if seg_len > 1e-8 {
            ((d - self.lengths[lo]) / seg_len).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (a, b) = (self.points[lo], self.points[hi]);
        Some([a[0] + (b[0] - a[0]) * alpha, a[1] + (b[1] - a[1]) * alpha])
    }
}
