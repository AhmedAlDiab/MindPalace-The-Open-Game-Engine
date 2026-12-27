//! Mobile-budgeted lighting primitives (`MAX_LOCAL_LIGHTS = 16`), CSM config,
//! and the 16-byte-aligned `LightingUniform` (`1264 B`, `@group(0) @binding(1)`).

use bytemuck::{Pod, Zeroable};

use crate::camera::Mat4;
use crate::uniforms::DirectionalLight;

/// Documented mobile-friendly cap on simultaneous point + spot lights.
/// Fits in `< 8%` of GLES3/WebGL2's minimum 16 KiB uniform buffer limit.
pub const MAX_LOCAL_LIGHTS: usize = 16;

/// Maximum directional cascaded shadow map (CSM) cascades packed in a 2×2 atlas.
pub const MAX_CSM_CASCADES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
/// Cascaded shadow map config.
pub struct CsmConfig {
    /// Whether enabled is enabled.
    pub enabled: bool,
    /// Cascade count.
    pub cascade_count: u32,
    /// Cascade resolution.
    pub cascade_resolution: u32,
    /// Shadow distance.
    pub shadow_distance: f32,
    /// Split lambda.
    pub split_lambda: f32,
    /// Custom splits.
    pub custom_splits: Option<[f32; MAX_CSM_CASCADES]>,
    /// Normal bias.
    pub normal_bias: f32,
    /// Depth bias.
    pub depth_bias: f32,
    /// Shadow strength.
    pub shadow_strength: f32,
}

impl Default for CsmConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            cascade_count: MAX_CSM_CASCADES as u32,
            cascade_resolution: 512,
            shadow_distance: 80.0,
            split_lambda: 0.65,
            custom_splits: None,
            normal_bias: 0.015,
            depth_bias: 0.0015,
            shadow_strength: 1.0,
        }
    }
}

/// Directional light with intensity and cascaded shadow map (CSM) configuration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DirectionalLight3D {
    /// Direction.
    pub direction: [f32; 3],
    /// Color.
    pub color: [f32; 3],
    /// Intensity.
    pub intensity: f32,
    /// Ambient.
    pub ambient: [f32; 3],
    /// Cascaded shadow map.
    pub csm: CsmConfig,
}

impl DirectionalLight3D {
    /// Create a new instance.
    pub fn new(direction: [f32; 3], color: [f32; 3], intensity: f32, ambient: [f32; 3]) -> Self {
        Self {
            direction: normalize_or(direction, [0.0, -1.0, 0.0]),
            color,
            intensity: intensity.max(0.0),
            ambient,
            csm: CsmConfig::default(),
        }
    }

    /// Convert to legacy.
    pub fn to_legacy(self) -> DirectionalLight {
        DirectionalLight::new(
            self.direction,
            [
                self.color[0] * self.intensity,
                self.color[1] * self.intensity,
                self.color[2] * self.intensity,
            ],
            self.ambient,
        )
    }
}

impl From<DirectionalLight> for DirectionalLight3D {
    fn from(l: DirectionalLight) -> Self {
        Self {
            direction: l.direction,
            color: l.color,
            intensity: 1.0,
            ambient: l.ambient,
            csm: CsmConfig {
                enabled: false,
                ..CsmConfig::default()
            },
        }
    }
}

impl Default for DirectionalLight3D {
    fn default() -> Self {
        Self::new(
            [-0.4, -1.0, -0.6],
            [1.0, 0.96, 0.9],
            1.0,
            [0.12, 0.12, 0.16],
        )
    }
}

/// Omnidirectional point light with quadratic range falloff.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointLight3D {
    /// Position.
    pub position: [f32; 3],
    /// Range.
    pub range: f32,
    /// Color.
    pub color: [f32; 3],
    /// Intensity.
    pub intensity: f32,
}

/// Cone spotlight with smooth inner/outer angular falloff and range attenuation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpotLight3D {
    /// Position.
    pub position: [f32; 3],
    /// Direction.
    pub direction: [f32; 3],
    /// Range.
    pub range: f32,
    /// Color.
    pub color: [f32; 3],
    /// Intensity.
    pub intensity: f32,
    /// Inner cone in radians.
    pub inner_cone_rad: f32,
    /// Outer cone in radians.
    pub outer_cone_rad: f32,
}

/// Packed GPU local-light record (`64 B`, matching `GpuLight3D` in WGSL).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub struct GpuLight3D {
    /// `xyz` = world position, `w` = range.
    pub pos_range: [f32; 4],
    /// `xyz` = travel direction (spot only), `w` = type (`0.0` = point, `1.0` = spot).
    pub dir_type: [f32; 4],
    /// `xyz` = linear RGB color, `w` = intensity.
    pub color_intensity: [f32; 4],
    /// `x` = cos(inner), `y` = cos(outer), `zw` = unused.
    pub cone: [f32; 4],
}

const _: () = assert!(core::mem::size_of::<GpuLight3D>() == 64);

/// Zero-allocation fixed-capacity rig holding up to [`MAX_LOCAL_LIGHTS`] lights.
#[derive(Clone, Copy, Debug)]
pub struct LightRig3D {
    lights: [GpuLight3D; MAX_LOCAL_LIGHTS],
    count: usize,
}

impl Default for LightRig3D {
    fn default() -> Self {
        Self::new()
    }
}

