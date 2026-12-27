//! Machine-readable budget stats for `mp bake mesh --stats`.

use serde::Serialize;

/// Per-LOD geometry and byte-budget breakdown.
#[derive(Clone, Debug, Serialize)]
pub struct LodStats {
    /// Level.
    pub level: u8,
    /// Vertices.
    pub vertices: usize,
    /// Triangles.
    pub triangles: usize,
    /// Bytes.
    pub bytes: usize,
    /// Screen error.
    pub screen_error: f32,
}

/// Skeletal skinning budget summary.
#[derive(Clone, Debug, Default, Serialize)]
pub struct SkinStats {
    /// Joints.
    pub joints: usize,
    /// Skinned vertices.
    pub skinned_vertices: usize,
    /// Bytes.
    pub bytes: usize,
}

/// Morph-target delta budget summary.
#[derive(Clone, Debug, Default, Serialize)]
pub struct MorphStats {
    /// Targets.
    pub targets: usize,
    /// Bytes.
    pub bytes: usize,
}

/// Animation clip/channel/keyframe budget summary.
#[derive(Clone, Debug, Default, Serialize)]
pub struct AnimStats {
    /// Clips.
    pub clips: usize,
    /// Channels.
    pub channels: usize,
    /// Keyframes.
    pub keyframes: usize,
    /// Bytes.
    pub bytes: usize,
}

/// Packed texture budget summary.
#[derive(Clone, Debug, Serialize)]
pub struct TextureStats {
    /// Path.
    pub path: String,
    /// Format.
    pub format: String,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Mips.
    pub mips: u32,
    /// Bytes.
    pub bytes: usize,
}

/// Full `mp bake mesh --stats` report (stays well inside the 32 KB CLI cap).
#[derive(Clone, Debug, Serialize)]
pub struct MeshBakeStats {
    /// Format.
    pub format: String,
    /// Raw in bytes.
    pub raw_bytes: usize,
    /// Baked in bytes.
    pub baked_bytes: usize,
    /// Compression ratio.
    pub compression_ratio: f32,
    /// Levels of detail.
    pub lods: Vec<LodStats>,
    /// Skin.
    pub skin: SkinStats,
    /// Morphs.
    pub morphs: MorphStats,
    /// Animations.
    pub animations: AnimStats,
    /// Textures.
    pub textures: Vec<TextureStats>,
    /// Digest.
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
