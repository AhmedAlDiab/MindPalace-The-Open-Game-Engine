//! Column-major `[[f32; 4]; 4]` matrices (`m[col][row]`), matching WGSL
//! `mat4x4<f32>` memory layout. Right-handed.
//!
//! ## Depth Convention (Locked)
//! - **Scene rendering:** **Reverse-Z** (`near -> 1.0`, `far -> 0.0`), paired
//!   with `TextureFormat::Depth32Float`, `LoadOp::Clear(0.0)`, and
//!   `CompareFunc::Greater`.
//!   - **WebGPU / Vulkan / Metal / DX12:** Native `[0, 1]` clip depth with
//!     IEEE-754 `Depth32Float` concentrates mantissa precision near `0.0` (far
//!     plane), eliminating far-plane Z-fighting across large depth ranges.
//!   - **WebGL2 / GLES3 (without `EXT_clip_control`):** Naga remaps WGSL clip
//!     depth `[0, 1]` via `gl_Position.z = 2.0 * z - w` into OpenGL `[-1, 1]`,
//!     and the GL viewport maps `[-1, 1]` back to `[0, 1]` inside
//!     `DEPTH_COMPONENT32F`. Semantics are identical (`glClearDepthf(0.0)`,
//!     `glDepthFunc(GL_GREATER)`), with graceful degradation to uniform ~23-bit
//!     precision.
//! - **Shadow maps:** **Standard-Z** (`near -> 0.0`, `far -> 1.0`) via
//!   [`orthographic_standard_z`], paired with `LoadOp::Clear(1.0)` and
//!   `CompareFunc::LessEqual`, avoiding negative depth-bias sign quirks on
//!   ANGLE/WebGL2 drivers.

/// 4x4 matrix type alias.
pub type Mat4 = [[f32; 4]; 4];

/// Identity constant.
pub const IDENTITY: Mat4 = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

/// Projection mode for [`Camera3D`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Projection3D {
    /// Perspective projection variant.
    Perspective {
        /// Field of view Y radians.
        fov_y_radians: f32,
    },
    /// Orthographic projection variant.
    Orthographic {
        /// Half height.
        half_height: f32,
    },
}

/// A camera looking from `eye` at `target`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera3D {
    /// Eye.
    pub eye: [f32; 3],
    /// Target.
    pub target: [f32; 3],
    /// Up.
    pub up: [f32; 3],
    /// Field of view Y radians.
    pub fov_y_radians: f32,
    /// Near.
    pub near: f32,
    /// Far.
    pub far: f32,
    /// Projection.
    pub projection: Projection3D,
}

impl Camera3D {
    /// Create a new perspective camera.
    ///
    /// `fov_y_radians` is the **vertical** field of view in radians; horizontal
    /// FOV scales with the `aspect` (`width / height`) passed to
    /// [`Self::projection_matrix`] or [`Self::view_projection`].
    pub fn new(
        eye: [f32; 3],
        target: [f32; 3],
        up: [f32; 3],
        fov_y_radians: f32,
        near: f32,
        far: f32,
    ) -> Self {
        Self {
            eye,
            target,
            up,
            fov_y_radians,
            near,
            far,
            projection: Projection3D::Perspective { fov_y_radians },
        }
    }

    /// Orthographic.
    pub fn orthographic(
        eye: [f32; 3],
        target: [f32; 3],
        up: [f32; 3],
        half_height: f32,
        near: f32,
        far: f32,
    ) -> Self {
        Self {
            eye,
            target,
            up,
            fov_y_radians: 0.0,
            near,
            far,
            projection: Projection3D::Orthographic { half_height },
        }
    }

    /// Right-handed view matrix (`world -> view`).
    pub fn view_matrix(&self) -> Mat4 {
        look_at(self.eye, self.target, self.up)
    }

    /// Right-handed Reverse-Z projection matrix (`view -> clip`, depth `[1, 0]`).
    pub fn projection_matrix(&self, aspect: f32) -> Mat4 {
        match self.projection {
            Projection3D::Perspective { fov_y_radians } => {
                perspective(fov_y_radians, aspect, self.near, self.far)
            }
            Projection3D::Orthographic { half_height } => {
                let hh = if half_height.is_finite() && half_height > 0.0 {
                    half_height
                } else {
                    1.0
                };
                let aspect = if aspect.is_finite() && aspect > 1e-4 {
                    aspect
                } else {
                    1.0
                };
                let hw = hh * aspect;
                orthographic(-hw, hw, -hh, hh, self.near, self.far)
            }
        }
    }

