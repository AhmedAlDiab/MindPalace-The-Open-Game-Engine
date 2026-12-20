//! Fixed-capacity touch stroke geometry and hit ordering helpers.

use crate::stroke::{
    MAX_STROKE_POINTS, MAX_STROKE_RAW, MAX_SWEEP_TARGETS, SweepShape, SweepTarget,
};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Track {
    pub(crate) id: u32,
    pub(crate) active: bool,
    pub(crate) raw: [[f32; 2]; MAX_STROKE_RAW],
    pub(crate) raw_len: usize,
    pub(crate) path: [[f32; 2]; MAX_STROKE_POINTS],
    pub(crate) path_len: usize,
    pub(crate) hits: u32,
    pub(crate) swept: u16,
}
pub(crate) const EMPTY_TRACK: Track = Track {
    id: 0,
    active: false,
    raw: [[0.0; 2]; MAX_STROKE_RAW],
    raw_len: 0,
    path: [[0.0; 2]; MAX_STROKE_POINTS],
    path_len: 0,
    hits: 0,
    swept: 0,
};

pub(crate) fn free_slot(tracks: &[Track], pointer_id: u32) -> Option<usize> {
    let mut empty = None;
    let mut any = None;
    for (index, track) in tracks.iter().enumerate() {
        if track.active {
            continue;
        }
        if track.id == pointer_id && track.path_len > 0 {
            return Some(index);
        }
        if track.path_len == 0 && empty.is_none() {
            empty = Some(index);
        }
        if any.is_none() {
            any = Some(index);
        }
    }
    empty.or(any)
}

pub(crate) fn segment_hit(a: [f32; 2], b: [f32; 2], shape: SweepShape) -> Option<f64> {
    let ax = f64::from(a[0]);
    let ay = f64::from(a[1]);
    let dx = f64::from(b[0]) - ax;
    let dy = f64::from(b[1]) - ay;
    match shape {
        SweepShape::Circle { center, radius } => {
            let fx = ax - f64::from(center[0]);
            let fy = ay - f64::from(center[1]);
            let r = f64::from(radius);
            let c = fx * fx + fy * fy - r * r;
            if c <= 0.0 {
                return Some(0.0);
            }
            let aa = dx * dx + dy * dy;
            if aa == 0.0 {
                return None;
            }
            let bb = 2.0 * (fx * dx + fy * dy);
            let disc = bb * bb - 4.0 * aa * c;
            if disc < 0.0 {
                return None;
            }
            let t = (-bb - disc.sqrt()) / (2.0 * aa);
            (0.0..=1.0).contains(&t).then_some(t)
        }
        SweepShape::Aabb { min, max } => {
            let mut near = 0.0f64;
            let mut far = 1.0f64;
            let axes = [
                (ax, dx, f64::from(min[0]), f64::from(max[0])),
                (ay, dy, f64::from(min[1]), f64::from(max[1])),
            ];
            for (p, d, lo, hi) in axes {
                if d == 0.0 {
                    if p < lo || p > hi {
                        return None;
                    }
                    continue;
                }
                let t1 = (lo - p) / d;
                let t2 = (hi - p) / d;
                let lo_t = t1.min(t2);
                let hi_t = t1.max(t2);
                near = near.max(lo_t);
                far = far.min(hi_t);
                if near > far {
                    return None;
                }
            }
            (near <= far).then_some(near.clamp(0.0, 1.0))
        }
    }
}

pub(crate) fn sweep_hits(
    a: [f32; 2],
    b: [f32; 2],
    targets: &[SweepTarget],
    hit_mask: u32,
    out: &mut [(f64, usize); crate::stroke::MAX_SWEEP_TARGETS],
) -> usize {
    let mut len = 0usize;
    for (index, target) in targets.iter().enumerate() {
        if hit_mask & (1u32 << index) != 0 {
            continue;
        }
        if let Some(t) = segment_hit(a, b, target.shape) {
            out[len] = (t, index);
            len += 1;
        }
    }
    let mut i = 1usize;
    while i < len {
        let value = out[i];
        let mut j = i;
        while j > 0 {
            let prev = out[j - 1];
            if prev.0 < value.0 || (prev.0 == value.0 && prev.1 <= value.1) {
                break;
            }
            out[j] = prev;
            j -= 1;
        }
        out[j] = value;
        i += 1;
    }
    len
}

