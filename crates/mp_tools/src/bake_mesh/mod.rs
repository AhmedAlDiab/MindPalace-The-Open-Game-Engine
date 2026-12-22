//! Host-only glTF 2.0 / GLB → binary `MPM1` `.mesh` + `.mesh.json` baker.

mod extract;
mod gltf;

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;

use extract::{
    compute_bounds, compute_flat_normals, extract_material, read_colors, read_indices, read_vec2,
    read_vec3,
};
use gltf::{GltfDoc, load_gltf};

pub const MESH_MAGIC: [u8; 4] = *b"MPM1";
pub const MESH_VERSION: u32 = 1;
pub const MAX_MESH_VERTICES: usize = 65_535;
pub const MAX_MESH_INDICES: usize = 196_608;

/// Companion metadata emitted alongside every baked `.mesh` binary.
#[derive(Clone, Debug, Serialize)]
pub struct MeshMeta {
    pub version: u32,
    pub mesh: String,
    pub vertices: usize,
    pub indices: usize,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub base_color: [f32; 4],
    pub base_color_texture: Option<String>,
    pub digest: String,
}

/// Output summary returned by [`bake_mesh`].
#[derive(Clone, Debug)]
pub struct MeshBakeReport {
    pub mesh_path: PathBuf,
    pub meta_path: PathBuf,
    pub meta: MeshMeta,
}

/// Convert a `.glb` or `.gltf` asset into an `MPM1` binary + `.mesh.json`.
pub fn bake_mesh(input: &Path, out_prefix: &Path) -> Result<MeshBakeReport, String> {
    let doc = load_gltf(input)?;
    let (positions, normals, uvs, colors, indices, material_index) = extract_first_primitive(&doc)?;
    let (bounds_min, bounds_max) = compute_bounds(&positions);
    let (base_color, base_color_texture) = extract_material(&doc, material_index);
    let binary = encode_mpm1(&positions, &normals, &uvs, &colors, &indices);

    let (mesh_path, meta_path) = resolve_output_paths(out_prefix);
    if let Some(parent) = mesh_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("could not create {}: {e}", parent.display()))?;
    }
    let mesh_filename = mesh_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("mesh.mesh")
        .to_owned();
    let meta = MeshMeta {
        version: MESH_VERSION,
        mesh: mesh_filename,
        vertices: positions.len(),
        indices: indices.len(),
        bounds_min,
        bounds_max,
        base_color,
        base_color_texture,
        digest: fnv1a_hex(&binary),
    };
    std::fs::write(&mesh_path, &binary)
        .map_err(|e| format!("could not write {}: {e}", mesh_path.display()))?;
    let meta_json = serde_json::to_string_pretty(&meta)
        .map_err(|e| format!("could not serialize mesh meta: {e}"))?;
    std::fs::write(&meta_path, format!("{meta_json}\n"))
        .map_err(|e| format!("could not write {}: {e}", meta_path.display()))?;
    Ok(MeshBakeReport {
        mesh_path,
        meta_path,
        meta,
    })
}

fn resolve_output_paths(out: &Path) -> (PathBuf, PathBuf) {
    let s = out.to_string_lossy();
    if let Some(stem) = s.strip_suffix(".mesh") {
        (
            out.to_path_buf(),
            PathBuf::from(format!("{stem}.mesh.json")),
        )
    } else {
        (
            PathBuf::from(format!("{s}.mesh")),
            PathBuf::from(format!("{s}.mesh.json")),
        )
    }
}

type PrimData = (
    Vec<[f32; 3]>,
    Vec<[f32; 3]>,
    Vec<[f32; 2]>,
    Vec<[u8; 4]>,
    Vec<u32>,
    Option<usize>,
);

