//! Unit tests for CLI-vs-project `mindpalace-*` version-skew detection.

use super::*;

#[test]
fn reports_skew_from_cargo_toml_and_lock_and_stays_quiet_when_matching() {
    let root = std::env::temp_dir().join(format!("mp-version-skew-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();

    let matching = format!(
        "[package]\nname = \"game\"\n[dependencies]\nmindpalace-runtime = \"{}\"\n",
        env!("CARGO_PKG_VERSION")
    );
    std::fs::write(root.join("Cargo.toml"), matching).unwrap();
    assert!(check_project_version_skew(&root).is_empty());

    std::fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"game\"\n[dependencies]\nmp_rt = { package = \"mindpalace-runtime\", version = \"=0.19.0\" }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("Cargo.lock"),
        "[[package]]\nname = \"mindpalace-schema\"\nversion = \"0.18.2\"\n",
    )
    .unwrap();
    let warnings = check_project_version_skew(&root);
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings[0].contains("v0.18.2"));
    assert!(warnings[0].contains(env!("CARGO_PKG_VERSION")));
    assert!(warnings[1].contains("v0.19.0"));

    let _ = std::fs::remove_dir_all(&root);
}
