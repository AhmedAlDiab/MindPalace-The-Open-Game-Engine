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
