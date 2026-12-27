//! KV-cache stability tests: every `--json` CLI command must produce
//! byte-for-byte identical stdout across back-to-back runs.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn fixture_dir() -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-kv-cache-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("fixture dir");
    dir
}

fn assert_stable(label: &str, args: &[&str]) {
    let a = Command::new(mp()).args(args).output().expect("run 1");
    let b = Command::new(mp()).args(args).output().expect("run 2");
    let sa = String::from_utf8(a.stdout).expect("utf8 a");
    let sb = String::from_utf8(b.stdout).expect("utf8 b");
    let ea = String::from_utf8_lossy(&a.stderr);
    let eb = String::from_utf8_lossy(&b.stderr);
    assert_eq!(
        a.status.code(),
        Some(0),
        "{label}: expected exit 0, got {:?} stderr={ea:?} stdout={sa:?}",
        a.status.code()
    );
    assert_eq!(a.status.code(), b.status.code(), "{label}: status differed");
    assert!(
        ea.is_empty() && eb.is_empty(),
        "{label}: non-empty stderr: {ea:?} / {eb:?}"
    );
    assert_eq!(sa, sb, "{label}: stdout differed between back-to-back runs");
    let parsed: serde_json::Value = serde_json::from_str(sa.trim())
        .unwrap_or_else(|e| panic!("{label}: stdout not single JSON ({e}): {sa:?}"));
    if parsed.is_object() {
        assert_eq!(
            parsed["ok"], true,
            "{label}: expected ok == true, got {parsed}"
        );
    } else if let Some(arr) = parsed.as_array() {
        assert!(!arr.is_empty(), "{label}: expected non-empty JSON array");
    } else {
        panic!("{label}: unexpected JSON value: {parsed}");
    }
}

/// Run `spec` twice in `dir` (`@input` expands to `input`) and compare stdout.
fn assert_bake_stable(dir: &Path, label: &str, input: &Path, spec: &str) -> serde_json::Value {
    let args: Vec<String> = spec
        .split_whitespace()
        .map(|token| match token {
            "@input" => input.to_string_lossy().into_owned(),
            other => other.to_owned(),
        })
        .collect();
    let run = || {
        Command::new(mp())
            .current_dir(dir)
            .args(&args)
            .output()
            .expect("run mp")
    };
    let (a, b) = (run(), run());
    assert_eq!(
        a.status.code(),
        Some(0),
        "{label}: {}",
        String::from_utf8_lossy(&a.stderr)
    );
    assert_eq!(
        a.stdout, b.stdout,
        "{label}: stdout differed between back-to-back runs"
    );
    serde_json::from_slice(&a.stdout).expect("single JSON object")
}

