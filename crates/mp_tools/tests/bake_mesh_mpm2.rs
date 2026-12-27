use std::path::PathBuf;

use mp_tools::bake_mesh::{
    FLAG_HAS_LODS, FLAG_MESHOPT_COMPRESSED, MPM2_MAGIC, MPM2_VERSION, MeshBakeOptions,
    bake_mesh_with_options, encode_rgba8_ktx2, pack_texture,
};

fn build_grid_gltf(dir: &std::path::Path, rows: usize, cols: usize) -> PathBuf {
    let mut positions = Vec::<f32>::new();
    let mut normals = Vec::<f32>::new();
    let mut uvs = Vec::<f32>::new();
    let mut indices = Vec::<u32>::new();

    for r in 0..=rows {
        for c in 0..=cols {
            let x = c as f32 / cols as f32;
            let z = r as f32 / rows as f32;
            positions.extend_from_slice(&[x, 0.0, z]);
            normals.extend_from_slice(&[0.0, 1.0, 0.0]);
            uvs.extend_from_slice(&[x, z]);
        }
    }
    let stride = (cols + 1) as u32;
    for r in 0..rows as u32 {
        for c in 0..cols as u32 {
            let i0 = r * stride + c;
            let i1 = i0 + 1;
            let i2 = i0 + stride;
            let i3 = i2 + 1;
            indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
        }
    }

    let mut bin = Vec::new();
    let pos_off = 0usize;
    for f in &positions {
        bin.extend_from_slice(&f.to_le_bytes());
    }
    let pos_len = bin.len();
    let norm_off = bin.len();
    for f in &normals {
        bin.extend_from_slice(&f.to_le_bytes());
    }
    let norm_len = bin.len() - norm_off;
    let uv_off = bin.len();
    for f in &uvs {
        bin.extend_from_slice(&f.to_le_bytes());
    }
    let uv_len = bin.len() - uv_off;
    let idx_off = bin.len();
    for i in &indices {
        bin.extend_from_slice(&i.to_le_bytes());
    }
    let idx_len = bin.len() - idx_off;

    let bin_path = dir.join("grid.bin");
    std::fs::write(&bin_path, &bin).unwrap();
    let vcount = (rows + 1) * (cols + 1);
    let gltf_json = format!(
        r#"{{
  "asset": {{ "version": "2.0" }},
  "scenes": [{{ "nodes": [0] }}],
  "nodes": [{{ "mesh": 0 }}],
  "meshes": [{{
    "primitives": [{{
      "attributes": {{ "POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2 }},
      "indices": 3
    }}]
  }}],
  "buffers": [{{ "uri": "grid.bin", "byteLength": {} }}],
  "bufferViews": [
    {{ "buffer": 0, "byteOffset": {pos_off}, "byteLength": {pos_len} }},
    {{ "buffer": 0, "byteOffset": {norm_off}, "byteLength": {norm_len} }},
    {{ "buffer": 0, "byteOffset": {uv_off}, "byteLength": {uv_len} }},
    {{ "buffer": 0, "byteOffset": {idx_off}, "byteLength": {idx_len} }}
  ],
  "accessors": [
    {{ "bufferView": 0, "componentType": 5126, "count": {vcount}, "type": "VEC3", "min": [0,0,0], "max": [1,0,1] }},
    {{ "bufferView": 1, "componentType": 5126, "count": {vcount}, "type": "VEC3" }},
    {{ "bufferView": 2, "componentType": 5126, "count": {vcount}, "type": "VEC2" }},
    {{ "bufferView": 3, "componentType": 5125, "count": {}, "type": "SCALAR" }}
  ]
}}"#,
        bin.len(),
        indices.len()
    );
    let gltf_path = dir.join("grid.gltf");
    std::fs::write(&gltf_path, gltf_json).unwrap();
    gltf_path
}

