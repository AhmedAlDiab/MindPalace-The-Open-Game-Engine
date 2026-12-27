use bytemuck::{Pod, Zeroable};

use crate::camera::Camera3D;

/// A single directional light plus flat ambient term.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DirectionalLight {
    /// Direction the light travels (normalised by [`DirectionalLight::new`]).
    pub direction: [f32; 3],
    /// Color.
    pub color: [f32; 3],
    /// Ambient.
    pub ambient: [f32; 3],
}

impl DirectionalLight {
    /// Create a new instance.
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
    /// View proj.
    pub view_proj: [[f32; 4]; 4],
    /// Camera position.
    pub camera_pos: [f32; 4],
    /// Light direction.
    pub light_dir: [f32; 4],
    /// Light color.
    pub light_color: [f32; 4],
    /// Ambient.
    pub ambient: [f32; 4],
}

const _: () = assert!(core::mem::size_of::<SceneUniform>() == 128);
const _: () = assert!(core::mem::align_of::<SceneUniform>() == 16);

impl SceneUniform {
    /// Create a new instance.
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

/// Inverse-transpose of `model`'s upper-left 3x3, stored column-major as
/// three `vec4` columns (row 3 unused). Falls back to the cofactor matrix for
/// rank-2 degenerate scales, to identity for rank <= 1, and to identity for
/// non-finite input.
pub fn normal_matrix_from_model(model: [[f32; 4]; 4]) -> [[f32; 4]; 3] {
    // `model` is column-major (`m[col][row]`); read the linear part row-major
    // so the cofactor formulas below match textbook notation.
    let a00 = model[0][0];
    let a01 = model[1][0];
    let a02 = model[2][0];
    let a10 = model[0][1];
    let a11 = model[1][1];
    let a12 = model[2][1];
    let a20 = model[0][2];
    let a21 = model[1][2];
    let a22 = model[2][2];

    let c00 = a11 * a22 - a12 * a21;
    let c01 = a12 * a20 - a10 * a22;
    let c02 = a10 * a21 - a11 * a20;
    let c10 = a02 * a21 - a01 * a22;
    let c11 = a00 * a22 - a02 * a20;
    let c12 = a01 * a20 - a00 * a21;
    let c20 = a01 * a12 - a02 * a11;
    let c21 = a02 * a10 - a00 * a12;
    let c22 = a00 * a11 - a01 * a10;

    let det = a00 * c00 + a01 * c01 + a02 * c02;

    if det.is_finite() && det.abs() > 1e-12 {
        let inv = 1.0 / det;
        let cols = [
            [c00 * inv, c10 * inv, c20 * inv, 0.0],
            [c01 * inv, c11 * inv, c21 * inv, 0.0],
            [c02 * inv, c12 * inv, c22 * inv, 0.0],
        ];
        if cols.iter().flatten().all(|value| value.is_finite()) {
            return cols;
        }
    }

    // Rank-2 (or lower) scale: the cofactor matrix keeps the surviving axes.
    let cof = [
        [c00, c10, c20, 0.0],
        [c01, c11, c21, 0.0],
        [c02, c12, c22, 0.0],
    ];
    let all_finite = cof.iter().flatten().all(|value| value.is_finite());
    let any_nonzero = cof.iter().flatten().any(|value| *value != 0.0);
    if all_finite && any_nonzero {
        return cof;
    }

    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ]
}

/// Per-object data (bind group 1).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct ObjectUniform {
    /// Model.
    pub model: [[f32; 4]; 4],
    /// Inverse-transpose of `model`'s rotation/scale (see
    /// [`normal_matrix_from_model`]), as three column-major `vec4` columns.
    pub normal_matrix: [[f32; 4]; 3],
    /// Base color.
    pub base_color: [f32; 4],
    /// `x` = specular exponent, `y` = specular strength.
    pub params: [f32; 4],
}

const _: () = assert!(core::mem::size_of::<ObjectUniform>() == 144);
const _: () = assert!(core::mem::align_of::<ObjectUniform>() == 16);

impl ObjectUniform {
    /// Create a new instance.
    pub fn new(
        model: [[f32; 4]; 4],
        base_color: [f32; 4],
        specular_exponent: f32,
        specular_strength: f32,
    ) -> Self {
        Self {
            model,
            normal_matrix: normal_matrix_from_model(model),
            base_color,
            params: [specular_exponent, specular_strength, 0.0, 0.0],
        }
    }

    /// Set `model` and recompute [`Self::normal_matrix`] so they stay in sync.
    pub fn set_model(&mut self, model: [[f32; 4]; 4]) {
        self.model = model;
        self.normal_matrix = normal_matrix_from_model(model);
    }
}
