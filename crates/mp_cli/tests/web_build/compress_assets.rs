//! Integration tests for `mp build web --compress-assets`.

use std::fs;

use super::fake_tools::{FAKE_BINDGEN_OK, FAKE_CARGO_OK, path_with, run_mp, write_tool};
use super::helpers::{TempDir, base_project};

#[test]
fn build_web_compress_assets_gzips_rgba_validates_and_default_leaves_raw() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);

    let tex_dir = project.join("assets/textures");
    fs::create_dir_all(&tex_dir).expect("create textures dir");
    let raw_rgba = vec![0x42u8; 128 * 128 * 4];
    fs::write(tex_dir.join("art.atlas.rgba"), &raw_rgba).expect("write rgba");

    let bin = temp.join("bin");
    write_tool(&bin, "cargo", FAKE_CARGO_OK);
    write_tool(&bin, "wasm-bindgen", FAKE_BINDGEN_OK);
    let envs = vec![("PATH", path_with(&bin))];

    let compressed_out = temp.join("compressed");
    let comp = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--out",
            compressed_out.to_str().unwrap(),
            "--compress-assets",
            "--json",
        ],
        &envs,
    );
    assert_eq!(
        comp.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&comp.stderr)
    );
    let gz_path = compressed_out.join("assets/textures/art.atlas.rgba.gz");
    assert!(gz_path.is_file(), "expected compressed .rgba.gz asset");
    assert!(
        !compressed_out
            .join("assets/textures/art.atlas.rgba")
            .exists(),
        "raw .rgba should not be staged when compressed"
    );
    let gz_bytes = fs::read(&gz_path).expect("read gz");
    assert_eq!(
        &gz_bytes[..3],
        &[0x1f, 0x8b, 0x08],
        "expected RFC 1952 gzip header"
    );
    assert!(
        gz_bytes.len() * 5 < raw_rgba.len(),
        "expected > 5x compression: raw={} gz={}",
        raw_rgba.len(),
        gz_bytes.len()
    );
    let manifest_text =
        fs::read_to_string(compressed_out.join("mp_web.json")).expect("read manifest");
    assert!(manifest_text.contains("assets/textures/art.atlas.rgba.gz"));

    let val = run_mp(
        None,
        &[
            "build",
            "web",
            "--validate-only",
            compressed_out.to_str().unwrap(),
            "--json",
        ],
        &[],
    );
    assert_eq!(
        val.status.code(),
        Some(0),
        "validate-only failed: {}\n{}",
        String::from_utf8_lossy(&val.stdout),
        String::from_utf8_lossy(&val.stderr)
    );

    let default_out = temp.join("default");
    let def = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--out",
            default_out.to_str().unwrap(),
            "--json",
        ],
        &envs,
    );
    assert_eq!(
        def.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&def.stderr)
    );
    assert!(default_out.join("assets/textures/art.atlas.rgba").is_file());
    assert!(
        !default_out
            .join("assets/textures/art.atlas.rgba.gz")
            .exists()
    );
    let def_manifest = fs::read_to_string(default_out.join("mp_web.json")).expect("read manifest");
    assert!(def_manifest.contains("assets/textures/art.atlas.rgba"));
    assert!(!def_manifest.contains(".rgba.gz"));
}
