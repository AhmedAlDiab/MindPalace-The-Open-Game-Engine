//! Project preflight, output-path, and asset rejection tests for `mp build web`.

use std::path::Path;

use super::helpers::{
    BASE_MANIFEST, TempDir, assert_failure, base_project, remove_file, replace_in_file, run,
    run_with_env, write_file,
};

#[test]
fn project_rejects_unsupported_features_and_manifest_blocks() {
    let temp = TempDir::new();
    let cases = [
        (
            "scripting_missing_entry",
            "play_games = false",
            "play_games = false\nscripting = true",
            "[scripting].entry",
        ),
        ("ads", "ads = false", "ads = true", "features.ads"),
        (
            "billing",
            "billing = false",
            "billing = true",
            "features.billing",
        ),
        (
            "play_games",
            "play_games = false",
            "play_games = true",
            "features.play_games",
        ),
        (
            "scripting_entry",
            "version_name = \"0.1.0\"",
            "version_name = \"0.1.0\"\n\n[scripting]\nentry = \"scripts/main.luau\"",
            "scripting.entry",
        ),
        (
            "levelplay",
            "version_name = \"0.1.0\"",
            "version_name = \"0.1.0\"\n\n[ads.levelplay]\nadapters = [\"unityads\"]",
            "ads.levelplay.adapters",
        ),
    ];
    for (i, (name, from, to, needle)) in cases.into_iter().enumerate() {
        let project = temp.join(&format!("p{i}"));
        base_project(&project);
        replace_in_file(&project.join("mindpalace.toml"), from, to);
        let output = run(&["build", "web", project.to_str().unwrap(), "--json"]);
        let value = assert_failure(&output, 1, "build web", "project");
        let error = value["error"].as_str().expect("error string");
        assert!(error.contains(needle), "{name}: {value}");
    }
}

#[test]
fn project_rejects_luau_scripts_before_cargo() {
    let temp = TempDir::new();
    let with_cargo = temp.join("with-cargo");
    base_project(&with_cargo);
    write_file(&with_cargo.join("scripts/nested/main.luau"), "-- luau\n");
    write_file(&with_cargo.join("scripts/other/tool.lua"), "-- lua\n");
    let output = run(&["build", "web", with_cargo.to_str().unwrap(), "--json"]);
    let value = assert_failure(&output, 1, "build web", "project");
    let error = value["error"].as_str().expect("error string");
    assert!(error.contains("not supported"), "{value}");

    // scan_scripts runs before Cargo/scene checks, even without Cargo.toml.
    let minimal = temp.join("minimal");
    write_file(&minimal.join("mindpalace.toml"), BASE_MANIFEST);
    write_file(&minimal.join("scripts/nested/main.luau"), "-- luau\n");
    let output = run(&["build", "web", minimal.to_str().unwrap(), "--json"]);
    let value = assert_failure(&output, 1, "build web", "project");
    let error = value["error"].as_str().expect("error string");
    assert!(error.contains("main.luau"), "{value}");
}

