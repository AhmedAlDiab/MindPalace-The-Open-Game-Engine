//! Full ISO/IEC 12113:2022 glTF 2.0 / GLB importer built on the `gltf` crate.
//!
//! Extracts nodes/meshes/primitives, PBR base color + textures, skins (joints,
//! inverse bind matrices, rest TRS), morph targets, and animation clips.

use std::path::Path;

use gltf::image::Format;
use gltf::mesh::util::ReadIndices;

use super::gltf_rig::{extract_animations, extract_skin};
use super::mpm2_encode::{BakeAnimClip, BakeMorphTarget, BakeSkin};

/// Maximum joints supported in runtime GLES3/WebGL2 uniform skinning.
pub const MAX_SKIN_JOINTS: usize = 64;
/// Maximum morph targets packed per baked mesh.
pub const MAX_MORPH_TARGETS: usize = 8;

/// Decoded RGBA8 image extracted from a glTF asset.
#[derive(Clone, Debug)]
pub struct ImportedImage {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// RGBA.
    pub rgba: Vec<u8>,
}

/// Complete imported glTF scene payload flattened for `MPM2` baking.
#[derive(Clone, Debug)]
pub struct ImportedGltf {
    /// Positions.
    pub positions: Vec<[f32; 3]>,
    /// Normals.
    pub normals: Vec<[f32; 3]>,
    /// UV coordinates.
    pub uvs: Vec<[f32; 2]>,
    /// Colors.
    pub colors: Vec<[u8; 4]>,
    /// Indices.
    pub indices: Vec<u32>,
    /// Base color.
    pub base_color: [f32; 4],
    /// Base color image.
    pub base_color_image: Option<ImportedImage>,
    /// Skin.
    pub skin: Option<BakeSkin>,
    /// Morphs.
    pub morphs: Vec<BakeMorphTarget>,
    /// Animations.
    pub animations: Vec<BakeAnimClip>,
    /// Primitive count.
    pub primitive_count: usize,
    /// Mesh count.
    pub mesh_count: usize,
    /// Camera count.
    pub camera_count: usize,
    /// Node count.
    pub node_count: usize,
}

