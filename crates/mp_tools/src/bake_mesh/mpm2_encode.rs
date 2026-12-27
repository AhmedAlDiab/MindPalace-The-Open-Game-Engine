//! Deterministic little-endian `MPM2` binary encoder.
//!
//! Layout:
//! - 32-byte header: magic `"MPM2"`, version `2`, flags, lod_count, joint_count,
//!   morph_count, anim_clip_count, skin_offset, morph_offset, anim_offset (WAIT:
//!   offsets live in section table immediately after header so header stays 32 B).
//! - Section table (24 B): `skin_offset`, `morph_offset`, `anim_offset`,
//!   `skin_bytes`, `morph_bytes`, `anim_bytes` (`u32` each).
//! - LOD table: `lod_count` × 24 B descriptors followed by LOD payloads.
//! - Optional skin, morph, and animation payloads.

use super::optimize_lod::EncodedLod;

/// Mpm2 magic constant.
pub const MPM2_MAGIC: [u8; 4] = *b"MPM2";
/// Mpm2 version constant.
pub const MPM2_VERSION: u32 = 2;

/// Flag meshopt compressed constant.
pub const FLAG_MESHOPT_COMPRESSED: u32 = 1 << 0;
/// Flag has skin constant.
pub const FLAG_HAS_SKIN: u32 = 1 << 1;
/// Flag has morphs constant.
pub const FLAG_HAS_MORPHS: u32 = 1 << 2;
/// Flag has animations constant.
pub const FLAG_HAS_ANIMATIONS: u32 = 1 << 3;
/// Flag has levels of detail constant.
pub const FLAG_HAS_LODS: u32 = 1 << 4;

/// Joint definition written to the `MPM2` skin section.
#[derive(Clone, Debug)]
pub struct BakeJoint {
    /// Parent.
    pub parent: i16,
    /// Inverse bind.
    pub inverse_bind: [[f32; 4]; 4],
    /// Rest translation.
    pub rest_translation: [f32; 3],
    /// Rest rotation.
    pub rest_rotation: [f32; 4],
    /// Rest scale.
    pub rest_scale: [f32; 3],
}

/// Optional skeletal skin section payload.
#[derive(Clone, Debug, Default)]
pub struct BakeSkin {
    /// Joints.
    pub joints: Vec<BakeJoint>,
    /// Per-vertex joint indices (`[u16; 4]`) matching LOD 0 order.
    pub vertex_joints: Vec<[u16; 4]>,
    /// Per-vertex normalized weights (`[f32; 4]`) matching LOD 0 order.
    pub vertex_weights: Vec<[f32; 4]>,
}

/// One morph target holding per-vertex position and normal deltas.
#[derive(Clone, Debug, Default)]
pub struct BakeMorphTarget {
    /// Position deltas.
    pub position_deltas: Vec<[f32; 3]>,
    /// Normal deltas.
    pub normal_deltas: Vec<[f32; 3]>,
}

/// Channel target property for an animation track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum BakeChannelPath {
    /// Translation variant.
    Translation = 0,
    /// Rotation variant.
    Rotation = 1,
    /// Scale variant.
    Scale = 2,
    /// Morph weights variant.
    MorphWeights = 3,
}

/// Keyframe interpolation mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum BakeInterpolation {
    /// Step variant.
    Step = 0,
    /// Linear variant.
    Linear = 1,
    /// Cubic spline variant.
    CubicSpline = 2,
}

/// One animation channel.
#[derive(Clone, Debug)]
pub struct BakeAnimChannel {
    /// Target index.
    pub target_index: u16,
    /// Path.
    pub path: BakeChannelPath,
    /// Interpolation.
    pub interpolation: BakeInterpolation,
    /// Times.
    pub times: Vec<f32>,
    /// Flattened float values (`3` for T/S, `4` for R, `morph_count` for weights).
    pub values: Vec<f32>,
}

/// One animation clip.
#[derive(Clone, Debug)]
pub struct BakeAnimClip {
    /// Name.
    pub name: String,
    /// Duration in seconds.
    pub duration_secs: f32,
    /// Channels.
    pub channels: Vec<BakeAnimChannel>,
}