#[test]
fn all_json_cli_commands_are_byte_identical_across_runs() {
    let dir = fixture_dir();
    let scene = dir.join("scene.json");
    let out_png = dir.join("snap.png");
    let dump_a = dir.join("a.json");
    let dump_b = dir.join("b.json");
    let spec = dir.join("verify.json");
    std::fs::write(
        &scene,
        r#"{
  "version": 1,
  "name": "kv_scene",
  "canvas": { "width": 1080, "height": 2400, "background": [0.05, 0.05, 0.08, 1.0] },
  "ui": {
    "root": {
      "type": "stack",
      "direction": "column",
      "padding": [24, 24, 24, 24],
      "gap": 24,
      "children": [
        { "name": "play_btn", "type": "button", "label": "Play", "width": 300, "height": 180 },
        { "name": "opts_btn", "type": "button", "label": "Opts", "width": 300, "height": 180 }
      ]
    }
  },
  "root_entities": [
    {
      "id": 1,
      "name": "hero",
      "components": {
        "Transform": { "x": 540.0, "y": 1200.0, "scale_x": 1.0, "scale_y": 1.0 },
        "ShapeSdf": { "shape": "rounded_rect", "size": [120.0, 120.0], "corner_radius": 10.0, "fill": [1.0, 0.4, 0.2, 1.0] }
      }
    }
  ]
}"#,
    )
    .unwrap();
    std::fs::write(
        &spec,
        r#"{
  "scene": "scene.json",
  "validate": true,
  "sim": { "ticks": 5, "seed": 42, "date": "2026-01-01" },
  "queries": ["play_btn above opts_btn"],
  "matrix": true
}"#,
    )
    .unwrap();
    let dump_state = Command::new(mp())
        .args([
            "sim",
            scene.to_str().unwrap(),
            "--ticks",
            "5",
            "--seed",
            "42",
            "--date",
            "2026-01-01",
            "--dump-state",
            dump_a.to_str().unwrap(),
            "--json",
        ])
        .output()
        .unwrap();
    assert!(dump_state.status.success());
    std::fs::copy(&dump_a, &dump_b).unwrap();

    let sp = scene.to_str().unwrap();
    let op = out_png.to_str().unwrap();
    let da = dump_a.to_str().unwrap();
    let db = dump_b.to_str().unwrap();
    let spec_p = spec.to_str().unwrap();
    let dir_p = dir.to_str().unwrap();

    assert_stable("capabilities", &["capabilities", "--json"]);
    assert_stable("mcp_tools", &["mcp", "--tools"]);
    assert_stable(
        "help_search",
        &["help", "search", "atlas", "--limit", "3", "--json"],
    );
    assert_stable("validate", &["validate", sp, "--json"]);
    assert_stable(
        "sim",
        &[
            "sim",
            sp,
            "--ticks",
            "5",
            "--seed",
            "42",
            "--date",
            "2026-01-01",
            "--json",
        ],
    );
    assert_stable(
        "snap",
        &[
            "snap",
            "--scene",
            sp,
            "--tick",
            "0",
            "--seed",
            "42",
            "--date",
            "2026-01-01",
            "--width",
            "108",
            "--height",
            "240",
            "--out",
            op,
            "--json",
        ],
    );
    assert_stable(
        "snap_matrix",
        &["snap", "--scene", sp, "--matrix", "--json"],
    );
    assert_stable(
        "snap_query",
        &[
            "snap",
            "--scene",
            sp,
            "--query",
            "play_btn above opts_btn",
            "--json",
        ],
    );
    assert_stable("snap_ascii", &["snap", "--scene", sp, "--ascii", "--json"]);
    assert_stable("snap_dom", &["snap", "--scene", sp, "--dom", "--json"]);
    assert_stable(
        "snap_diff",
        &["snap", "--diff", op, op, "--scene", sp, "--json"],
    );
    assert_stable(
        "check",
        &[
            "check",
            sp,
            "--ticks",
            "5",
            "--seed",
            "42",
            "--date",
            "2026-01-01",
            "--skip-snap",
            "--json",
        ],
    );
    assert_stable("diff", &["diff", da, db, "--json"]);
    assert_stable("map", &["map", sp, "--json"]);
    assert_stable("schema_digest", &["schema", "digest", "--json"]);
    assert_stable("schema_component", &["schema", "Transform", "--json"]);
    assert_stable("schema_digest_3d", &["schema", "digest", "--3d", "--json"]);
    let doctor_dir = dir.join("doctor_proj");
    let new_out = Command::new(mp())
        .args(["new", doctor_dir.to_str().unwrap(), "--template", "luau"])
        .output()
        .expect("mp new for doctor_api_diff fixture");
    assert!(new_out.status.success(), "mp new failed for doctor fixture");
    assert_stable(
        "doctor_api_diff",
        &[
            "doctor",
            doctor_dir.to_str().unwrap(),
            "--api-diff",
            "--json",
        ],
    );
    assert_stable(
        "fuzz",
        &[
            "fuzz",
            sp,
            "--ticks",
            "30",
            "--seed",
            "42",
            "--date",
            "2026-01-01",
            "--json",
        ],
    );
    assert_stable(
        "playtest",
        &[
            "playtest",
            sp,
            "--ticks",
            "5",
            "--seed",
            "42",
            "--stuck-window",
            "50",
            "--date",
            "2026-01-01",
            "--out",
            op,
            "--json",
        ],
    );
    assert_stable("verify", &["verify", "--spec", spec_p, "--json"]);
    assert_stable(
        "verify_numeric_update",
        &[
            "verify",
            sp,
            "--tick",
            "0",
            "--seed",
            "42",
            "--date",
            "2026-01-01",
            "--width",
            "108",
            "--height",
            "240",
            "--update",
            "--json",
        ],
    );
    assert_stable(
        "verify_numeric",
        &[
            "verify",
            sp,
            "--tick",
            "0",
            "--seed",
            "42",
            "--date",
            "2026-01-01",
            "--width",
            "108",
            "--height",
            "240",
            "--json",
        ],
    );
    assert_stable("batch", &["batch", spec_p, "--json"]);
    assert_stable("verify-levels", &["verify-levels", dir_p, "--json"]);
    assert_stable(
        "gen_sfx",
        &[
            "gen",
            "sfx",
            dir_p,
            "--preset",
            "click,pop",
            "--seed",
            "42",
            "--out",
            "assets/sfx",
            "--json",
        ],
    );
    let mut bin = Vec::new();
    for p in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
        for f in p {
            bin.extend_from_slice(&f.to_le_bytes());
        }
    }
    for i in [0u16, 1, 2] {
        bin.extend_from_slice(&i.to_le_bytes());
    }
    bin.extend_from_slice(&[0, 0]);
    let gltf_json = format!(
        r#"{{"asset":{{"version":"2.0"}},"buffers":[{{"byteLength":{},"uri":"tri.bin"}}],"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":36}},{{"buffer":0,"byteOffset":36,"byteLength":6}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3"}},{{"bufferView":1,"componentType":5123,"count":3,"type":"SCALAR"}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}},"indices":1}}]}}]}}"#,
        bin.len()
    );
    std::fs::write(dir.join("tri.bin"), &bin).unwrap();
    std::fs::write(dir.join("tri.gltf"), gltf_json).unwrap();
    let run_mesh = |label: &str| {
        let a = Command::new(mp())
            .current_dir(&dir)
            .args(["bake", "mesh", "tri.gltf", "--out", "assets/tri", "--json"])
            .output()
            .unwrap();
        let b = Command::new(mp())
            .current_dir(&dir)
            .args(["bake", "mesh", "tri.gltf", "--out", "assets/tri", "--json"])
            .output()
            .unwrap();
        assert_eq!(a.status.code(), Some(0), "{label}");
        assert_eq!(a.status.code(), b.status.code(), "{label}");
        assert_eq!(a.stdout, b.stdout, "{label}: stdout differed");
    };
    run_mesh("bake_mesh");
    std::fs::remove_dir_all(dir).unwrap();
}

