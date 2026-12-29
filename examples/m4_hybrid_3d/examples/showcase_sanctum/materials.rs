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
                base_color: [0.95, 0.96, 1.0, 1.0],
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
                base_color: [0.95, 0.97, 1.0, 1.0],
                specular_exponent: 38.0,
                specular_strength: 0.55,
                base_color_texture: Some((t.slate_floor, s)),
                ..Default::default()
            },
        )?,
        bronze: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [1.0, 0.92, 0.80, 1.0],
                specular_exponent: 64.0,
                specular_strength: 0.95,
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
        flame: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [4.2, 1.35, 0.16, 1.0],
                specular_strength: 0.0,
                cast_shadows: false,
                receive_shadows: false,
                ..Default::default()
            },
        )?,
        steel: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [0.95, 1.0, 1.08, 1.0],
                specular_exponent: 64.0,
                specular_strength: 0.90,
                base_color_texture: Some((t.armor, s)),
                ..Default::default()
            },
        )?,
        obsidian_armor: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [0.36, 0.39, 0.50, 1.0],
                specular_exponent: 52.0,
                specular_strength: 0.85,
                base_color_texture: Some((t.armor, s)),
                ..Default::default()
            },
        )?,
        cloak: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [0.88, 0.10, 0.15, 1.0],
                specular_exponent: 10.0,
                specular_strength: 0.12,
                base_color_texture: Some((t.fabric, s)),
                ..Default::default()
            },
        )?,
        blade_glow: mk(
            r3d,
            backend,
            MaterialDesc3D {
                base_color: [2.2, 8.2, 10.5, 1.0],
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
