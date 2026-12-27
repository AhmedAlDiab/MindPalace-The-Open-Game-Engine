//! Pure-Rust `MPM2` runtime loader wrapping `meshoptimizer-rs` decoding.
//!
//! Zero C++ dependencies; decodes `meshoptimizer-rs`-encoded vertex/index streams
//! and optional skin, morph-target, and animation clip sections.

use meshoptimizer_rs::Workspace;
use meshoptimizer_rs::codec::{decode_index_buffer, decode_vertex_buffer};

use crate::animation::AnimationClip3D;
use crate::mesh::Vertex3D;
use crate::mesh_io::{MESH_MAGIC, MESH_VERTEX_BYTES, parse_mesh_bytes};
use crate::morph::MorphTarget3D;
use crate::mpm2_sections::{parse_animations, parse_morphs, parse_skin, read_f32, read_u32};
use crate::skinning::{Skeleton3D, SkinVertex3D};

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

/// Decoded LOD level from an `MPM2` (or `MPM1`) asset.
#[derive(Clone, Debug, PartialEq)]
pub struct BakedLod3D {
    /// Vertices.
    pub vertices: Vec<Vertex3D>,
    /// Indices.
    pub indices: Vec<u32>,
    /// Screen error.
    pub screen_error: f32,
}

/// Complete decoded `MPM2` runtime asset.
#[derive(Clone, Debug, PartialEq)]
pub struct BakedAsset3D {
    /// Levels of detail.
    pub lods: Vec<BakedLod3D>,
    /// Skeleton.
    pub skeleton: Option<Skeleton3D>,
    /// Skin vertices.
    pub skin_vertices: Vec<SkinVertex3D>,
    /// Morph targets.
    pub morph_targets: Vec<MorphTarget3D>,
    /// Animations.
    pub animations: Vec<AnimationClip3D>,
}

/// Decode either `MPM2` or legacy `MPM1` bytes into a [`BakedAsset3D`].
pub fn parse_baked_asset_bytes(bytes: &[u8]) -> Result<BakedAsset3D, String> {
    if bytes.len() >= 4 && bytes[0..4] == MESH_MAGIC {
        let legacy = parse_mesh_bytes(bytes)?;
        return Ok(BakedAsset3D {
            lods: vec![BakedLod3D {
                vertices: legacy.vertices,
                indices: legacy.indices,
                screen_error: 0.0,
            }],
            skeleton: None,
            skin_vertices: Vec::new(),
            morph_targets: Vec::new(),
            animations: Vec::new(),
        });
    }
    if bytes.len() < 56 {
        return Err("MPM2 header truncated".to_owned());
    }
    if bytes[0..4] != MPM2_MAGIC {
        return Err("invalid mesh magic (expected MPM1 or MPM2)".to_owned());
    }
    let version = read_u32(bytes, 4)?;
    if version != MPM2_VERSION {
        return Err(format!("unsupported MPM2 version {version}"));
    }
    let flags = read_u32(bytes, 8)?;
    let lod_count = read_u32(bytes, 12)? as usize;
    let compressed = (flags & FLAG_MESHOPT_COMPRESSED) != 0;
    if lod_count == 0 {
        return Err("MPM2 contains zero LOD levels".to_owned());
    }

    let skin_off = read_u32(bytes, 32)? as usize;
    let skin_len = read_u32(bytes, 36)? as usize;
    let morph_off = read_u32(bytes, 40)? as usize;
    let morph_len = read_u32(bytes, 44)? as usize;
    let anim_off = read_u32(bytes, 48)? as usize;
    let anim_len = read_u32(bytes, 52)? as usize;

    let mut workspace = Workspace::default();
    let mut lods = Vec::with_capacity(lod_count);
    let mut off = 56usize;
    for _ in 0..lod_count {
        let vc = read_u32(bytes, off)? as usize;
        let ic = read_u32(bytes, off + 4)? as usize;
        let err = read_f32(bytes, off + 8)?;
        let v_off = read_u32(bytes, off + 12)? as usize;
        let v_len = read_u32(bytes, off + 16)? as usize;
        let i_len = read_u32(bytes, off + 20)? as usize;
        off += 24;

        let v_slice = bytes
            .get(v_off..v_off + v_len)
            .ok_or_else(|| "MPM2 vertex stream out of bounds".to_owned())?;
        let i_off = v_off + v_len;
        let i_slice = bytes
            .get(i_off..i_off + i_len)
            .ok_or_else(|| "MPM2 index stream out of bounds".to_owned())?;

        let raw_v = if compressed {
            decode_vertex_buffer(vc, MESH_VERTEX_BYTES, v_slice, &mut workspace)
                .map_err(|e| format!("meshoptimizer vertex decode failed: {e:?}"))?
        } else {
            v_slice.to_vec()
        };
        let raw_i = if compressed {
            decode_index_buffer(ic, 4, i_slice, &mut workspace)
                .map_err(|e| format!("meshoptimizer index decode failed: {e:?}"))?
        } else {
            i_slice.to_vec()
        };
        lods.push(BakedLod3D {
            vertices: decode_vertices(&raw_v, vc)?,
            indices: decode_indices(&raw_i, ic, vc)?,
            screen_error: err,
        });
    }

    let (skeleton, skin_vertices) = if skin_len > 0 {
        let s = bytes
            .get(skin_off..skin_off + skin_len)
            .ok_or_else(|| "MPM2 skin section out of bounds".to_owned())?;
        let (sk, sv) = parse_skin(s)?;
        (Some(sk), sv)
    } else {
        (None, Vec::new())
    };
    let morph_targets = if morph_len > 0 {
        let m = bytes
            .get(morph_off..morph_off + morph_len)
            .ok_or_else(|| "MPM2 morph section out of bounds".to_owned())?;
        parse_morphs(m)?
    } else {
        Vec::new()
    };
    let animations = if anim_len > 0 {
        let a = bytes
            .get(anim_off..anim_off + anim_len)
            .ok_or_else(|| "MPM2 animation section out of bounds".to_owned())?;
        parse_animations(a)?
    } else {
        Vec::new()
    };

    Ok(BakedAsset3D {
        lods,
        skeleton,
        skin_vertices,
        morph_targets,
        animations,
    })
}

fn decode_vertices(raw: &[u8], count: usize) -> Result<Vec<Vertex3D>, String> {
    if raw.len() != count * MESH_VERTEX_BYTES {
        return Err("decoded vertex buffer length mismatch".to_owned());
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let b = i * MESH_VERTEX_BYTES;
        let pos = [
            read_f32(raw, b)?,
            read_f32(raw, b + 4)?,
            read_f32(raw, b + 8)?,
        ];
        let norm = [
            read_f32(raw, b + 12)?,
            read_f32(raw, b + 16)?,
            read_f32(raw, b + 20)?,
        ];
        let uv = [read_f32(raw, b + 24)?, read_f32(raw, b + 28)?];
        let color = [raw[b + 32], raw[b + 33], raw[b + 34], raw[b + 35]];
        out.push(Vertex3D::with_color(pos, norm, uv, color));
    }
    Ok(out)
}

fn decode_indices(raw: &[u8], count: usize, vcount: usize) -> Result<Vec<u32>, String> {
    if raw.len() != count * 4 {
        return Err("decoded index buffer length mismatch".to_owned());
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let idx = read_u32(raw, i * 4)?;
        if idx as usize >= vcount {
            return Err("decoded index out of vertex bounds".to_owned());
        }
        out.push(idx);
    }
    Ok(out)
}