#[test]
fn project_preflight_rejects_missing_or_bad_cargo_lock_package_scene_and_id() {
    let temp = TempDir::new();
    type Mutation = (&'static str, &'static str, fn(&Path));
    let mutations: [Mutation; 9] = [
        ("missing Cargo.toml", "Cargo.toml", |p| {
            remove_file(&p.join("Cargo.toml"));
        }),
        ("rlib crate type", "cdylib", |p| {
            replace_in_file(&p.join("Cargo.toml"), "\"cdylib\"", "\"rlib\"");
        }),
        ("invalid package name", "package", |p| {
            replace_in_file(
                &p.join("Cargo.toml"),
                "name = \"web-demo\"",
                "name = \"bad name\"",
            );
        }),
        ("missing Cargo.lock", "Cargo.lock", |p| {
            remove_file(&p.join("Cargo.lock"));
        }),
        ("missing wasm-bindgen dependency", "wasm-bindgen", |p| {
            replace_in_file(&p.join("Cargo.toml"), "wasm-bindgen = \"=0.2.130\"\n", "");
        }),
        ("missing game id", "id", |p| {
            replace_in_file(
                &p.join("mindpalace.toml"),
                "id = \"com.example.webdemo\"\n",
                "",
            );
        }),
        ("missing main scene", "is missing", |p| {
            remove_file(&p.join("scenes/main.scene.json"));
        }),
        ("invalid scene JSON", "failed validation", |p| {
            write_file(&p.join("scenes/main.scene.json"), "{");
        }),
        ("escaping main scene", "main_scene", |p| {
            replace_in_file(
                &p.join("mindpalace.toml"),
                "main_scene = \"scenes/main.scene.json\"",
                "main_scene = \"../escape.json\"",
            );
        }),
    ];
    let distinct: std::collections::BTreeSet<&str> = mutations.iter().map(|m| m.1).collect();
    assert_eq!(
        distinct.len(),
        mutations.len(),
        "preflight rejection needles must be distinct"
    );
    for (i, (name, needle, mutate)) in mutations.into_iter().enumerate() {
        let project = temp.join(&format!("p{i}"));
        base_project(&project);
        mutate(&project);
        let output = run(&["build", "web", project.to_str().unwrap(), "--json"]);
        let value = assert_failure(&output, 1, "build web", "project");
        let error = value["error"].as_str().expect("error string");
        assert!(error.len() <= 1024, "{name}: {value}");
        assert!(
            error.contains(needle),
            "{name}: expected error containing `{needle}`, got {value}"
        );
    }
}

#[test]
fn unsafe_out_and_reserved_main_scene_are_path_errors() {
    let temp = TempDir::new();

    let empty_bin = temp.join("empty-bin");
    std::fs::create_dir_all(&empty_bin).expect("create empty bin");
    let empty_path = [("PATH", empty_bin.as_os_str().to_os_string())];

    let root_project = temp.join("root-out");
    base_project(&root_project);
    let root_arg = root_project.to_str().unwrap();
    let output = run_with_env(
        &["build", "web", root_arg, "--out", root_arg, "--json"],
        &empty_path,
    );
    assert_failure(&output, 1, "build web", "paths");

    let parent_project = temp.join("parent-out");
    base_project(&parent_project);
    let parent_arg = parent_project.parent().unwrap().to_str().unwrap();
    let output = run_with_env(
        &[
            "build",
            "web",
            parent_project.to_str().unwrap(),
            "--out",
            parent_arg,
            "--json",
        ],
        &empty_path,
    );
    assert_failure(&output, 1, "build web", "paths");

    for rel_out in [".", ".."] {
        let output = std::process::Command::new(super::helpers::mp())
            .current_dir(&root_project)
            .env("PATH", empty_bin.as_os_str())
            .args(["build", "web", ".", "--out", rel_out, "--json"])
            .output()
            .expect("mp runs");
        assert_failure(&output, 1, "build web", "paths");
    }

    let file_project = temp.join("file-out");
    base_project(&file_project);
    let file = file_project.join("blocked.txt");
    write_file(&file, "x");
    let output = run(&[
        "build",
        "web",
        file_project.to_str().unwrap(),
        "--out",
        file.to_str().unwrap(),
        "--json",
    ]);
    assert_failure(&output, 1, "build web", "paths");

    let reserved = temp.join("reserved-scene");
    base_project(&reserved);
    replace_in_file(
        &reserved.join("mindpalace.toml"),
        "main_scene = \"scenes/main.scene.json\"",
        "main_scene = \"index.html\"",
    );
    let output = run(&["build", "web", reserved.to_str().unwrap(), "--json"]);
    let value = assert_failure(&output, 1, "build web", "paths");
    let error = value["error"].as_str().expect("error string");
    assert!(error.contains("collides"), "{value}");
}

