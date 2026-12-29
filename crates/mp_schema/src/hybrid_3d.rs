//! Optional 3D components (`Mesh3D`, `Camera3D`) embedded directly in unified
//! hybrid 2D+3D Scene v1 documents.

use serde::{Deserialize, Serialize};

use crate::ValidationReport;
use crate::validate::{check_color, check_finite, is_safe_relative_asset};

fn default_scale_3d() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}

fn default_white() -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}

fn default_eye() -> [f32; 3] {
    [0.0, 2.0, 6.0]
}

fn default_up() -> [f32; 3] {
    [0.0, 1.0, 0.0]
}

fn default_fov_deg() -> f32 {
    60.0
}

fn default_near() -> f32 {
    0.1
}

fn default_far() -> f32 {
    100.0
}

/// Built-in procedural 3D primitive kind for [`Mesh3D`].
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Primitive3D {
    /// Axis-aligned unit cube.
    #[serde(alias = "Box")]
    Box,
    /// Unit sphere.
    #[serde(alias = "Sphere")]
    Sphere,
    /// Unit horizontal plane.
    #[serde(alias = "Plane")]
    Plane,
    /// Unit cylinder.
    #[serde(alias = "Cylinder")]
    Cylinder,
    /// Unit capsule.
    #[serde(alias = "Capsule")]
    Capsule,
}

/// Optional 3D mesh component for unified hybrid 2D+3D Scene v1 entities.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Mesh3D {
    /// Optional project-relative mesh asset path (e.g. `assets/cube.mpm2`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh: Option<String>,
    /// Optional built-in procedural primitive shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primitive: Option<Primitive3D>,
    /// World-space translation `[x, y, z]`.
    #[serde(default)]
    pub position: [f32; 3],
    /// Euler rotation `[rx, ry, rz]` in radians.
    #[serde(default)]
    pub rotation_euler: [f32; 3],
    /// Non-uniform scale `[sx, sy, sz]`.
    #[serde(default = "default_scale_3d")]
    pub scale: [f32; 3],
    /// Linear/sRGB tint color `[r, g, b, a]` in `0.0..=1.0`.
    #[serde(default = "default_white")]
    pub color: [f32; 4],
    /// Optional project-relative texture asset path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<String>,
}

impl Default for Mesh3D {
    fn default() -> Self {
        Self {
            mesh: None,
            primitive: Some(Primitive3D::Box),
            position: [0.0; 3],
            rotation_euler: [0.0; 3],
            scale: default_scale_3d(),
            color: default_white(),
            texture: None,
        }
    }
}

/// Optional 3D camera component (serialized as `"Camera3D"`) for unified hybrid
/// 2D+3D Scene v1 entities.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Camera3DComponent {
    /// Camera eye position `[x, y, z]`.
    #[serde(default = "default_eye")]
    pub eye: [f32; 3],
    /// Camera look-at target `[x, y, z]`.
    #[serde(default)]
    pub target: [f32; 3],
    /// Camera up vector `[x, y, z]`.
    #[serde(default = "default_up")]
    pub up: [f32; 3],
    /// Perspective vertical field of view in degrees `(1.0..179.0)`.
    #[serde(default = "default_fov_deg")]
    pub fov_deg: f32,
    /// Near clip distance (`> 0.0` for perspective).
    #[serde(default = "default_near")]
    pub near: f32,
    /// Far clip distance (`> near`).
    #[serde(default = "default_far")]
    pub far: f32,
    /// Optional orthographic half-height; switches projection to orthographic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ortho_half_height: Option<f32>,
}

impl Default for Camera3DComponent {
    fn default() -> Self {
        Self {
            eye: default_eye(),
            target: [0.0; 3],
            up: default_up(),
            fov_deg: default_fov_deg(),
            near: default_near(),
            far: default_far(),
            ortho_half_height: None,
        }
    }
}