/// Encode all baked sections into deterministic `MPM2` bytes.
pub fn encode_mpm2(
    lods: &[EncodedLod],
    skin: Option<&BakeSkin>,
    morphs: &[BakeMorphTarget],
    animations: &[BakeAnimClip],
) -> Vec<u8> {
    let mut flags = 0u32;
    if lods.iter().any(|l| l.compressed) {
        flags |= FLAG_MESHOPT_COMPRESSED;
    }
    if lods.len() > 1 {
        flags |= FLAG_HAS_LODS;
    }
    if skin.is_some_and(|s| !s.joints.is_empty()) {
        flags |= FLAG_HAS_SKIN;
    }
    if !morphs.is_empty() {
        flags |= FLAG_HAS_MORPHS;
    }
    if !animations.is_empty() {
        flags |= FLAG_HAS_ANIMATIONS;
    }

    let header_and_table = 32usize + 24usize;
    let lod_table_len = lods.len() * 24;
    let mut payload = Vec::new();
    let mut lod_entries: Vec<(u32, u32, f32, u32, u32, u32, u32)> = Vec::with_capacity(lods.len());
    let payload_base = (header_and_table + lod_table_len) as u32;

    for lod in lods {
        let v_off = payload_base + payload.len() as u32;
        payload.extend_from_slice(&lod.vertex_bytes);
        let i_off = payload_base + payload.len() as u32;
        payload.extend_from_slice(&lod.index_bytes);
        lod_entries.push((
            lod.vertex_count,
            lod.index_count,
            lod.screen_error,
            v_off,
            lod.vertex_bytes.len() as u32,
            i_off,
            lod.index_bytes.len() as u32,
        ));
    }

    let skin_bytes = skin.map(encode_skin).unwrap_or_default();
    let morph_bytes = encode_morphs(morphs);
    let anim_bytes = encode_animations(animations);

    let skin_off = if skin_bytes.is_empty() {
        0
    } else {
        payload_base + payload.len() as u32
    };
    payload.extend_from_slice(&skin_bytes);
    let morph_off = if morph_bytes.is_empty() {
        0
    } else {
        payload_base + payload.len() as u32
    };
    payload.extend_from_slice(&morph_bytes);
    let anim_off = if anim_bytes.is_empty() {
        0
    } else {
        payload_base + payload.len() as u32
    };
    payload.extend_from_slice(&anim_bytes);

    let mut out = Vec::with_capacity(header_and_table + lod_table_len + payload.len());
    // 32-byte header
    out.extend_from_slice(&MPM2_MAGIC);
    out.extend_from_slice(&MPM2_VERSION.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&(lods.len() as u32).to_le_bytes());
    out.extend_from_slice(&(skin.map_or(0, |s| s.joints.len()) as u32).to_le_bytes());
    out.extend_from_slice(&(morphs.len() as u32).to_le_bytes());
    out.extend_from_slice(&(animations.len() as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // reserved
    // 24-byte section table
    out.extend_from_slice(&skin_off.to_le_bytes());
    out.extend_from_slice(&(skin_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&morph_off.to_le_bytes());
    out.extend_from_slice(&(morph_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&anim_off.to_le_bytes());
    out.extend_from_slice(&(anim_bytes.len() as u32).to_le_bytes());
    // LOD table (24 B each) — wait: 7 fields = 28 B, adjust header math cleanly?
    // Store v_off, v_len, i_off, i_len, vcount, icount, screen_error?
    // Pack v_count:u32, i_count:u32, err:f32, v_off:u32, v_len:u32, i_len:u32 (i_off = v_off + v_len).
    for (vc, ic, err, v_off, v_len, _i_off, i_len) in lod_entries {
        out.extend_from_slice(&vc.to_le_bytes());
        out.extend_from_slice(&ic.to_le_bytes());
        out.extend_from_slice(&err.to_le_bytes());
        out.extend_from_slice(&v_off.to_le_bytes());
        out.extend_from_slice(&v_len.to_le_bytes());
        out.extend_from_slice(&i_len.to_le_bytes());
    }
    out.extend_from_slice(&payload);
    out
}

fn encode_skin(skin: &BakeSkin) -> Vec<u8> {
    if skin.joints.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    out.extend_from_slice(&(skin.joints.len() as u32).to_le_bytes());
    out.extend_from_slice(&(skin.vertex_joints.len() as u32).to_le_bytes());
    for j in &skin.joints {
        out.extend_from_slice(&j.parent.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        for col in j.inverse_bind {
            for f in col {
                out.extend_from_slice(&f.to_le_bytes());
            }
        }
        for f in j.rest_translation {
            out.extend_from_slice(&f.to_le_bytes());
        }
        for f in j.rest_rotation {
            out.extend_from_slice(&f.to_le_bytes());
        }
        for f in j.rest_scale {
            out.extend_from_slice(&f.to_le_bytes());
        }
    }
    for j in &skin.vertex_joints {
        for idx in j {
            out.extend_from_slice(&idx.to_le_bytes());
        }
    }
    for w in &skin.vertex_weights {
        for f in w {
            out.extend_from_slice(&f.to_le_bytes());
        }
    }
    out
}

fn encode_morphs(morphs: &[BakeMorphTarget]) -> Vec<u8> {
    if morphs.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    out.extend_from_slice(&(morphs.len() as u32).to_le_bytes());
    let vcount = morphs[0].position_deltas.len() as u32;
    out.extend_from_slice(&vcount.to_le_bytes());
    for m in morphs {
        for p in &m.position_deltas {
            for f in p {
                out.extend_from_slice(&f.to_le_bytes());
            }
        }
        for n in &m.normal_deltas {
            for f in n {
                out.extend_from_slice(&f.to_le_bytes());
            }
        }
    }
    out
}

fn encode_animations(clips: &[BakeAnimClip]) -> Vec<u8> {
    if clips.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    out.extend_from_slice(&(clips.len() as u32).to_le_bytes());
    for clip in clips {
        let name = clip.name.as_bytes();
        out.extend_from_slice(&(name.len() as u32).to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(&clip.duration_secs.to_le_bytes());
        out.extend_from_slice(&(clip.channels.len() as u32).to_le_bytes());
        for ch in &clip.channels {
            out.extend_from_slice(&ch.target_index.to_le_bytes());
            out.push(ch.path as u8);
            out.push(ch.interpolation as u8);
            out.extend_from_slice(&(ch.times.len() as u32).to_le_bytes());
            out.extend_from_slice(&(ch.values.len() as u32).to_le_bytes());
            for t in &ch.times {
                out.extend_from_slice(&t.to_le_bytes());
            }
            for v in &ch.values {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    out
}
