//! Material construction for Obsidian Sanctum.

use mp_render_3d::{MaterialDesc3D, PassKind3D, Renderer3D};

use super::mod_types::SanctumMaterials;
use super::textures::SanctumTextures;

pub fn create_materials(
    r3d: &mut Renderer3D,
    backend: &mut mp_render::WgpuBackend,
    t: &SanctumTextures,
) -> Result<SanctumMaterials, String> {
    let s = t.sampler;
    let mk = |r: &mut Renderer3D, b: &mut mp_render::WgpuBackend, d: MaterialDesc3D| {
        r.create_material(b, d)
    };
    Ok(SanctumMaterials {
        masonry: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [0.82, 0.85, 0.94, 1.0],
                specular_exponent: 18.0,
                specular_strength: 0.22,
                base_color_texture: Some((t.masonry, s)),
                ..Default::default()
            },
        )?,
        slate: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [0.86, 0.90, 0.98, 1.0],
                specular_exponent: 42.0,
                specular_strength: 0.58,
                base_color_texture: Some((t.slate_floor, s)),
                ..Default::default()
            },
        )?,
        obsidian_stone: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [0.16, 0.19, 0.28, 1.0],
                specular_exponent: 58.0,
                specular_strength: 0.68,
                base_color_texture: Some((t.slate_floor, s)),
                ..Default::default()
            },
        )?,
        iron: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [0.17, 0.18, 0.22, 1.0],
                specular_exponent: 48.0,
                specular_strength: 0.72,
                base_color_texture: Some((t.armor, s)),
                ..Default::default()
            },
        )?,
        bronze: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [0.76, 0.56, 0.34, 1.0],
                specular_exponent: 68.0,
                specular_strength: 0.95,
                base_color_texture: Some((t.bronze, s)),
                ..Default::default()
            },
        )?,
        gold_trim: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [1.0, 0.78, 0.36, 1.0],
                specular_exponent: 92.0,
                specular_strength: 1.15,
                base_color_texture: Some((t.bronze, s)),
                ..Default::default()
            },
        )?,
        crystal: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [1.8, 5.2, 6.8, 1.0],
                specular_exponent: 96.0,
                specular_strength: 1.2,
                receive_shadows: false,
                base_color_texture: Some((t.crystal, s)),
                ..Default::default()
            },
        )?,
        rune_emissive: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [0.8, 4.8, 6.5, 1.0],
                specular_strength: 0.0,
                cast_shadows: false,
                receive_shadows: false,
                base_color_texture: Some((t.crystal, s)),
                ..Default::default()
            },
        )?,
        energy_ring: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [0.35, 2.6, 3.4, 0.42],
                specular_strength: 0.4,
                pass: PassKind3D::Transparent,
                double_sided: true,
                cast_shadows: false,
                receive_shadows: false,
                base_color_texture: Some((t.crystal, s)),
                ..Default::default()
            },
        )?,
        ember_bed: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [3.2, 0.52, 0.08, 1.0],
                specular_strength: 0.0,
                cast_shadows: false,
                receive_shadows: false,
                ..Default::default()
            },
        )?,
        flame: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [5.5, 3.8, 1.15, 1.0],
                specular_strength: 0.0,
                double_sided: true,
                cast_shadows: false,
                receive_shadows: false,
                ..Default::default()
            },
        )?,
        flame_outer: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [3.8, 0.92, 0.08, 0.72],
                specular_strength: 0.0,
                pass: PassKind3D::Transparent,
                double_sided: true,
                cast_shadows: false,
                receive_shadows: false,
                ..Default::default()
            },
        )?,
        steel: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [0.48, 0.54, 0.66, 1.0],
                specular_exponent: 82.0,
                specular_strength: 1.10,
                base_color_texture: Some((t.armor, s)),
                ..Default::default()
            },
        )?,
        obsidian_armor: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [0.22, 0.25, 0.34, 1.0],
                specular_exponent: 68.0,
                specular_strength: 0.95,
                base_color_texture: Some((t.armor, s)),
                ..Default::default()
            },
        )?,
        cloak: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [0.76, 0.08, 0.13, 1.0],
                specular_exponent: 12.0,
                specular_strength: 0.16,
                double_sided: true,
                base_color_texture: Some((t.fabric, s)),
                ..Default::default()
            },
        )?,
        blade_glow: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [2.2, 8.6, 11.0, 1.0],
                specular_strength: 0.0,
                cast_shadows: false,
                receive_shadows: false,
                base_color_texture: Some((t.crystal, s)),
                ..Default::default()
            },
        )?,
        sentinel_eye: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [12.0, 2.4, 0.5, 1.0],
                specular_strength: 0.0,
                cast_shadows: false,
                receive_shadows: false,
                ..Default::default()
            },
        )?,
    })
}
