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
