//! Host-only glTF 2.0 / GLB → binary `MPM1`/`MPM2` `.mesh` + `.mesh.json` baker.

pub mod gltf_import;
mod gltf_rig;
pub mod ktx2_pack;
pub mod mpm2_encode;
pub mod optimize_lod;
pub mod stats;

use std::path::{Path, PathBuf};

use serde::Serialize;

pub use gltf_import::{MAX_MORPH_TARGETS, MAX_SKIN_JOINTS, import_gltf};
pub use ktx2_pack::{PackedTexture, encode_rgba8_ktx2, pack_texture};
pub use mpm2_encode::{
    BakeAnimChannel, BakeAnimClip, BakeChannelPath, BakeInterpolation, BakeJoint, BakeMorphTarget,
    BakeSkin, FLAG_HAS_ANIMATIONS, FLAG_HAS_LODS, FLAG_HAS_MORPHS, FLAG_HAS_SKIN,
    FLAG_MESHOPT_COMPRESSED, MPM2_MAGIC, MPM2_VERSION, encode_mpm2,
};
pub use optimize_lod::{MAX_LOD_LEVELS, VERTEX_STRIDE_BYTES, build_optimized_lods};
pub use stats::{AnimStats, LodStats, MeshBakeStats, MorphStats, SkinStats, TextureStats};

/// Mesh magic constant.
pub const MESH_MAGIC: [u8; 4] = *b"MPM1";
/// Mesh version constant.
pub const MESH_VERSION: u32 = 1;
/// Maximum mesh vertices constant.
pub const MAX_MESH_VERTICES: usize = 65_535;
/// Maximum mesh indices constant.
pub const MAX_MESH_INDICES: usize = 196_608;

/// Options controlling `MPM2` baking, LOD simplification, and KTX2/Basis packing.
#[derive(Clone, Copy, Debug)]
pub struct MeshBakeOptions {
    /// Maximum levels of detail.
    pub max_lods: u8,
    /// Whether compress meshopt is enabled.
    pub compress_meshopt: bool,
    /// Whether pack ktx2 is enabled.
    pub pack_ktx2: bool,
    /// Whether use basis is enabled.
    pub use_basis: bool,
    /// Whether legacy mpm1 is enabled.
    pub legacy_mpm1: bool,
}

impl Default for MeshBakeOptions {
    fn default() -> Self {
        Self {
            max_lods: MAX_LOD_LEVELS as u8,
            compress_meshopt: true,
            pack_ktx2: true,
            use_basis: true,
            legacy_mpm1: false,
        }
    }
}

/// Companion metadata emitted alongside every baked `.mesh` binary.
#[derive(Clone, Debug, Serialize)]
pub struct MeshMeta {
    /// Version.
    pub version: u32,
    /// Format.
    pub format: String,
    /// Mesh.
    pub mesh: String,
    /// Vertices.
    pub vertices: usize,
    /// Indices.
    pub indices: usize,
    /// Bounds minimum.
    pub bounds_min: [f32; 3],
    /// Bounds maximum.
    pub bounds_max: [f32; 3],
    /// Base color.
    pub base_color: [f32; 4],
    /// Base color texture.
    pub base_color_texture: Option<String>,
    /// Digest.
    pub digest: String,
}

/// Output summary returned by [`bake_mesh`] and [`bake_mesh_with_options`].
#[derive(Clone, Debug)]
pub struct MeshBakeReport {
    /// Mesh path.
    pub mesh_path: PathBuf,
    /// Meta path.
    pub meta_path: PathBuf,
    /// Texture paths.
    pub texture_paths: Vec<PathBuf>,
    /// Meta.
    pub meta: MeshMeta,
    /// Stats.
    pub stats: MeshBakeStats,
}

/// Legacy default entry point emitting `MPM2` with full optimization & stats.
pub fn bake_mesh(input: &Path, out_prefix: &Path) -> Result<MeshBakeReport, String> {
    bake_mesh_with_options(input, out_prefix, &MeshBakeOptions::default())
}

