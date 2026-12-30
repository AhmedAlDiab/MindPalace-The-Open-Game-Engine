//! Integration tests for `mp bake atlas --scale`, `--preview-png`, and overflow hints.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn fixture_dir() -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-bake-scale-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("fixture dir");
    dir
}

#[test]
fn bake_atlas_scale_doubles_dimensions_and_writes_preview_png() {
    let dir = fixture_dir();
    let sprites = dir.join("sprites");
    std::fs::create_dir_all(&sprites).unwrap();
    let sprite_path = sprites.join("hero.png");
    let rgba = [255u8, 0, 0, 255].repeat(4 * 4);
    mp_tools::write_png(&sprite_path, 4, 4, &rgba).unwrap();

    let out_prefix = dir.join("out/atlas");
    let preview_png = dir.join("out/preview.png");
    let out = Command::new(mp())
        .args([
            "bake",
            "atlas",
            sprites.to_str().unwrap(),
            "--out",
            out_prefix.to_str().unwrap(),
            "--scale",
            "2",
            "--no-trim",
            "--padding",
            "0",
            "--extrude",
            "0",
            "--preview-png",
            preview_png.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true);
    let meta_text = std::fs::read_to_string(dir.join("out/atlas.atlas.json")).unwrap();
    let meta: serde_json::Value = serde_json::from_str(&meta_text).unwrap();
    assert_eq!(meta["frames"]["hero"]["w"], 8);
    assert_eq!(meta["frames"]["hero"]["h"], 8);

    let png_bytes = std::fs::read(&preview_png).unwrap();
    assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

    // Overflow hint check for max_size <= 2048.
    let too_small = Command::new(mp())
        .args([
            "bake",
            "atlas",
            sprites.to_str().unwrap(),
            "--out",
            dir.join("small/atlas").to_str().unwrap(),
            "--scale",
            "2",
            "--max-size",
            "4",
            "--padding",
            "0",
            "--extrude",
            "0",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(too_small.status.code(), Some(1));
    let tv: serde_json::Value = serde_json::from_slice(&too_small.stdout).unwrap();
    assert!(
        tv["error"]
            .as_str()
            .unwrap()
            .contains("retry with --max-size 4096"),
        "missing hint: {tv}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
