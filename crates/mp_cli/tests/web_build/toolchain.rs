//! Web build publication, deterministic replacement, and doctor success tests.

use std::fs;
use std::path::Path;

use super::fake_tools::{
    FAKE_BINDGEN_OK, FAKE_CARGO_OK, assert_no_temp_dirs, path_with, run_mp, snapshot_dir,
    write_tool,
};
use super::helpers::{TempDir, base_project, stdout_json, write_file};

const FAKE_CARGO_VERSION: &str = r#"fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--version") {
        println!("cargo 1.96.0 (fake)");
        return;
    }
    std::process::exit(1);
}
"#;

const FAKE_RUSTC: &str = r#"fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--version") {
        println!("rustc 1.96.0 (fake)");
        return;
    }
    if args.first().map(String::as_str) == Some("--print")
        && args.get(1).map(String::as_str) == Some("sysroot")
    {
        println!("{}", std::env::var("MP_TEST_SYSROOT").unwrap_or_default());
        return;
    }
    std::process::exit(1);
}
"#;

#[test]
fn build_web_publishes_contract_bundle_and_reports_metrics() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let bin = temp.join("bin");
    write_tool(&bin, "cargo", FAKE_CARGO_OK);
    write_tool(&bin, "wasm-bindgen", FAKE_BINDGEN_OK);
    let cargo_log = temp.join("cargo-args.txt");
    let envs = vec![
        ("PATH", path_with(&bin)),
        ("MP_TEST_CARGO_ARGS", cargo_log.as_os_str().to_os_string()),
    ];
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
    assert!(
        output.stderr.is_empty(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value = stdout_json(&output);
    assert_eq!(value["ok"], true, "{value}");
    assert_eq!(value["exit_code"], 0, "{value}");
    assert_eq!(value["command"], "build web");
    assert_eq!(value["mode"], "web");
    assert_eq!(value["release"], false);
    assert_eq!(value["wasm_bindgen_version"], "0.2.130");
    assert_eq!(value["cargo_wasm_bytes"], 8);

    let out_str = value["out_dir"].as_str().expect("out_dir string");
    let out = Path::new(out_str);
    assert!(out.ends_with("dist/web"), "{}", out.display());
    assert!(out.is_dir(), "{}", out.display());
    let wasm_len = fs::metadata(out.join("web_demo_bg.wasm"))
        .expect("bg wasm metadata")
        .len();
    assert_eq!(value["wasm_bytes"], wasm_len);
    assert!(wasm_len > 8, "bindgen output should outgrow cargo wasm");
    let expected_assets = serde_json::json!(["assets/data/hello.txt", "scenes/main.scene.json"]);
    assert_eq!(value["assets"], expected_assets);
    assert_eq!(value["bundle_file_count"], 7);

    let files = snapshot_dir(out);
    let bundle_bytes: u64 = files.values().map(|bytes| bytes.len() as u64).sum();
    assert_eq!(value["bundle_bytes"], bundle_bytes);
    let names: Vec<&str> = files.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        [
            "assets/data/hello.txt",
            "index.html",
            "mp_web.json",
            "scenes/main.scene.json",
            "snippets/web_demo/helper.js",
            "web_demo.js",
            "web_demo_bg.wasm",
        ]
    );
    assert_no_temp_dirs(out.parent().unwrap());

    let html = String::from_utf8(files["index.html"].clone()).expect("index utf8");
    for needle in [
        "mindpalace-canvas",
        "<script type=\"module\">",
        "await import('./web_demo.js')",
        "try {",
        "catch (err)",
        "canvas.dataset.mpState = \"error\"",
        "mp-web-error",
        "console.error(err)",
        "unhandledrejection",
    ] {
        assert!(
            html.contains(needle),
            "index.html missing {needle:?}: {html}"
        );
    }
    let manifest: serde_json::Value =
        serde_json::from_slice(&files["mp_web.json"]).expect("mp_web.json parses");
    assert_eq!(manifest["format"], 1);
    assert_eq!(manifest["project_id"], "com.example.webdemo");
    assert_eq!(manifest["scene"], "scenes/main.scene.json");
    assert_eq!(manifest["seed"], 42);
    for flag in ["scripting", "ads", "billing", "play_games"] {
        assert_eq!(manifest[flag], false, "{flag}: {manifest}");
    }
    assert_eq!(manifest["backend"], "auto");
    assert_eq!(manifest["assets"], expected_assets);

    let source_asset = fs::read(project.join("assets/data/hello.txt")).unwrap();
    assert_eq!(files["assets/data/hello.txt"], source_asset);
    let source_scene = fs::read(project.join("scenes/main.scene.json")).unwrap();
    assert_eq!(files["scenes/main.scene.json"], source_scene);
    assert_eq!(
        files["snippets/web_demo/helper.js"].as_slice(),
        b"export const helper = 1;\n"
    );

    let recorded = fs::read_to_string(&cargo_log).expect("cargo args recorded");
    let recorded_args: Vec<&str> = recorded.lines().collect();
    assert_eq!(
        recorded_args,
        vec![
            "build",
            "--locked",
            "--target",
            "wasm32-unknown-unknown",
            "--lib",
            "--message-format=json-render-diagnostics",
            "--package",
            "web-demo",
        ]
    );
    assert!(!recorded_args.contains(&"--release"));
}

