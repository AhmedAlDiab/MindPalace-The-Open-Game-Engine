//! Machine-readable budget stats for `mp bake mesh --stats`.

use serde::Serialize;

/// Per-LOD geometry and byte-budget breakdown.
#[derive(Clone, Debug, Serialize)]
pub struct LodStats {
    pub level: u8,
    pub vertices: usize,
    pub triangles: usize,
    pub bytes: usize,
    pub screen_error: f32,
}

/// Skeletal skinning budget summary.
#[derive(Clone, Debug, Default, Serialize)]
pub struct SkinStats {
    pub joints: usize,
    pub skinned_vertices: usize,
    pub bytes: usize,
}

/// Morph-target delta budget summary.
#[derive(Clone, Debug, Default, Serialize)]
pub struct MorphStats {
    pub targets: usize,
    pub bytes: usize,
}

/// Animation clip/channel/keyframe budget summary.
#[derive(Clone, Debug, Default, Serialize)]
pub struct AnimStats {
    pub clips: usize,
    pub channels: usize,
    pub keyframes: usize,
    pub bytes: usize,
}

/// Packed texture budget summary.
#[derive(Clone, Debug, Serialize)]
pub struct TextureStats {
    pub path: String,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub mips: u32,
    pub bytes: usize,
}

/// Full `mp bake mesh --stats` report (stays well inside the 32 KB CLI cap).
#[derive(Clone, Debug, Serialize)]
pub struct MeshBakeStats {
    pub format: String,
    pub raw_bytes: usize,
    pub baked_bytes: usize,
    pub compression_ratio: f32,
    pub lods: Vec<LodStats>,
    pub skin: SkinStats,
    pub morphs: MorphStats,
    pub animations: AnimStats,
    pub textures: Vec<TextureStats>,
    pub digest: String,
}

impl MeshBakeStats {
    /// Compute compression ratio (`raw_bytes / baked_bytes`, or `1.0` if empty).
    pub fn ratio(raw_bytes: usize, baked_bytes: usize) -> f32 {
        if baked_bytes == 0 {
            1.0
        } else {
            raw_bytes as f32 / baked_bytes as f32
        }
    }
}
