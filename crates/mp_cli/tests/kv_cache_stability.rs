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

fn payload_ceiling(label: &str) -> usize {
    match label {
        "capabilities" => 24_576,
        "perceive" => 8_192,
        "explain" => 8_192,
        "diff_png" => 8_192,
        "scene_stats" => 8_192,
        "script_profile" => 8_192,
        "bake_atlas_inspect" => 8_192,
        "bake_font_inspect" => 8_192,
        "bake_mesh_inspect" => 8_192,
        "bake_spine_inspect" => 8_192,
        "budget" => 16_384,
        "rewind" => 16_384,
        l if l == "snap" || l.starts_with("snap_") => 16_384,
        _ => 32_768,
    }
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
    let ceiling = payload_ceiling(label);
    let bytes = sa.len();
    assert!(
        bytes <= ceiling,
        "{label}: payload {bytes} B exceeds ceiling {ceiling} B (+{} B delta)",
        bytes - ceiling
    );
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
    assert_stable("explain", &["explain", "MISSING_FIELD", "--json"]);
    assert_stable("checkpoint_list", &["checkpoint", "list", dir_p, "--json"]);
    assert_stable("perceive", &["perceive", sp, "--json"]);
    assert_stable("scene_stats", &["scene", "stats", sp, "--json"]);
    let script_path = dir.join("profile.luau");
    std::fs::write(
        &script_path,
        "--!strict\nlocal M = {}\nfunction M.on_tick(state, _dt)\n  state.n = (state.n or 0) + 1\nend\nreturn M\n",
    )
    .unwrap();
    assert_stable(
        "script_profile",
        &[
            "script",
            "profile",
            script_path.to_str().unwrap(),
            "--ticks",
            "5",
            "--seed",
            "42",
            "--json",
        ],
    );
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
        "snap_overlay",
        &[
            "snap",
            "--scene",
            sp,
            "--debug-overlay",
            "bounds,ui",
            "--width",
            "108",
            "--height",
            "240",
            "--out",
            op,
            "--json",
        ],
    );
    let gif_out = dir.join("snap.gif");
    assert_stable(
        "snap_gif",
        &[
            "snap",
            "--scene",
            sp,
            "--gif",
            "--count",
            "2",
            "--step",
            "1",
            "--width",
            "54",
            "--height",
            "120",
            "--out",
            gif_out.to_str().unwrap(),
            "--json",
        ],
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

    // bake atlas
    let sprite_png = dir.join("sprite.png");
    let pixels = vec![255u8; 4 * 4 * 4];
    mp_tools::write_png(&sprite_png, 4, 4, &pixels).expect("write sprite.png");
    let atlas_json = assert_bake_stable(
        &dir,
        "bake_atlas",
        &sprite_png,
        "bake atlas @input --out assets/sprite --json",
    );
    assert_eq!(atlas_json["ok"], true);

    // save migrate --dry-run
    let save_dir = dir.join("saves");
    std::fs::create_dir_all(&save_dir).unwrap();
    std::fs::write(
        save_dir.join("save_migrations.json"),
        r#"[{"from":1,"to":2,"ops":[{"op":"set_default","field":"lives","value":3}]}]"#,
    )
    .unwrap();
    std::fs::write(save_dir.join("slot.json"), r#"{"version":1,"data":{}}"#).unwrap();
    assert_stable(
        "save_migrate",
        &[
            "save",
            "migrate",
            save_dir.to_str().unwrap(),
            "--dry-run",
            "--target",
            "2",
            "--json",
        ],
    );

    // scene set / patch / undo
    let sc_copy = dir.join("scene_edit.json");
    let sc_orig = std::fs::read(&scene).unwrap();
    let assert_scene_op = |label: &str, args: &[&str], prime: Option<&[&str]>| {
        let run_once = || {
            std::fs::write(&sc_copy, &sc_orig).unwrap();
            let _ = std::fs::remove_file(dir.join(".mindpalace/scene_undo.json"));
            if let Some(p) = prime {
                let pr = Command::new(mp()).args(p).output().expect("prime");
                assert_eq!(pr.status.code(), Some(0), "{label} prime failed");
            }
            Command::new(mp()).args(args).output().expect(label)
        };
        let a = run_once();
        let b = run_once();
        assert_eq!(a.status.code(), Some(0), "{label}: {:?}", a.status.code());
        assert_eq!(a.status.code(), b.status.code(), "{label}: status differed");
        assert!(
            a.stderr.is_empty() && b.stderr.is_empty(),
            "{label}: stderr"
        );
        assert_eq!(a.stdout, b.stdout, "{label}: stdout differed");
        let parsed: serde_json::Value = serde_json::from_slice(&a.stdout).expect("json");
        assert_eq!(parsed["ok"], true, "{label}: {parsed}");
    };
    let scp = sc_copy.to_str().unwrap();
    assert_scene_op(
        "scene_set",
        &["scene", "set", scp, "hero.Transform.x", "540.0", "--json"],
        None,
    );
    assert_scene_op(
        "scene_patch",
        &[
            "scene",
            "patch",
            scp,
            r#"[{"op":"replace","path":"/name","value":"kv_scene"}]"#,
            "--json",
        ],
        None,
    );
    assert_scene_op(
        "scene_undo",
        &["scene", "undo", scp, "--json"],
        Some(&["scene", "set", scp, "hero.Transform.x", "541.0", "--json"]),
    );

    // script check, trace, bisect
    assert_stable(
        "script_check",
        &["script", "check", doctor_dir.to_str().unwrap(), "--json"],
    );
    assert_stable(
        "trace",
        &[
            "trace",
            sp,
            "--entity",
            "hero",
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
        "bisect",
        &[
            "bisect",
            sp,
            "--ticks",
            "5",
            "--seed",
            "42",
            "--baseline-seed",
            "42",
            "--date",
            "2026-01-01",
            "--json",
        ],
    );

    // new (clean target before each run)
    let new_dir = dir.join("new_proj");
    let run_new = || {
        let _ = std::fs::remove_dir_all(&new_dir);
        Command::new(mp())
            .args([
                "new",
                new_dir.to_str().unwrap(),
                "--template",
                "luau",
                "--json",
            ])
            .output()
            .expect("mp new")
    };
    let (na, nb) = (run_new(), run_new());
    assert_eq!(na.status.code(), Some(0), "new");
    assert_eq!(na.status.code(), nb.status.code(), "new status");
    assert!(na.stderr.is_empty() && nb.stderr.is_empty(), "new stderr");
    assert_eq!(na.stdout, nb.stdout, "new stdout differed");
    let nj: serde_json::Value = serde_json::from_slice(&na.stdout).expect("new json");
    assert_eq!(nj["ok"], true, "new: {nj}");

    // serve (hello + ping + shutdown over stdin)
    let sess_dir = dir.join("serve_sess");
    let serve_input =
        b"{\"type\":\"hello\",\"protocol_version\":1}\n{\"id\":1,\"op\":\"ping\"}\n{\"id\":2,\"op\":\"shutdown\"}\n";
    let run_serve = || {
        use std::io::Write;
        use std::process::Stdio;
        let _ = std::fs::remove_dir_all(&sess_dir);
        let mut child = Command::new(mp())
            .args(["serve", dir_p, "--session-dir", sess_dir.to_str().unwrap()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn mp serve");
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(serve_input)
            .expect("write serve input");
        drop(child.stdin.take());
        child.wait_with_output().expect("wait mp serve")
    };
    let (sva, svb) = (run_serve(), run_serve());
    assert_eq!(sva.status.code(), Some(0), "serve");
    assert_eq!(sva.status.code(), svb.status.code(), "serve status");
    assert!(
        sva.stderr.is_empty() && svb.stderr.is_empty(),
        "serve stderr"
    );
    assert_eq!(sva.stdout, svb.stdout, "serve stdout differed");
    let sv_lines: Vec<serde_json::Value> = String::from_utf8(sva.stdout)
        .expect("utf8")
        .lines()
        .map(|l| serde_json::from_str(l).expect("serve line json"))
        .collect();
    assert_eq!(sv_lines.len(), 3, "serve lines: {sv_lines:?}");
    assert_eq!(sv_lines[0]["type"], "hello_ack");
    assert_eq!(sv_lines[1]["ok"], true);
    assert_eq!(sv_lines[2]["ok"], true);

    // External-toolchain / interactive commands: verify help search JSON + --help determinism.
    for cmd in ["build", "preview", "record", "test"] {
        assert_stable(
            &format!("help_search_{cmd}"),
            &["help", "search", cmd, "--limit", "1", "--json"],
        );
        let ha = Command::new(mp()).args([cmd, "--help"]).output().unwrap();
        let hb = Command::new(mp()).args([cmd, "--help"]).output().unwrap();
        assert_eq!(ha.status.code(), Some(0), "{cmd} --help");
        assert_eq!(ha.status.code(), hb.status.code(), "{cmd} --help status");
        assert!(
            ha.stderr.is_empty() && hb.stderr.is_empty(),
            "{cmd} --help stderr"
        );
        assert_eq!(ha.stdout, hb.stdout, "{cmd} --help stdout differed");
    }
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
    let font_meta = dir.join("assets/font.msdf.json");
    assert_stable(
        "bake_font_inspect",
        &[
            "bake",
            "font",
            font_meta.to_str().unwrap(),
            "--inspect",
            "--json",
        ],
    );

    let atlas_meta = dir.join("assets/sample.atlas.json");
    std::fs::write(dir.join("assets/sample.rgba"), vec![0u8; 4 * 4 * 4]).unwrap();
    std::fs::write(
        &atlas_meta,
        r#"{"version":1,"image":"sample.rgba","width":4,"height":4,"frames":{"full":{"x":0,"y":0,"w":4,"h":4}}}"#,
    )
    .unwrap();
    assert_stable(
        "bake_atlas_inspect",
        &[
            "bake",
            "atlas",
            atlas_meta.to_str().unwrap(),
            "--inspect",
            "--json",
        ],
    );

    let hero = dir.join("hero.json");
    std::fs::write(&hero, SPINE_FIXTURE).unwrap();
    let spine_spec = "bake spine @input --out assets/hero.spine.baked.json --fps 30 --json";
    let spine_json = assert_bake_stable(&dir, "bake_spine", &hero, spine_spec);
    assert_eq!(spine_json["ok"], true);
    let spine_baked = dir.join("assets/hero.spine.baked.json");
    assert_stable(
        "bake_spine_inspect",
        &[
            "bake",
            "spine",
            spine_baked.to_str().unwrap(),
            "--inspect",
            "--json",
        ],
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn explain_covers_exit_codes_and_unknown_exits_2() {
    for code in [
        "0",
        "1",
        "2",
        "3",
        "4",
        "5",
        "MISSING_FIELD",
        "REV_MISMATCH",
    ] {
        let out = Command::new(mp())
            .args(["explain", code, "--json"])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "code={code}");
        let j: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(j["ok"], true);
        assert_eq!(j["code"], code);
        assert!(!j["cause"].as_str().unwrap().is_empty());
        assert!(!j["fix"].as_str().unwrap().is_empty());
        assert!(!j["doc_anchor"].as_str().unwrap().is_empty());
        assert!(out.stdout.len() <= 8_192, "explain {code} exceeded 8 KB");
    }
    let bad = Command::new(mp())
        .args(["explain", "NOT_A_REAL_CODE", "--json"])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
    let j: serde_json::Value = serde_json::from_slice(&bad.stdout).unwrap();
    assert_eq!(j["ok"], false);
    assert_eq!(j["exit_code"], 2);
}