#[test]
fn build_web_release_relative_out_and_atomic_replace_are_deterministic() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let bin = temp.join("bin");
    write_tool(&bin, "cargo", FAKE_CARGO_OK);
    write_tool(&bin, "wasm-bindgen", FAKE_BINDGEN_OK);
    let cargo_log = temp.join("cargo-args.txt");
    let envs = vec![
        ("PATH", path_with(&bin)),
        ("MP_TEST_CARGO_ARGS", cargo_log.as_os_str().to_os_string()),
    ];
    let args = [
        "build",
        "web",
        ".",
        "--out",
        "built/web",
        "--release",
        "--json",
    ];

    let first = run_mp(Some(&project), &args, &envs);
    assert_eq!(
        first.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&first.stdout),
        String::from_utf8_lossy(&first.stderr)
    );
    let first_value = stdout_json(&first);
    assert_eq!(first_value["release"], true, "{first_value}");
    let out = Path::new(first_value["out_dir"].as_str().expect("out_dir string"));
    assert!(out.is_dir(), "out_dir must exist: {}", out.display());
    let canonical_out = out.canonicalize().expect("canonical out_dir");
    let expected_out = project
        .canonicalize()
        .expect("canonical project")
        .join("built")
        .join("web");
    assert_eq!(canonical_out, expected_out, "out_dir must resolve from cwd");
    let recorded = fs::read_to_string(&cargo_log).expect("cargo args recorded");
    let recorded_args: Vec<&str> = recorded.lines().collect();
    assert!(recorded_args.contains(&"--release"), "{recorded_args:?}");

    let before = snapshot_dir(out);
    assert_eq!(before.len(), 7);
    write_file(&out.join("stale.txt"), "stale\n");

    let second = run_mp(Some(&project), &args, &envs);
    assert_eq!(
        second.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&second.stdout),
        String::from_utf8_lossy(&second.stderr)
    );
    let second_value = stdout_json(&second);
    assert_eq!(second_value, first_value, "metrics must be deterministic");
    let after = snapshot_dir(out);
    assert!(
        !after.contains_key("stale.txt"),
        "stale file must be removed"
    );
    assert!(!out.join("stale.txt").exists());
    assert_eq!(after, before, "published bundle must be byte-identical");
    assert_no_temp_dirs(out.parent().unwrap());
}

#[test]
fn doctor_web_success_with_fake_toolchain() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let sysroot = temp.join("sysroot");
    let lib_dir = sysroot.join("lib/rustlib/wasm32-unknown-unknown/lib");
    fs::create_dir_all(&lib_dir).unwrap();
    let bin = temp.join("bin");
    write_tool(&bin, "rustc", FAKE_RUSTC);
    write_tool(&bin, "cargo", FAKE_CARGO_VERSION);
    write_tool(&bin, "wasm-bindgen", FAKE_BINDGEN_OK);
    let envs = vec![
        ("PATH", path_with(&bin)),
        ("MP_TEST_SYSROOT", sysroot.as_os_str().to_os_string()),
    ];
    let output = run_mp(
        None,
        &["doctor", "--web", project.to_str().unwrap(), "--json"],
        &envs,
    );
    let value = stdout_json(&output);
    assert_eq!(output.status.code(), Some(0), "{value}");
    assert_eq!(value["ok"], true, "{value}");
    assert_eq!(value["exit_code"], 0, "{value}");
    assert_eq!(value["command"], "doctor");
    assert_eq!(value["mode"], "web");
    assert_eq!(value["rustc"], "rustc 1.96.0 (fake)");
    assert_eq!(value["cargo"], "cargo 1.96.0 (fake)");
    assert_eq!(value["wasm_target"]["triple"], "wasm32-unknown-unknown");
    assert_eq!(value["wasm_target"]["installed"], true);
    assert_eq!(value["wasm_bindgen"]["installed"], true);
    assert_eq!(value["wasm_bindgen"]["version"], "0.2.130");
    assert_eq!(value["wasm_bindgen"]["required"], "0.2.130");
    assert_eq!(value["wasm_bindgen"]["matches"], true);
    assert_eq!(value["project"]["ok"], true);
    assert_eq!(value["project"]["asset_count"], 2);
    assert_eq!(value["warnings"], serde_json::json!([]), "{value}");
}

