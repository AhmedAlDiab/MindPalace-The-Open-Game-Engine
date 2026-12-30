use super::*;

#[test]
fn names_round_trip_toml_and_controls_fail_before_success() {
    for (index, name) in ["quote\"slash\\", "日本語 café", "single'quote"]
        .iter()
        .enumerate()
    {
        let root = fixture_dir(&format!("name-{index}"));
        let output = run(&["new", root.to_str().unwrap(), "--name", name, "--json"]);
        let value = stdout_json(&output);
        assert!(output.status.success(), "{value}");
        let text = std::fs::read_to_string(root.join("mindpalace.toml")).unwrap();
        let manifest: toml::Value = toml::from_str(&text).unwrap();
        assert_eq!(manifest["project"]["name"].as_str(), Some(*name));
        std::fs::remove_dir_all(root).unwrap();
    }
    for name in ["bad\nname", "bad\tname", "bad\u{7f}name"] {
        let root = fixture_dir("control-name");
        let output = run(&["new", root.to_str().unwrap(), "--name", name, "--json"]);
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(stdout_json(&output)["ok"], false);
        assert!(!root.join("mindpalace.toml").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn manifest_main_scene_cannot_escape_project() {
    let parent = fixture_dir("main-scene-escape");
    let root = parent.join("game");
    std::fs::create_dir(&root).unwrap();
    write(
        &parent.join("outside.json"),
        r#"{"version":1,"name":"outside","canvas":{"width":10,"height":10},"root_entities":[]}"#,
    );
    for reference in ["../outside.json", "..\\outside.json"] {
        write(
            &root.join("mindpalace.toml"),
            &format!(
                "[project]\nname='safe'\nmain_scene={}\n",
                toml::Value::String(reference.into())
            ),
        );
        let output = run(&["sim", root.to_str().unwrap(), "--json"]);
        assert_eq!(output.status.code(), Some(1), "{}", stdout_json(&output));
        let value = stdout_json(&output);
        assert_eq!(value["ok"], false);
        assert!(
            value["error"]
                .as_str()
                .unwrap()
                .contains("escapes the project root"),
            "{value}"
        );
    }
    std::fs::remove_dir_all(parent).unwrap();
}

#[test]
fn sim_notes_data_only_when_scripting_enabled_and_snap_applies_input() {
    let dir = fixture_dir("c2-sim-snap-input");
    write(
        &dir.join("mindpalace.toml"),
        "[project]\nname='scr'\nmain_scene='scenes/main.scene.json'\n[features]\nscripting=true\n",
    );
    let scene = dir.join("scenes/main.scene.json");
    std::fs::create_dir_all(scene.parent().unwrap()).unwrap();
    write(
        &scene,
        r#"{"version":1,"name":"s","canvas":{"width":64,"height":64,"background":[0.0,0.0,0.0,1.0]},"root_entities":[{"id":1,"name":"player","components":{"Transform":{"x":10.0,"y":10.0},"ShapeSdf":{"shape":"circle","size":[12.0,12.0],"fill":[1.0,0.2,0.2,1.0]}}}]}"#,
    );
    let sim_out = run(&["sim", dir.to_str().unwrap(), "--ticks", "1", "--json"]);
    let sim_json = stdout_json(&sim_out);
    assert_eq!(sim_out.status.code(), Some(0), "{sim_json}");
    assert_eq!(sim_json["ok"], true);
    assert!(
        sim_json["state_hash"]
            .as_str()
            .is_some_and(|s| s.len() == 16)
    );
    assert!(
        sim_json["note"]
            .as_str()
            .is_some_and(|n| n.contains("data-only")),
        "{sim_json}"
    );

    let input = dir.join("move.json");
    write(
        &input,
        r#"{"events":[{"tick":1,"target":1,"x":48.0,"y":48.0,"phase":"down"}]}"#,
    );
    let base_png = dir.join("base.png");
    let moved_png = dir.join("moved.png");
    let base = run(&[
        "snap",
        "--scene",
        scene.to_str().unwrap(),
        "--tick",
        "2",
        "--out",
        base_png.to_str().unwrap(),
        "--json",
    ]);
    let moved = run(&[
        "snap",
        "--scene",
        scene.to_str().unwrap(),
        "--tick",
        "2",
        "--input",
        input.to_str().unwrap(),
        "--out",
        moved_png.to_str().unwrap(),
        "--json",
    ]);
    let base_j = stdout_json(&base);
    let moved_j = stdout_json(&moved);
    assert_eq!(base.status.code(), Some(0), "{base_j}");
    assert_eq!(moved.status.code(), Some(0), "{moved_j}");
    assert_ne!(base_j["state_hash"], moved_j["state_hash"]);
    assert_ne!(
        std::fs::read(&base_png).unwrap(),
        std::fs::read(&moved_png).unwrap()
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn script_check_single_file_reports_files_checked_and_skip_warning() {
    let dir = fixture_dir("c2-script-check-single");
    let file = dir.join("solo.luau");
    write(&file, "--!strict\nreturn {}\n");
    let out = run(&["script", "check", file.to_str().unwrap(), "--json"]);
    let json = stdout_json(&out);
    assert_eq!(out.status.code(), Some(0), "{json}");
    assert_eq!(json["ok"], true);
    assert_eq!(json["stage"]["files_checked"], 1, "{json}");
    if json["luau_analyze"]["skipped"] == true {
        assert_eq!(json["luau_analyze_skipped"], true, "{json}");
        assert!(
            json["warnings"].as_array().is_some_and(|w| !w.is_empty()),
            "{json}"
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}
