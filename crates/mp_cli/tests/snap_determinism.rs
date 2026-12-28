//! Determinism (`--date`) and `clear_color` blank-frame verdict contracts for `mp snap`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn fixture_dir(tag: &str) -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-snap-det-{}-{tag}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("fixture dir");
    dir
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("parent dir");
    std::fs::write(path, text).expect("write fixture");
}

fn run_mp(args: &[&str]) -> Output {
    Command::new(mp()).args(args).output().expect("run mp")
}

fn parse_json(output: &Output) -> serde_json::Value {
    let stdout = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(stdout.trim()).unwrap_or_else(|err| {
        panic!(
            "invalid JSON stdout ({err}): {stdout}\nstderr: {}",
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

#[test]
fn sim_and_snap_match_state_hash_on_date_dependent_scene_and_reject_bad_date() {
    let dir = fixture_dir("date-cli");
    let scene = dir.join("scenes/main.scene.json");
    write(
        &scene,
        r##"{"version":1,"name":"date_test","canvas":{"width":32,"height":32,"background":[0.06,0.1,0.16,1.0]},"root_entities":[{"id":1,"components":{"Transform":{"x":16,"y":16},"ShapeSdf":{"shape":"circle","size":[12,12],"fill":[1.0,0.25,0.25,1.0]}}}]}"##,
    );
    let scene_str = scene.to_str().unwrap();

    // 1. Default date (2026-01-01)
    let sim_default = parse_json(&run_mp(&["sim", scene_str, "--ticks", "2", "--json"]));
    assert_eq!(sim_default["ok"], true);
    assert_eq!(sim_default["utc_date"], "2026-01-01");
    let snap_out_1 = dir.join("out1.png");
    let snap_default = parse_json(&run_mp(&[
        "snap",
        "--scene",
        scene_str,
        "--tick",
        "2",
        "--out",
        snap_out_1.to_str().unwrap(),
        "--json",
    ]));
    assert_eq!(snap_default["ok"], true);
    assert_eq!(snap_default["state_hash"], sim_default["state_hash"]);

    // 2. Explicit --date + manifest [sim].default_date
    write(
        &dir.join("mindpalace.toml"),
        "[project]\nname = \"date_test\"\nmain_scene = \"scenes/main.scene.json\"\n\n[sim]\ndefault_date = \"2026-06-15\"\n",
    );
    let sim_manifest = parse_json(&run_mp(&["sim", scene_str, "--ticks", "2", "--json"]));
    assert_eq!(sim_manifest["utc_date"], "2026-06-15");
    assert_ne!(sim_manifest["utc_date"], sim_default["utc_date"]);
    assert_ne!(sim_manifest["day_index"], sim_default["day_index"]);
    let snap_out_2 = dir.join("out2.png");
    let snap_manifest = parse_json(&run_mp(&[
        "snap",
        "--scene",
        scene_str,
        "--tick",
        "2",
        "--out",
        snap_out_2.to_str().unwrap(),
        "--json",
    ]));
    assert_eq!(snap_manifest["ok"], true);
    assert_eq!(snap_manifest["state_hash"], sim_manifest["state_hash"]);

    let sim_explicit = parse_json(&run_mp(&[
        "sim",
        scene_str,
        "--ticks",
        "2",
        "--date",
        "2027-03-09",
        "--json",
    ]));
    assert_eq!(sim_explicit["utc_date"], "2027-03-09");
    assert_ne!(sim_explicit["utc_date"], sim_manifest["utc_date"]);
    assert_ne!(sim_explicit["day_index"], sim_manifest["day_index"]);
    assert_ne!(sim_explicit["utc_date"], sim_default["utc_date"]);
    assert_ne!(sim_explicit["day_index"], sim_default["day_index"]);
    let snap_out_3 = dir.join("out3.png");
    let snap_explicit = parse_json(&run_mp(&[
        "snap",
        "--scene",
        scene_str,
        "--tick",
        "2",
        "--date",
        "2027-03-09",
        "--out",
        snap_out_3.to_str().unwrap(),
        "--json",
    ]));
    assert_eq!(snap_explicit["ok"], true);
    assert_eq!(snap_explicit["state_hash"], sim_explicit["state_hash"]);

    // 2b. Verify a date-reading GamePlugin produces distinct state_hash values per date.
    struct DatePlugin;
    impl mp_runtime::GamePlugin for DatePlugin {
        fn register(&self, app: &mut mp_runtime::GameApp) {
            app.add_fixed_system(mp_runtime::FixedStage::Update, |app| {
                let offset = (app.utc_day_index() % 1000) as f32 + (app.daily_seed(7) % 100) as f32;
                if let Ok(mut tr) = app
                    .world_mut()
                    .get::<&mut mp_runtime::prelude::Transform>(mp_core::StableId(1))
                {
                    tr.x = 8.0 + offset;
                }
            });
        }
    }
    let scene_doc: mp_schema::Scene =
        serde_json::from_str(&std::fs::read_to_string(&scene).unwrap()).unwrap();
    let hash_for_date = |date: (i32, u32, u32)| -> String {
        let mut app = mp_runtime::GameApp::from_scene(scene_doc.clone(), 42).unwrap();
        app.set_utc_date_override(Some(date));
        mp_runtime::GamePlugin::register(&DatePlugin, &mut app);
        app.step();
        app.snapshot().state_hash
    };
    let h_default = hash_for_date((2026, 1, 1));
    let h_manifest = hash_for_date((2026, 6, 15));
    let h_explicit = hash_for_date((2027, 3, 9));
    assert_ne!(h_default, h_manifest);
    assert_ne!(h_manifest, h_explicit);
    assert_ne!(h_default, h_explicit);

    // 3. Invalid --date fails with exit 1 JSON envelope
    let bad = run_mp(&[
        "snap",
        "--scene",
        scene_str,
        "--date",
        "31-12-2026",
        "--json",
    ]);
    assert_eq!(bad.status.code(), Some(1));
    let bad_json = parse_json(&bad);
    assert_eq!(bad_json["ok"], false);
    assert_eq!(bad_json["exit_code"], 1);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[cfg_attr(windows, ignore = "Unix PATH shim required")]
fn compiled_runner_date_forwarding_changes_sim_and_snap_state_hash() {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir = fixture_dir("date-runner-shim");
        write(
            &dir.join("mindpalace.toml"),
            "[project]\nname = \"date_shim\"\nmain_scene = \"scenes/main.scene.json\"\n",
        );
        write(
            &dir.join("Cargo.toml"),
            "[package]\nname = \"date_shim\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
             [[bin]]\nname = \"date_shim\"\npath = \"src/main.rs\"\n\n\
             [dependencies]\nmp_runner = { path = \"missing/mp_runner\" }\n",
        );
        write(&dir.join("src/main.rs"), "fn main() {}\n");
        let scene = dir.join("scenes/main.scene.json");
        write(
            &scene,
            r#"{"version":1,"name":"date_shim","canvas":{"width":32,"height":32},"root_entities":[{"id":1,"components":{"Transform":{"x":16,"y":16}}}]}"#,
        );
        let bin = dir.join("fake_bin");
        std::fs::create_dir_all(&bin).unwrap();
        let fake_cargo = bin.join("cargo");
        std::fs::write(
            &fake_cargo,
            "#!/bin/sh\n\
             prev=''\n\
             date='missing'\n\
             for arg in \"$@\"; do\n\
               if [ \"$prev\" = '--date' ]; then date=\"$arg\"; fi\n\
               prev=\"$arg\"\n\
             done\n\
             printf '{\"ok\":true,\"utc_date\":\"%s\",\"state_hash\":\"date-%s\"}\\n' \"$date\" \"$date\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake_cargo, std::fs::Permissions::from_mode(0o755)).unwrap();

        let run_shim = |args: &[&str]| {
            parse_json(
                &Command::new(mp())
                    .env("PATH", &bin)
                    .args(args)
                    .output()
                    .expect("run mp with date shim"),
            )
        };
        let scene_str = scene.to_str().unwrap();
        let out_png = dir.join("out.png");
        let out_str = out_png.to_str().unwrap();

        let sim_def = run_shim(&["sim", scene_str, "--ticks", "2", "--json"]);
        let snap_def = run_shim(&["snap", "--scene", scene_str, "--out", out_str, "--json"]);
        assert_eq!(sim_def["state_hash"], "date-2026-01-01");
        assert_eq!(snap_def["state_hash"], sim_def["state_hash"]);

        write(
            &dir.join("mindpalace.toml"),
            "[project]\nname = \"date_shim\"\nmain_scene = \"scenes/main.scene.json\"\n\n[sim]\ndefault_date = \"2026-06-15\"\n",
        );
        let sim_man = run_shim(&["sim", scene_str, "--ticks", "2", "--json"]);
        let snap_man = run_shim(&["snap", "--scene", scene_str, "--out", out_str, "--json"]);
        assert_eq!(sim_man["state_hash"], "date-2026-06-15");
        assert_eq!(snap_man["state_hash"], sim_man["state_hash"]);
        assert_ne!(sim_man["state_hash"], sim_def["state_hash"]);
        assert_ne!(snap_man["state_hash"], snap_def["state_hash"]);

        let sim_exp = run_shim(&[
            "sim",
            scene_str,
            "--ticks",
            "2",
            "--date",
            "2027-03-09",
            "--json",
        ]);
        let snap_exp = run_shim(&[
            "snap",
            "--scene",
            scene_str,
            "--date",
            "2027-03-09",
            "--out",
            out_str,
            "--json",
        ]);
        assert_eq!(sim_exp["state_hash"], "date-2027-03-09");
        assert_eq!(snap_exp["state_hash"], sim_exp["state_hash"]);
        assert_ne!(sim_exp["state_hash"], sim_man["state_hash"]);
        assert_ne!(snap_exp["state_hash"], snap_man["state_hash"]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn snap_accepts_uniform_non_clear_frame_and_rejects_clear_only_frame() {
    let dir = fixture_dir("blank-verdict");

    // Scene 1: full-screen solid quad distinct from clear_color (1 distinct colour, non_background > 0).
    let uniform_scene = dir.join("uniform.scene.json");
    write(
        &uniform_scene,
        r##"{"version":1,"name":"uniform","canvas":{"width":32,"height":32,"background":[0.06,0.12,0.19,1.0]},"root_entities":[{"id":1,"components":{"Transform":{"x":16,"y":16},"ShapeSdf":{"shape":"rounded_rect","size":[64,64],"corner_radius":0.0,"fill":[0.88,0.25,0.12,1.0]}}}]}"##,
    );
    let uniform_png = dir.join("uniform.png");
    let uniform_out = run_mp(&[
        "snap",
        "--scene",
        uniform_scene.to_str().unwrap(),
        "--out",
        uniform_png.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        uniform_out.status.code(),
        Some(0),
        "uniform non-clear frame must pass: {}",
        String::from_utf8_lossy(&uniform_out.stdout)
    );
    let uniform_json = parse_json(&uniform_out);
    assert_eq!(uniform_json["ok"], true);
    assert!(uniform_json["non_background_pixels"].as_u64().unwrap() > 0);
    assert_eq!(uniform_json["distinct_colours"], 1);
    assert!(uniform_png.is_file());

    // Scene 2: empty scene (clear_color only) must fail with exit 1 while still writing PNG.
    let blank_scene = dir.join("blank.scene.json");
    write(
        &blank_scene,
        r##"{"version":1,"name":"blank","canvas":{"width":32,"height":32,"background":[0.06,0.12,0.19,1.0]},"root_entities":[]}"##,
    );
    let blank_png = dir.join("blank.png");
    let blank_out = run_mp(&[
        "snap",
        "--scene",
        blank_scene.to_str().unwrap(),
        "--out",
        blank_png.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(blank_out.status.code(), Some(1));
    let blank_json = parse_json(&blank_out);
    assert_eq!(blank_json["ok"], false);
    assert_eq!(blank_json["exit_code"], 1);
    assert_eq!(blank_json["non_background_pixels"], 0);
    assert!(
        blank_png.is_file(),
        "blank PNG must still be written as evidence"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
