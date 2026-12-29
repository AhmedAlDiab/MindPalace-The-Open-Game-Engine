//! Materials and shared transform helpers for Aegis Protocol.

use mp_render_3d::{MaterialDesc3D, MaterialId, PassKind3D, Renderer3D};

use super::textures::AegisTextures;

pub const IDENTITY: [[f32; 4]; 4] = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

pub fn mat_trs(pos: [f32; 3], scale: [f32; 3]) -> [[f32; 4]; 4] {
    [
        [scale[0], 0.0, 0.0, 0.0],
        [0.0, scale[1], 0.0, 0.0],
        [0.0, 0.0, scale[2], 0.0],
        [pos[0], pos[1], pos[2], 1.0],
    ]
}

pub struct AegisMaterials {
    pub concrete: MaterialId,
    pub deck_dark: MaterialId,
    pub hazard: MaterialId,
    pub crate_mat: MaterialId,
    pub cobalt: MaterialId,
    pub obsidian: MaterialId,
    pub steel: MaterialId,
    pub conduit_cyan: MaterialId,
    pub glow_cyan: MaterialId,
    pub glow_crimson: MaterialId,
    pub holo_move: MaterialId,
    pub holo_threat: MaterialId,
}

impl AegisMaterials {
    pub fn build(
        r3d: &mut Renderer3D,
        b: &mut mp_render::WgpuBackend,
        t: &AegisTextures,
    ) -> Result<Self, String> {
        let s = t.sampler;
        let mk = |r: &mut Renderer3D, b: &mut mp_render::WgpuBackend, d: MaterialDesc3D| {
            r.create_material(b, d)
        };
        Ok(Self {
            concrete: mk(
                r3d,
                b,
                MaterialDesc3D {
                    base_color: [0.84, 0.88, 0.96, 1.0],
                    specular_exponent: 24.0,
                    specular_strength: 0.25,
                    base_color_texture: Some((t.concrete, s)),
                    ..Default::default()
                },
            )?,
            deck_dark: mk(
                r3d,
                b,
                MaterialDesc3D {
                    base_color: [0.32, 0.36, 0.44, 1.0],
                    specular_exponent: 32.0,
                    specular_strength: 0.42,
                    base_color_texture: Some((t.concrete, s)),
                    ..Default::default()
                },
            )?,
            hazard: mk(
                r3d,
                b,
                MaterialDesc3D {
                    base_color: [1.0, 0.96, 0.90, 1.0],
                    specular_exponent: 20.0,
                    specular_strength: 0.20,
                    base_color_texture: Some((t.hazard, s)),
                    ..Default::default()
                },
            )?,
            crate_mat: mk(
                r3d,
                b,
                MaterialDesc3D {
                    base_color: [0.92, 0.94, 0.88, 1.0],
                    specular_exponent: 16.0,
                    specular_strength: 0.18,
                    base_color_texture: Some((t.crate_tex, s)),
                    ..Default::default()
                },
            )?,
            cobalt: mk(
                r3d,
                b,
                MaterialDesc3D {
                    base_color: [1.0, 1.0, 1.05, 1.0],
                    specular_exponent: 58.0,
                    specular_strength: 0.78,
                    base_color_texture: Some((t.cobalt, s)),
                    ..Default::default()
                },
            )?,
            obsidian: mk(
                r3d,
                b,
                MaterialDesc3D {
                    base_color: [1.0, 1.0, 1.0, 1.0],
                    specular_exponent: 64.0,
                    specular_strength: 0.88,
                    base_color_texture: Some((t.obsidian, s)),
                    ..Default::default()
                },
            )?,
            steel: mk(
                r3d,
                b,
                MaterialDesc3D {
                    base_color: [0.58, 0.62, 0.70, 1.0],
                    specular_exponent: 48.0,
                    specular_strength: 0.65,
                    base_color_texture: Some((t.concrete, s)),
                    ..Default::default()
                },
            )?,
            conduit_cyan: mk(
                r3d,
                b,
                MaterialDesc3D {
                    base_color: [0.45, 3.8, 5.2, 1.0],
                    specular_strength: 0.0,
                    cast_shadows: false,
                    receive_shadows: false,
                    ..Default::default()
                },
            )?,
            glow_cyan: mk(
                r3d,
                b,
                MaterialDesc3D {
                    base_color: [1.2, 6.2, 9.2, 1.0],
                    specular_strength: 0.0,
                    cast_shadows: false,
                    receive_shadows: false,
                    ..Default::default()
                },
            )?,
            glow_crimson: mk(
                r3d,
                b,
                MaterialDesc3D {
                    base_color: [8.8, 1.0, 0.55, 1.0],
                    specular_strength: 0.0,
                    cast_shadows: false,
                    receive_shadows: false,
                    ..Default::default()
                },
            )?,
            holo_move: mk(
                r3d,
                b,
                MaterialDesc3D {
                    base_color: [0.16, 2.2, 3.0, 0.52],
                    specular_strength: 0.0,
                    pass: PassKind3D::Transparent,
                    double_sided: true,
                    cast_shadows: false,
                    receive_shadows: false,
                    base_color_texture: Some((t.holo_tile, s)),
                    ..Default::default()
                },
            )?,
            holo_threat: mk(
                r3d,
                b,
                MaterialDesc3D {
                    base_color: [3.0, 0.36, 0.24, 0.58],
                    specular_strength: 0.0,
                    pass: PassKind3D::Transparent,
                    double_sided: true,
                    cast_shadows: false,
                    receive_shadows: false,
                    base_color_texture: Some((t.holo_tile, s)),
                    ..Default::default()
                },
            )?,
        })
    }
}
