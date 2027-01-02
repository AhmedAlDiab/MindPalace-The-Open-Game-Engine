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
    assert!(!toolchain_failure(
        "error[E0463]: can't find crate for `missing`"
    ));
}

#[test]
fn compiler_errors_override_toolchain_substring_heuristics() {
    let stage = cargo_stage(
        false,
        r#"{"reason":"compiler-message","message":{"level":"error","message":"can't find crate for missing","code":{"code":"E0463"},"spans":[]}}"#,
        "target may not be installed",
    );
    assert!(!stage.ok);
    assert!(!stage.toolchain);
    assert_eq!(stage.diagnostics[0]["code"], "E0463");
}

#[test]
fn test_panic_mentioning_not_installed_is_not_toolchain_failure() {
    let stage = cargo_stage(
        false,
        "running 1 test\ntest missing_tool ... FAILED\ntest result: FAILED. 0 passed; 1 failed; 0 ignored\n",
        "   Running tests/doctor.rs (target/debug/deps/doctor)\nthread 'missing_tool' panicked at foo:1:1:\nadb is not installed: no such file or directory (os error 2)\n",
    );
    assert!(!stage.ok);
    assert!(!stage.toolchain, "test failure must exit 1, not 4");
    assert_eq!(stage.counts.failed, 1);

    let pre = cargo_stage(
        false,
        "",
        "error: toolchain '1.96.0-x86_64-unknown-linux-gnu' is not installed\n",
    );
    assert!(!pre.ok);
    assert!(pre.toolchain);
}

#[test]
fn run_cargo_ignores_the_legacy_mp_cargo_environment_hook() {
    if std::env::var_os("MP_TEST_CARGO_CHILD").is_some() {
        let stage = run_cargo(Path::new("."), &["--version".into()]);
        assert!(stage.ok, "{stage:?}");
        return;
    }
    let result = Command::new(std::env::current_exe().unwrap())
        .arg("run_cargo_ignores_the_legacy_mp_cargo_environment_hook")
        .env("MP_TEST_CARGO_CHILD", "1")
        .env("MP_CARGO", "missing-executable")
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
}

#[test]
fn fmt_stdout_diff_is_reported_as_diagnostics() {
    let stage = cargo_stage(
        false,
        "Diff in src/lib.rs:1:\n-fn x( ){ }\n+fn x() {}\n",
        "",
    );
    assert!(!stage.ok);
    assert!(!stage.toolchain);
    assert_eq!(stage.diagnostics[0]["message"], "Diff in src/lib.rs:1:");
    assert_eq!(stage.diagnostics.len(), 3);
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
    std::fs::create_dir_all(&root).unwrap();
    for (directory, package) in [(".", "demo"), ("core", "demo-core"), ("host", "demo-host")] {
        let dir = root.join(directory);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            format!("[package]\nname = \"{package}\"\nversion = \"0.1.0\"\n"),
        )
        .unwrap();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/lib.rs"), "").unwrap();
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
    assert!(!child.locked);
    std::fs::write(root.join("Cargo.lock"), "").unwrap();
    assert!(cargo_scope(&root.join("core")).unwrap().locked);

    let standalone = root.join("standalone");
    std::fs::create_dir_all(standalone.join("src")).unwrap();
    std::fs::write(standalone.join("src/lib.rs"), "").unwrap();
    std::fs::write(
        standalone.join("Cargo.toml"),
        "[package]\nname = \"standalone\"\nversion = \"0.1.0\"\n[workspace]\n",
    )
    .unwrap();
    assert!(
        !cargo_scope(&standalone).unwrap().locked,
        "unrelated ancestor Cargo.lock must not lock a standalone workspace"
    );
    std::fs::write(
        standalone.join("Cargo.toml"),
        "[package]\nname = \"standalone\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    assert!(
        !cargo_scope(&standalone).unwrap().locked,
        "even an unowned package must not inherit an ancestor lockfile"
    );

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

#[test]
fn virtual_workspace_expands_concrete_and_wildcard_members() {
    let root = std::env::temp_dir().join(format!(
        "mp-virtual-ws-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&root);
    for (dir, pkg) in [
        ("crates/alpha", "ws-alpha"),
        ("crates/beta", "ws-beta"),
        ("game", "ws-game"),
    ] {
        let full = root.join(dir);
        std::fs::create_dir_all(full.join("src")).unwrap();
        std::fs::write(
            full.join("Cargo.toml"),
            format!("[package]\nname = \"{pkg}\"\nversion = \"0.1.0\"\n"),
        )
        .unwrap();
        std::fs::write(full.join("src/lib.rs"), "pub fn entry() {}\n").unwrap();
    }
    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nmembers = [\"crates/*\", \"game\"]\n",
    )
    .unwrap();

    let scope = cargo_scope(&root).expect("virtual workspace scope");
    assert!(!scope.is_package_scoped());
    assert_eq!(
        scope.package_names(),
        vec!["ws-alpha", "ws-beta", "ws-game"]
    );
    assert_eq!(
        scope.package_dirs(),
        vec![
            root.join("crates/alpha"),
            root.join("crates/beta"),
            root.join("game"),
        ]
    );
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn progress_line_filter_surfaces_real_alsa_and_error_diagnostics() {
    let stderr = "\
   Downloading crates ...
  Downloaded alsa-sys v0.3.1
   Compiling alsa-sys v0.3.1
    Checking mindpalace-audio v0.22.0
error: failed to run custom build command for `alsa-sys v0.3.1`
pkg-config has not been configured to support cross-compilation.
";
    let stage = cargo_stage(false, "", stderr);
    assert!(!stage.ok);
    assert!(!stage.diagnostics.is_empty());
    let joined: Vec<&str> = stage
        .diagnostics
        .iter()
        .filter_map(|d| d["message"].as_str())
        .collect();
    assert!(
        joined
            .iter()
            .any(|m| m.contains("alsa-sys") && m.contains("error:")),
        "expected alsa-sys error diagnostic, got {joined:?}"
    );
    assert!(
        joined.iter().any(|m| m.contains("pkg-config")),
        "expected pkg-config diagnostic, got {joined:?}"
    );
    for m in &joined {
        assert!(
            !is_cargo_progress_line(m),
            "progress line leaked into diagnostics: {m}"
        );
    }
}