/// Convert a `.glb` or `.gltf` asset into an `MPM2` (or legacy `MPM1`) binary.
pub fn bake_mesh_with_options(
    input: &Path,
    out_prefix: &Path,
    opts: &MeshBakeOptions,
) -> Result<MeshBakeReport, String> {
    let imported = import_gltf(input)?;
    if imported.positions.len() > MAX_MESH_VERTICES {
        return Err(format!(
            "mesh vertex count {} exceeds MAX_MESH_VERTICES ({MAX_MESH_VERTICES})",
            imported.positions.len()
        ));
    }
    if imported.indices.len() > MAX_MESH_INDICES {
        return Err(format!(
            "mesh index count {} exceeds MAX_MESH_INDICES ({MAX_MESH_INDICES})",
            imported.indices.len()
        ));
    }
    if opts.legacy_mpm1 && (imported.mesh_count > 1 || imported.primitive_count > 1) {
        return Err(format!(
            "multi-mesh/multi-primitive glTF is not supported in legacy MPM1 mode (meshes={}, primitives={})",
            imported.mesh_count, imported.primitive_count
        ));
    }
    let (bounds_min, bounds_max) = compute_bounds(&imported.positions);
    let (mesh_path, meta_path) = resolve_output_paths(out_prefix);
    if let Some(parent) = mesh_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("could not create {}: {e}", parent.display()))?;
    }

    let raw_bytes = imported.positions.len() * VERTEX_STRIDE_BYTES + imported.indices.len() * 4;
    let mut texture_paths = Vec::new();
    let mut texture_stats = Vec::new();
    let mut base_color_texture = None;

    if opts.pack_ktx2
        && let Some(ref img) = imported.base_color_image
    {
        let packed = pack_texture(&img.rgba, img.width, img.height, opts.use_basis)?;
        let stem = mesh_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("mesh");
        let tex_name = format!("{stem}.base_color.{}", packed.extension);
        let tex_path = mesh_path.with_file_name(&tex_name);
        std::fs::write(&tex_path, &packed.bytes)
            .map_err(|e| format!("could not write {}: {e}", tex_path.display()))?;
        texture_stats.push(TextureStats {
            path: tex_name.clone(),
            format: packed.format_label,
            width: packed.width,
            height: packed.height,
            mips: packed.mips,
            bytes: packed.bytes.len(),
        });
        texture_paths.push(tex_path);
        base_color_texture = Some(tex_name);
    }

    let (binary, version, format, lod_stats, skin_stats, morph_stats, anim_stats) = if opts
        .legacy_mpm1
    {
        let b = encode_mpm1(
            &imported.positions,
            &imported.normals,
            &imported.uvs,
            &imported.colors,
            &imported.indices,
        );
        let lods = vec![LodStats {
            level: 0,
            vertices: imported.positions.len(),
            triangles: imported.indices.len() / 3,
            bytes: b.len(),
            screen_error: 0.0,
        }];
        (
            b,
            MESH_VERSION,
            "MPM1".to_owned(),
            lods,
            SkinStats::default(),
            MorphStats::default(),
            AnimStats::default(),
        )
    } else {
        let packed_verts = pack_vertices(
            &imported.positions,
            &imported.normals,
            &imported.uvs,
            &imported.colors,
        );
        let (lods, remap) = build_optimized_lods(
            &imported.positions,
            &packed_verts,
            &imported.indices,
            opts.max_lods,
            opts.compress_meshopt,
        )?;
        for lod in &lods {
            if lod.vertex_count as usize > MAX_MESH_VERTICES {
                return Err(format!(
                    "baked LOD {} vertex count {} exceeds MAX_MESH_VERTICES ({MAX_MESH_VERTICES})",
                    lod.level, lod.vertex_count
                ));
            }
            if lod.index_count as usize > MAX_MESH_INDICES {
                return Err(format!(
                    "baked LOD {} index count {} exceeds MAX_MESH_INDICES ({MAX_MESH_INDICES})",
                    lod.level, lod.index_count
                ));
            }
        }
        let remapped_skin = imported.skin.as_ref().map(|s| remap_skin(s, &remap));
        let remapped_morphs = remap_morphs(&imported.morphs, &remap);
        let b = encode_mpm2(
            &lods,
            remapped_skin.as_ref(),
            &remapped_morphs,
            &imported.animations,
        );
        let lod_stats = lods
            .iter()
            .map(|l| LodStats {
                level: l.level,
                vertices: l.vertex_count as usize,
                triangles: (l.index_count / 3) as usize,
                bytes: l.vertex_bytes.len() + l.index_bytes.len(),
                screen_error: l.screen_error,
            })
            .collect();
        let skin_stats = remapped_skin
            .as_ref()
            .map_or_else(SkinStats::default, |s| SkinStats {
                joints: s.joints.len(),
                skinned_vertices: s.vertex_joints.len(),
                bytes: s.joints.len() * 108 + s.vertex_joints.len() * 24,
            });
        let morph_stats = if remapped_morphs.is_empty() {
            MorphStats::default()
        } else {
            MorphStats {
                targets: remapped_morphs.len(),
                bytes: remapped_morphs.len() * remapped_morphs[0].position_deltas.len() * 24,
            }
        };
        let anim_stats = AnimStats {
            clips: imported.animations.len(),
            channels: imported.animations.iter().map(|c| c.channels.len()).sum(),
            keyframes: imported
                .animations
                .iter()
                .flat_map(|c| c.channels.iter())
                .map(|ch| ch.times.len())
                .sum(),
            bytes: imported
                .animations
                .iter()
                .flat_map(|c| c.channels.iter())
                .map(|ch| (ch.times.len() + ch.values.len()) * 4)
                .sum(),
        };
        (
            b,
            MPM2_VERSION,
            "MPM2".to_owned(),
            lod_stats,
            skin_stats,
            morph_stats,
            anim_stats,
        )
    };

    let digest = fnv1a_hex(&binary);
    let baked_bytes = binary.len();
    let mesh_filename = mesh_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("mesh.mesh")
        .to_owned();
    let meta = MeshMeta {
        version,
        format: format.clone(),
        mesh: mesh_filename,
        vertices: imported.positions.len(),
        indices: imported.indices.len(),
        bounds_min,
        bounds_max,
        base_color: imported.base_color,
        base_color_texture,
        digest: digest.clone(),
    };
    let stats = MeshBakeStats {
        format,
        raw_bytes,
        baked_bytes,
        compression_ratio: MeshBakeStats::ratio(raw_bytes, baked_bytes),
        lods: lod_stats,
        skin: skin_stats,
        morphs: morph_stats,
        animations: anim_stats,
        textures: texture_stats,
        digest,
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
        texture_paths,
        meta,
        stats,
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

fn pack_vertices(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    colors: &[[u8; 4]],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(positions.len() * VERTEX_STRIDE_BYTES);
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
    out
}

fn remap_skin(skin: &BakeSkin, remap: &[u32]) -> BakeSkin {
    let mut vj = vec![[0u16; 4]; remap.len()];
    let mut vw = vec![[1.0f32, 0.0, 0.0, 0.0]; remap.len()];
    for (old_idx, &new_idx) in remap.iter().enumerate() {
        let ni = new_idx as usize;
        if ni < vj.len() && old_idx < skin.vertex_joints.len() {
            vj[ni] = skin.vertex_joints[old_idx];
            vw[ni] = skin.vertex_weights[old_idx];
        }
    }
    BakeSkin {
        joints: skin.joints.clone(),
        vertex_joints: vj,
        vertex_weights: vw,
    }
}

fn remap_morphs(morphs: &[BakeMorphTarget], remap: &[u32]) -> Vec<BakeMorphTarget> {
    morphs
        .iter()
        .map(|m| {
            let mut pd = vec![[0.0f32; 3]; remap.len()];
            let mut nd = vec![[0.0f32; 3]; remap.len()];
            for (old_idx, &new_idx) in remap.iter().enumerate() {
                let ni = new_idx as usize;
                if ni < pd.len() && old_idx < m.position_deltas.len() {
                    pd[ni] = m.position_deltas[old_idx];
                    nd[ni] = m.normal_deltas[old_idx];
                }
            }
            BakeMorphTarget {
                position_deltas: pd,
                normal_deltas: nd,
            }
        })
        .collect()
}

fn encode_mpm1(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    colors: &[[u8; 4]],
    indices: &[u32],
) -> Vec<u8> {
    let mut out =
        Vec::with_capacity(16 + positions.len() * VERTEX_STRIDE_BYTES + indices.len() * 4);
    out.extend_from_slice(&MESH_MAGIC);
    out.extend_from_slice(&MESH_VERSION.to_le_bytes());
    out.extend_from_slice(&(positions.len() as u32).to_le_bytes());
    out.extend_from_slice(&(indices.len() as u32).to_le_bytes());
    out.extend_from_slice(&pack_vertices(positions, normals, uvs, colors));
    for &idx in indices {
        out.extend_from_slice(&idx.to_le_bytes());
    }
    out
}

fn compute_bounds(positions: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let mut min = positions[0];
    let mut max = positions[0];
    for p in &positions[1..] {
        for i in 0..3 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    (min, max)
}

fn fnv1a_hex(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}