#[test]
fn bake_mesh_emits_mpm2_with_meshopt_compression_and_lods() {
    let dir = std::env::temp_dir().join(format!("mp-bake-mpm2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let input = build_grid_gltf(&dir, 12, 12); // 288 triangles -> generates LODs

    let opts = MeshBakeOptions {
        max_lods: 4,
        compress_meshopt: true,
        pack_ktx2: true,
        use_basis: true,
        legacy_mpm1: false,
    };
    let report = bake_mesh_with_options(&input, &dir.join("out/grid"), &opts).unwrap();
    let bytes = std::fs::read(&report.mesh_path).unwrap();
    assert_eq!(&bytes[0..4], &MPM2_MAGIC);
    let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    let flags = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    assert_eq!(version, MPM2_VERSION);
    assert_ne!(flags & FLAG_MESHOPT_COMPRESSED, 0);
    assert_ne!(flags & FLAG_HAS_LODS, 0);
    assert!(report.stats.lods.len() >= 2, "expected simplified LODs");
    assert!(report.stats.lods[1].triangles < report.stats.lods[0].triangles);

    let json_text = serde_json::to_string(&report.stats).unwrap();
    assert!(json_text.len() < 32_768);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pack_texture_emits_valid_ktx2_and_basis() {
    let rgba: Vec<u8> = (0..16 * 16 * 4).map(|i| (i % 255) as u8).collect();
    let ktx = encode_rgba8_ktx2(&rgba, 16, 16).unwrap();
    let reader = ktx2::Reader::new(&ktx).expect("valid KTX2 v2");
    assert_eq!(reader.header().pixel_width, 16);
    assert_eq!(reader.header().pixel_height, 16);

    let basis = pack_texture(&rgba, 16, 16, true).expect("Basis UASTC encode");
    assert_eq!(basis.extension, "basis");
    assert!(!basis.bytes.is_empty());

    let mut transcoder = basis_universal::Transcoder::new();
    assert!(
        transcoder.validate_header(&basis.bytes),
        "Basis header must be valid"
    );
    assert!(
        transcoder.validate_file_checksums(&basis.bytes, true),
        "Basis file checksums must validate"
    );
    let info = transcoder
        .image_info(&basis.bytes, 0)
        .expect("Basis image 0 info");
    assert_eq!((info.m_width, info.m_height), (16, 16));
    assert_eq!(info.m_total_levels, 1);
    transcoder
        .prepare_transcoding(&basis.bytes)
        .expect("Basis prepare_transcoding must succeed");
    let decoded = transcoder
        .transcode_image_level(
            &basis.bytes,
            basis_universal::TranscoderTextureFormat::RGBA32,
            basis_universal::TranscodeParameters {
                image_index: 0,
                level_index: 0,
                decode_flags: None,
                output_row_pitch_in_blocks_or_pixels: None,
                output_rows_in_pixels: None,
            },
        )
        .expect("Basis RGBA32 transcode");
    assert_eq!(decoded.len(), 16 * 16 * 4);
    assert!(
        decoded
            .as_chunks::<4>()
            .0
            .iter()
            .zip(rgba.as_chunks::<4>().0.iter())
            .any(|(d, s)| d[0].abs_diff(s[0]) < 16),
        "transcoded Basis pixels should resemble source RGBA"
    );
}

fn write_temp_gltf(name: &str, json: &str, bin: &[u8]) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("mp-bake-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bin_path = dir.join("mesh.bin");
    std::fs::write(&bin_path, bin).unwrap();
    let gltf_path = dir.join("mesh.gltf");
    std::fs::write(&gltf_path, json).unwrap();
    (dir, gltf_path)
}

#[test]
fn bake_mesh_rejects_excess_vertices_and_indices() {
    let vcount = 65_536usize;
    let mut bin = Vec::with_capacity(vcount * 12 + 12);
    for i in 0..vcount {
        for f in [i as f32, 0.0, 0.0] {
            bin.extend_from_slice(&f.to_le_bytes());
        }
    }
    let idx_off = bin.len();
    for i in [0u32, 1, 2] {
        bin.extend_from_slice(&i.to_le_bytes());
    }
    let json = format!(
        r#"{{
  "asset": {{ "version": "2.0" }},
  "meshes": [{{ "primitives": [{{ "attributes": {{ "POSITION": 0 }}, "indices": 1 }}] }}],
  "buffers": [{{ "uri": "mesh.bin", "byteLength": {} }}],
  "bufferViews": [
    {{ "buffer": 0, "byteOffset": 0, "byteLength": {idx_off} }},
    {{ "buffer": 0, "byteOffset": {idx_off}, "byteLength": 12 }}
  ],
  "accessors": [
    {{ "bufferView": 0, "componentType": 5126, "count": {vcount}, "type": "VEC3" }},
    {{ "bufferView": 1, "componentType": 5125, "count": 3, "type": "SCALAR" }}
  ]
}}"#,
        bin.len()
    );
    let (dir, gltf_path) = write_temp_gltf("max-verts", &json, &bin);
    let err = bake_mesh_with_options(&gltf_path, &dir.join("out"), &MeshBakeOptions::default())
        .unwrap_err();
    assert!(err.contains("MAX_MESH_VERTICES"), "unexpected error: {err}");
    let _ = std::fs::remove_dir_all(&dir);

    let icount = 196_611usize;
    let mut bin2 = Vec::with_capacity(36 + icount * 4);
    for f in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        bin2.extend_from_slice(&f.to_le_bytes());
    }
    for i in 0..icount {
        bin2.extend_from_slice(&((i % 3) as u32).to_le_bytes());
    }
    let json2 = format!(
        r#"{{
  "asset": {{ "version": "2.0" }},
  "meshes": [{{ "primitives": [{{ "attributes": {{ "POSITION": 0 }}, "indices": 1 }}] }}],
  "buffers": [{{ "uri": "mesh.bin", "byteLength": {} }}],
  "bufferViews": [
    {{ "buffer": 0, "byteOffset": 0, "byteLength": 36 }},
    {{ "buffer": 0, "byteOffset": 36, "byteLength": {} }}
  ],
  "accessors": [
    {{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" }},
    {{ "bufferView": 1, "componentType": 5125, "count": {icount}, "type": "SCALAR" }}
  ]
}}"#,
        bin2.len(),
        icount * 4
    );
    let (dir2, gltf_path2) = write_temp_gltf("max-idxs", &json2, &bin2);
    let err2 = bake_mesh_with_options(&gltf_path2, &dir2.join("out"), &MeshBakeOptions::default())
        .unwrap_err();
    assert!(
        err2.contains("MAX_MESH_INDICES"),
        "unexpected error: {err2}"
    );
    let _ = std::fs::remove_dir_all(&dir2);
}

