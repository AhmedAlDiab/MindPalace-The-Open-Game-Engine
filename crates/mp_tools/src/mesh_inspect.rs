//! Pure-Rust `MPM2` binary mesh inspector and budget metrics.
//!
//! Validates header magic/version, LOD descriptors, section bounds, decoded
//! vertex/index streams, finite coordinates, index bounds, and degenerate
//! triangle counts without linking `wgpu` or any C++ runtime.

use meshoptimizer_rs::Workspace;
use meshoptimizer_rs::codec::{decode_index_buffer, decode_vertex_buffer};
use serde::Serialize;

use crate::bake_mesh::mpm2_encode::{
    FLAG_HAS_SKIN, FLAG_MESHOPT_COMPRESSED, MPM2_MAGIC, MPM2_VERSION,
};

/// Vertex stride in bytes for `MPM2` LOD vertex streams.
const MESH_VERTEX_BYTES: usize = 36;

/// Deterministic inspection report for a single `.mpm2` mesh binary.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Mpm2InspectReport {
    /// Container format tag (`"MPM2"`).
    pub format: String,
    /// Binary format version (`2`).
    pub version: u32,
    /// Total file size in bytes.
    pub byte_size: u64,
    /// Vertex count of LOD 0.
    pub vertex_count: u32,
    /// Index count of LOD 0.
    pub index_count: u32,
    /// Triangle count of LOD 0 (`index_count / 3`).
    pub triangle_count: u32,
    /// Number of LOD levels present in the container.
    pub lod_count: u32,
    /// Number of submeshes/primitives (`1` in `MPM2`).
    pub submesh_count: u32,
    /// Axis-aligned bounding box minimum `[x, y, z]`.
    pub aabb_min: [f32; 3],
    /// Axis-aligned bounding box maximum `[x, y, z]`.
    pub aabb_max: [f32; 3],
    /// Bounding sphere radius measured from the AABB center.
    pub bounding_sphere_radius: f32,
    /// Whether any vertex carries a non-zero normal.
    pub has_normals: bool,
    /// Whether any vertex carries a non-zero UV coordinate.
    pub has_uvs: bool,
    /// Whether tangent vectors are stored (`false` in `MPM2`).
    pub has_tangents: bool,
    /// Whether a skeletal skin section or flag is present.
    pub has_skinning: bool,
    /// Triangles with repeated vertex indices or near-zero area.
    pub degenerate_triangles: u32,
}

