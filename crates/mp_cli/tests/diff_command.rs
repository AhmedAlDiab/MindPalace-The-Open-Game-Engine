//! Cross-platform integration tests for `mp diff` visual PNG comparison.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use mp_tools::png_ops::read_png;

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn fixture_dir() -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-diff-png-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create fixture dir");
    std::fs::canonicalize(&dir).expect("canonicalize fixture dir")
}

fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) {
    mp_tools::write_png(path, width, height, rgba).expect("write png");
}

#[test]
fn identical_pngs_exit_zero_and_repeat_deterministically() {
    let dir = fixture_dir();
    let a = dir.join("a.png");
    let b = dir.join("b.png");
    let rgba = vec![40u8; 8 * 8 * 4];
    write_png(&a, 8, 8, &rgba);
    write_png(&b, 8, 8, &rgba);

    let r1 = Command::new(mp())
        .args(["diff", a.to_str().unwrap(), b.to_str().unwrap(), "--json"])
        .output()
        .expect("run 1");
    let r2 = Command::new(mp())
        .args(["diff", a.to_str().unwrap(), b.to_str().unwrap(), "--json"])
        .output()
        .expect("run 2");

    assert_eq!(r1.status.code(), Some(0));
    assert_eq!(r1.stdout, r2.stdout);
    assert!(r1.stdout.len() <= 8_192);
    let parsed: serde_json::Value = serde_json::from_slice(&r1.stdout).expect("json");
    assert_eq!(parsed["identical"], true);
    assert_eq!(parsed["changed_pixels"], 0);
    assert_eq!(parsed["dimension_mismatch"], false);
    assert_eq!(parsed["max_channel_delta"], 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn known_patch_reports_bbox_delta_and_writes_diff_png() {
    let dir = fixture_dir();
    let a = dir.join("base.png");
    let b = dir.join("cand.png");
    let out = dir.join("diff.png");
    let base = vec![50u8; 10 * 10 * 4];
    let mut cand = base.clone();
    // Modify a 2x2 patch at (3, 4) with delta 40 on the R channel.
    for y in 4..6 {
        for x in 3..5 {
            let i = (y * 10 + x) * 4;
            cand[i] = 90;
        }
    }
    write_png(&a, 10, 10, &base);
    write_png(&b, 10, 10, &cand);

    let r = Command::new(mp())
        .args([
            "diff",
            a.to_str().unwrap(),
            b.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("diff patch");
    assert_eq!(r.status.code(), Some(3));
    assert!(r.stdout.len() <= 8_192);
    let parsed: serde_json::Value = serde_json::from_slice(&r.stdout).expect("json");
    assert_eq!(parsed["identical"], false);
    assert_eq!(parsed["changed_pixels"], 4);
    assert_eq!(parsed["max_channel_delta"], 40);
    assert_eq!(parsed["changed_bbox"], serde_json::json!([3, 4, 2, 2]));
    let diff_img = read_png(&out).expect("readable diff png");
    assert_eq!((diff_img.width, diff_img.height), (10, 10));

    // Threshold absorbs delta -> exit 0.
    let r_tol = Command::new(mp())
        .args([
            "diff",
            a.to_str().unwrap(),
            b.to_str().unwrap(),
            "--threshold",
            "40",
            "--json",
        ])
        .output()
        .expect("diff threshold");
    assert_eq!(r_tol.status.code(), Some(0));

    // max-diff-pct allows 4% -> exit 0.
    let r_pct = Command::new(mp())
        .args([
            "diff",
            a.to_str().unwrap(),
            b.to_str().unwrap(),
            "--max-diff-pct",
            "5.0",
            "--json",
        ])
        .output()
        .expect("diff max pct");
    assert_eq!(r_pct.status.code(), Some(0));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mismatched_dimensions_and_missing_files_return_expected_exits() {
    let dir = fixture_dir();
    let a = dir.join("small.png");
    let b = dir.join("large.png");
    write_png(&a, 4, 4, &[10u8; 4 * 4 * 4]);
    write_png(&b, 6, 4, &[10u8; 6 * 4 * 4]);

    let r = Command::new(mp())
        .args(["diff", a.to_str().unwrap(), b.to_str().unwrap(), "--json"])
        .output()
        .expect("mismatch");
    assert_eq!(r.status.code(), Some(3));
    let parsed: serde_json::Value = serde_json::from_slice(&r.stdout).expect("json");
    assert_eq!(parsed["dimension_mismatch"], true);

    let missing = dir.join("nope.png");
    let r_missing = Command::new(mp())
        .args([
            "diff",
            a.to_str().unwrap(),
            missing.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("missing");
    assert_eq!(r_missing.status.code(), Some(2));

    let _ = std::fs::remove_dir_all(&dir);
}