/// Validate a hybrid [`Mesh3D`] component into `report`.
pub(crate) fn validate_mesh_3d(
    file: &str,
    base: &str,
    mesh: &Mesh3D,
    report: &mut ValidationReport,
) {
    if mesh.mesh.is_none() && mesh.primitive.is_none() {
        report.error(
            file,
            base,
            "MISSING_FIELD",
            "Mesh3D requires either `mesh` or `primitive`",
        );
    }
    for (label, path) in [
        ("mesh", mesh.mesh.as_deref()),
        ("texture", mesh.texture.as_deref()),
    ] {
        if let Some(p) = path {
            check_asset_field(file, &format!("{base}.{label}"), p, label, report);
        }
    }
    check_vec3(file, &format!("{base}.position"), &mesh.position, report);
    check_vec3(
        file,
        &format!("{base}.rotation_euler"),
        &mesh.rotation_euler,
        report,
    );
    for (axis, value) in mesh.scale.iter().enumerate() {
        let field = format!("{base}.scale[{axis}]");
        check_finite(file, &field, *value, report);
        if value.is_finite() {
            if *value < 0.0 {
                report.error(
                    file,
                    field,
                    "INVALID_VALUE",
                    "Mesh3D scale components must be non-negative",
                );
            } else if *value == 0.0 {
                report.warning(
                    file,
                    field,
                    "ZERO_SCALE",
                    "scale is zero; entity will be hidden (prefer Visible component)",
                );
            }
        }
    }
    check_color(file, &format!("{base}.color"), &mesh.color, report);
}

fn check_asset_field(
    file: &str,
    path: &str,
    raw: &str,
    label: &str,
    report: &mut ValidationReport,
) {
    if raw.trim().is_empty() {
        report.error(
            file,
            path,
            "EMPTY_ASSET_PATH",
            format!("{label} path must not be empty"),
        );
    } else if !is_safe_relative_asset(raw) {
        report.error(
            file,
            path,
            "UNSAFE_PATH",
            format!("{label} path must be a safe relative path"),
        );
    }
}

fn check_vec3(file: &str, path: &str, values: &[f32; 3], report: &mut ValidationReport) {
    for (axis, value) in values.iter().enumerate() {
        check_finite(file, &format!("{path}[{axis}]"), *value, report);
    }
}

/// Validate a hybrid [`Camera3DComponent`] into `report`.
pub(crate) fn validate_camera_3d(
    file: &str,
    base: &str,
    cam: &Camera3DComponent,
    report: &mut ValidationReport,
) {
    check_vec3(file, &format!("{base}.eye"), &cam.eye, report);
    check_vec3(file, &format!("{base}.target"), &cam.target, report);
    check_vec3(file, &format!("{base}.up"), &cam.up, report);
    let up_len_sq = cam.up[0] * cam.up[0] + cam.up[1] * cam.up[1] + cam.up[2] * cam.up[2];
    if cam.up.iter().all(|v| v.is_finite()) && up_len_sq <= 1e-12 {
        report.error(
            file,
            format!("{base}.up"),
            "INVALID_VALUE",
            "Camera3D up vector must be non-zero",
        );
    }
    if cam.eye.iter().all(|v| v.is_finite()) && cam.target.iter().all(|v| v.is_finite()) {
        let dx = cam.target[0] - cam.eye[0];
        let dy = cam.target[1] - cam.eye[1];
        let dz = cam.target[2] - cam.eye[2];
        if dx * dx + dy * dy + dz * dz <= 1e-12 {
            report.error(
                file,
                format!("{base}.target"),
                "INVALID_VALUE",
                "Camera3D target must differ from eye",
            );
        }
    }
    check_finite(file, &format!("{base}.near"), cam.near, report);
    check_finite(file, &format!("{base}.far"), cam.far, report);
    if cam.ortho_half_height.is_none() && cam.near.is_finite() && cam.near <= 0.0 {
        report.error(
            file,
            format!("{base}.near"),
            "INVALID_VALUE",
            "perspective Camera3D near plane must be greater than zero",
        );
    }
    if cam.near.is_finite() && cam.far.is_finite() && cam.far <= cam.near {
        report.error(
            file,
            format!("{base}.far"),
            "INVALID_VALUE",
            "Camera3D far plane must be greater than near",
        );
    }
    check_finite(file, &format!("{base}.fov_deg"), cam.fov_deg, report);
    if cam.fov_deg.is_finite() && !(1.0..179.0).contains(&cam.fov_deg) {
        report.error(
            file,
            format!("{base}.fov_deg"),
            "INVALID_VALUE",
            "Camera3D fov_deg must be in (1.0..179.0)",
        );
    }
    if let Some(hh) = cam.ortho_half_height {
        check_finite(file, &format!("{base}.ortho_half_height"), hh, report);
        if hh.is_finite() && hh <= 0.0 {
            report.error(
                file,
                format!("{base}.ortho_half_height"),
                "INVALID_VALUE",
                "Camera3D ortho_half_height must be greater than zero",
            );
        }
    }
}