const SPINE_FIXTURE: &str = r#"{"skeleton":{"spine":"3.8.99"},"bones":[{"name":"root"},{"name":"head","parent":"root","y":40}],"slots":[{"name":"head_slot","bone":"head","attachment":"face"}],"animations":{"idle":{"bones":{"root":{"rotate":[{"time":0,"angle":0},{"time":0.2,"angle":30}]}}}}}"#;

#[test]
fn bake_spine_and_font_preset_chars_file_json_is_stable() {
    let dir = fixture_dir();
    let font = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/m2_arcade/assets/fonts/Silkscreen-Regular.ttf");
    std::fs::write(dir.join("chars.txt"), "Café Привет مرحبا\n").unwrap();
    let font_spec = "bake font @input --out assets/font --size 16 --px-range 2 --preset latin1 --chars-file chars.txt --json";
    let font_json = assert_bake_stable(&dir, "bake_font_preset", &font, font_spec);
    assert_eq!(font_json["ok"], true);
    assert!(font_json["requested_chars"].as_u64().unwrap() >= 191);

    let hero = dir.join("hero.json");
    std::fs::write(&hero, SPINE_FIXTURE).unwrap();
    let spine_spec = "bake spine @input --out assets/hero.spine.baked.json --fps 30 --json";
    let spine_json = assert_bake_stable(&dir, "bake_spine", &hero, spine_spec);
    assert_eq!(spine_json["ok"], true);
    std::fs::remove_dir_all(dir).unwrap();
}