    /// Unit forward vector from `eye` toward `target`.
    pub fn forward(&self) -> [f32; 3] {
        let f = normalize(sub(self.target, self.eye));
        if dot(f, f) <= f32::EPSILON {
            [0.0, 0.0, -1.0]
        } else {
            f
        }
    }

    /// View projection.
    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        let view = self.view_matrix();
        let proj = self.projection_matrix(aspect);
        mat_mul(&proj, &view)
    }
}

impl Default for Camera3D {
    fn default() -> Self {
        let fov_y_radians = 60.0_f32.to_radians();
        Self {
            eye: [0.0, 2.0, 6.0],
            target: [0.0; 3],
            up: [0.0, 1.0, 0.0],
            fov_y_radians,
            near: 0.1,
            far: 100.0,
            projection: Projection3D::Perspective { fov_y_radians },
        }
    }
}

/// Right-handed Reverse-Z perspective projection mapping view-space `z` in
/// `[-near, -far]` to clip depth `[1, 0]`.
///
/// `fov_y` is the **vertical** field of view in radians, and `aspect` is
/// `viewport_width / viewport_height`.
///
/// Non-finite or degenerate arguments fall back to a 60° field of view, square
/// aspect and `0.1..near + 100` depth range. A `NaN` here would otherwise turn
/// every vertex into `NaN`, and WebGPU culls the whole scene with no error.
pub fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let fov_y = if fov_y.is_finite() && fov_y > 0.0 {
        fov_y
    } else {
        core::f32::consts::FRAC_PI_3
    };
    let mut f = 1.0 / (fov_y * 0.5).tan();
    if !f.is_finite() || f.abs() < 1e-6 {
        f = 1.0 / (core::f32::consts::FRAC_PI_3 * 0.5).tan();
    }
    let aspect = if aspect.is_finite() && aspect > 1e-6 {
        aspect
    } else {
        1.0
    };
    let near = if near.is_finite() && near > 0.0 {
        near
    } else {
        0.1
    };
    let far = if far.is_finite() && far > near {
        far
    } else {
        near + 100.0
    };
    let range = far - near;
    [
        [f / aspect, 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, near / range, -1.0],
        [0.0, 0.0, near * far / range, 0.0],
    ]
}

/// Right-handed Reverse-Z orthographic projection mapping view-space `z` in
/// `[-near, -far]` to clip depth `[1, 0]`.
pub fn orthographic(left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32) -> Mat4 {
    let finite = [left, right, bottom, top, near, far]
        .iter()
        .all(|v| v.is_finite());
    if !finite || (right - left).abs() < 1e-6 || (top - bottom).abs() < 1e-6 || (far - near) <= 1e-6
    {
        return IDENTITY;
    }
    let rl = right - left;
    let tb = top - bottom;
    let fn_ = far - near;
    [
        [2.0 / rl, 0.0, 0.0, 0.0],
        [0.0, 2.0 / tb, 0.0, 0.0],
        [0.0, 0.0, 1.0 / fn_, 0.0],
        [-(right + left) / rl, -(top + bottom) / tb, far / fn_, 1.0],
    ]
}

