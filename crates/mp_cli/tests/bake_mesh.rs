//! Integration tests for `mp bake mesh` (`.glb`, `.gltf` + `.bin`, base64 URI,
//! round-trip into `mp_render_3d::parse_mesh_bytes`, and path-containment rejections).

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

fn check_mpm1(bytes: &[u8], expected_verts: u32, expected_indices: u32) -> ([f32; 3], [u8; 4]) {
    assert_eq!(&bytes[0..4], b"MPM1");
    assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 1);
    let vc = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    let ic = u32::from_le_bytes(bytes[12..16].try_into().unwrap());
    assert_eq!(vc, expected_verts);
    assert_eq!(ic, expected_indices);
    assert_eq!(bytes.len(), 16 + vc as usize * 36 + ic as usize * 4);
    let nx = f32::from_le_bytes(bytes[28..32].try_into().unwrap());
    let ny = f32::from_le_bytes(bytes[32..36].try_into().unwrap());
    let nz = f32::from_le_bytes(bytes[36..40].try_into().unwrap());
    let color: [u8; 4] = bytes[48..52].try_into().unwrap();
    ([nx, ny, nz], color)
}

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn temp_dir(tag: &str) -> PathBuf {
    let n = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp_bake_mesh_{tag}_{}_{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn tri_bin() -> Vec<u8> {
    let mut bin = Vec::new();
    let positions: [[f32; 3]; 3] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    for p in positions {
        for f in p {
            bin.extend_from_slice(&f.to_le_bytes());
        }
    }
    let indices: [u16; 3] = [0, 1, 2];
    for i in indices {
        bin.extend_from_slice(&i.to_le_bytes());
    }
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    bin
}

fn gltf_json(bin_len: usize, uri: Option<&str>) -> String {
    let buf_entry = match uri {
        Some(u) => format!(r#"{{ "byteLength": {bin_len}, "uri": "{u}" }}"#),
        None => format!(r#"{{ "byteLength": {bin_len} }}"#),
    };
    format!(
        r#"{{
  "asset": {{ "version": "2.0" }},
  "buffers": [ {buf_entry} ],
  "bufferViews": [
    {{ "buffer": 0, "byteOffset": 0, "byteLength": 36 }},
    {{ "buffer": 0, "byteOffset": 36, "byteLength": 6 }}
  ],
  "accessors": [
    {{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" }},
    {{ "bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR" }}
  ],
  "materials": [
    {{ "pbrMetallicRoughness": {{ "baseColorFactor": [0.2, 0.8, 0.4, 1.0] }} }}
  ],
  "meshes": [
    {{ "primitives": [ {{ "attributes": {{ "POSITION": 0 }}, "indices": 1, "material": 0 }} ] }}
  ]
}}"#
    )
}

fn build_glb(json_str: &str, bin: &[u8]) -> Vec<u8> {
    let mut json = json_str.as_bytes().to_vec();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let mut b = bin.to_vec();
    while !b.len().is_multiple_of(4) {
        b.push(0);
    }
    let total = 12 + 8 + json.len() + 8 + b.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&0x4654_6C67u32.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
    out.extend_from_slice(&json);
    out.extend_from_slice(&(b.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
    out.extend_from_slice(&b);
    out
}

fn b64_encode(input: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = if chunk.len() > 1 { chunk[1] } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] } else { 0 };
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 3) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[test]
fn bakes_glb_and_gltf_bin_and_base64_into_valid_mpm1() {
    let dir = temp_dir("valid");
    let bin = tri_bin();

    // 1. GLB
    let glb_path = dir.join("tri.glb");
    fs::write(&glb_path, build_glb(&gltf_json(bin.len(), None), &bin)).unwrap();
    let out = Command::new(mp())
        .current_dir(&dir)
        .args([
            "bake",
            "mesh",
            "tri.glb",
            "--out",
            "out/tri",
            "--legacy-mpm1",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(v["ok"], true);
    assert_eq!(v["mesh_path"], "out/tri.mesh");
    assert_eq!(v["vertices"], 3);
    assert_eq!(v["indices"], 3);
    let (normal0, color0) = check_mpm1(&fs::read(dir.join("out/tri.mesh")).unwrap(), 3, 3);
    assert_eq!(normal0, [0.0, 0.0, 1.0]);
    assert_eq!(color0, [255, 255, 255, 255]);

    // 2. glTF + external .bin
    fs::write(dir.join("tri.bin"), &bin).unwrap();
    fs::write(
        dir.join("tri_ext.gltf"),
        gltf_json(bin.len(), Some("tri.bin")),
    )
    .unwrap();
    let out2 = Command::new(mp())
        .current_dir(&dir)
        .args([
            "bake",
            "mesh",
            "tri_ext.gltf",
            "--out",
            "out/ext.mesh",
            "--legacy-mpm1",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(out2.status.code(), Some(0));
    check_mpm1(&fs::read(dir.join("out/ext.mesh")).unwrap(), 3, 3);

    // 3. glTF + data base64 URI
    let uri = format!("data:application/octet-stream;base64,{}", b64_encode(&bin));
    fs::write(dir.join("tri_b64.gltf"), gltf_json(bin.len(), Some(&uri))).unwrap();
    let out3 = Command::new(mp())
        .current_dir(&dir)
        .args([
            "bake",
            "mesh",
            "tri_b64.gltf",
            "--out",
            "out/b64",
            "--legacy-mpm1",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(out3.status.code(), Some(0));
    check_mpm1(&fs::read(dir.join("out/b64.mesh")).unwrap(), 3, 3);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn nested_mesh_output_is_project_relative() {
    let root = temp_dir("project");
    let nested = root.join("models");
    fs::create_dir(&nested).unwrap();
    fs::write(root.join("mindpalace.toml"), "[project]\nname='demo'\n").unwrap();
    let bin = tri_bin();
    fs::write(
        nested.join("tri.glb"),
        build_glb(&gltf_json(bin.len(), None), &bin),
    )
    .unwrap();
    let run = || {
        Command::new(mp())
            .current_dir(&nested)
            .args([
                "bake",
                "mesh",
                "tri.glb",
                "--out",
                "out/tri",
                "--legacy-mpm1",
                "--json",
            ])
            .output()
            .unwrap()
    };
    let out = run();
    assert!(out.status.success());
    let value: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(value["mesh_path"], "out/tri.mesh");
    assert_eq!(value["meta_path"], "out/tri.mesh.json");
    assert!(root.join("out/tri.mesh").is_file());
    assert!(root.join("out/tri.mesh.json").is_file());
    assert!(!nested.join("out").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[cfg_attr(windows, ignore = "Unix symlink test")]
fn bake_mesh_rejects_symlinked_meta_output() {
    #[cfg(unix)]
    {
        let root = temp_dir("project-symlink");
        let nested = root.join("models");
        fs::create_dir(&nested).unwrap();
        fs::write(root.join("mindpalace.toml"), "[project]\nname='demo'\n").unwrap();
        let bin = tri_bin();
        fs::write(
            nested.join("tri.glb"),
            build_glb(&gltf_json(bin.len(), None), &bin),
        )
        .unwrap();
        let run = || {
            Command::new(mp())
                .current_dir(&nested)
                .args([
                    "bake",
                    "mesh",
                    "tri.glb",
                    "--out",
                    "out/tri",
                    "--legacy-mpm1",
                    "--json",
                ])
                .output()
                .unwrap()
        };
        assert!(run().status.success());
        let meta = root.join("out/tri.mesh.json");
        fs::remove_file(&meta).unwrap();
        std::os::unix::fs::symlink("missing", meta).unwrap();
        assert_eq!(run().status.code(), Some(1));
        assert!(!root.join("out/missing").exists());
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn rejects_escaping_bin_uris_and_out_paths() {
    let dir = temp_dir("escape");
    let proj = dir.join("proj");
    fs::create_dir_all(&proj).unwrap();
    let bin = tri_bin();
    // Create the escaping target on disk so containment causes rejection, not missing file.
    fs::write(dir.join("secret.bin"), &bin).unwrap();
    fs::write(
        proj.join("good.glb"),
        build_glb(&gltf_json(bin.len(), None), &bin),
    )
    .unwrap();

    for bad_out in [
        "../escape.mesh",
        "/tmp/escape.mesh",
        "\\Windows\\a.mesh",
        "C:\\escape.mesh",
    ] {
        let out = Command::new(mp())
            .current_dir(&proj)
            .args(["bake", "mesh", "good.glb", "--out", bad_out, "--json"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "bad_out={bad_out}");
        let v: Value = serde_json::from_slice(&out.stdout).expect("single json");
        assert_eq!(v["ok"], false);
    }

    for bad_uri in [
        "../secret.bin",
        "/etc/passwd",
        "\\\\server\\a.bin",
        "C:\\\\evil.bin",
    ] {
        let gltf = gltf_json(bin.len(), Some(bad_uri));
        let path = proj.join("evil.gltf");
        fs::write(&path, gltf).unwrap();
        let out = Command::new(mp())
            .current_dir(&proj)
            .args(["bake", "mesh", "evil.gltf", "--out", "out/evil", "--json"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "bad_uri={bad_uri}");
        let v: Value = serde_json::from_slice(&out.stdout).expect("single json");
        assert_eq!(v["ok"], false);
        let err = v["error"].as_str().unwrap_or("");
        assert!(
            !err.contains("No such file") && !err.contains("not found"),
            "bad_uri={bad_uri} should fail on containment, got: {v}"
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rejects_multi_primitive_and_honors_declared_material_index() {
    let dir = temp_dir("multi_mat");
    let bin = tri_bin();

    // Multi-primitive glTF fails closed naming both counts.
    let multi = format!(
        r#"{{
  "asset": {{ "version": "2.0" }},
  "buffers": [ {{ "byteLength": {} }} ],
  "bufferViews": [
    {{ "buffer": 0, "byteOffset": 0, "byteLength": 36 }},
    {{ "buffer": 0, "byteOffset": 36, "byteLength": 6 }}
  ],
  "accessors": [
    {{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" }},
    {{ "bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR" }}
  ],
  "meshes": [
    {{ "primitives": [
      {{ "attributes": {{ "POSITION": 0 }}, "indices": 1 }},
      {{ "attributes": {{ "POSITION": 0 }}, "indices": 1 }}
    ] }}
  ]
}}"#,
        bin.len()
    );
    let multi_path = dir.join("multi.glb");
    fs::write(&multi_path, build_glb(&multi, &bin)).unwrap();
    let out = Command::new(mp())
        .current_dir(&dir)
        .args([
            "bake",
            "mesh",
            "multi.glb",
            "--out",
            "out/multi",
            "--legacy-mpm1",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let v: Value = serde_json::from_slice(&out.stdout).expect("single json");
    let err = v["error"].as_str().unwrap_or("");
    assert!(
        err.contains("meshes=1") && err.contains("primitives=2"),
        "expected both counts in error: {err}"
    );

    // Primitive referencing material index 1 uses material[1], not material[0].
    let mat1 = format!(
        r#"{{
  "asset": {{ "version": "2.0" }},
  "buffers": [ {{ "byteLength": {} }} ],
  "bufferViews": [
    {{ "buffer": 0, "byteOffset": 0, "byteLength": 36 }},
    {{ "buffer": 0, "byteOffset": 36, "byteLength": 6 }}
  ],
  "accessors": [
    {{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" }},
    {{ "bufferView": 1, "componentType": 5123, "count": 3, "type": "SCALAR" }}
  ],
  "materials": [
    {{ "pbrMetallicRoughness": {{ "baseColorFactor": [1.0, 0.0, 0.0, 1.0] }} }},
    {{ "pbrMetallicRoughness": {{ "baseColorFactor": [0.0, 0.0, 1.0, 1.0] }} }}
  ],
  "meshes": [
    {{ "primitives": [ {{ "attributes": {{ "POSITION": 0 }}, "indices": 1, "material": 1 }} ] }}
  ]
}}"#,
        bin.len()
    );
    let mat1_path = dir.join("mat1.glb");
    fs::write(&mat1_path, build_glb(&mat1, &bin)).unwrap();
    let out_mat = Command::new(mp())
        .current_dir(&dir)
        .args(["bake", "mesh", "mat1.glb", "--out", "out/mat1", "--json"])
        .output()
        .unwrap();
    assert_eq!(out_mat.status.code(), Some(0));
    let meta: Value =
        serde_json::from_str(&fs::read_to_string(dir.join("out/mat1.mesh.json")).unwrap()).unwrap();
    assert_eq!(meta["base_color"], serde_json::json!([0.0, 0.0, 1.0, 1.0]));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn inspect_mpm2_reports_deterministic_metrics_and_enforces_budgets() {
    let dir = temp_dir("inspect");
    let bin = tri_bin();
    fs::write(dir.join("tri.bin"), &bin).unwrap();
    fs::write(dir.join("tri.gltf"), gltf_json(bin.len(), Some("tri.bin"))).unwrap();

    // Bake to MPM2
    let bake_out = Command::new(mp())
        .current_dir(&dir)
        .args(["bake", "mesh", "tri.gltf", "--out", "out/tri", "--json"])
        .output()
        .unwrap();
    assert_eq!(
        bake_out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&bake_out.stdout)
    );

    // Inspect twice and verify byte-identical deterministic JSON <= 8,192 B
    let inspect1 = Command::new(mp())
        .current_dir(&dir)
        .args(["bake", "mesh", "out/tri.mesh", "--inspect", "--json"])
        .output()
        .unwrap();
    let inspect2 = Command::new(mp())
        .current_dir(&dir)
        .args(["bake", "mesh", "out/tri.mesh", "--inspect", "--json"])
        .output()
        .unwrap();
    assert_eq!(inspect1.status.code(), Some(0));
    assert_eq!(inspect1.stdout, inspect2.stdout);
    assert!(inspect1.stdout.len() <= 8_192);
    let v: Value = serde_json::from_slice(&inspect1.stdout).expect("inspect json");
    assert_eq!(v["ok"], true);
    assert_eq!(v["format"], "MPM2");
    assert_eq!(v["vertex_count"], 3);
    assert_eq!(v["triangle_count"], 1);
    assert!(v["sha256"].as_str().unwrap().len() == 64);
    assert!(v["bounding_sphere_radius"].as_f64().unwrap().is_finite());

    // Budget failure in inspect mode (exit 3)
    let over_tris_i = Command::new(mp())
        .current_dir(&dir)
        .args([
            "bake",
            "mesh",
            "out/tri.mesh",
            "--inspect",
            "--max-triangles",
            "0",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(over_tris_i.status.code(), Some(3));
    let over_verts_i = Command::new(mp())
        .current_dir(&dir)
        .args([
            "bake",
            "mesh",
            "out/tri.mesh",
            "--inspect",
            "--max-vertices",
            "2",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(over_verts_i.status.code(), Some(3));

    // Budget failure in bake mode (exit 3)
    let over_tris_b = Command::new(mp())
        .current_dir(&dir)
        .args([
            "bake",
            "mesh",
            "tri.gltf",
            "--out",
            "out/tri_b",
            "--max-triangles",
            "0",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(over_tris_b.status.code(), Some(3));
    let over_verts_b = Command::new(mp())
        .current_dir(&dir)
        .args([
            "bake",
            "mesh",
            "tri.gltf",
            "--out",
            "out/tri_v",
            "--max-vertices",
            "2",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(over_verts_b.status.code(), Some(3));

    // Corrupt/truncated MPM2 fails closed with exit 2
    fs::write(dir.join("bad.mesh"), b"MPM2truncated").unwrap();
    let bad = Command::new(mp())
        .current_dir(&dir)
        .args(["bake", "mesh", "bad.mesh", "--inspect", "--json"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));

    let _ = fs::remove_dir_all(&dir);
}
