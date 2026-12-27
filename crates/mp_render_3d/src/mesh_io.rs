//! Compact binary `MPM1` mesh loader for runtime and Android builds.
//!
//! No glTF or JSON parser is linked into `mp_render_3d`: the host-only
//! `mp bake mesh` command converts `.glb`/`.gltf` assets into `MPM1` bytes.

use crate::mesh::{Mesh3D, Vertex3D};

/// 4-byte little-endian magic header for MindPalace binary meshes.
pub const MESH_MAGIC: [u8; 4] = *b"MPM1";
/// Supported `MPM1` format version.
pub const MESH_VERSION: u32 = 1;
/// Hard ceiling on vertices in a single `MPM1` mesh.
pub const MAX_MESH_VERTICES: u32 = 65_535;
/// Hard ceiling on indices in a single `MPM1` mesh.
pub const MAX_MESH_INDICES: u32 = 196_608;
/// Header size in bytes (`magic` + `version` + `vertex_count` + `index_count`).
pub const MESH_HEADER_BYTES: usize = 16;
/// Serialized byte size of one [`Vertex3D`].
pub const MESH_VERTEX_BYTES: usize = 36;
/// Serialized byte size of one `u32` triangle index.
pub const MESH_INDEX_BYTES: usize = 4;

/// Decoded CPU-side `MPM1` geometry ready for GPU upload.
#[derive(Clone, Debug, PartialEq)]
pub struct MeshData {
    /// Vertices.
    pub vertices: Vec<Vertex3D>,
    /// Indices.
    pub indices: Vec<u32>,
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| "mesh data truncated".to_owned())?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_f32_le(bytes: &[u8], offset: usize, label: &str) -> Result<f32, String> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| "mesh data truncated".to_owned())?;
    let value = f32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
    if !value.is_finite() {
        return Err(format!("mesh contains non-finite {label}"));
    }
    Ok(value)
}

/// Validate and decode binary `MPM1` bytes into vertices and `u32` indices.
pub fn parse_mesh_bytes(bytes: &[u8]) -> Result<MeshData, String> {
    if bytes.len() < MESH_HEADER_BYTES {
        return Err("mesh header truncated".to_owned());
    }
    if bytes[0..4] != MESH_MAGIC {
        return Err("invalid mesh magic (expected MPM1)".to_owned());
    }
    let version = read_u32_le(bytes, 4)?;
    if version != MESH_VERSION {
        return Err(format!("unsupported mesh version {version}"));
    }
    let vertex_count = read_u32_le(bytes, 8)?;
    let index_count = read_u32_le(bytes, 12)?;
    if vertex_count == 0 || index_count == 0 {
        return Err("mesh must contain non-zero vertices and indices".to_owned());
    }
    if vertex_count > MAX_MESH_VERTICES {
        return Err(format!(
            "mesh vertex count {vertex_count} exceeds limit {MAX_MESH_VERTICES}"
        ));
    }
    if index_count > MAX_MESH_INDICES {
        return Err(format!(
            "mesh index count {index_count} exceeds limit {MAX_MESH_INDICES}"
        ));
    }

    let v_bytes = (vertex_count as usize)
        .checked_mul(MESH_VERTEX_BYTES)
        .ok_or_else(|| "mesh vertex byte size overflow".to_owned())?;
    let i_bytes = (index_count as usize)
        .checked_mul(MESH_INDEX_BYTES)
        .ok_or_else(|| "mesh index byte size overflow".to_owned())?;
    let expected = MESH_HEADER_BYTES
        .checked_add(v_bytes)
        .and_then(|n| n.checked_add(i_bytes))
        .ok_or_else(|| "mesh total byte size overflow".to_owned())?;
    if bytes.len() != expected {
        return Err(format!(
            "mesh byte length {} does not match expected {expected}",
            bytes.len()
        ));
    }

    let mut vertices = Vec::with_capacity(vertex_count as usize);
    let mut off = MESH_HEADER_BYTES;
    for _ in 0..vertex_count {
        let position = [
            read_f32_le(bytes, off, "position")?,
            read_f32_le(bytes, off + 4, "position")?,
            read_f32_le(bytes, off + 8, "position")?,
        ];
        let normal = [
            read_f32_le(bytes, off + 12, "normal")?,
            read_f32_le(bytes, off + 16, "normal")?,
            read_f32_le(bytes, off + 20, "normal")?,
        ];
        let uv = [
            read_f32_le(bytes, off + 24, "uv")?,
            read_f32_le(bytes, off + 28, "uv")?,
        ];
        let color = [
            bytes[off + 32],
            bytes[off + 33],
            bytes[off + 34],
            bytes[off + 35],
        ];
        vertices.push(Vertex3D::with_color(position, normal, uv, color));
        off += MESH_VERTEX_BYTES;
    }

    let mut indices = Vec::with_capacity(index_count as usize);
    for _ in 0..index_count {
        let idx = read_u32_le(bytes, off)?;
        if idx >= vertex_count {
            return Err(format!(
                "mesh index {idx} out of bounds for {vertex_count} vertices"
            ));
        }
        indices.push(idx);
        off += MESH_INDEX_BYTES;
    }

    Ok(MeshData { vertices, indices })
}

