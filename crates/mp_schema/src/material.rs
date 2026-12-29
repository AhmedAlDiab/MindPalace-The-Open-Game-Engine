//! Compact per-entity custom 2D material component (`Material2d`).

use serde::{Deserialize, Serialize};

use crate::ValidationReport;

/// Maximum UTF-8 byte length accepted for a custom 2D fragment shader (256 KiB).
pub const MAX_MATERIAL_SHADER_BYTES: usize = 256 * 1024;

/// Custom WGSL fragment material bound to a 64-byte uniform block (`params`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "schema-gen", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Material2d {
    /// `.wgsl` shader path relative to the scene file (or project `assets/`).
    pub shader: String,
    /// Fixed 64-byte uniform payload forwarded as `u.params` (`vec4<f32>` x 4).
    #[serde(default)]
    pub params: [f32; 16],
}

impl Default for Material2d {
    fn default() -> Self {
        Self {
            shader: String::new(),
            params: [0.0; 16],
        }
    }
}

/// Validate semantic invariants for [`Material2d`].
pub fn validate_material(file: &str, base: &str, mat: &Material2d, report: &mut ValidationReport) {
    let trimmed = mat.shader.trim();
    if trimmed.is_empty() {
        report.error(
            file,
            format!("{base}.shader"),
            "EMPTY_ASSET_PATH",
            "shader path must not be empty",
        );
    } else if !crate::validate::is_safe_2d_asset(trimmed) {
        report.error(
            file,
            format!("{base}.shader"),
            "UNSAFE_PATH",
            "shader path must be a safe relative path",
        );
    } else if !trimmed.ends_with(".wgsl") {
        report.error(
            file,
            format!("{base}.shader"),
            "INVALID_SHADER_PATH",
            "shader path must end with .wgsl",
        );
    }
    for (i, v) in mat.params.iter().enumerate() {
        if !v.is_finite() {
            report.error(
                file,
                format!("{base}.params[{i}]"),
                "NON_FINITE",
                "material param must be finite",
            );
        }
    }
}