/// Import a `.glb` or `.gltf` file via the `gltf` crate.
pub fn import_gltf(path: &Path) -> Result<ImportedGltf, String> {
    let raw = std::fs::read(path).map_err(|e| format!("could not read {}: {e}", path.display()))?;
    let gltf = gltf::Gltf::from_slice_without_validation(&raw)
        .map_err(|e| format!("glTF parse failed for {}: {e}", path.display()))?;
    // Reject escaping or absolute buffer/image URIs before reading from disk.
    for buffer in gltf.document.buffers() {
        if let gltf::buffer::Source::Uri(uri) = buffer.source()
            && !uri.starts_with("data:")
            && !is_safe_relative_uri(uri)
        {
            return Err(format!("unsafe glTF buffer uri: {uri}"));
        }
    }
    for image in gltf.document.images() {
        if let gltf::image::Source::Uri { uri, .. } = image.source()
            && !uri.starts_with("data:")
            && !is_safe_relative_uri(uri)
        {
            return Err(format!("unsafe glTF image uri: {uri}"));
        }
    }
    let base = path.parent();
    let buffers = gltf::import_buffers(&gltf.document, base, gltf.blob)
        .map_err(|e| format!("glTF buffer import failed for {}: {e}", path.display()))?;
    let images = gltf::import_images(&gltf.document, base, &buffers)
        .map_err(|e| format!("glTF image import failed for {}: {e}", path.display()))?;
    let doc = gltf.document;

    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    let mut vertex_joints = Vec::new();
    let mut vertex_weights = Vec::new();
    let mut morphs: Vec<BakeMorphTarget> = Vec::new();
    let mut base_color = [1.0f32; 4];
    let mut base_color_image = None;
    let mut primitive_count = 0usize;

    for mesh in doc.meshes() {
        for prim in mesh.primitives() {
            if prim.mode() != gltf::mesh::Mode::Triangles {
                return Err(format!(
                    "unsupported glTF primitive mode {:?} (expected Triangles)",
                    prim.mode()
                ));
            }
            if primitive_count == 0 {
                let pbr = prim.material().pbr_metallic_roughness();
                base_color = pbr.base_color_factor();
                if let Some(info) = pbr.base_color_texture() {
                    let img_idx = info.texture().source().index();
                    if let Some(img) = images.get(img_idx) {
                        base_color_image = Some(to_rgba8(img));
                    }
                }
            }
            primitive_count += 1;
            let reader = prim.reader(|b| Some(&buffers[b.index()]));
            let base_v_usize = positions.len();
            let base_v = u32::try_from(base_v_usize)
                .map_err(|_| "glTF vertex count exceeds u32 range".to_owned())?;
            let prim_pos: Vec<[f32; 3]> = reader
                .read_positions()
                .ok_or_else(|| "glTF primitive missing POSITION attribute".to_owned())?
                .collect();
            let vcount = prim_pos.len();
            positions.extend_from_slice(&prim_pos);

            let had_normals = reader.read_normals().is_some();
            if let Some(ns) = reader.read_normals() {
                let start = normals.len();
                normals.extend(ns);
                if normals.len() - start != vcount {
                    return Err(format!(
                        "glTF NORMAL count {} does not match POSITION count {vcount}",
                        normals.len() - start
                    ));
                }
            } else {
                normals.extend(std::iter::repeat_n([0.0, 0.0, 1.0], vcount));
            }
            if let Some(ts) = reader.read_tex_coords(0) {
                let start = uvs.len();
                uvs.extend(ts.into_f32());
                if uvs.len() - start != vcount {
                    return Err(format!(
                        "glTF TEXCOORD_0 count {} does not match POSITION count {vcount}",
                        uvs.len() - start
                    ));
                }
            } else {
                uvs.extend(std::iter::repeat_n([0.0, 0.0], vcount));
            }
            if let Some(cs) = reader.read_colors(0) {
                let start = colors.len();
                colors.extend(cs.into_rgba_u8());
                if colors.len() - start != vcount {
                    return Err(format!(
                        "glTF COLOR_0 count {} does not match POSITION count {vcount}",
                        colors.len() - start
                    ));
                }
            } else {
                colors.extend(std::iter::repeat_n([255, 255, 255, 255], vcount));
            }
            if let Some(js) = reader.read_joints(0) {
                let start = vertex_joints.len();
                vertex_joints.extend(js.into_u16());
                if vertex_joints.len() - start != vcount {
                    return Err(format!(
                        "glTF JOINTS_0 count {} does not match POSITION count {vcount}",
                        vertex_joints.len() - start
                    ));
                }
            } else {
                vertex_joints.extend(std::iter::repeat_n([0, 0, 0, 0], vcount));
            }
            if let Some(ws) = reader.read_weights(0) {
                let start = vertex_weights.len();
                vertex_weights.extend(ws.into_f32().map(normalize_weights));
                if vertex_weights.len() - start != vcount {
                    return Err(format!(
                        "glTF WEIGHTS_0 count {} does not match POSITION count {vcount}",
                        vertex_weights.len() - start
                    ));
                }
            } else {
                vertex_weights.extend(std::iter::repeat_n([1.0, 0.0, 0.0, 0.0], vcount));
            }

            let prim_idx_start = indices.len();
            if let Some(read_idx) = reader.read_indices() {
                match read_idx {
                    ReadIndices::U8(iter) => {
                        for raw_i in iter {
                            push_validated_index(&mut indices, base_v, u32::from(raw_i), vcount)?;
                        }
                    }
                    ReadIndices::U16(iter) => {
                        for raw_i in iter {
                            push_validated_index(&mut indices, base_v, u32::from(raw_i), vcount)?;
                        }
                    }
                    ReadIndices::U32(iter) => {
                        for raw_i in iter {
                            push_validated_index(&mut indices, base_v, raw_i, vcount)?;
                        }
                    }
                }
            } else {
                for raw_i in 0..vcount {
                    let raw_u32 = u32::try_from(raw_i)
                        .map_err(|_| "glTF vertex count exceeds u32 range".to_owned())?;
                    push_validated_index(&mut indices, base_v, raw_u32, vcount)?;
                }
            }
            if !(indices.len() - prim_idx_start).is_multiple_of(3) {
                return Err(format!(
                    "glTF primitive index count {} must be a multiple of 3",
                    indices.len() - prim_idx_start
                ));
            }

            if !had_normals {
                compute_flat_normals_slice(
                    &positions[base_v_usize..],
                    &indices[prim_idx_start..],
                    base_v_usize,
                    &mut normals[base_v_usize..],
                );
            }
            for (ti, disp) in reader
                .read_morph_targets()
                .take(MAX_MORPH_TARGETS)
                .enumerate()
            {
                if morphs.len() <= ti {
                    morphs.push(BakeMorphTarget {
                        position_deltas: vec![[0.0; 3]; base_v as usize],
                        normal_deltas: vec![[0.0; 3]; base_v as usize],
                    });
                }
                let target = &mut morphs[ti];
                if let Some(dp) = disp.0 {
                    target.position_deltas.extend(dp);
                } else {
                    target
                        .position_deltas
                        .extend(std::iter::repeat_n([0.0; 3], vcount));
                }
                if let Some(dn) = disp.1 {
                    target.normal_deltas.extend(dn);
                } else {
                    target
                        .normal_deltas
                        .extend(std::iter::repeat_n([0.0; 3], vcount));
                }
            }
        }
    }
    if positions.is_empty() || indices.is_empty() {
        return Err("glTF contains no triangle geometry".to_owned());
    }
    if !indices.len().is_multiple_of(3) {
        return Err("glTF triangle index count must be a multiple of 3".to_owned());
    }

    let total_v = positions.len();
    for m in &mut morphs {
        m.position_deltas.resize(total_v, [0.0; 3]);
        m.normal_deltas.resize(total_v, [0.0; 3]);
    }

    let (skin, node_to_joint) = extract_skin(&doc, &buffers, vertex_joints, vertex_weights)?;
    let animations = extract_animations(&doc, &buffers, &node_to_joint, morphs.len());

    Ok(ImportedGltf {
        positions,
        normals,
        uvs,
        colors,
        indices,
        base_color,
        base_color_image,
        skin,
        morphs,
        animations,
        primitive_count,
        mesh_count: doc.meshes().count(),
        camera_count: doc.cameras().count(),
        node_count: doc.nodes().count(),
    })
}

