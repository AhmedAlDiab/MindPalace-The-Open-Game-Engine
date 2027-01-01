//! Toolchain and artifact selection failure tests for `mp build web`.

use std::fs;

use super::fake_tools::{
    FAKE_BINDGEN_FAIL, FAKE_BINDGEN_MISMATCH, FAKE_BINDGEN_OK, FAKE_CARGO_FAIL, FAKE_CARGO_OK,
    assert_bounded_excerpt, assert_no_temp_dirs, isolated_path, path_with, run_mp, write_tool,
};
use super::helpers::{TempDir, assert_failure, base_project};

#[test]
fn invalid_lock_versions_fail_build_and_doctor_without_install_recommendations() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let bin = temp.join("bin");
    write_tool(
        &bin,
        "cargo",
        r#"fn main() {
    std::fs::write(std::env::var_os("MP_TEST_CARGO_MARKER").unwrap(), b"").unwrap();
    println!("cargo 1.100.1");
}
"#,
    );
    let marker = temp.join("cargo-ran");
    let envs = [
        ("PATH", isolated_path(&bin)),
        ("MP_TEST_CARGO_MARKER", marker.as_os_str().to_os_string()),
    ];
    for version in [
        None,
        Some("130"),
        Some("\"\""),
        Some("\"=0.2.130\""),
        Some("\"0.2.130;touch lock_payload_marker\""),
        Some("\"0.2.130\\n\""),
    ] {
        let version = version
            .map(|value| format!("version = {value}\n"))
            .unwrap_or_default();
        fs::write(
            project.join("Cargo.lock"),
            format!("version = 3\n[[package]]\nname = \"wasm-bindgen\"\nversion = \"0.2.130\"\n[[package]]\nname = \"wasm-bindgen\"\n{version}"),
        )
        .unwrap();
        let _ = fs::remove_file(&marker);
        for (command, args) in [
            (
                "build web",
                vec!["build", "web", project.to_str().unwrap(), "--json"],
            ),
            (
                "doctor",
                vec!["doctor", "--web", project.to_str().unwrap(), "--json"],
            ),
        ] {
            let output = run_mp(None, &args, &envs);
            let value = assert_failure(&output, 4, command, "bindgen");
            assert_eq!(
                value["error"],
                "Cargo.lock contains an invalid wasm-bindgen version; regenerate the lockfile"
            );
            let all_output = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(!all_output.contains("lock_payload_marker"), "{all_output}");
            assert!(!all_output.contains("cargo install"), "{all_output}");
            if command == "build web" {
                assert!(!marker.exists(), "build must reject the lock before Cargo");
            } else {
                assert!(value["wasm_bindgen"]["required"].is_null());
                assert!(value["wasm_bindgen"]["matches"].is_null());
                assert_eq!(value["project"]["error_class"], "bindgen");
                assert!(value["warnings"].as_array().unwrap().iter().any(|warning| {
                    warning
                        .as_str()
                        .unwrap()
                        .starts_with("wasm-bindgen CLI unavailable:")
                }));
            }
            assert!(!project.join("dist").exists());
            assert_no_temp_dirs(&project);
        }
    }
}

