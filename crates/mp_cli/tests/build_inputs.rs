//! Bad inputs must fail before launching Gradle or creating its output tree.
use std::{
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};
static NEXT: AtomicUsize = AtomicUsize::new(0);
fn project() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mp-build-inputs-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    std::fs::write(dir.join("mindpalace.toml"), "[project]\nname='test'\n").unwrap();
    std::fs::write(
        dir.join("scenes/main.scene.json"),
        r#"{"version":1,"name":"test","canvas":{"width":100,"height":100},"root_entities":[]}"#,
    )
    .unwrap();
    dir
}
fn build(dir: &std::path::Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_mp"))
        .args(["build", "android", "--json"])
        .args(args)
        .arg(dir)
        .output()
        .unwrap()
}
#[test]
fn invalid_scene_and_missing_assets_fail_before_shell_discovery() {
    let dir = project();
    std::fs::write(dir.join("scenes/main.scene.json"), "{}").unwrap();
    let out = build(&dir, &[]);
    assert_eq!(
        out.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    std::fs::write(dir.join("scenes/main.scene.json"), r#"{"version":1,"name":"test","canvas":{"width":100,"height":100},"root_entities":[{"id":1,"components":{"Transform":{},"TextMsdf":{"text":"Hi","font":"../assets/missing.json","size":12}}}]}"#).unwrap();
    let out = build(&dir, &[]);
    assert_eq!(
        out.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(!dir.join("android").exists());
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn release_allows_single_abi_apk_but_aab_requires_all() {
    let dir = project();
    for abi in ["arm64-v8a", "x86_64"] {
        let out = build(&dir, &["--release", "--abi", abi]);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(out.status.code(), Some(4), "{stdout}");
        let j: serde_json::Value = serde_json::from_str(&stdout).expect("json");
        assert_eq!(j["ok"], false, "{j}");
        assert_eq!(j["error_class"], "toolchain", "{j}");
        let err = j["error"].as_str().unwrap_or("");
        assert!(
            err.contains("has no android/ Gradle shell"),
            "abi={abi}: {j}"
        );
    }
    let out = build(&dir, &["--aab", "--abi", "x86_64"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stdout).contains("AAB builds require --abi all"));
    std::fs::write(
        dir.join("mindpalace.toml"),
        "[ads.levelplay]\nadapters=['untrusted:artifact:latest']\n",
    )
    .unwrap();
    assert_eq!(build(&dir, &[]).status.code(), Some(1));
    std::fs::write(
        dir.join("mindpalace.toml"),
        "[ads.levelplay]\nadapters=['unityads']\n[features]\naudio=false\ncomplex_text=true\n",
    )
    .unwrap();
    let out = build(&dir, &["--abi", "x86_64"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(4), "{stdout}");
    let j: serde_json::Value = serde_json::from_str(&stdout).expect("json");
    assert_eq!(j["ok"], false, "{j}");
    assert_eq!(j["error_class"], "toolchain", "{j}");
    assert!(
        j["error"]
            .as_str()
            .unwrap_or("")
            .contains("has no android/ Gradle shell"),
        "{j}"
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("deprecated and ignored"));
    std::fs::remove_dir_all(dir).unwrap();
}
