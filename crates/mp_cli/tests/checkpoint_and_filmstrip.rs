//! Integration tests for `mp checkpoint save|restore|diff|list` and `mp snap --filmstrip`.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mp-cp-film-{tag}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    dir
}

#[test]
fn checkpoint_save_diff_list_restore_and_rejects_traversal() {
    let dir = temp_dir("cp");
    let scene = dir.join("scenes/main.scene.json");
    let original_scene = br#"{"version":1,"name":"cp","demo_motion":true,"canvas":{"width":200,"height":200},"root_entities":[]}"#;
    let original_script = b"--!strict\nreturn {}\n";
    std::fs::write(&scene, original_scene).unwrap();
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(dir.join("scripts/main.luau"), original_script).unwrap();
    std::fs::write(dir.join("baseline.sha256"), "deadbeef\n").unwrap();

    // Reject unsafe IDs.
    for bad in ["../evil", "a/b", "a\\b", "..", ".hidden", ""] {
        let out = Command::new(mp())
            .args(["checkpoint", "save", bad, dir.to_str().unwrap(), "--json"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "bad id={bad:?}");
    }

    // Save.
    let save = Command::new(mp())
        .args([
            "checkpoint",
            "save",
            "base_1",
            dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(save.status.code(), Some(0));
    let save_j: serde_json::Value = serde_json::from_slice(&save.stdout).unwrap();
    assert_eq!(save_j["ok"], true);
    assert_eq!(save_j["file_count"], 3);
    assert!(save_j["files"].get("scenes/main.scene.json").is_some());
    assert!(save_j["files"].get("scripts/main.luau").is_some());

    // List.
    let list = Command::new(mp())
        .args(["checkpoint", "list", dir.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert_eq!(list.status.code(), Some(0));
    let list_j: serde_json::Value = serde_json::from_slice(&list.stdout).unwrap();
    assert_eq!(list_j["checkpoints"].as_array().unwrap().len(), 1);
    assert_eq!(list_j["checkpoints"][0]["id"], "base_1");

    // Modify scene, add extra script, remove baseline.
    std::fs::write(&scene, b"{\"version\":1,\"name\":\"modified\"}").unwrap();
    std::fs::write(dir.join("scripts/extra.luau"), b"-- extra\n").unwrap();
    std::fs::remove_file(dir.join("baseline.sha256")).unwrap();

    // Diff.
    let diff = Command::new(mp())
        .args([
            "checkpoint",
            "diff",
            "base_1",
            dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(diff.status.code(), Some(0));
    let diff_j: serde_json::Value = serde_json::from_slice(&diff.stdout).unwrap();
    assert_eq!(diff_j["changed"].as_array().unwrap().len(), 1);
    assert_eq!(diff_j["changed"][0]["path"], "scenes/main.scene.json");
    assert_eq!(diff_j["added"].as_array().unwrap().len(), 1);
    assert_eq!(diff_j["added"][0]["path"], "scripts/extra.luau");
    assert_eq!(diff_j["removed"].as_array().unwrap().len(), 1);
    assert_eq!(diff_j["removed"][0]["path"], "baseline.sha256");

    // Restore.
    let restore = Command::new(mp())
        .args([
            "checkpoint",
            "restore",
            "base_1",
            dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(restore.status.code(), Some(0));
    assert_eq!(std::fs::read(&scene).unwrap(), original_scene);
    assert_eq!(
        std::fs::read(dir.join("scripts/main.luau")).unwrap(),
        original_script
    );
    assert_eq!(
        std::fs::read(dir.join("baseline.sha256")).unwrap(),
        b"deadbeef\n"
    );
    assert!(!dir.join("scripts/extra.luau").exists());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn snap_filmstrip_renders_contact_sheet_and_supports_ticks_mode() {
    let dir = temp_dir("film");
    let scene = dir.join("scenes/main.scene.json");
    std::fs::write(
        &scene,
        r#"{"version":1,"name":"mv","demo_motion":true,"canvas":{"width":120,"height":160},"root_entities":[{"id":1,"name":"orb","components":{"Transform":{"x":60.0,"y":80.0},"ShapeSdf":{"shape":"circle","size":[24.0,24.0],"fill":[0.9,0.3,0.2,1.0]}}}]}"#,
    )
    .unwrap();
    let out_png = dir.join("strip.png");
    let out = Command::new(mp())
        .args([
            "snap",
            "--scene",
            scene.to_str().unwrap(),
            "--filmstrip",
            "--count",
            "4",
            "--step",
            "10",
            "--width",
            "64",
            "--height",
            "80",
            "--out",
            out_png.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.stdout.len() <= 16_384, "filmstrip JSON > 16 KB");
    let j: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(j["ok"], true);
    assert_eq!(j["mode"], "filmstrip");
    assert_eq!(j["width"], 64 * 4);
    assert_eq!(j["height"], 80 + 16);
    let frames = j["frames"].as_array().unwrap();
    assert_eq!(frames.len(), 4);
    assert_eq!(frames[0]["tick"], 0);
    assert_eq!(frames[0]["changed"], false);
    assert_eq!(frames[3]["tick"], 30);
    assert_eq!(frames[3]["changed"], true);

    let img = mp_tools::png_ops::read_png(&out_png).expect("valid PNG");
    assert_eq!(img.width, 256);
    assert_eq!(img.height, 96);
    let mut cell0 = Vec::new();
    let mut cell3 = Vec::new();
    for y in 0..80usize {
        let row = y * (img.width as usize) * 4;
        cell0.extend_from_slice(&img.rgba[row..row + 64 * 4]);
        cell3.extend_from_slice(&img.rgba[row + 192 * 4..row + 256 * 4]);
    }
    assert_ne!(cell0, cell3, "moving ticks must render distinct pixels");

    // Explicit --ticks mode.
    let out_ticks = dir.join("strip_ticks.png");
    let t_res = Command::new(mp())
        .args([
            "snap",
            "--scene",
            scene.to_str().unwrap(),
            "--filmstrip",
            "--ticks",
            "0,12,24",
            "--width",
            "64",
            "--height",
            "80",
            "--out",
            out_ticks.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(t_res.status.code(), Some(0));
    let tj: serde_json::Value = serde_json::from_slice(&t_res.stdout).unwrap();
    assert_eq!(tj["frames"].as_array().unwrap().len(), 3);
    assert_eq!(tj["frames"][1]["tick"], 12);

    // Compatibility: --ticks with --count succeeds, with --ticks authoritative.
    let both = Command::new(mp())
        .args([
            "snap",
            "--scene",
            scene.to_str().unwrap(),
            "--filmstrip",
            "--ticks",
            "0,5",
            "--count",
            "2",
            "--out",
            dir.join("both.png").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(both.status.code(), Some(0));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn checkpoint_delete_and_prune_keep_newest_and_reject_unsafe_ids() {
    let dir = temp_dir("del-prune");
    std::fs::write(
        dir.join("scenes/main.scene.json"),
        br#"{"version":1,"name":"cp","canvas":{"width":64,"height":64},"root_entities":[]}"#,
    )
    .unwrap();
    let git_dir = dir.join(".git");
    std::fs::create_dir_all(&git_dir).unwrap();
    std::fs::write(git_dir.join("HEAD"), "ref: refs/heads/main\n").unwrap();

    // Traversal rejection on delete.
    for bad in ["../evil", "a/b", "a\\b", "..", ".hidden", ""] {
        let out = Command::new(mp())
            .args(["checkpoint", "delete", bad, dir.to_str().unwrap(), "--json"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(1), "bad delete id={bad:?}");
    }

    // Missing ID error on delete.
    let missing = Command::new(mp())
        .args([
            "checkpoint",
            "delete",
            "does_not_exist",
            dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(2));

    // Save 4 checkpoints in deterministic order (names deliberately unsorted).
    for id in ["z_first", "m_second", "a_third", "b_fourth"] {
        let out = Command::new(mp())
            .args(["checkpoint", "save", id, dir.to_str().unwrap(), "--json"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0));
    }

    // Delete one explicitly.
    let del = Command::new(mp())
        .args([
            "checkpoint",
            "delete",
            "m_second",
            dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(del.status.code(), Some(0));
    let dj: serde_json::Value = serde_json::from_slice(&del.stdout).unwrap();
    assert_eq!(dj["ok"], true);
    assert_eq!(dj["id"], "m_second");
    assert_eq!(dj["deleted"], true);

    // Prune keeping newest 2 -> keeps b_fourth, a_third; deletes z_first.
    let prune = Command::new(mp())
        .args([
            "checkpoint",
            "prune",
            "--keep",
            "2",
            dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(prune.status.code(), Some(0));
    let pj: serde_json::Value = serde_json::from_slice(&prune.stdout).unwrap();
    assert_eq!(pj["ok"], true);
    assert_eq!(pj["keep"], 2);
    assert_eq!(pj["kept"], serde_json::json!(["b_fourth", "a_third"]));
    assert_eq!(pj["deleted"], serde_json::json!(["z_first"]));

    // Prune --keep 0 clears the rest without touching .git.
    let clear = Command::new(mp())
        .args([
            "checkpoint",
            "prune",
            "--keep",
            "0",
            dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(clear.status.code(), Some(0));
    let cj: serde_json::Value = serde_json::from_slice(&clear.stdout).unwrap();
    assert_eq!(cj["kept"], serde_json::json!([]));
    assert_eq!(cj["deleted"], serde_json::json!(["b_fourth", "a_third"]));
    assert_eq!(
        std::fs::read_to_string(git_dir.join("HEAD")).unwrap(),
        "ref: refs/heads/main\n"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn snap_filmstrip_renders_ui_and_rejects_oversized_sheet() {
    let dir = temp_dir("film-ui");
    let scene = dir.join("scenes/ui.scene.json");
    std::fs::write(
        &scene,
        r#"{"version":1,"name":"ui_only","canvas":{"width":120,"height":160,"background":[0.0,0.0,0.0,1.0]},"root_entities":[],"ui":{"root":{"type":"stack","padding":[12,12,12,12],"fill":[0.2,0.8,0.4,1.0],"children":[{"type":"button","label":"PLAY","width":96,"height":64}]}}}"#,
    )
    .unwrap();
    let out_png = dir.join("ui_strip.png");
    let ok = Command::new(mp())
        .args([
            "snap",
            "--scene",
            scene.to_str().unwrap(),
            "--filmstrip",
            "--count",
            "1",
            "--width",
            "64",
            "--height",
            "80",
            "--out",
            out_png.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        ok.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&ok.stdout),
        String::from_utf8_lossy(&ok.stderr)
    );
    let img = mp_tools::png_ops::read_png(&out_png).expect("valid PNG");
    let mut non_black = 0usize;
    for y in 0..80usize {
        let row = y * (img.width as usize) * 4;
        for px in img.rgba[row..row + 64 * 4].as_chunks::<4>().0 {
            if px[0] > 0 || px[1] > 0 || px[2] > 0 {
                non_black += 1;
            }
        }
    }
    assert!(
        non_black > 100,
        "expected filmstrip to render authored UI pixels, got {non_black}"
    );

    // Oversized sheet request (32 * 2048 * 2064 * 4 > 64 MiB) must fail cleanly with exit 1.
    let too_big = Command::new(mp())
        .args([
            "snap",
            "--scene",
            scene.to_str().unwrap(),
            "--filmstrip",
            "--count",
            "32",
            "--width",
            "2048",
            "--height",
            "2048",
            "--out",
            dir.join("huge.png").to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(too_big.status.code(), Some(1));
    let tj: serde_json::Value = serde_json::from_slice(&too_big.stdout).unwrap();
    assert_eq!(tj["ok"], false);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn snap_filmstrip_allows_count_alongside_ticks_with_ticks_authoritative() {
    let dir = temp_dir("filmstrip_count_ticks");
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    let scene = dir.join("scenes/main.scene.json");
    std::fs::write(
        &scene,
        r#"{"version":1,"name":"strip","canvas":{"width":64,"height":64},"root_entities":[{"id":1,"name":"dot","components":{"Transform":{"x":32,"y":32},"ShapeSdf":{"shape":"circle","size":[20,20],"fill":[1,0,0,1]}}}]}"#,
    )
    .unwrap();
    let out_png = dir.join("strip.png");
    let out = Command::new(mp())
        .args([
            "snap",
            "--scene",
            scene.to_str().unwrap(),
            "--filmstrip",
            "--count",
            "3",
            "--ticks",
            "10,20,30",
            "--out",
            out_png.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true);
    let frames = v["frames"].as_array().expect("frames array");
    assert_eq!(frames.len(), 3);
    assert_eq!(frames[0]["tick"], 10);
    assert_eq!(frames[1]["tick"], 20);
    assert_eq!(frames[2]["tick"], 30);
    let _ = std::fs::remove_dir_all(&dir);
}
