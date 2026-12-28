//! Minimal inline 2D vector helpers shared across `mp_physics_2d`.

#[inline]
pub(crate) fn finite2(v: [f32; 2]) -> bool {
    v[0].is_finite() && v[1].is_finite()
}

#[inline]
pub(crate) fn cross(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[1] - a[1] * b[0]
}

#[inline]
pub(crate) fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

#[inline]
pub(crate) fn sub(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

#[inline]
pub(crate) fn add(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

#[inline]
pub(crate) fn rotate(v: [f32; 2], cos: f32, sin: f32) -> [f32; 2] {
    [v[0] * cos - v[1] * sin, v[0] * sin + v[1] * cos]
}

#[inline]
pub(crate) fn inv_rotate(v: [f32; 2], cos: f32, sin: f32) -> [f32; 2] {
    [v[0] * cos + v[1] * sin, -v[0] * sin + v[1] * cos]
}

/// True when segments `ab` and `cd` cross or touch (collinear overlap and shared endpoints included).
pub(crate) fn segments_intersect(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> bool {
    const EPS: f32 = 1e-6;
    fn on_segment(p: [f32; 2], q: [f32; 2], r: [f32; 2]) -> bool {
        r[0] >= p[0].min(q[0]) - EPS
            && r[0] <= p[0].max(q[0]) + EPS
            && r[1] >= p[1].min(q[1]) - EPS
            && r[1] <= p[1].max(q[1]) + EPS
    }
    let d1 = cross(sub(b, a), sub(c, a));
    let d2 = cross(sub(b, a), sub(d, a));
    let d3 = cross(sub(d, c), sub(a, c));
    let d4 = cross(sub(d, c), sub(b, c));
    if ((d1 > EPS && d2 < -EPS) || (d1 < -EPS && d2 > EPS))
        && ((d3 > EPS && d4 < -EPS) || (d3 < -EPS && d4 > EPS))
    {
        return true;
    }
    (d1.abs() <= EPS && on_segment(a, b, c))
        || (d2.abs() <= EPS && on_segment(a, b, d))
        || (d3.abs() <= EPS && on_segment(c, d, a))
        || (d4.abs() <= EPS && on_segment(c, d, b))
}
