//! Integration tests for `cdylib+rlib`, virtual workspace `--package`,
//! asset pruning, and largest-asset budget warnings.

use std::fs;
use std::path::Path;

use super::fake_tools::{FAKE_BINDGEN_OK, path_with, run_mp, write_tool};
use super::helpers::{TempDir, assert_failure, base_project, stdout_json, write_file};

const FAKE_CARGO_CDYLIB_RLIB: &str = r#"fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(pos) = args.iter().position(|a| a == "--package") {
        if let Some(pkg) = args.get(pos + 1) {
            if let Some(path) = std::env::var_os("MP_TEST_CARGO_PKG") {
                let _ = std::fs::write(path, pkg);
            }
        }
    }
    let manifest = if std::path::Path::new("game_web/Cargo.toml").is_file() {
        std::fs::canonicalize("game_web/Cargo.toml").unwrap()
    } else {
        std::fs::canonicalize("Cargo.toml").unwrap()
    };
    let lib_name = if manifest.to_string_lossy().contains("game_web") {
        "game_web"
    } else {
        "web_demo"
    };
    let out_dir = std::path::PathBuf::from("target/wasm32-unknown-unknown/debug");
    std::fs::create_dir_all(&out_dir).unwrap();
    let wasm = out_dir.join(format!("{lib_name}.wasm"));
    let rlib = out_dir.join(format!("lib{lib_name}.rlib"));
    std::fs::write(&wasm, b"\0asm\x01\x00\x00\x00").unwrap();
    std::fs::write(&rlib, b"not-wasm").unwrap();
    let json = serde_json::json!({
        "reason": "compiler-artifact",
        "manifest_path": manifest.to_string_lossy(),
        "target": { "kind": ["cdylib", "rlib"], "crate_types": ["cdylib", "rlib"] },
        "filenames": [rlib.to_string_lossy(), wasm.to_string_lossy()],
    });
    println!("{json}");
}
"#;

#[test]
fn cdylib_plus_rlib_selects_wasm_artifact_cleanly() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let cargo_toml = fs::read_to_string(project.join("Cargo.toml"))
        .unwrap()
        .replace(
            "crate-type = [\"cdylib\"]",
            "crate-type = [\"cdylib\", \"rlib\"]",
        );
    write_file(&project.join("Cargo.toml"), &cargo_toml);

    let bin = temp.join("bin");
    write_tool(
        &bin,
        "cargo",
        &FAKE_CARGO_CDYLIB_RLIB.replace(
            "serde_json::json!({\n        \"reason\": \"compiler-artifact\",\n        \"manifest_path\": manifest.to_string_lossy(),\n        \"target\": { \"kind\": [\"cdylib\", \"rlib\"], \"crate_types\": [\"cdylib\", \"rlib\"] },\n        \"filenames\": [rlib.to_string_lossy(), wasm.to_string_lossy()],\n    });",
            "format!(\"{{\\\"reason\\\":\\\"compiler-artifact\\\",\\\"manifest_path\\\":\\\"{}\\\",\\\"target\\\":{{\\\"kind\\\":[\\\"cdylib\\\",\\\"rlib\\\"],\\\"crate_types\\\":[\\\"cdylib\\\",\\\"rlib\\\"]}},\\\"filenames\\\":[\\\"{}\\\",\\\"{}\\\"]}}\", manifest.to_string_lossy().replace('\\\\', \"\\\\\\\\\"), rlib.to_string_lossy().replace('\\\\', \"\\\\\\\\\"), wasm.to_string_lossy().replace('\\\\', \"\\\\\\\\\"));",
        ),
    );
    write_tool(&bin, "wasm-bindgen", FAKE_BINDGEN_OK);
    let envs = vec![("PATH", path_with(&bin))];
    let output = run_mp(
        None,
        &["build", "web", project.to_str().unwrap(), "--json"],
        &envs,
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(&output);
    assert_eq!(value["ok"], true, "{value}");
    let out = Path::new(value["out_dir"].as_str().unwrap());
    assert!(out.join("web_demo_bg.wasm").is_file());
}

