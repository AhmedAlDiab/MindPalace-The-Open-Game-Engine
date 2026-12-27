//! `meshoptimizer-rs` wrapper for vertex cache, overdraw, fetch optimization,
//! LOD simplification, and compressed vertex/index stream encoding.

use meshoptimizer_rs::codec::{
    IndexEncoding, VertexEncoding, encode_index_buffer, encode_vertex_buffer,
};
use meshoptimizer_rs::{
    Positions, SimplifyOptions, SimplifySettings, VertexStream, Workspace, optimize_overdraw,
    optimize_vertex_cache, optimize_vertex_fetch, optimize_vertex_fetch_remap, remap_index_buffer,
    remap_vertex_buffer, simplify,
};

/// Maximum LOD levels generated per baked mesh (`LOD 0..=3`).
pub const MAX_LOD_LEVELS: usize = 4;
/// Byte stride of one packed `Vertex3D` (pos + normal + uv + packed RGBA color).
pub const VERTEX_STRIDE_BYTES: usize = 36;
/// Minimum triangle count before generating simplified LOD levels.
const MIN_LOD_TRIANGLES: usize = 64;
/// Target triangle ratio for each LOD level relative to LOD 0.
const LOD_RATIOS: [f32; MAX_LOD_LEVELS] = [1.0, 0.5, 0.25, 0.125];

/// One optimized and encoded LOD level ready for `MPM2` serialization.
#[derive(Clone, Debug)]
pub struct EncodedLod {
    /// Level.
    pub level: u8,
    /// Vertex count.
    pub vertex_count: u32,
    /// Index count.
    pub index_count: u32,
    /// Screen error.
    pub screen_error: f32,
    /// Vertex in bytes.
    pub vertex_bytes: Vec<u8>,
    /// Index in bytes.
    pub index_bytes: Vec<u8>,
    /// Whether compressed is enabled.
    pub compressed: bool,
}