/// Encode [`Vertex3D`] and `u32` indices into binary `MPM1` bytes.
pub fn encode_mesh_bytes(vertices: &[Vertex3D], indices: &[u32]) -> Result<Vec<u8>, String> {
    if vertices.is_empty() || indices.is_empty() {
        return Err("mesh must contain non-zero vertices and indices".to_owned());
    }
    let vcount = u32::try_from(vertices.len()).map_err(|_| "vertex count overflow".to_owned())?;
    let icount = u32::try_from(indices.len()).map_err(|_| "index count overflow".to_owned())?;
    if vcount > MAX_MESH_VERTICES {
        return Err(format!(
            "mesh vertex count {vcount} exceeds limit {MAX_MESH_VERTICES}"
        ));
    }
    if icount > MAX_MESH_INDICES {
        return Err(format!(
            "mesh index count {icount} exceeds limit {MAX_MESH_INDICES}"
        ));
    }
    let total = MESH_HEADER_BYTES + vertices.len() * MESH_VERTEX_BYTES + indices.len() * 4;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&MESH_MAGIC);
    out.extend_from_slice(&MESH_VERSION.to_le_bytes());
    out.extend_from_slice(&vcount.to_le_bytes());
    out.extend_from_slice(&icount.to_le_bytes());
    for v in vertices {
        for p in v.position {
            if !p.is_finite() {
                return Err("mesh contains non-finite position".to_owned());
            }
            out.extend_from_slice(&p.to_le_bytes());
        }
        for n in v.normal {
            if !n.is_finite() {
                return Err("mesh contains non-finite normal".to_owned());
            }
            out.extend_from_slice(&n.to_le_bytes());
        }
        for t in v.uv {
            if !t.is_finite() {
                return Err("mesh contains non-finite uv".to_owned());
            }
            out.extend_from_slice(&t.to_le_bytes());
        }
        out.extend_from_slice(&v.color);
    }
    for &idx in indices {
        if idx >= vcount {
            return Err(format!(
                "mesh index {idx} out of bounds for {vcount} vertices"
            ));
        }
        out.extend_from_slice(&idx.to_le_bytes());
    }
    Ok(out)
}

/// Decode binary `MPM1` bytes and upload them directly to a [`Mesh3D`].
pub fn load_mesh_bytes(
    backend: &mut dyn mp_render::GpuBackend,
    bytes: &[u8],
) -> Result<Mesh3D, String> {
    let data = parse_mesh_bytes(bytes)?;
    Ok(Mesh3D::from_raw(backend, &data.vertices, &data.indices))
}
