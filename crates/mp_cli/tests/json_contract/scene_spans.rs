use super::*;

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let destination = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_tree(&path, &destination);
        } else {
            std::fs::copy(path, destination).unwrap();
        }
    }
}

#[test]
fn m2_arcade_one_field_changes_exactly_one_line_in_lf_and_crlf() {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/m2_arcade");
    let dir = fixture_dir("scene-spans");
    copy_tree(&example.join("assets"), &dir.join("assets"));
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    std::fs::copy(example.join("mindpalace.toml"), dir.join("mindpalace.toml")).unwrap();
    let lf = std::fs::read_to_string(example.join("scenes/game.scene.json"))
        .unwrap()
        .replace("\r\n", "\n");
    let scene = dir.join("scenes/game.scene.json");
    for newline in ["\n", "\r\n"] {
        let original = lf.replace('\n', newline);
        write(&scene, &original);
        let output = run(&[
            "scene",
            "set",
            scene.to_str().unwrap(),
            "player.Transform.x",
            "541.0",
            "--json",
        ]);
        assert_eq!(output.status.code(), Some(0), "{}", stdout_json(&output));
        let updated = std::fs::read(&scene).unwrap();
        let expected = original.replacen(
            "\"x\": 540.0, \"y\": 2070.0",
            "\"x\": 541.0, \"y\": 2070.0",
            1,
        );
        assert_eq!(updated, expected.as_bytes(), "all other bytes must survive");
        let before: Vec<_> = original.split_inclusive('\n').collect();
        let updated = String::from_utf8(updated).unwrap();
        let after: Vec<_> = updated.split_inclusive('\n').collect();
        assert_eq!(before.len(), after.len());
        assert_eq!(
            before.iter().zip(after).filter(|(a, b)| **a != *b).count(),
            1
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn scene_set_can_repair_invalid_component_by_name_or_assigned_id() {
    let dir = fixture_dir("scene-repair");
    let scene = dir.join("main.scene.json");
    let original = "{\"version\":1,\"name\":\"repair\",\"canvas\":{\"width\":100,\"height\":100},\"root_entities\":[{\"name\":\"player\",\"components\":{\"Transform\":{\"x\":\"bad\"}}}]}\n";
    for selector in ["player.Transform.x", "#1.Transform.x"] {
        write(&scene, original);
        let output = run(&[
            "scene",
            "set",
            scene.to_str().unwrap(),
            selector,
            "42",
            "--json",
        ]);
        assert_eq!(output.status.code(), Some(0), "{}", stdout_json(&output));
        assert_eq!(
            std::fs::read(&scene).unwrap(),
            original.replace("\"bad\"", "42").as_bytes()
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn legacy_android_release_shell_fails_before_invoking_gradle() {
    let dir = fixture_dir("legacy-shell");
    let created = run(&["new", dir.to_str().unwrap(), "--json"]);
    assert_eq!(created.status.code(), Some(0), "{}", stdout_json(&created));
    write(
        &dir.join("android/app/build.gradle.kts"),
        "// legacy src/main/jniLibs layout\n",
    );
    let output = run(&[
        "build",
        "android",
        dir.to_str().unwrap(),
        "--release",
        "--allow-debug-signing",
        "--json",
    ]);
    let report = stdout_json(&output);
    assert_eq!(output.status.code(), Some(4), "{report}");
    let text = report.to_string();
    assert!(text.contains("legacy Android JNI layout"), "{report}");
    assert!(text.contains("upgrade"));
    assert!(!text.contains("the cargo-ndk build did not run"));
    std::fs::remove_dir_all(dir).unwrap();
}