/// Optimize vertices/indices for GPU cache + overdraw + fetch, generate up to
/// `max_lods` simplified levels, and encode each stream with `meshoptimizer-rs`.
pub fn build_optimized_lods(
    positions: &[[f32; 3]],
    packed_vertices: &[u8],
    indices: &[u32],
    max_lods: u8,
    compress: bool,
) -> Result<(Vec<EncodedLod>, Vec<u32>), String> {
    let mut workspace = Workspace::default();
    let vcount = positions.len();
    let stride = VERTEX_STRIDE_BYTES;
    if packed_vertices.len() != vcount * stride {
        return Err("packed vertex buffer length does not match vertex count".to_owned());
    }

    // Optimize LOD 0: cache -> overdraw -> fetch (keeping remap table for skin/morphs).
    let cached = optimize_vertex_cache(indices, vcount, &mut workspace)
        .map_err(|e| format!("meshoptimizer vertex cache optimization failed: {e:?}"))?;
    let overdrawn = optimize_overdraw(
        &cached,
        Positions::from_packed(positions),
        1.05,
        &mut workspace,
    )
    .map_err(|e| format!("meshoptimizer overdraw optimization failed: {e:?}"))?;
    let remap_res = optimize_vertex_fetch_remap(&overdrawn, vcount, &mut workspace)
        .map_err(|e| format!("meshoptimizer vertex fetch remap failed: {e:?}"))?;
    let lod0_remap = remap_res.remap;
    let lod0_vcount = remap_res.vertex_count;
    let lod0_indices = remap_index_buffer(Some(&overdrawn), &lod0_remap, &mut workspace)
        .map_err(|e| format!("meshoptimizer index remap failed: {e:?}"))?;
    let stream = VertexStream::new(packed_vertices, vcount, stride, stride, 0)
        .map_err(|e| format!("meshoptimizer vertex stream invalid: {e:?}"))?;
    let mut lod0_verts = remap_vertex_buffer(stream, &lod0_remap, &mut workspace)
        .map_err(|e| format!("meshoptimizer vertex remap failed: {e:?}"))?;
    lod0_verts.truncate(lod0_vcount * stride);
    let lod0_positions = extract_positions(&lod0_verts, lod0_vcount, stride);

    let mut lods = Vec::new();
    lods.push(encode_one_lod(
        0,
        &lod0_verts,
        &lod0_indices,
        lod0_vcount,
        0.0,
        compress,
        &mut workspace,
    )?);

    let tri_count = lod0_indices.len() / 3;
    let target_lods = (max_lods as usize).clamp(1, MAX_LOD_LEVELS);
    if target_lods > 1 && tri_count >= MIN_LOD_TRIANGLES {
        let pos_view = Positions::from_packed(&lod0_positions);
        for (level, &ratio) in LOD_RATIOS.iter().enumerate().skip(1).take(target_lods - 1) {
            let target_indices = ((lod0_indices.len() as f32 * ratio) as usize / 3).max(4) * 3;
            if target_indices >= lod0_indices.len() {
                continue;
            }
            let settings = SimplifySettings {
                target_index_count: target_indices,
                target_error: 0.05 * (level as f32),
                options: SimplifyOptions::EMPTY,
            };
            let simplified = match simplify(&lod0_indices, pos_view, settings, &mut workspace) {
                Ok(s) => s,
                Err(_) => continue,
            };
            if simplified.indices.is_empty() || simplified.indices.len() >= lod0_indices.len() {
                continue;
            }
            let c_idx = optimize_vertex_cache(&simplified.indices, lod0_vcount, &mut workspace)
                .map_err(|e| format!("meshoptimizer LOD {level} cache opt failed: {e:?}"))?;
            let stream = VertexStream::new(&lod0_verts, lod0_vcount, stride, stride, 0)
                .map_err(|e| format!("meshoptimizer LOD {level} stream invalid: {e:?}"))?;
            let lod_fetch = optimize_vertex_fetch(&c_idx, stream, &mut workspace)
                .map_err(|e| format!("meshoptimizer LOD {level} fetch opt failed: {e:?}"))?;
            let lvcount = lod_fetch.vertex_count;
            lods.push(encode_one_lod(
                level as u8,
                &lod_fetch.vertices,
                &lod_fetch.indices,
                lvcount,
                simplified.error,
                compress,
                &mut workspace,
            )?);
        }
    }

    Ok((lods, lod0_remap))
}

fn encode_one_lod(
    level: u8,
    vertices: &[u8],
    indices: &[u32],
    vcount: usize,
    screen_error: f32,
    compress: bool,
    workspace: &mut Workspace,
) -> Result<EncodedLod, String> {
    let (vertex_bytes, index_bytes, compressed) = if compress {
        let vb = encode_vertex_buffer(
            vertices,
            vcount,
            VERTEX_STRIDE_BYTES,
            VertexEncoding::default(),
            workspace,
        )
        .map_err(|e| format!("meshoptimizer vertex encode failed: {e:?}"))?;
        let ib = encode_index_buffer(indices, IndexEncoding::default(), workspace)
            .map_err(|e| format!("meshoptimizer index encode failed: {e:?}"))?;
        (vb, ib, true)
    } else {
        let mut ib = Vec::with_capacity(indices.len() * 4);
        for &idx in indices {
            ib.extend_from_slice(&idx.to_le_bytes());
        }
        (vertices.to_vec(), ib, false)
    };
    Ok(EncodedLod {
        level,
        vertex_count: vcount as u32,
        index_count: indices.len() as u32,
        screen_error,
        vertex_bytes,
        index_bytes,
        compressed,
    })
}

fn extract_positions(verts: &[u8], count: usize, stride: usize) -> Vec<[f32; 3]> {
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let base = i * stride;
        let x = f32::from_le_bytes(verts[base..base + 4].try_into().unwrap());
        let y = f32::from_le_bytes(verts[base + 4..base + 8].try_into().unwrap());
        let z = f32::from_le_bytes(verts[base + 8..base + 12].try_into().unwrap());
        out.push([x, y, z]);
    }
    out
}