/// Right-handed Standard-Z orthographic projection mapping view-space `z` in
/// `[-near, -far]` to clip depth `[0, 1]` (used for directional shadow maps).
pub fn orthographic_standard_z(
    left: f32,
    right: f32,
    bottom: f32,
    top: f32,
    near: f32,
    far: f32,
) -> Mat4 {
    let finite = [left, right, bottom, top, near, far]
        .iter()
        .all(|v| v.is_finite());
    if !finite || (right - left).abs() < 1e-6 || (top - bottom).abs() < 1e-6 || (far - near) <= 1e-6
    {
        return IDENTITY;
    }
    let rl = right - left;
    let tb = top - bottom;
    let nf = near - far;
    [
        [2.0 / rl, 0.0, 0.0, 0.0],
        [0.0, 2.0 / tb, 0.0, 0.0],
        [0.0, 0.0, 1.0 / nf, 0.0],
        [-(right + left) / rl, -(top + bottom) / tb, near / nf, 1.0],
    ]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(a: [f32; 3]) -> [f32; 3] {
    let len = dot(a, a).sqrt();
    if len <= f32::EPSILON {
        return a;
    }
    [a[0] / len, a[1] / len, a[2] / len]
}

/// Compute an orthonormal right-handed `(right, up, forward)` camera basis.
///
/// Returns `None` when any coordinate is non-finite or `eye == target`.
/// When `up` is zero or (anti)parallel to `forward`, a perpendicular fallback
/// axis is selected so top-down cameras never collapse to `NaN`.
pub(crate) fn look_at_basis(
    eye: [f32; 3],
    target: [f32; 3],
    up: [f32; 3],
) -> Option<([f32; 3], [f32; 3], [f32; 3])> {
    if !eye.iter().all(|v| v.is_finite())
        || !target.iter().all(|v| v.is_finite())
        || !up.iter().all(|v| v.is_finite())
    {
        return None;
    }
    let dir = sub(target, eye);
    let len_sq = dot(dir, dir);
    if !len_sq.is_finite() || len_sq <= 1e-12 {
        return None;
    }
    let inv = len_sq.sqrt().recip();
    let f = [dir[0] * inv, dir[1] * inv, dir[2] * inv];
    let mut up = if dot(up, up) <= f32::EPSILON {
        [0.0, 1.0, 0.0]
    } else {
        up
    };
    let mut s = cross(f, up);
    if dot(s, s) <= 1e-8 {
        // `up` is (anti)parallel to the view direction: any axis with a
        // meaningful component perpendicular to `f` works.
        up = if f[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 0.0, 1.0]
        };
        s = cross(f, up);
    }
    let s = normalize(s);
    let u = cross(s, f);
    Some((s, u, f))
}

/// Right-handed view matrix.
///
/// Returns [`IDENTITY`] when `eye == target` (there is no direction to look
/// along). When `up` is parallel to the view direction — a top-down camera with
/// `up = +Y` looking straight down, for example — a fallback axis is chosen so
/// the basis never collapses to zero and produces `NaN` rows.
pub fn look_at(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> Mat4 {
    let Some((s, u, f)) = look_at_basis(eye, target, up) else {
        return IDENTITY;
    };
    [
        [s[0], u[0], -f[0], 0.0],
        [s[1], u[1], -f[1], 0.0],
        [s[2], u[2], -f[2], 0.0],
        [-dot(s, eye), -dot(u, eye), dot(f, eye), 1.0],
    ]
}

/// Translation matrix for `[x, y, z]`.
pub fn translation(t: [f32; 3]) -> Mat4 {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [t[0], t[1], t[2], 1.0],
    ]
}

