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
        "id=\"mp-loading\"",
        "role=\"status\"",
        "aria-live=\"polite\"",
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
    assert!(
        !html.contains("http://") && !html.contains("https://"),
        "index.html must not contain external URLs: {html}"
    );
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
    assert!(
        matches!(
            value["web_scripting"]["status"].as_str(),
            Some("ok" | "optional_missing")
        ),
        "unexpected web_scripting.status: {value}"
    );
    assert_eq!(value["project"]["ok"], true);
    assert_eq!(value["project"]["asset_count"], 2);
    assert_eq!(value["warnings"], serde_json::json!([]), "{value}");

    for path in ["Cargo.toml", "Cargo.lock"] {
        let file = project.join(path);
        fs::write(
            &file,
            fs::read_to_string(&file)
                .unwrap()
                .replace("0.2.130", "0.2.99"),
        )
        .unwrap();
    }
    let output = run_mp(
        None,
        &["doctor", "--web", project.to_str().unwrap(), "--json"],
        &envs,
    );
    let value = stdout_json(&output);
    assert_eq!(output.status.code(), Some(4), "{value}");
    assert_eq!(value["wasm_bindgen"]["required"], "0.2.99");
    assert_eq!(value["wasm_bindgen"]["matches"], false);
    assert!(
        value["error"]
            .as_str()
            .unwrap()
            .contains("cargo install wasm-bindgen-cli --version 0.2.99 --locked"),
        "{value}"
    );
}