#[test]
fn bindgen_version_mismatch_and_missing_tool_fail_before_cargo() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let cargo_marker = temp.join("cargo-ran");
    let cargo_log = temp.join("cargo-args.txt");

    let mismatch_bin = temp.join("mismatch-bin");
    write_tool(&mismatch_bin, "cargo", FAKE_CARGO_OK);
    write_tool(&mismatch_bin, "wasm-bindgen", FAKE_BINDGEN_MISMATCH);
    let envs = vec![
        ("PATH", path_with(&mismatch_bin)),
        (
            "MP_TEST_CARGO_MARKER",
            cargo_marker.as_os_str().to_os_string(),
        ),
        ("MP_TEST_CARGO_ARGS", cargo_log.as_os_str().to_os_string()),
    ];
    let output = run_mp(
        None,
        &["build", "web", project.to_str().unwrap(), "--json"],
        &envs,
    );
    let value = assert_failure(&output, 4, "build web", "bindgen");
    let error = value["error"].as_str().expect("error string");
    assert!(
        error.contains("0.2.129") && error.contains("0.2.130"),
        "{value}"
    );
    assert!(
        error.contains("cargo install wasm-bindgen-cli --version 0.2.130 --locked"),
        "{value}"
    );
    assert!(
        !cargo_marker.exists(),
        "cargo must not run after version mismatch"
    );
    assert!(!cargo_log.exists());
    assert!(!project.join("dist").exists());

    let missing_bin = temp.join("missing-bin");
    write_tool(&missing_bin, "cargo", FAKE_CARGO_OK);
    let envs = vec![
        ("PATH", isolated_path(&missing_bin)),
        (
            "MP_TEST_CARGO_MARKER",
            cargo_marker.as_os_str().to_os_string(),
        ),
    ];
    let output = run_mp(
        None,
        &["build", "web", project.to_str().unwrap(), "--json"],
        &envs,
    );
    let value = assert_failure(&output, 4, "build web", "toolchain");
    let error = value["error"].as_str().expect("error string");
    assert!(error.contains("wasm-bindgen"), "{value}");
    assert!(
        error.contains("cargo install wasm-bindgen-cli --version 0.2.130 --locked"),
        "{value}"
    );
    assert!(
        !cargo_marker.exists(),
        "cargo must not run when wasm-bindgen is missing"
    );
    assert!(!project.join("dist").exists());

    write_tool(
        &missing_bin,
        "wasm-bindgen",
        "fn main() { eprintln!(\"probe failed\"); std::process::exit(9); }",
    );
    let output = run_mp(
        None,
        &["build", "web", project.to_str().unwrap(), "--json"],
        &envs,
    );
    let value = assert_failure(&output, 4, "build web", "bindgen");
    assert!(
        value["error"]
            .as_str()
            .unwrap()
            .contains("cargo install wasm-bindgen-cli --version 0.2.130 --locked"),
        "{value}"
    );
    assert!(!cargo_marker.exists());
    assert!(!project.join("dist").exists());
}

#[test]
fn bindgen_failure_cleans_stage_and_reports_bounded_excerpt() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let bin = temp.join("bin");
    write_tool(&bin, "cargo", FAKE_CARGO_OK);
    write_tool(&bin, "wasm-bindgen", FAKE_BINDGEN_FAIL);
    let cargo_marker = temp.join("cargo-ran");
    let envs = vec![
        ("PATH", path_with(&bin)),
        (
            "MP_TEST_CARGO_MARKER",
            cargo_marker.as_os_str().to_os_string(),
        ),
    ];
    let output = run_mp(
        None,
        &["build", "web", project.to_str().unwrap(), "--json"],
        &envs,
    );
    let value = assert_failure(&output, 4, "build web", "bindgen");
    let error = value["error"].as_str().expect("error string");
    assert!(error.contains("wasm-bindgen failed"), "{value}");
    assert_bounded_excerpt(&value, "bindgen exploded");
    assert!(
        cargo_marker.exists(),
        "cargo should have run before bindgen"
    );
    assert!(project.join("dist").is_dir());
    assert!(
        !project.join("dist/web").exists(),
        "failed bindgen must not publish"
    );
    assert_no_temp_dirs(&project.join("dist"));
}

#[test]
fn cargo_failure_reports_cargo_class_and_bounded_excerpt() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let bin = temp.join("bin");
    write_tool(&bin, "cargo", FAKE_CARGO_FAIL);
    write_tool(&bin, "wasm-bindgen", FAKE_BINDGEN_OK);
    let cargo_marker = temp.join("cargo-ran");
    let bindgen_marker = temp.join("bindgen-ran");
    let envs = vec![
        ("PATH", path_with(&bin)),
        (
            "MP_TEST_CARGO_MARKER",
            cargo_marker.as_os_str().to_os_string(),
        ),
        (
            "MP_TEST_BINDGEN_MARKER",
            bindgen_marker.as_os_str().to_os_string(),
        ),
    ];
    let output = run_mp(
        None,
        &["build", "web", project.to_str().unwrap(), "--json"],
        &envs,
    );
    let value = assert_failure(&output, 4, "build web", "cargo");
    let error = value["error"].as_str().expect("error string");
    assert!(
        error.contains("cargo build failed") && error.contains("web-demo"),
        "{value}"
    );
    assert_bounded_excerpt(&value, "fake compile failed");
    assert!(cargo_marker.exists(), "cargo should have run");
    assert!(
        !bindgen_marker.exists(),
        "bindgen build must not run after cargo failure"
    );
    assert!(
        !project.join("dist").exists(),
        "staging must start only after successful cargo"
    );
}