#[test]
fn luau_template_wires_wasm_start_and_scripting_manifest() {
    let temp = TempDir::new();
    let project = temp.join("luau-demo");
    let engine = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root");
    let output = run_mp(
        None,
        &[
            "new",
            project.to_str().unwrap(),
            "--template",
            "luau",
            "--engine-path",
            engine.to_str().unwrap(),
            "--json",
        ],
        &[],
    );
    let value = stdout_json(&output);
    assert_eq!(output.status.code(), Some(0), "{value}");
    assert_eq!(value["ok"], true, "{value}");
    assert_eq!(value["template"], "luau", "{value}");

    let web_rs = fs::read_to_string(project.join("src/web.rs")).expect("src/web.rs");
    assert!(web_rs.contains("#[wasm_bindgen::prelude::wasm_bindgen(start)]"));
    assert!(web_rs.contains("mp_web::start_scripted()"));

    let cargo_toml = fs::read_to_string(project.join("Cargo.toml")).expect("Cargo.toml");
    assert!(cargo_toml.contains("features = [\"scripting\"]"));
    assert!(cargo_toml.contains("wasm-bindgen = \"=0.2.130\""));

    let manifest = fs::read_to_string(project.join("mindpalace.toml")).expect("mindpalace.toml");
    assert!(manifest.contains("scripting = true"));
    assert!(manifest.contains("entry = \"scripts/main.luau\""));
}

#[test]
fn bindgen_version_mismatch_fails_with_install_hint() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let bin = temp.join("bin");
    let fake_bindgen_old = r#"fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--version") {
        println!("wasm-bindgen 0.2.99");
        return;
    }
    std::process::exit(1);
}
"#;
    write_tool(&bin, "cargo", FAKE_CARGO_OK);
    write_tool(&bin, "wasm-bindgen", fake_bindgen_old);
    let envs = vec![("PATH", path_with(&bin))];
    let output = run_mp(
        None,
        &["build", "web", project.to_str().unwrap(), "--json"],
        &envs,
    );
    assert_eq!(output.status.code(), Some(4));
    let value = stdout_json(&output);
    let msg = value["error"].as_str().unwrap_or("");
    assert!(
        msg.contains("cargo install wasm-bindgen-cli --version 0.2.130 --locked"),
        "expected install hint, got: {value}"
    );
}

#[test]
fn build_web_validate_only_accepts_valid_and_rejects_bad_bundles() {
    let temp = TempDir::new();
    let bundle = temp.join("bundle");
    fs::create_dir_all(bundle.join("assets")).unwrap();
    write_file(&bundle.join("assets/a.txt"), "ok");
    write_file(&bundle.join("index.html"), "<!doctype html><html></html>");
    write_file(
        &bundle.join("mp_web.json"),
        r#"{"format":1,"ads":false,"billing":false,"play_games":false,"assets":["assets/a.txt"]}"#,
    );

    let ok = run_mp(
        None,
        &[
            "build",
            "web",
            bundle.to_str().unwrap(),
            "--validate-only",
            "--json",
        ],
        &[],
    );
    assert_eq!(
        ok.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&ok.stdout)
    );
    let ok_json = stdout_json(&ok);
    assert_eq!(ok_json["ok"], true);
    assert_eq!(ok_json["asset_count"], 1);

    // Missing declared asset -> exit 3.
    write_file(
        &bundle.join("mp_web.json"),
        r#"{"format":1,"ads":false,"billing":false,"play_games":false,"assets":["assets/missing.txt"]}"#,
    );
    let missing = run_mp(
        None,
        &[
            "build",
            "web",
            bundle.to_str().unwrap(),
            "--validate-only",
            "--json",
        ],
        &[],
    );
    assert_eq!(missing.status.code(), Some(3));

    // Forbidden mobile flag -> exit 3.
    write_file(
        &bundle.join("mp_web.json"),
        r#"{"format":1,"ads":true,"billing":false,"play_games":false,"assets":["assets/a.txt"]}"#,
    );
    let ads = run_mp(
        None,
        &[
            "build",
            "web",
            bundle.to_str().unwrap(),
            "--validate-only",
            "--json",
        ],
        &[],
    );
    assert_eq!(ads.status.code(), Some(3));

    // Missing directory -> exit 2.
    let gone = temp.join("does-not-exist");
    let bad_dir = run_mp(
        None,
        &[
            "build",
            "web",
            gone.to_str().unwrap(),
            "--validate-only",
            "--json",
        ],
        &[],
    );
    assert_eq!(bad_dir.status.code(), Some(2));
}
