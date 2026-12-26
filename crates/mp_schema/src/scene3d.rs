//! Declarative 3D scene format (`.scene3d.json`, version 1).
//!
//! Kept deliberately separate from the 2D `Scene` schema so the core 2D
//! `mp schema digest` stays byte-identical and 2D-only projects pay zero
//! schema-budget overhead.

use serde::{Deserialize, Serialize};

#[path = "validate_scene3d.rs"]
mod validate;

pub use validate::validate_scene_3d;

/// Supported `.scene3d.json` schema version.
pub const SCENE3D_VERSION: u32 = 1;
/// Mobile ceiling for combined point + spot lights in a `.scene3d.json` scene.
pub const MAX_LOCAL_LIGHTS_3D: usize = 16;

fn default_true() -> bool {
    true
}
fn default_one() -> f32 {
    1.0
}
fn default_spec_exp() -> f32 {
    32.0
}
fn default_spec_str() -> f32 {
    0.5
}
fn default_range() -> f32 {
    10.0
}
fn default_inner_deg() -> f32 {
    15.0
}
fn default_outer_deg() -> f32 {
    30.0
}
fn default_clear() -> [f32; 4] {
    [0.12, 0.12, 0.18, 1.0]
}
fn default_up() -> [f32; 3] {
    [0.0, 1.0, 0.0]
}
fn default_near() -> f32 {
    0.1
}
fn default_far() -> f32 {
    100.0
}
fn default_scale() -> [f32; 3] {
    [1.0, 1.0, 1.0]
}
fn default_color() -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}
fn default_light_dir() -> [f32; 3] {
    [-0.5, -0.9, -0.6]
}
fn default_light_color() -> [f32; 3] {
    [1.0, 0.96, 0.9]
}
fn default_ambient() -> [f32; 3] {
    [0.12, 0.13, 0.18]
}

/// Top-level declarative 3D scene document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Scene3d {
    pub version: u32,
    #[serde(default = "default_clear")]
    pub clear: [f32; 4],
    pub camera: Camera3d,
    #[serde(default)]
    pub light: DirectionalLight3d,
    #[serde(default)]
    pub point_lights: Vec<PointLight3dDef>,
    #[serde(default)]
    pub spot_lights: Vec<SpotLight3dDef>,
    #[serde(default)]
    pub entities: Vec<Entity3dDef>,
}

/// One placed 3D mesh entity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Entity3dDef {
    pub id: String,
    #[serde(default)]
    pub transform: Transform3d,
    pub mesh: Mesh3d,
}

/// 3D TRS transform (Euler rotation in degrees).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Transform3d {
    #[serde(default)]
    pub pos: [f32; 3],
    #[serde(default)]
    pub rot_deg: [f32; 3],
    #[serde(default = "default_scale")]
    pub scale: [f32; 3],
}

impl Default for Transform3d {
    fn default() -> Self {
        Self {
            pos: [0.0; 3],
            rot_deg: [0.0; 3],
            scale: default_scale(),
        }
    }
}

/// Mesh asset reference and basic material tint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Mesh3d {
    pub src: String,
    #[serde(default)]
    pub texture: Option<String>,
    #[serde(default = "default_color")]
    pub color: [f32; 4],
    #[serde(default)]
    pub alpha_blend: bool,
    #[serde(default)]
    pub alpha_cutoff: f32,
    #[serde(default)]
    pub double_sided: bool,
    #[serde(default = "default_true")]
    pub cast_shadows: bool,
    #[serde(default = "default_true")]
    pub receive_shadows: bool,
    #[serde(default = "default_spec_exp")]
    pub specular_exponent: f32,
    #[serde(default = "default_spec_str")]
    pub specular_strength: f32,
}

/// Perspective or orthographic 3D camera.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Camera3d {
    pub eye: [f32; 3],
    pub target: [f32; 3],
    #[serde(default = "default_up")]
    pub up: [f32; 3],
    #[serde(default)]
    pub fov_deg: Option<f32>,
    #[serde(default)]
    pub ortho_half_h: Option<f32>,
    #[serde(default = "default_near")]
    pub near: f32,
    #[serde(default = "default_far")]
    pub far: f32,
}

/// Single directional key light plus ambient fill.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct DirectionalLight3d {
    #[serde(default = "default_light_dir")]
    pub dir: [f32; 3],
    #[serde(default = "default_light_color")]
    pub color: [f32; 3],
    #[serde(default = "default_ambient")]
    pub ambient: [f32; 3],
    #[serde(default = "default_one")]
    pub intensity: f32,
    #[serde(default = "default_true")]
    pub cast_shadows: bool,
}

impl Default for DirectionalLight3d {
    fn default() -> Self {
        Self {
            dir: default_light_dir(),
            color: default_light_color(),
            ambient: default_ambient(),
            intensity: default_one(),
            cast_shadows: true,
        }
    }
}

/// Local omnidirectional point light definition.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct PointLight3dDef {
    pub pos: [f32; 3],
    #[serde(default = "default_light_color")]
    pub color: [f32; 3],
    #[serde(default = "default_one")]
    pub intensity: f32,
    #[serde(default = "default_range")]
    pub range: f32,
}

/// Local directional cone spot light definition.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct SpotLight3dDef {
    pub pos: [f32; 3],
    #[serde(default = "default_light_dir")]
    pub dir: [f32; 3],
    #[serde(default = "default_light_color")]
    pub color: [f32; 3],
    #[serde(default = "default_one")]
    pub intensity: f32,
    #[serde(default = "default_range")]
    pub range: f32,
    #[serde(default = "default_inner_deg")]
    pub inner_deg: f32,
    #[serde(default = "default_outer_deg")]
    pub outer_deg: f32,
}
