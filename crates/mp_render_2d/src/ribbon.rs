//! Zero-allocation polyline, tapered trail, telegraph arrow, and dashed arc builders.

use crate::polygon::{PolygonBatch, PolygonVertex, finite2, finite4};

#[derive(Clone, Copy, Debug, PartialEq)]
/// Ribbon style.
pub struct RibbonStyle {
    /// Width.
    pub width: f32,
    /// Color.
    pub color: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq)]
/// Arrow style.
pub struct ArrowStyle {
    /// Width.
    pub width: f32,
    /// Head length.
    pub head_length: f32,
    /// Head width.
    pub head_width: f32,
    /// Color.
    pub color: [f32; 4],
}

fn lerp4(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

fn push_segment(
    batch: &mut PolygonBatch,
    a: [f32; 2],
    b: [f32; 2],
    half_a: f32,
    half_b: f32,
    col_a: [f32; 4],
    col_b: [f32; 4],
) {
    if !finite2(a) || !finite2(b) || !finite4(col_a) || !finite4(col_b) {
        return;
    }
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len_sq = dx * dx + dy * dy;
    if !len_sq.is_finite() || len_sq <= 1e-8 {
        return;
    }
    let inv = len_sq.sqrt().recip();
    let (nx, ny) = (-dy * inv, dx * inv);
    let p0 = PolygonVertex::new([a[0] + nx * half_a, a[1] + ny * half_a], col_a);
    let p1 = PolygonVertex::new([a[0] - nx * half_a, a[1] - ny * half_a], col_a);
    let p2 = PolygonVertex::new([b[0] - nx * half_b, b[1] - ny * half_b], col_b);
    let p3 = PolygonVertex::new([b[0] + nx * half_b, b[1] + ny * half_b], col_b);
    batch.push_quad(p0, p1, p2, p3);
}

/// Emit a constant-width polyline ribbon into `batch`.
pub fn push_polyline(batch: &mut PolygonBatch, points: &[[f32; 2]], style: RibbonStyle) {
    if points.len() < 2 || !style.width.is_finite() || style.width <= 0.0 || !finite4(style.color) {
        return;
    }
    let hw = style.width * 0.5;
    for pair in points.windows(2) {
        push_segment(batch, pair[0], pair[1], hw, hw, style.color, style.color);
    }
}

/// Emit a tapered ribbon trail interpolating width and color from start to end.
pub fn push_trail(
    batch: &mut PolygonBatch,
    points: &[[f32; 2]],
    start_width: f32,
    end_width: f32,
    start_color: [f32; 4],
    end_color: [f32; 4],
) {
    let n = points.len();
    if n < 2
        || !start_width.is_finite()
        || !end_width.is_finite()
        || (start_width <= 0.0 && end_width <= 0.0)
        || !finite4(start_color)
        || !finite4(end_color)
    {
        return;
    }
    let denom = (n - 1) as f32;
    for i in 0..(n - 1) {
        let t0 = i as f32 / denom;
        let t1 = (i + 1) as f32 / denom;
        let ha = (start_width + (end_width - start_width) * t0).max(0.0) * 0.5;
        let hb = (start_width + (end_width - start_width) * t1).max(0.0) * 0.5;
        push_segment(
            batch,
            points[i],
            points[i + 1],
            ha,
            hb,
            lerp4(start_color, end_color, t0),
            lerp4(start_color, end_color, t1),
        );
    }
}

/// Emit a telegraph arrow (shaft + triangular head) from `from` to `to`.
pub fn push_telegraph_arrow(
    batch: &mut PolygonBatch,
    from: [f32; 2],
    to: [f32; 2],
    style: ArrowStyle,
) {
    if !finite2(from)
        || !finite2(to)
        || !finite4(style.color)
        || !style.width.is_finite()
        || !style.head_length.is_finite()
        || !style.head_width.is_finite()
        || style.width <= 0.0
        || style.head_length <= 0.0
        || style.head_width <= 0.0
    {
        return;
    }
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let len_sq = dx * dx + dy * dy;
    if !len_sq.is_finite() || len_sq <= 1e-8 {
        return;
    }
    let len = len_sq.sqrt();
    let (tx, ty) = (dx / len, dy / len);
    let (nx, ny) = (-ty, tx);
    let head_len = style.head_length.min(len);
    let neck = [to[0] - tx * head_len, to[1] - ty * head_len];
    if len > head_len + 1e-4 {
        let hw = style.width * 0.5;
        push_segment(batch, from, neck, hw, hw, style.color, style.color);
    }
    let hhw = style.head_width * 0.5;
    let left = [neck[0] + nx * hhw, neck[1] + ny * hhw];
    let right = [neck[0] - nx * hhw, neck[1] - ny * hhw];
    batch.push_triangle(left, right, to, style.color);
}

/// Maximum dashes emitted by [`push_dashed_arc`] to bound per-call CPU work.
pub const MAX_DASHES: u32 = 1024;

/// Emit a dashed circular arc using portable scalar trig (`mp_core::sin_cos_rad`).
#[allow(clippy::too_many_arguments)]
pub fn push_dashed_arc(
    batch: &mut PolygonBatch,
    center: [f32; 2],
    radius: f32,
    start_rad: f32,
    sweep_rad: f32,
    dashes: u32,
    width: f32,
    color: [f32; 4],
) {
    let dashes = dashes.min(MAX_DASHES);
    if !finite2(center)
        || !radius.is_finite()
        || radius <= 0.0
        || !start_rad.is_finite()
        || !sweep_rad.is_finite()
        || sweep_rad.abs() <= 1e-6
        || dashes == 0
        || !width.is_finite()
        || width <= 0.0
        || !finite4(color)
    {
        return;
    }
    let period = sweep_rad / dashes as f32;
    let dash_arc = period * 0.55;
    let hw = width * 0.5;
    let sub_steps = 4u32;
    for d in 0..dashes {
        let a0 = start_rad + period * d as f32;
        let mut prev = {
            let (s, c) = mp_core::sin_cos_rad(a0);
            [center[0] + c * radius, center[1] + s * radius]
        };
        for k in 1..=sub_steps {
            let a = a0 + dash_arc * (k as f32 / sub_steps as f32);
            let (s, c) = mp_core::sin_cos_rad(a);
            let cur = [center[0] + c * radius, center[1] + s * radius];
            push_segment(batch, prev, cur, hw, hw, color, color);
            prev = cur;
        }
    }
}
