use super::*;

#[test]
fn manifest_seed_and_snap_omission_follow_explicit_precedence() {
    let root = fixture_dir("launch-defaults");
    std::fs::create_dir_all(root.join("scenes/nested")).unwrap();
    std::fs::write(root.join("mindpalace.toml"), "[sim]\ndefault_seed = 7\n").unwrap();
    let scene = root.join("scenes/nested/game.scene.json");
    std::fs::write(&scene, r#"{"version":1,"name":"seed","demo_motion":true,"canvas":{"width":64,"height":64},"root_entities":[{"id":1,"components":{"Transform":{"x":32,"y":32},"ShapeSdf":{"shape":"circle","size":[16,16]}}}]}"#).unwrap();
    let path = scene.to_str().unwrap();
    let sim = |seed: Option<&str>| {
        let mut args = vec!["sim", path, "--ticks", "10", "--json"];
        if let Some(seed) = seed {
            args.extend(["--seed", seed]);
        }
        let output = run(&args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    let implicit = sim(None);
    assert_eq!(implicit["seed"], 7);
    assert_eq!(implicit["state_hash"], sim(Some("7"))["state_hash"]);
    assert_ne!(implicit["state_hash"], sim(Some("42"))["state_hash"]);
    for manifest in [true, false] {
        if !manifest {
            std::fs::remove_file(root.join("mindpalace.toml")).unwrap();
        }
        let mut hashes = Vec::new();
        for explicit in [false, true] {
            let out = root.join(format!("snap-{manifest}-{explicit}.png"));
            let mut args = vec![
                "snap",
                "--scene",
                path,
                "--tick",
                "10",
                "--out",
                out.to_str().unwrap(),
                "--json",
            ];
            if explicit {
                args.extend(["--seed", if manifest { "7" } else { "42" }]);
            }
            let output = run(&args);
            assert!(
                output.status.success(),
                "status={} stdout={} stderr={}",
                output.status,
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            hashes.push(value["state_hash"].clone());
        }
        assert_eq!(hashes[0], hashes[1]);
    }
}

#[test]
fn recorded_checkout_notice_is_stderr_only_and_aliases_are_quiet() {
    let root = fixture_dir("recorded-notice");
    let recorded = root.join("checkout");
    std::fs::create_dir_all(recorded.join("crates/mp_player")).unwrap();
    std::fs::write(recorded.join("crates/mp_player/Cargo.toml"), "[package]\n").unwrap();
    let config = if cfg!(target_os = "windows") {
        root.join("MindPalace")
    } else if cfg!(target_os = "macos") {
        root.join("Library/Application Support/MindPalace")
    } else {
        root.join("mindpalace")
    };
    std::fs::create_dir_all(&config).unwrap();
    let run_doctor = || {
        Command::new(mp())
            .args(["doctor", "--json"])
            .env_remove("MINDPALACE_HOME")
            .env("LOCALAPPDATA", &root)
            .env("XDG_CONFIG_HOME", &root)
            .env("HOME", &root)
            .output()
            .unwrap()
    };
    std::fs::write(config.join("engine-root.txt"), recorded.to_str().unwrap()).unwrap();
    let output = run_doctor();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        stderr.matches("mp: using recorded engine root").count(),
        1,
        "{stderr}"
    );
    let _: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let engine = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    std::fs::write(
        config.join("engine-root.txt"),
        engine.join(".").to_str().unwrap(),
    )
    .unwrap();
    assert!(!String::from_utf8_lossy(&run_doctor().stderr).contains("mp: using recorded"));
}