#[test]
fn artifact_selection_rejects_missing_wrong_manifest_non_wasm_multiple_and_ambiguous() {
    let cases: [(&str, &str, &str); 5] = [
        (
            "missing",
            r##"println!("{}", r#"{"reason":"build-finished","success":true}"#);"##,
            "found 0",
        ),
        (
            "wrong manifest",
            r##"println!("{}", r#"{"reason":"compiler-artifact","manifest_path":"other/Cargo.toml","target":{"kind":["cdylib"],"crate_types":["cdylib"]},"filenames":["artifacts/a.wasm"]}"#);"##,
            "found 0",
        ),
        (
            "non wasm",
            r##"println!("{}", r#"{"reason":"compiler-artifact","manifest_path":"Cargo.toml","target":{"kind":["rlib"],"crate_types":["rlib"]},"filenames":["artifacts/a.wasm"]}"#);"##,
            "found 0",
        ),
        (
            "multiple",
            r##"println!("{}", r#"{"reason":"compiler-artifact","manifest_path":"Cargo.toml","target":{"kind":["cdylib"],"crate_types":["cdylib"]},"filenames":["artifacts/a.wasm"]}"#);
    println!("{}", r#"{"reason":"compiler-artifact","manifest_path":"Cargo.toml","target":{"kind":["cdylib"],"crate_types":["cdylib"]},"filenames":["artifacts/b.wasm"]}"#);"##,
            "found 2",
        ),
        (
            "ambiguous",
            r##"println!("{}", r#"{"reason":"compiler-artifact","manifest_path":"Cargo.toml","target":{"kind":["cdylib"],"crate_types":["cdylib"]},"filenames":["artifacts/a.wasm","artifacts/b.wasm"]}"#);"##,
            "exactly one wasm filename",
        ),
    ];

    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let bin = temp.join("bin");
    write_tool(&bin, "wasm-bindgen", FAKE_BINDGEN_OK);
    let cargo_marker = temp.join("cargo-ran");
    let bindgen_marker = temp.join("bindgen-ran");
    let envs = vec![
        ("PATH", path_with(&bin)),
        (
            "MP_TEST_CARGO_MARKER",
            cargo_marker.as_os_str().to_os_string(),
        ),
        (
            "MP_TEST_BINDGEN_MARKER",
            bindgen_marker.as_os_str().to_os_string(),
        ),
    ];
    for (name, stmt, needle) in cases {
        let _ = fs::remove_file(&cargo_marker);
        let body = format!(
            "fn main() {{\n    if let Some(path) = std::env::var_os(\"MP_TEST_CARGO_MARKER\") {{\n        std::fs::write(path, b\"\").expect(\"write cargo marker\");\n    }}\n    {stmt}\n}}\n"
        );
        write_tool(&bin, "cargo", &body);
        let output = run_mp(
            None,
            &["build", "web", project.to_str().unwrap(), "--json"],
            &envs,
        );
        let value = assert_failure(&output, 4, "build web", "artifact");
        let error = value["error"].as_str().expect("error string");
        assert!(error.contains(needle), "{name}: {value}");
        assert!(cargo_marker.exists(), "{name}: cargo should have run");
        assert!(
            !bindgen_marker.exists(),
            "{name}: bindgen build must not run"
        );
        assert!(
            !project.join("dist").exists(),
            "{name}: staging must start only after artifact selection"
        );
    }
}
