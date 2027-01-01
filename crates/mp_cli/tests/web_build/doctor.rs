//! `mp doctor --web` conflict handling and structured report tests.

use std::fs;

use super::helpers::{
    TempDir, assert_failure, base_project, replace_in_file, run, run_in, run_with_env,
};

#[test]
fn doctor_web_conflicts_and_struct() {
    let temp = TempDir::new();
    let record = temp.path().to_str().expect("temp path");
    let conflicts: [&[&str]; 5] = [
        &["doctor", "--web", "--record-engine-path", record, "--json"],
        &["doctor", "--web", "--api-diff", "--json"],
        &["doctor", "--web", "--repair-shell", "--json"],
        &["doctor", "--web", "--dry-run", "--json"],
        &["doctor", "--web", "--force", "--json"],
    ];
    for args in conflicts {
        let output = run(args);
        let value = assert_failure(&output, 1, "doctor", "usage");
        let error = value["error"].as_str().expect("error string");
        assert!(error.contains("--web cannot be combined"), "{value}");
    }

    let text = run_in(temp.path(), &["doctor", "--web", "--api-diff"]);
    assert_eq!(text.status.code(), Some(1));
    assert!(text.stdout.is_empty(), "text mode must not emit JSON");
    let stderr = String::from_utf8_lossy(&text.stderr);
    assert!(
        stderr.contains("mp: --web cannot be combined"),
        "stderr: {stderr}"
    );

    let empty_bin = temp.join("empty-bin");
    fs::create_dir_all(&empty_bin).expect("create empty bin");
    let missing_envs = [("PATH", empty_bin.as_os_str().to_os_string())];

    let output = run_with_env(&["doctor", "--web", "--json"], &missing_envs);
    let value = assert_failure(&output, 4, "doctor", "toolchain");
    assert!(value["rustc"].is_null());
    assert!(value["cargo"].is_null());
    assert_eq!(value["wasm_target"]["triple"], "wasm32-unknown-unknown");
    assert_eq!(value["wasm_target"]["installed"], false);
    assert!(value["wasm_target"]["lib_dir"].is_null());
    assert_eq!(value["wasm_bindgen"]["installed"], false);
    assert!(value["wasm_bindgen"]["required"].is_null());
    assert!(value["wasm_bindgen"]["matches"].is_null());
    assert!(value["project"].is_null());
    let warnings = value["warnings"].as_array().expect("warnings array");
    assert_eq!(warnings.len(), 4, "{warnings:?}");
    assert!(
        warnings
            .iter()
            .any(|warning| warning.as_str() == Some("rustc is not installed"))
    );
    assert!(
        warnings
            .iter()
            .any(|warning| warning.as_str() == Some("cargo is not installed"))
    );
    assert!(warnings.iter().any(|warning| {
        warning
            .as_str()
            .is_some_and(|text| text.contains("wasm32-unknown-unknown"))
    }));
    assert!(warnings.iter().any(|warning| {
        warning
            .as_str()
            .is_some_and(|text| text.starts_with("wasm-bindgen CLI unavailable:"))
    }));
    let error = value["error"].as_str().expect("error string");
    assert!(
        error.contains("missing web toolchain prerequisites"),
        "{value}"
    );
    assert!(
        error.contains("cargo install wasm-bindgen-cli --version 0.2.130 --locked"),
        "{value}"
    );

    let project = temp.join("bad-project");
    base_project(&project);
    replace_in_file(
        &project.join("mindpalace.toml"),
        "ads = false",
        "ads = true",
    );
    let output = run_with_env(
        &["doctor", "--web", project.to_str().unwrap(), "--json"],
        &missing_envs,
    );
    let value = assert_failure(&output, 1, "doctor", "project");
    assert_eq!(value["project"]["ok"], false);
    assert_eq!(value["project"]["error_class"], "project");
    assert_eq!(value["wasm_bindgen"]["installed"], false);
    assert!(value["wasm_bindgen"]["required"].is_null());
}
