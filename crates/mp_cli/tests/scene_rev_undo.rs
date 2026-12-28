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

#[test]
fn undo_detects_conflict_force_corrupt_and_wrong_scene() {
    let dir = fixture_dir();
    let scene = dir.join("scene.json");
    std::fs::write(&scene, SCENE_LF).unwrap();
    let sp = scene.to_str().unwrap();

    // Mutate once to create a valid undo snapshot.
    let (c1, s1) = run_json(&["scene", "set", sp, "canvas.width", "720", "--json"]);
    assert_eq!(c1, Some(0));
    let written_rev = s1["rev"].as_str().unwrap().to_owned();

    // External modification triggers exit 5 conflict unless --force is passed.
    let external = std::fs::read_to_string(&scene)
        .unwrap()
        .replace("720", "800");
    std::fs::write(&scene, &external).unwrap();
    let (cc, conflict) = run_json(&["scene", "undo", sp, "--json"]);
    assert_eq!(cc, Some(5));
    assert_eq!(conflict["error_code"], "REV_MISMATCH");
    assert_eq!(conflict["expected_rev"], written_rev);
    assert!(conflict["actual_rev"].as_str().is_some());
    assert_eq!(std::fs::read_to_string(&scene).unwrap(), external);

    // --force overrides the conflict and restores SCENE_LF.
    let (cf, forced) = run_json(&["scene", "undo", sp, "--force", "--json"]);
    assert_eq!(cf, Some(0));
    assert_eq!(forced["status"], "restored");
    assert_eq!(std::fs::read_to_string(&scene).unwrap(), SCENE_LF);

    // Corrupt sidecar returns CORRUPT_UNDO_SNAPSHOT (distinct from missing).
    let (c2, _) = run_json(&["scene", "set", sp, "canvas.width", "640", "--json"]);
    assert_eq!(c2, Some(0));
    let undo_dir = dir.join(".mindpalace").join("undo");
    let sidecar = std::fs::read_dir(&undo_dir)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    std::fs::write(&sidecar, b"{not-valid-json").unwrap();
    let (cb, bad) = run_json(&["scene", "undo", sp, "--json"]);
    assert_eq!(cb, Some(1));
    assert_eq!(bad["error_code"], "CORRUPT_UNDO_SNAPSHOT");

    // Wrong record.scene returns REV_MISMATCH.
    let wrong = serde_json::json!({
        "scene": "other.json",
        "prev_rev": "0000000000000000",
        "written_rev": written_rev,
        "content": SCENE_LF,
    });
    std::fs::write(&sidecar, serde_json::to_vec(&wrong).unwrap()).unwrap();
    let (cw, wrong_err) = run_json(&["scene", "undo", sp, "--force", "--json"]);
    assert_eq!(cw, Some(5));
    assert_eq!(wrong_err["error_code"], "REV_MISMATCH");

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn write_lock_blocks_concurrent_edits_via_file_or_project_dir() {
    let dir = fixture_dir();
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    let scene = dir.join("scenes/main.scene.json");
    std::fs::write(&scene, SCENE_LF).unwrap();
    std::fs::write(
        dir.join("mindpalace.toml"),
        "[project]\nname = \"lock_test\"\nmain_scene = \"scenes/main.scene.json\"\n",
    )
    .unwrap();
    let mut lock_os = scene.as_os_str().to_os_string();
    lock_os.push(".mp-write.lock");
    let lock_path = PathBuf::from(lock_os);
    std::fs::write(&lock_path, format!("pid={}\n", std::process::id())).unwrap();

    for target in [scene.to_str().unwrap(), dir.to_str().unwrap()] {
        let (code, err) = run_json(&["scene", "set", target, "canvas.width", "720", "--json"]);
        assert_eq!(code, Some(5), "{target}: {err}");
        assert_eq!(err["ok"], false);
    }
    assert_eq!(std::fs::read_to_string(&scene).unwrap(), SCENE_LF);
    std::fs::remove_file(&lock_path).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}
