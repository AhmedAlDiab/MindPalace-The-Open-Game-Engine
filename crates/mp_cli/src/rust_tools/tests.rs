use super::*;

#[test]
fn parses_only_libtest_summary_lines() {
    let counts = parse_counts(
        "test result: ok. 7 passed; 0 failed; 2 ignored; 0 measured; 3 filtered out\n",
        "warning: 99 passed in an example\n",
    );
    assert_eq!(counts.passed, 7);
    assert_eq!(counts.failed, 0);
    assert_eq!(counts.ignored, 2);
}

#[test]
fn identifies_missing_rust_toolchain_separately_from_compile_errors() {
    assert!(toolchain_failure(
        "could not execute process `rustc`: not found"
    ));
    assert!(!toolchain_failure("error[E0308]: mismatched types"));
}

#[test]
fn scaffold_workspace_scope_selects_root_core_and_host_only() {
    let root = std::env::temp_dir().join(format!(
        "mp-cargo-scope-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    for (directory, package) in [(".", "demo"), ("core", "demo-core"), ("host", "demo-host")] {
        let dir = root.join(directory);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            format!("[package]\nname = \"{package}\"\nversion = \"0.1.0\"\n"),
        )
        .unwrap();
    }
    std::fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[workspace]\nmembers = [\"core\", \"host\"]\n",
    )
    .unwrap();

    let scope = cargo_scope(&root).expect("workspace scope");
    assert_eq!(scope.root, root);
    let owned = |names: &[&str]| {
        Some(
            names
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(scope.packages, owned(&["demo", "demo-core", "demo-host"]));
    assert_eq!(
        scope.package_dirs(),
        vec![root.clone(), root.join("core"), root.join("host")]
    );
    let child = cargo_scope(&root.join("core")).expect("member scope");
    assert_eq!(child.packages, owned(&["demo-core"]));
    assert_eq!(child.package_dirs(), vec![root.join("core")]);

    let data = root.join("data-only");
    std::fs::create_dir_all(data.join("scenes")).unwrap();
    std::fs::write(data.join("mindpalace.toml"), "[project]\nname = \"data\"\n").unwrap();
    let scene = data.join("scenes/main.scene.json");
    std::fs::write(&scene, "{}").unwrap();
    assert!(
        cargo_scope(&scene).is_none(),
        "data projects must not borrow the ancestor workspace"
    );
    std::fs::remove_dir_all(root).unwrap();
}