fn extract_first_primitive(doc: &GltfDoc) -> Result<PrimData, String> {
    let meshes = doc
        .json
        .get("meshes")
        .and_then(Value::as_array)
        .ok_or_else(|| "glTF contains no mesh primitives".to_owned())?;
    let prims = meshes
        .first()
        .and_then(|m| m.get("primitives"))
        .and_then(Value::as_array)
        .ok_or_else(|| "glTF contains no mesh primitives".to_owned())?;
    if meshes.len() > 1 || prims.len() > 1 {
        return Err(format!(
            "multi-mesh/multi-primitive glTF is not supported (meshes={}, primitives={})",
            meshes.len(),
            prims.len()
        ));
    }
    let prim = prims
        .first()
        .ok_or_else(|| "glTF contains no mesh primitives".to_owned())?;
    let material_index = prim
        .get("material")
        .and_then(Value::as_u64)
        .map(|i| i as usize);
    let mode = prim.get("mode").and_then(Value::as_u64).unwrap_or(4);
    if mode != 4 {
        return Err(format!(
            "unsupported primitive mode {mode} (only TRIANGLES mode 4 is supported)"
        ));
    }
    let attrs = prim
        .get("attributes")
        .and_then(Value::as_object)
        .ok_or_else(|| "primitive missing attributes".to_owned())?;
    let pos_idx = attrs
        .get("POSITION")
        .and_then(Value::as_u64)
        .ok_or_else(|| "primitive missing POSITION attribute".to_owned())?
        as usize;
    let positions = read_vec3(doc, pos_idx, "POSITION")?;
    let vcount = positions.len();
    if vcount == 0 || vcount > MAX_MESH_VERTICES {
        return Err(format!(
            "vertex count {vcount} out of range 1..={MAX_MESH_VERTICES}"
        ));
    }
    let indices = if let Some(idx_acc) = prim.get("indices").and_then(Value::as_u64) {
        read_indices(doc, idx_acc as usize, vcount)?
    } else {
        (0..vcount as u32).collect()
    };
    if indices.is_empty() || indices.len() > MAX_MESH_INDICES {
        return Err(format!(
            "index count {} out of range 1..={MAX_MESH_INDICES}",
            indices.len()
        ));
    }
    if !indices.len().is_multiple_of(3) {
        return Err("triangle index count must be a multiple of 3".to_owned());
    }
    let normals = if let Some(n_acc) = attrs.get("NORMAL").and_then(Value::as_u64) {
        let n = read_vec3(doc, n_acc as usize, "NORMAL")?;
        if n.len() != vcount {
            return Err("NORMAL count does not match POSITION count".to_owned());
        }
        n
    } else {
        compute_flat_normals(&positions, &indices)
    };
    let uvs = if let Some(uv_acc) = attrs.get("TEXCOORD_0").and_then(Value::as_u64) {
        let u = read_vec2(doc, uv_acc as usize, "TEXCOORD_0")?;
        if u.len() != vcount {
            return Err("TEXCOORD_0 count does not match POSITION count".to_owned());
        }
        u
    } else {
        vec![[0.0, 0.0]; vcount]
    };
    let colors = if let Some(c_acc) = attrs.get("COLOR_0").and_then(Value::as_u64) {
        let c = read_colors(doc, c_acc as usize)?;
        if c.len() != vcount {
            return Err("COLOR_0 count does not match POSITION count".to_owned());
        }
        c
    } else {
        vec![[255, 255, 255, 255]; vcount]
    };
    Ok((positions, normals, uvs, colors, indices, material_index))
}

fn encode_mpm1(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    colors: &[[u8; 4]],
    indices: &[u32],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(16 + positions.len() * 36 + indices.len() * 4);
    out.extend_from_slice(&MESH_MAGIC);
    out.extend_from_slice(&MESH_VERSION.to_le_bytes());
    out.extend_from_slice(&(positions.len() as u32).to_le_bytes());
    out.extend_from_slice(&(indices.len() as u32).to_le_bytes());
    for i in 0..positions.len() {
        for f in positions[i] {
            out.extend_from_slice(&f.to_le_bytes());
        }
        for f in normals[i] {
            out.extend_from_slice(&f.to_le_bytes());
        }
        for f in uvs[i] {
            out.extend_from_slice(&f.to_le_bytes());
        }
        out.extend_from_slice(&colors[i]);
    }
    for &idx in indices {
        out.extend_from_slice(&idx.to_le_bytes());
    }
    out
}

fn fnv1a_hex(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}
