//! Integration tests for `--expect-rev` optimistic concurrency and `mp scene undo`.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn fixture_dir() -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-scene-rev-undo-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create fixture dir");
    dir
}

const SCENE_LF: &str = "{\n  \"version\": 1,\n  \"name\": \"rev_test\",\n  \"canvas\": { \"width\": 540, \"height\": 1200 },\n  \"root_entities\": []\n}\n";

fn run_json(args: &[&str]) -> (Option<i32>, serde_json::Value) {
    let out = Command::new(mp()).args(args).output().expect("run mp");
    let text = String::from_utf8(out.stdout).expect("utf8 stdout");
    let value: serde_json::Value = serde_json::from_str(text.trim())
        .unwrap_or_else(|e| panic!("not single JSON ({e}) for {args:?}: {text:?}"));
    (out.status.code(), value)
}

#[test]
fn rev_is_crlf_invariant_and_shared_by_validate_and_map() {
    let dir = fixture_dir();
    let scene = dir.join("scene.json");
    std::fs::write(&scene, SCENE_LF).unwrap();
    let sp = scene.to_str().unwrap();

    let (c1, v1) = run_json(&["validate", sp, "--json"]);
    let (c2, m1) = run_json(&["map", sp, "--json"]);
    assert_eq!(c1, Some(0));
    assert_eq!(c2, Some(0));
    let rev_lf = v1["rev"].as_str().expect("validate rev").to_owned();
    assert_eq!(rev_lf.len(), 16);
    assert_eq!(m1["scene_rev"], rev_lf);

    std::fs::write(&scene, SCENE_LF.replace('\n', "\r\n")).unwrap();
    let (c3, v2) = run_json(&["validate", sp, "--json"]);
    assert_eq!(c3, Some(0));
    assert_eq!(v2["rev"], rev_lf, "LF and CRLF must hash identically");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn expect_rev_guards_stale_writes_and_reports_conflict_diff() {
    let dir = fixture_dir();
    let scene = dir.join("scene.json");
    std::fs::write(&scene, SCENE_LF).unwrap();
    let sp = scene.to_str().unwrap();

    let (_, val) = run_json(&["validate", sp, "--json"]);
    let rev0 = val["rev"].as_str().unwrap().to_owned();

    // Matching rev succeeds and returns updated rev.
    let (c_set, set_ok) = run_json(&[
        "scene",
        "set",
        sp,
        "canvas.width",
        "720",
        "--expect-rev",
        &rev0,
        "--json",
    ]);
    assert_eq!(c_set, Some(0));
    assert_eq!(set_ok["prev_rev"], rev0);
    let rev1 = set_ok["rev"].as_str().unwrap().to_owned();
    assert_ne!(rev0, rev1);

    // Stale rev0 against disk rev1 exits 5 with REV_MISMATCH + structured diff.
    let before = std::fs::read_to_string(&scene).unwrap();
    let (c_conflict, conflict) = run_json(&[
        "scene",
        "patch",
        sp,
        r#"[{"op":"replace","path":"/canvas/height","value":1000}]"#,
        "--expect-rev",
        &rev0,
        "--json",
    ]);
    assert_eq!(c_conflict, Some(5));
    assert_eq!(conflict["ok"], false);
    assert_eq!(conflict["exit_code"], 5);
    assert_eq!(conflict["error_code"], "REV_MISMATCH");
    assert_eq!(conflict["expected_rev"], rev0);
    assert_eq!(conflict["actual_rev"], rev1);
    assert!(conflict["diff"].is_object(), "expected diff: {conflict}");
    assert_eq!(std::fs::read_to_string(&scene).unwrap(), before);

    // Matching rev1 patch succeeds.
    let (c_patch, patch_ok) = run_json(&[
        "scene",
        "patch",
        sp,
        r#"[{"op":"replace","path":"/canvas/height","value":1000}]"#,
        "--expect-rev",
        &rev1,
        "--json",
    ]);
    assert_eq!(c_patch, Some(0));
    assert_eq!(patch_ok["prev_rev"], rev1);
    let rev2 = patch_ok["rev"].as_str().unwrap().to_owned();
    assert_ne!(rev1, rev2);

    // External hand edit also invalidates expect-rev.
    std::fs::write(&scene, before.replace("720", "1080")).unwrap();
    let (c_ext, ext_err) = run_json(&[
        "scene",
        "set",
        sp,
        "canvas.width",
        "900",
        "--expect-rev",
        &rev2,
        "--json",
    ]);
    assert_eq!(c_ext, Some(5));
    assert_eq!(ext_err["error_code"], "REV_MISMATCH");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn undo_restores_previous_bytes_and_ignores_dry_run_or_noop() {
    let dir = fixture_dir();
    let scene = dir.join("scene.json");
    std::fs::write(&scene, SCENE_LF).unwrap();
    let sp = scene.to_str().unwrap();

    // No undo snapshot yet.
    let (c_empty, empty) = run_json(&["scene", "undo", sp, "--json"]);
    assert_eq!(c_empty, Some(2));
    assert_eq!(empty["error_code"], "NO_UNDO_SNAPSHOT");

    // Mutate once (saves SCENE_LF as the undo snapshot).
    let (c1, _) = run_json(&["scene", "set", sp, "canvas.width", "720", "--json"]);
    assert_eq!(c1, Some(0));
    let edited = std::fs::read_to_string(&scene).unwrap();
    assert!(edited.contains("720"));

    // Dry-run and no-op must NOT clobber the undo snapshot.
    let (cd, _) = run_json(&[
        "scene",
        "set",
        sp,
        "canvas.width",
        "900",
        "--dry-run",
        "--json",
    ]);
    assert_eq!(cd, Some(0));
    let (cn, _) = run_json(&["scene", "set", sp, "canvas.width", "720", "--json"]);
    assert_eq!(cn, Some(0));

    // Undo dry-run reports restoration without changing disk.
    let (cu_dry, u_dry) = run_json(&["scene", "undo", sp, "--dry-run", "--json"]);
    assert_eq!(cu_dry, Some(0));
    assert_eq!(u_dry["status"], "dry-run");
    assert_eq!(u_dry["would_change"], true);
    assert_eq!(u_dry["changed"], false);
    assert_eq!(std::fs::read_to_string(&scene).unwrap(), edited);

    // Real undo restores SCENE_LF byte-for-byte and consumes the snapshot.
    let (cu, u_ok) = run_json(&["scene", "undo", sp, "--json"]);
    assert_eq!(cu, Some(0));
    assert_eq!(u_ok["status"], "restored");
    assert_eq!(u_ok["changed"], true);
    assert_eq!(std::fs::read_to_string(&scene).unwrap(), SCENE_LF);

    // Second undo fails cleanly with exit 2.
    let (c_again, again) = run_json(&["scene", "undo", sp, "--json"]);
    assert_eq!(c_again, Some(2));
    assert_eq!(again["error_code"], "NO_UNDO_SNAPSHOT");

    // Verify undo dir is strictly under the project root.
    assert!(dir.join(".mindpalace").join("undo").is_dir());
    std::fs::remove_dir_all(dir).unwrap();
}
