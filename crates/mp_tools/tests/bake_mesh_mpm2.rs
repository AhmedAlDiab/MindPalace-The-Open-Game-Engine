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
}