impl LightRig3D {
    /// Create a new instance.
    pub const fn new() -> Self {
        Self {
            lights: [GpuLight3D {
                pos_range: [0.0; 4],
                dir_type: [0.0; 4],
                color_intensity: [0.0; 4],
                cone: [0.0; 4],
            }; MAX_LOCAL_LIGHTS],
            count: 0,
        }
    }

    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.count = 0;
    }

    /// Return the number of items.
    pub fn len(&self) -> usize {
        self.count
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Push a point light; returns `false` if [`MAX_LOCAL_LIGHTS`] is reached.
    pub fn push_point(&mut self, light: PointLight3D) -> bool {
        if self.count >= MAX_LOCAL_LIGHTS {
            return false;
        }
        self.lights[self.count] = GpuLight3D {
            pos_range: [
                light.position[0],
                light.position[1],
                light.position[2],
                light.range.max(1e-3),
            ],
            dir_type: [0.0, -1.0, 0.0, 0.0],
            color_intensity: [
                light.color[0],
                light.color[1],
                light.color[2],
                light.intensity.max(0.0),
            ],
            cone: [1.0, 0.0, 0.0, 0.0],
        };
        self.count += 1;
        true
    }

    /// Push a spot light; returns `false` if [`MAX_LOCAL_LIGHTS`] is reached.
    pub fn push_spot(&mut self, light: SpotLight3D) -> bool {
        if self.count >= MAX_LOCAL_LIGHTS {
            return false;
        }
        let dir = normalize_or(light.direction, [0.0, -1.0, 0.0]);
        let max_inner = core::f32::consts::FRAC_PI_2 - 1e-3;
        let raw_inner = if light.inner_cone_rad.is_finite() {
            light.inner_cone_rad
        } else {
            0.0
        };
        let raw_outer = if light.outer_cone_rad.is_finite() {
            light.outer_cone_rad
        } else {
            core::f32::consts::FRAC_PI_2
        };
        let inner = raw_inner.clamp(0.0, max_inner);
        let outer = raw_outer.clamp(inner + 1e-3, core::f32::consts::FRAC_PI_2);
        self.lights[self.count] = GpuLight3D {
            pos_range: [
                light.position[0],
                light.position[1],
                light.position[2],
                light.range.max(1e-3),
            ],
            dir_type: [dir[0], dir[1], dir[2], 1.0],
            color_intensity: [
                light.color[0],
                light.color[1],
                light.color[2],
                light.intensity.max(0.0),
            ],
            cone: [inner.cos(), outer.cos(), 0.0, 0.0],
        };
        self.count += 1;
        true
    }

    /// Lights.
    pub fn lights(&self) -> &[GpuLight3D] {
        &self.lights[..self.count]
    }
}

/// GPU lighting + CSM uniform block (`1264 B`, `@group(0) @binding(1)`).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct LightingUniform {
    /// Cascade vp.
    pub cascade_vp: [Mat4; MAX_CSM_CASCADES],
    /// `x..=z` = cascade far distances, `w` = active cascade count.
    pub cascade_splits: [f32; 4],
    /// `x` = normal_bias, `y` = depth_bias, `z` = shadow_strength, `w` = atlas_dim.
    pub shadow_params: [f32; 4],
    /// `x` = local_light_count, `y` = shadows_enabled (0/1).
    pub counts: [u32; 4],
    /// Lights.
    pub lights: [GpuLight3D; MAX_LOCAL_LIGHTS],
}

const _: () = assert!(core::mem::size_of::<LightingUniform>() == 1264);
const _: () = assert!(core::mem::align_of::<LightingUniform>() == 16);

impl LightingUniform {
    /// Build.
    pub fn build(
        rig: &LightRig3D,
        cascade_vp: [Mat4; MAX_CSM_CASCADES],
        splits: [f32; MAX_CSM_CASCADES],
        csm: &CsmConfig,
        atlas_dim: f32,
        shadows_enabled: bool,
    ) -> Self {
        let mut lights = [GpuLight3D::default(); MAX_LOCAL_LIGHTS];
        let n = rig.count.min(MAX_LOCAL_LIGHTS);
        lights[..n].copy_from_slice(&rig.lights[..n]);
        let count = csm.cascade_count.clamp(1, MAX_CSM_CASCADES as u32);
        Self {
            cascade_vp,
            cascade_splits: [splits[0], splits[1], splits[2], count as f32],
            shadow_params: [
                csm.normal_bias,
                csm.depth_bias,
                csm.shadow_strength.clamp(0.0, 1.0),
                atlas_dim.max(2.0),
            ],
            counts: [n as u32, u32::from(shadows_enabled), 0, 0],
            lights,
        }
    }
}

fn normalize_or(v: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let len_sq = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if len_sq > 1e-12 && len_sq.is_finite() {
        let inv = len_sq.sqrt().recip();
        [v[0] * inv, v[1] * inv, v[2] * inv]
    } else {
        fallback
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_spot_clamps_extreme_and_non_finite_cones_without_panicking() {
        let mut rig = LightRig3D::new();
        for (inner, outer) in [
            (core::f32::consts::FRAC_PI_2, 0.1),
            (10.0, 20.0),
            (f32::NAN, f32::INFINITY),
            (f32::NEG_INFINITY, f32::NAN),
        ] {
            assert!(rig.push_spot(SpotLight3D {
                position: [0.0; 3],
                direction: [0.0, -1.0, 0.0],
                range: 5.0,
                color: [1.0; 3],
                intensity: 1.0,
                inner_cone_rad: inner,
                outer_cone_rad: outer,
            }));
        }
        assert_eq!(rig.len(), 4);
        for l in rig.lights() {
            assert!(l.cone[0].is_finite() && l.cone[1].is_finite());
            assert!(l.cone[0] > l.cone[1]);
        }
    }
}