#[cfg(unix)]
#[test]
fn symlinked_scripts_assets_and_out_are_rejected() {
    use std::fs;
    use std::os::unix::fs::symlink;

    let temp = TempDir::new();

    let real_scripts = temp.join("real-scripts");
    fs::create_dir_all(&real_scripts).unwrap();
    let scripts_project = temp.join("scripts-project");
    base_project(&scripts_project);
    symlink(&real_scripts, scripts_project.join("scripts")).unwrap();
    let output = run(&["build", "web", scripts_project.to_str().unwrap(), "--json"]);
    assert_failure(&output, 1, "build web", "project");

    let real_asset = temp.join("real-asset.txt");
    fs::write(&real_asset, "x").unwrap();
    let asset_project = temp.join("asset-project");
    base_project(&asset_project);
    symlink(&real_asset, asset_project.join("assets/link.txt")).unwrap();
    let output = run(&["build", "web", asset_project.to_str().unwrap(), "--json"]);
    assert_failure(&output, 2, "build web", "assets");

    let outside_out = temp.join("outside-web");
    fs::create_dir_all(&outside_out).unwrap();
    let out_project = temp.join("out-project");
    base_project(&out_project);
    fs::create_dir_all(out_project.join("dist")).unwrap();
    symlink(&outside_out, out_project.join("dist/web")).unwrap();
    let output = run(&["build", "web", out_project.to_str().unwrap(), "--json"]);
    assert_failure(&output, 1, "build web", "paths");
}

#[cfg(unix)]
#[test]
fn asset_caps_and_invalid_paths_are_rejected() {
    use std::fs;

    let temp = TempDir::new();

    let bad_path = temp.join("bad-path");
    base_project(&bad_path);
    write_file(&bad_path.join("assets/bad:name.txt"), "x");
    let output = run(&["build", "web", bad_path.to_str().unwrap(), "--json"]);
    let value = assert_failure(&output, 2, "build web", "assets");
    let error = value["error"].as_str().expect("error string");
    assert!(error.contains("valid bundle path"), "{value}");

    let many = temp.join("many-assets");
    base_project(&many);
    let dir = many.join("assets/many");
    fs::create_dir_all(&dir).unwrap();
    for i in 0..1025 {
        fs::File::create(dir.join(format!("f{i:04}.txt"))).unwrap();
    }
    let output = run(&["build", "web", many.to_str().unwrap(), "--json"]);
    let value = assert_failure(&output, 2, "build web", "assets");
    let error = value["error"].as_str().expect("error string");
    assert!(error.contains("limit") && error.contains("1024"), "{value}");
}

#[test]
fn scripted_project_preflight_checks_stage1_and_missing_entry() {
    let temp = TempDir::new();
    let project = temp.join("scripted-bad-stage1");
    base_project(&project);
    replace_in_file(
        &project.join("mindpalace.toml"),
        "play_games = false",
        "play_games = false\nscripting = true",
    );
    replace_in_file(
        &project.join("mindpalace.toml"),
        "version_name = \"0.1.0\"",
        "version_name = \"0.1.0\"\n\n[scripting]\nentry = \"scripts/main.luau\"",
    );
    write_file(
        &project.join("scripts/main.luau"),
        "local M = {}\nreturn M\n",
    );
    let output = run(&["build", "web", project.to_str().unwrap(), "--json"]);
    let value = assert_failure(&output, 1, "build web", "project");
    let error = value["error"].as_str().expect("error string");
    assert!(error.contains("MP_SCRIPT_STRICT_MISSING"), "{value}");

    write_file(
        &project.join("scripts/main.luau"),
        "--!strict\nlocal M = {}\nreturn M\n",
    );
    let empty_bin = temp.join("empty-bin");
    std::fs::create_dir_all(&empty_bin).expect("create empty bin");
    let output = run_with_env(
        &["doctor", "--web", project.to_str().unwrap(), "--json"],
        &[("PATH", empty_bin.as_os_str().to_os_string())],
    );
    let value = assert_failure(&output, 4, "doctor", "toolchain");
    assert_eq!(value["project"]["ok"], true, "{value}");
    assert_eq!(value["project"]["scripting"], true, "{value}");
    assert_eq!(value["web_scripting"]["required"], true, "{value}");
}
