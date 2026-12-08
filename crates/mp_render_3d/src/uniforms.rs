use bytemuck::{Pod, Zeroable};

use crate::camera::Camera3D;

/// A single directional light plus flat ambient term.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DirectionalLight {
    /// Direction the light travels (normalised by [`DirectionalLight::new`]).
    pub direction: [f32; 3],
    pub color: [f32; 3],
    pub ambient: [f32; 3],
}

impl DirectionalLight {
    pub fn new(direction: [f32; 3], color: [f32; 3], ambient: [f32; 3]) -> Self {
        let len = (direction[0] * direction[0]
            + direction[1] * direction[1]
            + direction[2] * direction[2])
            .sqrt();
        let direction = if len > f32::EPSILON {
            [direction[0] / len, direction[1] / len, direction[2] / len]
        } else {
            [0.0, -1.0, 0.0]
        };
        Self {
            direction,
            color,
            ambient,
        }
    }
}

impl Default for DirectionalLight {
    fn default() -> Self {
        Self::new([-0.4, -1.0, -0.6], [1.0, 0.96, 0.9], [0.12, 0.12, 0.16])
    }
}

/// Per-frame scene data (bind group 0).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct SceneUniform {
    pub view_proj: [[f32; 4]; 4],
    pub camera_pos: [f32; 4],
    pub light_dir: [f32; 4],
    pub light_color: [f32; 4],
    pub ambient: [f32; 4],
}

const _: () = assert!(core::mem::size_of::<SceneUniform>() == 128);
const _: () = assert!(core::mem::align_of::<SceneUniform>() == 16);

impl SceneUniform {
    pub fn new(camera: &Camera3D, aspect: f32, light: &DirectionalLight) -> Self {
        Self {
            view_proj: camera.view_projection(aspect),
            camera_pos: [camera.eye[0], camera.eye[1], camera.eye[2], 1.0],
            light_dir: [
                light.direction[0],
                light.direction[1],
                light.direction[2],
                0.0,
            ],
            light_color: [light.color[0], light.color[1], light.color[2], 1.0],
            ambient: [light.ambient[0], light.ambient[1], light.ambient[2], 1.0],
        }
    }
}

/// Per-object data (bind group 1).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct ObjectUniform {
    pub model: [[f32; 4]; 4],
    pub base_color: [f32; 4],
    /// `x` = specular exponent, `y` = specular strength.
    pub params: [f32; 4],
}

const _: () = assert!(core::mem::size_of::<ObjectUniform>() == 96);
const _: () = assert!(core::mem::align_of::<ObjectUniform>() == 16);

impl ObjectUniform {
    pub fn new(
        model: [[f32; 4]; 4],
        base_color: [f32; 4],
        specular_exponent: f32,
        specular_strength: f32,
    ) -> Self {
        Self {
            model,
            base_color,
            params: [specular_exponent, specular_strength, 0.0, 0.0],
        }
    }
}