#[test]
fn virtual_workspace_requires_package_and_builds_selected_cdylib_member() {
    let temp = TempDir::new();
    let project = temp.join("ws");
    write_file(
        &project.join("mindpalace.toml"),
        "[project]\nname = \"ws-demo\"\n\n[game]\nid = \"com.example.wsdemo\"\n",
    );
    write_file(
        &project.join("Cargo.toml"),
        "[workspace]\nresolver = \"2\"\nmembers = [\"game_web\", \"helper\"]\n",
    );
    write_file(
        &project.join("Cargo.lock"),
        "version = 3\n\n[[package]]\nname = \"wasm-bindgen\"\nversion = \"0.2.130\"\n",
    );
    write_file(
        &project.join("game_web/Cargo.toml"),
        "[package]\nname = \"game_web\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\ncrate-type = [\"cdylib\", \"rlib\"]\n\n[dependencies]\nwasm-bindgen = \"=0.2.130\"\n",
    );
    write_file(&project.join("game_web/src/lib.rs"), "");
    write_file(
        &project.join("helper/Cargo.toml"),
        "[package]\nname = \"helper\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    );
    write_file(&project.join("helper/src/lib.rs"), "");
    write_file(
        &project.join("scenes/main.scene.json"),
        "{\"version\":1,\"name\":\"ws\",\"canvas\":{\"width\":270,\"height\":480},\"root_entities\":[]}",
    );

    let bin = temp.join("bin");
    write_tool(
        &bin,
        "cargo",
        &FAKE_CARGO_CDYLIB_RLIB.replace(
            "serde_json::json!({\n        \"reason\": \"compiler-artifact\",\n        \"manifest_path\": manifest.to_string_lossy(),\n        \"target\": { \"kind\": [\"cdylib\", \"rlib\"], \"crate_types\": [\"cdylib\", \"rlib\"] },\n        \"filenames\": [rlib.to_string_lossy(), wasm.to_string_lossy()],\n    });",
            "format!(\"{{\\\"reason\\\":\\\"compiler-artifact\\\",\\\"manifest_path\\\":\\\"{}\\\",\\\"target\\\":{{\\\"kind\\\":[\\\"cdylib\\\",\\\"rlib\\\"],\\\"crate_types\\\":[\\\"cdylib\\\",\\\"rlib\\\"]}},\\\"filenames\\\":[\\\"{}\\\",\\\"{}\\\"]}}\", manifest.to_string_lossy().replace('\\\\', \"\\\\\\\\\"), rlib.to_string_lossy().replace('\\\\', \"\\\\\\\\\"), wasm.to_string_lossy().replace('\\\\', \"\\\\\\\\\"));",
        ),
    );
    write_tool(&bin, "wasm-bindgen", FAKE_BINDGEN_OK);
    let pkg_marker = temp.join("pkg.txt");
    let envs = vec![
        ("PATH", path_with(&bin)),
        ("MP_TEST_CARGO_PKG", pkg_marker.as_os_str().to_os_string()),
    ];

    let missing_pkg = run_mp(
        None,
        &["build", "web", project.to_str().unwrap(), "--json"],
        &envs,
    );
    let err = assert_failure(&missing_pkg, 1, "build web", "project");
    assert!(
        err["error"].as_str().unwrap().contains("game_web"),
        "diagnostic should list available cdylib member: {err}"
    );

    let ok = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--package",
            "game_web",
            "--json",
        ],
        &envs,
    );
    assert_eq!(
        ok.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&ok.stdout),
        String::from_utf8_lossy(&ok.stderr)
    );
    let value = stdout_json(&ok);
    assert_eq!(value["ok"], true, "{value}");
    assert_eq!(fs::read_to_string(&pkg_marker).unwrap().trim(), "game_web");
}

#[test]
fn asset_pruning_and_playable_largest_asset_warnings_work_end_to_end() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    write_file(
        &project.join("mindpalace.toml"),
        "[project]\nname = \"prune-demo\"\n\n[game]\nid = \"com.example.prunedemo\"\n\n[web]\nexclude_assets = [\"*.raw\"]\n",
    );
    write_file(&project.join("assets/font.ttf"), "source-ttf");
    write_file(&project.join("assets/font.msdf.png"), "preview-png");
    write_file(&project.join("assets/font.msdf.json"), "{\"glyphs\":[]}");
    write_file(&project.join("assets/font.msdf.rgba"), &"x".repeat(512));
    write_file(&project.join("assets/LICENSE.txt"), "MIT");
    write_file(&project.join("assets/debug.raw"), "drop-me");

    let bin = temp.join("bin");
    write_tool(
        &bin,
        "cargo",
        &FAKE_CARGO_CDYLIB_RLIB.replace(
            "serde_json::json!({\n        \"reason\": \"compiler-artifact\",\n        \"manifest_path\": manifest.to_string_lossy(),\n        \"target\": { \"kind\": [\"cdylib\", \"rlib\"], \"crate_types\": [\"cdylib\", \"rlib\"] },\n        \"filenames\": [rlib.to_string_lossy(), wasm.to_string_lossy()],\n    });",
            "format!(\"{{\\\"reason\\\":\\\"compiler-artifact\\\",\\\"manifest_path\\\":\\\"{}\\\",\\\"target\\\":{{\\\"kind\\\":[\\\"cdylib\\\",\\\"rlib\\\"],\\\"crate_types\\\":[\\\"cdylib\\\",\\\"rlib\\\"]}},\\\"filenames\\\":[\\\"{}\\\",\\\"{}\\\"]}}\", manifest.to_string_lossy().replace('\\\\', \"\\\\\\\\\"), rlib.to_string_lossy().replace('\\\\', \"\\\\\\\\\"), wasm.to_string_lossy().replace('\\\\', \"\\\\\\\\\"));",
        ),
    );
    write_tool(&bin, "wasm-bindgen", FAKE_BINDGEN_OK);
    let envs = vec![("PATH", path_with(&bin))];

    let out = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--playable",
            "--json",
        ],
        &envs,
    );
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let value = stdout_json(&out);
    assert_eq!(value["excluded_assets"], 3, "{value}");
    let assets: Vec<&str> = value["assets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(!assets.contains(&"assets/font.ttf"));
    assert!(!assets.contains(&"assets/font.msdf.png"));
    assert!(!assets.contains(&"assets/debug.raw"));
    assert!(assets.contains(&"assets/LICENSE.txt"));
    assert!(assets.contains(&"assets/font.msdf.json"));
    assert!(assets.contains(&"assets/font.msdf.rgba"));
    let warnings = value["warnings"].as_array().expect("warnings array");
    assert!(
        !warnings.is_empty(),
        "expected largest-asset warning: {value}"
    );
    let top = warnings[0]["top_assets"].as_array().expect("top_assets");
    assert_eq!(top[0]["path"], "assets/font.msdf.rgba");
}