/// Assert per-command removal in fake tools without changing the test process environment.
fn checked_web_tool(source: &str) -> String {
    source.replacen("fn main() {", r#"fn main() {
    for key in ["LIBRARY_PATH", "PKG_CONFIG_PATH", "PKG_CONFIG_SYSROOT_DIR", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS"] {
        assert!(std::env::var_os(key).is_none(), "host environment leaked: {}", key);
    }
    for key in ["WASI_SDK_PATH", "LUAU_CXXFLAGS", "CC_wasm32_unknown_unknown", "CXX_wasm32_unknown_unknown", "AR_wasm32_unknown_unknown", "CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS"] {
        assert_eq!(std::env::var(key).unwrap(), "retained");
    }
"#, 1)
}

#[test]
fn web_subprocesses_scrub_host_flags_without_clearing_target_environment() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let bin = temp.join("bin");
    write_tool(&bin, "cargo", &checked_web_tool(FAKE_CARGO_OK));
    write_tool(&bin, "wasm-bindgen", &checked_web_tool(FAKE_BINDGEN_OK));
    let mut envs = vec![("PATH", path_with(&bin))];
    for key in [
        "LIBRARY_PATH",
        "PKG_CONFIG_PATH",
        "PKG_CONFIG_SYSROOT_DIR",
        "RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
    ] {
        envs.push((key, "host".into()));
    }
    for key in [
        "WASI_SDK_PATH",
        "LUAU_CXXFLAGS",
        "CC_wasm32_unknown_unknown",
        "CXX_wasm32_unknown_unknown",
        "AR_wasm32_unknown_unknown",
        "CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS",
    ] {
        envs.push((key, "retained".into()));
    }
    let output = run_mp(
        None,
        &["build", "web", project.to_str().unwrap(), "--json"],
        &envs,
    );
    assert_eq!(output.status.code(), Some(0), "{}", stdout_json(&output));
    let sysroot = temp.join("sysroot");
    fs::create_dir_all(sysroot.join("lib/rustlib/wasm32-unknown-unknown/lib")).unwrap();
    write_tool(&bin, "rustc", FAKE_RUSTC);
    write_tool(&bin, "cargo", FAKE_CARGO_VERSION);
    envs.push(("MP_TEST_SYSROOT", sysroot.into_os_string()));
    let output = run_mp(
        None,
        &["doctor", "--web", project.to_str().unwrap(), "--json"],
        &envs,
    );
    assert_eq!(output.status.code(), Some(0), "{}", stdout_json(&output));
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
    fs::create_dir_all(bundle.join("scenes")).unwrap();
    write_file(&bundle.join("assets/a.txt"), "ok");
    write_file(&bundle.join("scenes/main.scene.json"), "{}");
    write_file(
        &bundle.join("demo.js"),
        "export default async function() {}",
    );
    write_file(&bundle.join("demo_bg.wasm"), "\0asm\x01\x00\x00\x00");
    let valid_html =
        "<!doctype html><html><script type=\"module\">await import('./demo.js');</script></html>";
    write_file(&bundle.join("index.html"), valid_html);
    let valid_manifest = r#"{"format":1,"project_id":"com.example.demo","scene":"scenes/main.scene.json","seed":42,"scripting":false,"ads":false,"billing":false,"play_games":false,"backend":"auto","assets":["assets/a.txt","scenes/main.scene.json"]}"#;
    write_file(&bundle.join("mp_web.json"), valid_manifest);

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
    assert_eq!(ok_json["asset_count"], 2);

    // Valid --portal poki bundle passes (explicit and auto-detected); evil URL fails exit 3.
    write_file(
        &bundle.join("portal.js"),
        "window.MPPortal = { name: \"poki\" };\n",
    );
    write_file(
        &bundle.join("index.html"),
        "<!doctype html><html><script src=\"https://game-cdn.poki.com/scripts/v2/poki-sdk.js\"></script><script src=\"./portal.js\"></script><script type=\"module\">await import('./demo.js');</script></html>",
    );
    for extra in [&["--portal", "poki"][..], &[][..]] {
        let mut args = vec!["build", "web", bundle.to_str().unwrap(), "--validate-only"];
        args.extend_from_slice(extra);
        args.push("--json");
        let poki_ok = run_mp(None, &args, &[]);
        assert_eq!(
            poki_ok.status.code(),
            Some(0),
            "extra={extra:?} stdout={}",
            String::from_utf8_lossy(&poki_ok.stdout)
        );
    }
    write_file(
        &bundle.join("index.html"),
        "<!doctype html><html><script src=\"https://evil.example/x.js\"></script><script type=\"module\">await import('./demo.js');</script></html>",
    );
    let evil = run_mp(
        None,
        &[
            "build",
            "web",
            bundle.to_str().unwrap(),
            "--validate-only",
            "--portal",
            "poki",
            "--json",
        ],
        &[],
    );
    assert_eq!(evil.status.code(), Some(3));

    // Passing a project root (mindpalace.toml, no index.html) gives an explicit dist/web hint.
    let proj_root = temp.join("proj-root");
    write_file(
        &proj_root.join("mindpalace.toml"),
        "[project]\nname = \"x\"\n",
    );
    let root_err = run_mp(
        None,
        &[
            "build",
            "web",
            proj_root.to_str().unwrap(),
            "--validate-only",
            "--json",
        ],
        &[],
    );
    assert_eq!(root_err.status.code(), Some(2));
    let root_json = stdout_json(&root_err);
    assert!(
        root_json["errors"][0]
            .as_str()
            .is_some_and(|msg| msg.contains("dist/web")),
        "expected dist/web hint: {root_json}"
    );

    // Restore valid HTML, then remove wasm entrypoint -> exit 3.
    write_file(&bundle.join("index.html"), valid_html);
    fs::remove_file(bundle.join("demo_bg.wasm")).unwrap();
    let no_wasm = run_mp(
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
    assert_eq!(no_wasm.status.code(), Some(3));
    write_file(&bundle.join("demo_bg.wasm"), "\0asm\x01\x00\x00\x00");

    // Missing index.html -> exit 3.
    fs::remove_file(bundle.join("index.html")).unwrap();
    let no_index = run_mp(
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
    assert_eq!(no_index.status.code(), Some(3));
    write_file(&bundle.join("index.html"), valid_html);

    // Unbootable manifest (missing project_id/scene) -> exit 3.
    write_file(
        &bundle.join("mp_web.json"),
        r#"{"format":1,"ads":false,"billing":false,"play_games":false,"assets":["assets/a.txt"]}"#,
    );
    let unbootable = run_mp(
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
    assert_eq!(unbootable.status.code(), Some(3));

    // Missing declared asset -> exit 3.
    write_file(
        &bundle.join("mp_web.json"),
        r#"{"format":1,"project_id":"com.example.demo","scene":"scenes/main.scene.json","assets":["assets/missing.txt"]}"#,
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
        r#"{"format":1,"project_id":"com.example.demo","scene":"scenes/main.scene.json","ads":true,"assets":["scenes/main.scene.json"]}"#,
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

    // Conflicting build flags with --validate-only -> exit 1.
    for conflict in [
        &["--release"][..],
        &["--single-file"][..],
        &["--playable"][..],
        &["--max-bytes", "1024"][..],
    ] {
        let mut args = vec!["build", "web", bundle.to_str().unwrap(), "--validate-only"];
        args.extend_from_slice(conflict);
        args.push("--json");
        let res = run_mp(None, &args, &[]);
        assert_eq!(
            res.status.code(),
            Some(1),
            "conflict={conflict:?} stdout={}",
            String::from_utf8_lossy(&res.stdout)
        );
    }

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

#[test]
fn build_web_defaults_to_web_profile_and_honors_explicit_overrides() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let cargo_toml = project.join("Cargo.toml");
    let mut text = fs::read_to_string(&cargo_toml).unwrap();
    text.push_str("\n[profile.web]\ninherits = \"release\"\nopt-level = \"s\"\n");
    write_file(&cargo_toml, &text);

    let bin = temp.join("bin");
    write_tool(&bin, "cargo", FAKE_CARGO_OK);
    write_tool(&bin, "wasm-bindgen", FAKE_BINDGEN_OK);
    let cargo_log = temp.join("cargo-args.txt");
    let envs = vec![
        ("PATH", path_with(&bin)),
        ("MP_TEST_CARGO_ARGS", cargo_log.as_os_str().to_os_string()),
    ];

    // 1. Default with [profile.web] -> --profile web
    let default_out = run_mp(
        None,
        &["build", "web", project.to_str().unwrap(), "--json"],
        &envs,
    );
    assert_eq!(default_out.status.code(), Some(0));
    assert_eq!(stdout_json(&default_out)["profile"], "web");
    let args = fs::read_to_string(&cargo_log).unwrap();
    assert!(args.contains("--profile\nweb\n"), "{args:?}");

    // 2. Explicit --release overrides [profile.web]
    let rel_out = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--release",
            "--json",
        ],
        &envs,
    );
    assert_eq!(rel_out.status.code(), Some(0));
    assert_eq!(stdout_json(&rel_out)["profile"], "release");
    let args = fs::read_to_string(&cargo_log).unwrap();
    assert!(args.lines().any(|l| l == "--release"), "{args:?}");

    // 3. Explicit --debug overrides [profile.web]
    let dbg_out = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--debug",
            "--json",
        ],
        &envs,
    );
    assert_eq!(dbg_out.status.code(), Some(0));
    assert_eq!(stdout_json(&dbg_out)["profile"], "dev");
    let args = fs::read_to_string(&cargo_log).unwrap();
    assert!(
        !args.contains("--profile") && !args.contains("--release"),
        "{args:?}"
    );

    // 4. Conflicting --debug --release and --validate-only --debug -> exit 1
    let both = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--debug",
            "--release",
            "--json",
        ],
        &envs,
    );
    assert_eq!(both.status.code(), Some(1));
    let val_dbg = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--validate-only",
            "--debug",
            "--json",
        ],
        &envs,
    );
    assert_eq!(val_dbg.status.code(), Some(1));
}

#[test]
fn mp_web_readme_starter_scene_validates() {
    let readme = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("mp_web/README.md");
    let text = fs::read_to_string(readme).expect("read mp_web/README.md");
    let (_, after) = text
        .split_once("`scenes/main.scene.json`:\n\n```json\n")
        .expect("starter scene snippet");
    let (snippet, _) = after.split_once("\n```").expect("closing fence");
    let scene = mp_schema::validate_scene("scenes/main.scene.json", snippet)
        .expect("starter scene snippet must validate");
    assert_eq!(scene.version, 1);
    assert_eq!(scene.root_entities.len(), 1);
}
