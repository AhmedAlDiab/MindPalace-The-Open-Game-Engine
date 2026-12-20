//! Integration tests for standalone `mp new --genre arcade|puzzle|grid|card` skeletons.

use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mp-genre-{tag}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn all_four_genres_scaffold_validate_and_simulate() {
    let mp = env!("CARGO_BIN_EXE_mp");
    for genre in ["arcade", "puzzle", "grid", "card"] {
        let root = temp_dir(genre);
        let new_out = Command::new(mp)
            .args(["new", root.to_str().unwrap(), "--genre", genre, "--json"])
            .output()
            .unwrap();
        assert!(
            new_out.status.success(),
            "new --genre {genre} failed: {}",
            String::from_utf8_lossy(&new_out.stdout)
        );
        let new_json: serde_json::Value = serde_json::from_slice(&new_out.stdout).unwrap();
        assert_eq!(new_json["ok"], true);
        assert_eq!(new_json["genre"], genre);

        let val_out = Command::new(mp)
            .args(["validate", root.to_str().unwrap(), "--json"])
            .output()
            .unwrap();
        assert!(
            val_out.status.success(),
            "validate {genre} failed: {}",
            String::from_utf8_lossy(&val_out.stdout)
        );

        let sim_out = Command::new(mp)
            .args(["sim", root.to_str().unwrap(), "--ticks", "5", "--json"])
            .output()
            .unwrap();
        assert!(
            sim_out.status.success(),
            "sim {genre} failed: {}",
            String::from_utf8_lossy(&sim_out.stdout)
        );
        let sim_json: serde_json::Value = serde_json::from_slice(&sim_out.stdout).unwrap();
        assert_eq!(sim_json["ok"], true);
        if genre == "grid" {
            assert_eq!(sim_json["entities"], 16);
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn unknown_genre_fails_before_creating_files() {
    let mp = env!("CARGO_BIN_EXE_mp");
    let root = temp_dir("bogus");
    let out = Command::new(mp)
        .args(["new", root.to_str().unwrap(), "--genre", "bogus", "--json"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(!root.exists());
}