#[test]
fn import_gltf_rejects_out_of_bounds_index_without_panicking() {
    let mut bin = Vec::new();
    for f in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        bin.extend_from_slice(&f.to_le_bytes());
    }
    for i in [0u32, 1, 9] {
        bin.extend_from_slice(&i.to_le_bytes());
    }
    let json = format!(
        r#"{{
  "asset": {{ "version": "2.0" }},
  "meshes": [{{ "primitives": [{{ "attributes": {{ "POSITION": 0 }}, "indices": 1 }}] }}],
  "buffers": [{{ "uri": "mesh.bin", "byteLength": {} }}],
  "bufferViews": [
    {{ "buffer": 0, "byteOffset": 0, "byteLength": 36 }},
    {{ "buffer": 0, "byteOffset": 36, "byteLength": 12 }}
  ],
  "accessors": [
    {{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" }},
    {{ "bufferView": 1, "componentType": 5125, "count": 3, "type": "SCALAR" }}
  ]
}}"#,
        bin.len()
    );
    let (dir, gltf_path) = write_temp_gltf("oob-idx", &json, &bin);
    let err = mp_tools::bake_mesh::import_gltf(&gltf_path).unwrap_err();
    assert!(err.contains("out of bounds"), "unexpected error: {err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn import_gltf_refuses_truncating_skin_referenced_past_64_joints() {
    let mut bin = Vec::new();
    for f in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        bin.extend_from_slice(&f.to_le_bytes());
    }
    let joints_off = bin.len();
    for j in [[64u16, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0]] {
        for v in j {
            bin.extend_from_slice(&v.to_le_bytes());
        }
    }
    let weights_off = bin.len();
    for _ in 0..3 {
        for w in [1.0f32, 0.0, 0.0, 0.0] {
            bin.extend_from_slice(&w.to_le_bytes());
        }
    }
    let idx_off = bin.len();
    for i in [0u32, 1, 2] {
        bin.extend_from_slice(&i.to_le_bytes());
    }
    let nodes: String = (0..65).map(|_| "{}").collect::<Vec<_>>().join(",");
    let joint_list: String = (0..65).map(|i| i.to_string()).collect::<Vec<_>>().join(",");
    let json = format!(
        r#"{{
  "asset": {{ "version": "2.0" }},
  "nodes": [{nodes}],
  "skins": [{{ "joints": [{joint_list}] }}],
  "meshes": [{{ "primitives": [{{ "attributes": {{ "POSITION": 0, "JOINTS_0": 1, "WEIGHTS_0": 2 }}, "indices": 3 }}] }}],
  "buffers": [{{ "uri": "mesh.bin", "byteLength": {} }}],
  "bufferViews": [
    {{ "buffer": 0, "byteOffset": 0, "byteLength": 36 }},
    {{ "buffer": 0, "byteOffset": {joints_off}, "byteLength": 24 }},
    {{ "buffer": 0, "byteOffset": {weights_off}, "byteLength": 48 }},
    {{ "buffer": 0, "byteOffset": {idx_off}, "byteLength": 12 }}
  ],
  "accessors": [
    {{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" }},
    {{ "bufferView": 1, "componentType": 5123, "count": 3, "type": "VEC4" }},
    {{ "bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC4" }},
    {{ "bufferView": 3, "componentType": 5125, "count": 3, "type": "SCALAR" }}
  ]
}}"#,
        bin.len()
    );
    let (dir, gltf_path) = write_temp_gltf("skin-65", &json, &bin);
    let err = mp_tools::bake_mesh::import_gltf(&gltf_path).unwrap_err();
    assert!(
        err.contains("refusing to truncate"),
        "unexpected error: {err}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn import_gltf_topologically_orders_child_before_parent_joints_and_remaps_refs() {
    let mut bin = Vec::new();
    for f in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
        bin.extend_from_slice(&f.to_le_bytes());
    }
    let joints_off = bin.len();
    // Original joint 0 is the child node (0); original joint 1 is the parent node (1).
    for j in [[0u16, 1, 0, 0], [0, 0, 0, 0], [1, 1, 1, 1]] {
        for v in j {
            bin.extend_from_slice(&v.to_le_bytes());
        }
    }
    let weights_off = bin.len();
    for _ in 0..3 {
        for w in [1.0f32, 0.0, 0.0, 0.0] {
            bin.extend_from_slice(&w.to_le_bytes());
        }
    }
    let idx_off = bin.len();
    for i in [0u32, 1, 2] {
        bin.extend_from_slice(&i.to_le_bytes());
    }
    let anim_in_off = bin.len();
    for t in [0.0f32, 1.0] {
        bin.extend_from_slice(&t.to_le_bytes());
    }
    let anim_out_off = bin.len();
    for v in [0.0f32, 0.0, 0.0, 0.0, 2.0, 0.0] {
        bin.extend_from_slice(&v.to_le_bytes());
    }
    let json = format!(
        r#"{{
  "asset": {{ "version": "2.0" }},
  "nodes": [
    {{ "translation": [0.0, 1.0, 0.0] }},
    {{ "children": [0], "translation": [0.0, 0.0, 0.0] }}
  ],
  "skins": [{{ "joints": [0, 1] }}],
  "animations": [{{
    "name": "lift_child",
    "samplers": [{{ "input": 4, "output": 5, "interpolation": "LINEAR" }}],
    "channels": [{{ "sampler": 0, "target": {{ "node": 0, "path": "translation" }} }}]
  }}],
  "meshes": [{{ "primitives": [{{ "attributes": {{ "POSITION": 0, "JOINTS_0": 1, "WEIGHTS_0": 2 }}, "indices": 3 }}] }}],
  "buffers": [{{ "uri": "mesh.bin", "byteLength": {} }}],
  "bufferViews": [
    {{ "buffer": 0, "byteOffset": 0, "byteLength": 36 }},
    {{ "buffer": 0, "byteOffset": {joints_off}, "byteLength": 24 }},
    {{ "buffer": 0, "byteOffset": {weights_off}, "byteLength": 48 }},
    {{ "buffer": 0, "byteOffset": {idx_off}, "byteLength": 12 }},
    {{ "buffer": 0, "byteOffset": {anim_in_off}, "byteLength": 8 }},
    {{ "buffer": 0, "byteOffset": {anim_out_off}, "byteLength": 24 }}
  ],
  "accessors": [
    {{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" }},
    {{ "bufferView": 1, "componentType": 5123, "count": 3, "type": "VEC4" }},
    {{ "bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC4" }},
    {{ "bufferView": 3, "componentType": 5125, "count": 3, "type": "SCALAR" }},
    {{ "bufferView": 4, "componentType": 5126, "count": 2, "type": "SCALAR" }},
    {{ "bufferView": 5, "componentType": 5126, "count": 2, "type": "VEC3" }}
  ]
}}"#,
        bin.len()
    );
    let (dir, gltf_path) = write_temp_gltf("topo-skin", &json, &bin);
    let imported = mp_tools::bake_mesh::import_gltf(&gltf_path).unwrap();
    let skin = imported.skin.expect("expected skin");
    assert_eq!(skin.joints.len(), 2);
    // Parent node (orig 1) must be emitted before child node (orig 0).
    assert_eq!(skin.joints[0].parent, -1);
    assert_eq!(skin.joints[1].parent, 0);
    assert_eq!(skin.vertex_joints[0], [1, 0, 1, 1]);
    assert_eq!(skin.vertex_joints[2], [0, 0, 0, 0]);
    assert_eq!(imported.animations[0].channels[0].target_index, 1);
    let _ = std::fs::remove_dir_all(&dir);
}