fn push_validated_index(
    indices: &mut Vec<u32>,
    base_v: u32,
    raw_i: u32,
    vcount: usize,
) -> Result<(), String> {
    if (raw_i as usize) >= vcount {
        return Err(format!(
            "glTF index {raw_i} out of bounds for primitive with {vcount} vertices"
        ));
    }
    let idx = base_v
        .checked_add(raw_i)
        .ok_or_else(|| "glTF vertex index overflowed u32".to_owned())?;
    indices.push(idx);
    Ok(())
}

fn compute_flat_normals_slice(
    positions: &[[f32; 3]],
    prim_indices: &[u32],
    base_v: usize,
    out: &mut [[f32; 3]],
) {
    let vcount = positions.len();
    for tri in prim_indices.as_chunks::<3>().0 {
        let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        if i0 < base_v || i1 < base_v || i2 < base_v {
            continue;
        }
        let (li0, li1, li2) = (i0 - base_v, i1 - base_v, i2 - base_v);
        if li0 >= vcount || li1 >= vcount || li2 >= vcount {
            continue;
        }
        let (a, b, c) = (positions[li0], positions[li1], positions[li2]);
        let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len > 1e-8 {
            let unit = [n[0] / len, n[1] / len, n[2] / len];
            out[li0] = unit;
            out[li1] = unit;
            out[li2] = unit;
        }
    }
}

fn to_rgba8(img: &gltf::image::Data) -> ImportedImage {
    let pixels = (img.width * img.height) as usize;
    let mut rgba = Vec::with_capacity(pixels * 4);
    match img.format {
        Format::R8G8B8A8 => rgba.extend_from_slice(&img.pixels),
        Format::R8G8B8 => {
            for chunk in img.pixels.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
        }
        Format::R8G8 => {
            for chunk in img.pixels.as_chunks::<2>().0 {
                rgba.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
        }
        Format::R8 => {
            for &g in &img.pixels {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        _ => rgba.resize(pixels * 4, 255),
    }
    ImportedImage {
        width: img.width,
        height: img.height,
        rgba,
    }
}

fn is_safe_relative_uri(raw: &str) -> bool {
    if raw.is_empty() {
        return false;
    }
    let bytes = raw.as_bytes();
    let has_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    if raw.starts_with('/') || raw.starts_with('\\') || has_drive {
        return false;
    }
    if raw.split(['/', '\\']).any(|seg| seg == "..") {
        return false;
    }
    !Path::new(raw).is_absolute()
}

fn normalize_weights(w: [f32; 4]) -> [f32; 4] {
    let sum = w[0] + w[1] + w[2] + w[3];
    if sum > 1e-6 {
        [w[0] / sum, w[1] / sum, w[2] / sum, w[3] / sum]
    } else {
        [1.0, 0.0, 0.0, 0.0]
    }
}
