//! Shared types and matrix helpers for Obsidian Sanctum.

use mp_render_3d::MaterialId;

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

pub struct SanctumMaterials {
    pub masonry: MaterialId,
    pub slate: MaterialId,
    pub obsidian_stone: MaterialId,
    pub iron: MaterialId,
    pub bronze: MaterialId,
    pub gold_trim: MaterialId,
    pub crystal: MaterialId,
    pub rune_emissive: MaterialId,
    pub energy_ring: MaterialId,
    pub ember_bed: MaterialId,
    pub flame: MaterialId,
    pub flame_outer: MaterialId,
    pub steel: MaterialId,
    pub obsidian_armor: MaterialId,
    pub cloak: MaterialId,
    pub blade_glow: MaterialId,
    pub sentinel_eye: MaterialId,
}
