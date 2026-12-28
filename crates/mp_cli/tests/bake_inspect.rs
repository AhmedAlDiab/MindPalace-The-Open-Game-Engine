//! Integration tests for `mp bake font --inspect` and `mp bake atlas --inspect`
//! including budget gates and deterministic JSON output ceilings.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn temp_dir(tag: &str) -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("mp-bake-inspect-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn font_inspect_is_deterministic_enforces_budgets_and_rejects_corrupt() {
    let dir = temp_dir("font");
    let json_path = dir.join("sample.msdf.json");
    let rgba_path = dir.join("sample.msdf.rgba");
    std::fs::write(&rgba_path, vec![128u8; 8 * 8 * 4]).expect("write rgba");
    std::fs::write(
        &json_path,
        r#"{
  "version": 1,
  "image": "sample.msdf.rgba",
  "width": 8,
  "height": 8,
  "size": 32.0,
  "px_range": 4.0,
  "line_height": 36.0,
  "glyphs": {
    "A": { "x": 0, "y": 0, "w": 4, "h": 4, "advance": 8.0, "offset_x": 0.0, "offset_y": 0.0 },
    "B": { "x": 4, "y": 0, "w": 4, "h": 4, "advance": 8.0, "offset_x": 0.0, "offset_y": 0.0 }
  }
}"#,
    )
    .expect("write font json");

    let run1 = Command::new(mp())
        .args(["bake", "font"])
        .arg(&json_path)
        .args(["--inspect", "--json"])
        .output()
        .expect("run 1");
    let run2 = Command::new(mp())
        .args(["bake", "font"])
        .arg(&json_path)
        .args(["--inspect", "--json"])
        .output()
        .expect("run 2");
    assert_eq!(run1.status.code(), Some(0));
    assert_eq!(run1.stdout, run2.stdout);
    assert!(run1.stdout.len() <= 8_192);
    let parsed: serde_json::Value = serde_json::from_slice(&run1.stdout).expect("json");
    assert_eq!(parsed["ok"], true);
    assert_eq!(parsed["glyph_count"], 2);
    assert_eq!(parsed["bounds_ok"], true);
    assert_eq!(parsed["sha256"].as_str().map(str::len), Some(64));

    let over_glyphs = Command::new(mp())
        .args(["bake", "font"])
        .arg(&json_path)
        .args(["--inspect", "--max-glyphs", "1", "--json"])
        .output()
        .expect("over glyphs");
    assert_eq!(over_glyphs.status.code(), Some(3));

    let over_bytes = Command::new(mp())
        .args(["bake", "font"])
        .arg(&json_path)
        .args(["--inspect", "--max-bytes", "16", "--json"])
        .output()
        .expect("over bytes");
    assert_eq!(over_bytes.status.code(), Some(3));

    let corrupt = dir.join("corrupt.msdf.json");
    std::fs::write(&corrupt, b"{not json").expect("write corrupt");
    let bad = Command::new(mp())
        .args(["bake", "font"])
        .arg(&corrupt)
        .args(["--inspect", "--json"])
        .output()
        .expect("bad font");
    assert_eq!(bad.status.code(), Some(2));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn atlas_bake_then_inspect_enforces_budgets_and_rejects_corrupt() {
    let dir = temp_dir("atlas");
    let sprite_dir = dir.join("sprites");
    std::fs::create_dir_all(&sprite_dir).expect("sprites dir");
    mp_tools::write_png(sprite_dir.join("a.png"), 4, 4, &[255u8; 4 * 4 * 4]).expect("a.png");
    mp_tools::write_png(sprite_dir.join("b.png"), 4, 4, &[128u8; 4 * 4 * 4]).expect("b.png");

    let out_prefix = dir.join("baked").join("ui");
    let baked = Command::new(mp())
        .args(["bake", "atlas"])
        .arg(&sprite_dir)
        .arg("--out")
        .arg(&out_prefix)
        .arg("--json")
        .output()
        .expect("bake atlas");
    assert_eq!(
        baked.status.code(),
        Some(0),
        "stderr={} stdout={}",
        String::from_utf8_lossy(&baked.stderr),
        String::from_utf8_lossy(&baked.stdout)
    );
    let baked_json: serde_json::Value = serde_json::from_slice(&baked.stdout).expect("bake json");
    let atlas_path = PathBuf::from(baked_json["atlas_path"].as_str().expect("atlas_path"));

    let run1 = Command::new(mp())
        .args(["bake", "atlas"])
        .arg(&atlas_path)
        .args(["--inspect", "--json"])
        .output()
        .expect("inspect 1");
    let run2 = Command::new(mp())
        .args(["bake", "atlas"])
        .arg(&atlas_path)
        .args(["--inspect", "--json"])
        .output()
        .expect("inspect 2");
    assert_eq!(run1.status.code(), Some(0));
    assert_eq!(run1.stdout, run2.stdout);
    assert!(run1.stdout.len() <= 8_192);
    let parsed: serde_json::Value = serde_json::from_slice(&run1.stdout).expect("json");
    assert_eq!(parsed["ok"], true);
    assert_eq!(parsed["sprite_count"], 2);
    assert_eq!(parsed["duplicate_rects"], 0);
    assert_eq!(parsed["out_of_bounds_rects"], 0);
    assert_eq!(parsed["sha256"].as_str().map(str::len), Some(64));

    let over_sprites = Command::new(mp())
        .args(["bake", "atlas"])
        .arg(&atlas_path)
        .args(["--inspect", "--max-sprites", "1", "--json"])
        .output()
        .expect("over sprites");
    assert_eq!(over_sprites.status.code(), Some(3));

    let over_bytes = Command::new(mp())
        .args(["bake", "atlas"])
        .arg(&atlas_path)
        .args(["--inspect", "--max-bytes", "8", "--json"])
        .output()
        .expect("over bytes");
    assert_eq!(over_bytes.status.code(), Some(3));

    let corrupt = dir.join("corrupt.atlas.json");
    std::fs::write(&corrupt, b"{bad").expect("write corrupt");
    let bad = Command::new(mp())
        .args(["bake", "atlas"])
        .arg(&corrupt)
        .args(["--inspect", "--json"])
        .output()
        .expect("bad atlas");
    assert_eq!(bad.status.code(), Some(2));

    let _ = std::fs::remove_dir_all(&dir);
}