/// Non-uniform scale matrix for `[sx, sy, sz]`.
pub fn scale(s: [f32; 3]) -> Mat4 {
    [
        [s[0], 0.0, 0.0, 0.0],
        [0.0, s[1], 0.0, 0.0],
        [0.0, 0.0, s[2], 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// Rotation about the +X axis (right-handed, counter-clockwise seen from +X).
pub fn rotation_x(angle: f32) -> Mat4 {
    let (s, c) = mp_core::sin_cos_rad(angle);
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, c, s, 0.0],
        [0.0, -s, c, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// Rotation about the +Y axis (right-handed, counter-clockwise seen from +Y).
pub fn rotation_y(angle: f32) -> Mat4 {
    let (s, c) = mp_core::sin_cos_rad(angle);
    [
        [c, 0.0, -s, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [s, 0.0, c, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// Rotation about the +Z axis (right-handed, counter-clockwise seen from +Z).
pub fn rotation_z(angle: f32) -> Mat4 {
    let (s, c) = mp_core::sin_cos_rad(angle);
    [
        [c, s, 0.0, 0.0],
        [-s, c, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// `a * b` (apply `b` first, then `a`).
pub fn mat_mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut out = [[0.0_f32; 4]; 4];
    for (col, out_col) in out.iter_mut().enumerate() {
        for (row, value) in out_col.iter_mut().enumerate() {
            let mut sum = 0.0;
            for (k, a_col) in a.iter().enumerate() {
                sum += a_col[row] * b[col][k];
            }
            *value = sum;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transform(m: &Mat4, p: [f32; 3]) -> [f32; 4] {
        let v = [p[0], p[1], p[2], 1.0];
        let mut out = [0.0; 4];
        for (row, value) in out.iter_mut().enumerate() {
            for (col, component) in v.iter().enumerate() {
                *value += m[col][row] * component;
            }
        }
        out
    }

    #[test]
    fn perspective_maps_near_and_far_to_one_and_zero_reverse_z() {
        let m = perspective(1.0, 1.5, 0.1, 100.0);
        let near = transform(&m, [0.0, 0.0, -0.1]);
        let far = transform(&m, [0.0, 0.0, -100.0]);
        assert!((near[2] / near[3] - 1.0).abs() < 1e-5);
        assert!((far[2] / far[3]).abs() < 1e-5);
    }

    #[test]
    fn rotation_y_quarter_turn_maps_x_to_negative_z() {
        let r = transform(&rotation_y(core::f32::consts::FRAC_PI_2), [1.0, 0.0, 0.0]);
        assert!(r[0].abs() < 1e-6 && r[1].abs() < 1e-6 && (r[2] + 1.0).abs() < 1e-6);
    }

    #[test]
    fn mat_mul_identity_is_neutral() {
        let m = Camera3D::default().view_projection(0.5);
        assert_eq!(mat_mul(&IDENTITY, &m), m);
        assert_eq!(mat_mul(&m, &IDENTITY), m);
    }

    #[test]
    fn look_at_places_target_in_front() {
        let m = look_at([0.0, 0.0, 5.0], [0.0; 3], [0.0, 1.0, 0.0]);
        let p = transform(&m, [0.0; 3]);
        assert!((p[2] + 5.0).abs() < 1e-5);
    }

    fn assert_finite_basis(m: &Mat4) {
        assert!(m.iter().flatten().all(|value| value.is_finite()), "{m:?}");
        for (column, values) in m.iter().take(3).enumerate() {
            let norm = values.iter().map(|value| value * value).sum::<f32>();
            assert!(norm > 1e-12, "degenerate basis column {column} in {m:?}");
        }
    }

    #[test]
    fn look_at_survives_eye_equals_target_and_parallel_up() {
        assert_eq!(
            look_at([1.0, 2.0, 3.0], [1.0, 2.0, 3.0], [0.0, 1.0, 0.0]),
            IDENTITY,
            "a zero view direction has no orientation to derive"
        );
        for (eye, target, up) in [
            // Straight down with `up = +Y` (parallel to the view direction).
            ([0.0, 5.0, 0.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            // `up` parallel to the view direction.
            ([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 2.0]),
            // Zero `up`.
            ([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 0.0]),
        ] {
            assert_finite_basis(&look_at(eye, target, up));
        }
    }

    #[test]
    fn perspective_survives_non_finite_and_degenerate_arguments() {
        for (fov, aspect, near, far) in [
            (f32::NAN, 0.0, f32::INFINITY, f32::NAN),
            (0.0, -1.0, -2.0, -3.0),
            (core::f32::consts::PI, 1.0, 1.0, 1.0),
        ] {
            assert_finite_basis(&perspective(fov, aspect, near, far));
        }
        let camera = Camera3D::new(
            [1.0; 3],
            [1.0; 3],
            [0.0, 1.0, 0.0],
            f32::NAN,
            f32::NAN,
            f32::NAN,
        );
        let matrix = camera.view_projection(f32::NAN);
        assert!(matrix.iter().flatten().all(|value| value.is_finite()));
    }

    #[test]
    fn translation_scale_and_axis_rotations_transform_points() {
        let t = transform(&translation([2.0, -3.0, 4.0]), [1.0, 1.0, 1.0]);
        assert_eq!(t, [3.0, -2.0, 5.0, 1.0]);

        let s = transform(&scale([2.0, 3.0, 4.0]), [1.0, -1.0, 0.5]);
        assert_eq!(s, [2.0, -3.0, 2.0, 1.0]);

        let rx = transform(&rotation_x(core::f32::consts::FRAC_PI_2), [0.0, 1.0, 0.0]);
        assert!(rx[0].abs() < 1e-6 && rx[1].abs() < 1e-6 && (rx[2] - 1.0).abs() < 1e-6);

        let rz = transform(&rotation_z(core::f32::consts::FRAC_PI_2), [1.0, 0.0, 0.0]);
        assert!(rz[0].abs() < 1e-6 && (rz[1] - 1.0).abs() < 1e-6 && rz[2].abs() < 1e-6);
    }
}