/// Inspect and validate an `MPM2` binary buffer, returning deterministic metrics.
pub fn inspect_mpm2_bytes(bytes: &[u8]) -> Result<Mpm2InspectReport, String> {
    if bytes.len() < 56 {
        return Err("MPM2 header truncated".to_owned());
    }
    if bytes[0..4] != MPM2_MAGIC {
        return Err("invalid mesh magic (expected MPM2)".to_owned());
    }
    let version = read_u32(bytes, 4)?;
    if version != MPM2_VERSION {
        return Err(format!("unsupported MPM2 version {version}"));
    }
    let flags = read_u32(bytes, 8)?;
    let lod_count = read_u32(bytes, 12)?;
    if lod_count == 0 {
        return Err("MPM2 contains zero LOD levels".to_owned());
    }
    let compressed = (flags & FLAG_MESHOPT_COMPRESSED) != 0;

    let skin_off = read_u32(bytes, 32)? as usize;
    let skin_len = read_u32(bytes, 36)? as usize;
    let morph_off = read_u32(bytes, 40)? as usize;
    let morph_len = read_u32(bytes, 44)? as usize;
    let anim_off = read_u32(bytes, 48)? as usize;
    let anim_len = read_u32(bytes, 52)? as usize;

    check_section_bounds(bytes.len(), skin_off, skin_len, "skin")?;
    check_section_bounds(bytes.len(), morph_off, morph_len, "morph")?;
    check_section_bounds(bytes.len(), anim_off, anim_len, "animation")?;

    let lod_table_end = 56usize
        .checked_add((lod_count as usize).saturating_mul(24))
        .ok_or_else(|| "MPM2 LOD table size overflow".to_owned())?;
    if bytes.len() < lod_table_end {
        return Err("MPM2 LOD table truncated".to_owned());
    }

    let mut lod0 = None;
    let mut off = 56usize;
    for i in 0..lod_count {
        let vc = read_u32(bytes, off)? as usize;
        let ic = read_u32(bytes, off + 4)? as usize;
        let _err = read_f32(bytes, off + 8)?;
        let v_off = read_u32(bytes, off + 12)? as usize;
        let v_len = read_u32(bytes, off + 16)? as usize;
        let i_len = read_u32(bytes, off + 20)? as usize;
        off += 24;

        let v_end = v_off
            .checked_add(v_len)
            .ok_or_else(|| "MPM2 vertex stream offset overflow".to_owned())?;
        let i_end = v_end
            .checked_add(i_len)
            .ok_or_else(|| "MPM2 index stream offset overflow".to_owned())?;
        if i_end > bytes.len() {
            return Err(format!("MPM2 LOD {i} stream out of bounds"));
        }
        if i == 0 {
            lod0 = Some((vc, ic, &bytes[v_off..v_end], &bytes[v_end..i_end]));
        }
    }

    let (vc, ic, v_slice, i_slice) = lod0.ok_or_else(|| "MPM2 missing LOD 0".to_owned())?;
    if !ic.is_multiple_of(3) {
        return Err(format!("MPM2 index count {ic} is not divisible by 3"));
    }

    let mut workspace = Workspace::default();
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

    if raw_v.len() != vc * MESH_VERTEX_BYTES {
        return Err("MPM2 decoded vertex buffer length mismatch".to_owned());
    }
    if raw_i.len() != ic * 4 {
        return Err("MPM2 decoded index buffer length mismatch".to_owned());
    }

    let mut positions = Vec::with_capacity(vc);
    let mut aabb_min = [f32::INFINITY; 3];
    let mut aabb_max = [f32::NEG_INFINITY; 3];
    let mut has_normals = false;
    let mut has_uvs = false;

    for i in 0..vc {
        let b = i * MESH_VERTEX_BYTES;
        let p = [
            read_f32(&raw_v, b)?,
            read_f32(&raw_v, b + 4)?,
            read_f32(&raw_v, b + 8)?,
        ];
        let n = [
            read_f32(&raw_v, b + 12)?,
            read_f32(&raw_v, b + 16)?,
            read_f32(&raw_v, b + 20)?,
        ];
        let uv = [read_f32(&raw_v, b + 24)?, read_f32(&raw_v, b + 28)?];
        for c in 0..3 {
            if !p[c].is_finite() {
                return Err(format!("non-finite vertex position at index {i}"));
            }
            if !n[c].is_finite() {
                return Err(format!("non-finite vertex normal at index {i}"));
            }
            aabb_min[c] = aabb_min[c].min(p[c]);
            aabb_max[c] = aabb_max[c].max(p[c]);
        }
        if !uv[0].is_finite() || !uv[1].is_finite() {
            return Err(format!("non-finite vertex UV at index {i}"));
        }
        if n[0] != 0.0 || n[1] != 0.0 || n[2] != 0.0 {
            has_normals = true;
        }
        if uv[0] != 0.0 || uv[1] != 0.0 {
            has_uvs = true;
        }
        positions.push(p);
    }

    if vc == 0 {
        aabb_min = [0.0; 3];
        aabb_max = [0.0; 3];
    }
    let center = [
        0.5 * (aabb_min[0] + aabb_max[0]),
        0.5 * (aabb_min[1] + aabb_max[1]),
        0.5 * (aabb_min[2] + aabb_max[2]),
    ];
    let mut max_r2 = 0.0f32;
    for p in &positions {
        let dx = p[0] - center[0];
        let dy = p[1] - center[1];
        let dz = p[2] - center[2];
        max_r2 = max_r2.max(dx * dx + dy * dy + dz * dz);
    }

    let mut degenerate_triangles = 0u32;
    for t in 0..(ic / 3) {
        let i0 = read_u32(&raw_i, t * 12)? as usize;
        let i1 = read_u32(&raw_i, t * 12 + 4)? as usize;
        let i2 = read_u32(&raw_i, t * 12 + 8)? as usize;
        if i0 >= vc || i1 >= vc || i2 >= vc {
            return Err(format!("index out of bounds at triangle {t}"));
        }
        if i0 == i1 || i1 == i2 || i2 == i0 {
            degenerate_triangles += 1;
            continue;
        }
        let p0 = positions[i0];
        let p1 = positions[i1];
        let p2 = positions[i2];
        let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
        let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
        let cx = e1[1] * e2[2] - e1[2] * e2[1];
        let cy = e1[2] * e2[0] - e1[0] * e2[2];
        let cz = e1[0] * e2[1] - e1[1] * e2[0];
        if cx * cx + cy * cy + cz * cz <= 1e-12 {
            degenerate_triangles += 1;
        }
    }

    Ok(Mpm2InspectReport {
        format: "MPM2".to_owned(),
        version,
        byte_size: bytes.len() as u64,
        vertex_count: vc as u32,
        index_count: ic as u32,
        triangle_count: (ic / 3) as u32,
        lod_count,
        submesh_count: 1,
        aabb_min,
        aabb_max,
        bounding_sphere_radius: max_r2.sqrt(),
        has_normals,
        has_uvs,
        has_tangents: false,
        has_skinning: (flags & FLAG_HAS_SKIN) != 0 || skin_len > 0,
        degenerate_triangles,
    })
}

fn check_section_bounds(total: usize, off: usize, len: usize, label: &str) -> Result<(), String> {
    if len == 0 {
        return Ok(());
    }
    let end = off
        .checked_add(len)
        .ok_or_else(|| format!("MPM2 {label} section offset overflow"))?;
    if end > total {
        return Err(format!("MPM2 {label} section out of bounds"));
    }
    Ok(())
}

fn read_u32(bytes: &[u8], off: usize) -> Result<u32, String> {
    let slice = bytes
        .get(off..off + 4)
        .ok_or_else(|| "MPM2 unexpected EOF".to_owned())?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_f32(bytes: &[u8], off: usize) -> Result<f32, String> {
    Ok(f32::from_bits(read_u32(bytes, off)?))
}

#[cfg(test)]
#[path = "mesh_inspect_tests.rs"]
mod tests;
