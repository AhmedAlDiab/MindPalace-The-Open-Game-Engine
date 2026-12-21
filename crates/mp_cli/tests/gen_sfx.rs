//! Integration tests for `mp gen sfx`.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use mp_runtime::audio::decode_wav;

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn temp_dir(tag: &str) -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-gen-sfx-{tag}-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn generates_all_nine_presets_deduped_sorted_and_round_trippable() {
    let dir = temp_dir("all9");
    let out = Command::new(mp())
        .args([
            "gen",
            "sfx",
            dir.to_str().unwrap(),
            "--preset",
            "win,click,pop,chime,fail,slice,impact,ping,pluck,click",
            "--seed",
            "42",
            "--out",
            "assets/sfx",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let val: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(val["ok"], true);
    assert_eq!(val["out"], "assets/sfx");
    let files = val["files"].as_array().unwrap();
    assert_eq!(files.len(), 9);
    let names: Vec<&str> = files
        .iter()
        .map(|f| f["preset"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        vec![
            "chime", "click", "fail", "impact", "ping", "pluck", "pop", "slice", "win"
        ]
    );
    for f in files {
        let rel = f["path"].as_str().unwrap();
        assert!(!rel.starts_with('/'), "must be project-relative: {rel}");
        let wav = fs::read(dir.join(rel)).unwrap();
        let clip = decode_wav(&wav).expect("valid PCM16 WAV");
        assert_eq!(clip.frames(), f["frames"].as_u64().unwrap() as usize);
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rejects_bad_presets_and_cross_platform_escaping_out_paths() {
    let dir = temp_dir("reject");
    for bad_args in [
        vec!["--preset", "nope"],
        vec!["--preset", ""],
        vec!["--preset", "click", "--out", "../escape"],
        vec!["--preset", "click", "--out", "/etc/sfx"],
        vec!["--preset", "click", "--out", r"\Windows\sfx"],
        vec!["--preset", "click", "--out", r"C:\sfx"],
    ] {
        let mut cmd = Command::new(mp());
        cmd.args(["gen", "sfx", dir.to_str().unwrap()]);
        cmd.args(&bad_args);
        cmd.arg("--json");
        let out = cmd.output().unwrap();
        assert_eq!(out.status.code(), Some(1), "args={bad_args:?}");
        let val: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(val["ok"], false, "args={bad_args:?}");
    }
    let _ = fs::remove_dir_all(&dir);
}