pub(crate) fn simplify_path(
    raw: &[[f32; 2]],
    out: &mut [[f32; 2]; MAX_STROKE_POINTS],
    epsilon: f32,
) -> usize {
    let n = raw.len();
    if n == 0 {
        return 0;
    }
    let mut eps = f64::from(epsilon);
    let mut chosen = [[0.0f32; 2]; MAX_STROKE_RAW];
    let mut count = 0usize;
    for attempt in 0..5 {
        let mut keep = [false; MAX_STROKE_RAW];
        keep[0] = true;
        keep[n - 1] = true;
        let mut stack = [(0usize, 0usize); MAX_STROKE_RAW + 2];
        let mut top = 1usize;
        stack[0] = (0, n - 1);
        while top > 0 {
            top -= 1;
            let (start, end) = stack[top];
            if end <= start + 1 {
                continue;
            }
            let a = raw[start];
            let b = raw[end];
            let dx = f64::from(b[0]) - f64::from(a[0]);
            let dy = f64::from(b[1]) - f64::from(a[1]);
            let den = dx * dx + dy * dy;
            let mut best = eps * eps;
            let mut index = None;
            for (i, &p) in raw.iter().enumerate().take(end).skip(start + 1) {
                let px = f64::from(p[0]) - f64::from(a[0]);
                let py = f64::from(p[1]) - f64::from(a[1]);
                let t = if den == 0.0 {
                    0.0
                } else {
                    ((px * dx + py * dy) / den).clamp(0.0, 1.0)
                };
                let ex = px - t * dx;
                let ey = py - t * dy;
                let d = ex * ex + ey * ey;
                if d > best {
                    best = d;
                    index = Some(i);
                }
            }
            if let Some(i) = index {
                keep[i] = true;
                stack[top] = (start, i);
                stack[top + 1] = (i, end);
                top += 2;
            }
        }
        count = 0;
        for (i, &kept) in keep.iter().enumerate().take(n) {
            if kept {
                chosen[count] = raw[i];
                count += 1;
            }
        }
        if count <= MAX_STROKE_POINTS || attempt == 4 {
            break;
        }
        eps *= 4.0;
    }
    if count > MAX_STROKE_POINTS {
        for (i, point) in out.iter_mut().enumerate() {
            *point = chosen[i * (count - 1) / (MAX_STROKE_POINTS - 1)];
        }
        MAX_STROKE_POINTS
    } else {
        out[..count].copy_from_slice(&chosen[..count]);
        count
    }
}

pub(crate) fn snap_path(path: &mut [[f32; 2]], len: usize, grid_cell: f32, grid_snap: f32) {
    if grid_cell <= 0.0 {
        return;
    }
    let cell = f64::from(grid_cell);
    let limit = f64::from(grid_snap);
    for point in &mut path[..len] {
        for value in point {
            let v = f64::from(*value);
            let line = (v / cell).round() * cell;
            if (v - line).abs() <= limit {
                *value = line as f32;
            }
        }
    }
}

pub(crate) fn store_targets(
    targets: &mut [SweepTarget; MAX_SWEEP_TARGETS],
    input: &[SweepTarget],
) -> usize {
    let mut len = 0;
    for target in input {
        if len == MAX_SWEEP_TARGETS {
            break;
        }
        if target.shape.is_valid() {
            targets[len] = *target;
            len += 1;
        }
    }
    len
}

pub(crate) fn remap_hits(tracks: &mut [Track], targets: &[SweepTarget], previous: &[SweepTarget]) {
    for track in tracks {
        let mut mask = 0u32;
        for (index, target) in targets.iter().enumerate() {
            for (old_index, old) in previous.iter().enumerate() {
                if track.hits & (1u32 << old_index) != 0 && old.id == target.id {
                    mask |= 1u32 << index;
                }
            }
        }
        track.hits = mask;
    }
}
