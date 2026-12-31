//! Android-shell regressions for `mp new`.
//!
//! The Gradle shell is the only thing that turns a scaffold into an installable
//! app, so these assertions run against a real `mp new` output tree instead of
//! the `include_str!` template: a file that is written but never packaged, or a
//! flag the build script forgets to forward, fails here.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn project_dir(template: &str) -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "mp-scaffold-android-{}-{template}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let output = Command::new(mp())
        .args([
            "new",
            dir.to_str().unwrap(),
            "--template",
            template,
            "--json",
        ])
        .output()
        .expect("mp binary runs");
    assert_eq!(
        output.status.code(),
        Some(0),
        "mp new --template {template} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    dir
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("could not read {}: {error}", path.display()))
}

/// The variant-specific native task blocks, so a `--features` flag anywhere
/// else on the page cannot satisfy the assertion.
fn cargo_ndk_block(build: &str) -> &str {
    let start = build
        .find("fun registerCargoNdkBuild")
        .expect("the shell must register cargoNdkBuild");
    let end = build[start..]
        .find("val cargoNdkBuildDebug")
        .map(|offset| start + offset)
        .expect("variant native tasks must be declared");
    &build[start..end]
}

fn assert_shell_contract(root: &Path) {
    let gradle_properties = root.join("android/gradle.properties");
    let properties = read(&gradle_properties);
    assert!(
        properties.contains("android.useAndroidX=true"),
        "a shell without AndroidX cannot configure appcompat/games-activity"
    );
    assert!(
        properties.contains("-Xmx3g"),
        "the JVM heap must be pinned for a cold CI daemon"
    );
    assert!(properties.contains("org.gradle.caching=true"));

    let build = read(&root.join("android/app/build.gradle.kts"));
    let cargo = cargo_ndk_block(&build);
    assert!(
        cargo.contains("\"--features\"") && cargo.contains("joinToString(\",\")"),
        "cargo-ndk must receive the enabled features:\n{cargo}"
    );
    assert!(build.contains("it.name == \"preDebugBuild\""));
    assert!(build.contains("it.name == \"preReleaseBuild\""));
    assert!(
        cargo.contains("outputs.upToDateWhen { false }"),
        "Cargo feature/profile changes must never be certified from Gradle's cache:\n{cargo}"
    );
    assert!(
        build.contains("getByName(\"main\").jniLibs.setSrcDirs(emptyList<File>())"),
        "a stale legacy jniLibs tree must not be packaged"
    );
    assert!(build.contains("generated/mpJniLibs/debug"));
    assert!(build.contains("generated/mpJniLibs/release"));
    assert!(
        build.contains("include(\"**/*.json\")"),
        "scene sync must recurse into sub-directories"
    );
    assert!(
        build.contains("exclude(\"**/*.png\", \"**/*.ttf\", \"**/*.otf\", \"**/*.frames.json\")"),
        "asset sync must exclude raw sources recursively"
    );
    assert!(
        build.contains("contains(\"[workspace]\")"),
        "the repo-root probe must look for the workspace manifest"
    );
    assert!(build.contains("findProperty(\"mpAllowDebugSigning\")"));
    assert!(build.contains("if (mpRelease == true) checkReleaseInputs()"));
    assert!(build.contains("include(*mpAbis.toTypedArray())"));
    assert!(build.contains("val mpSplits = providers.gradleProperty(\"mpSplits\")"));
    assert!(build.contains("mpBundleRequested"));
    assert!(build.contains("AAB builds require mpAbis=all"));
    assert!(cargo.contains("mpAbis.forEach"));
    assert!(build.contains("resValue(\"string\", \"levelplay_app_key\", levelplayAppKey)"));
    assert!(build.contains("unityads-adapter:5.17.0"));
    assert!(build.contains("into(\"assets\")"));
    assert!(
        !read(&root.join("android/app/src/features/levelplay/res/values/strings.xml"))
            .contains("${")
    );
    assert!(build.contains("verifyDebugApk"));
    assert!(
        build.contains(
            "tasks.matching { it.name == \"assembleDebug\" }.configureEach { finalizedBy(verifyDebugApk) }"
        ),
        "verifyDebugApk must be attached as finalizedBy on assembleDebug"
    );
    assert!(build.contains("verifyReleaseApk"));
    assert!(build.contains("\"verifyApk\""));
    assert!(build.contains("e_shoff"));
    assert!(build.contains("1_048_576"));
}

#[test]
fn rust_scaffold_ships_the_android_shell_contract() {
    let dir = project_dir("rust");
    assert_shell_contract(&dir);
    let manifest: toml::Value = toml::from_str(&read(&dir.join("Cargo.toml"))).unwrap();
    assert!(
        !dir.join("src/lib.rs").exists(),
        "rust template must not emit boilerplate src/lib.rs"
    );
    assert!(
        dir.join("android/entry.rs").is_file(),
        "rust template must emit android/entry.rs"
    );
    assert_eq!(manifest["lib"]["path"].as_str(), Some("android/entry.rs"));
    assert!(read(&dir.join("android/entry.rs")).contains("mp_player_host::android_entry!"));
    assert!(manifest["dependencies"].get("mp_player_host").is_none());
    assert!(
        manifest["target"]["cfg(target_os = \"android\")"]["dependencies"]
            .get("mp_player_host")
            .is_some()
    );
    let config = read(&dir.join("mindpalace.toml"));
    assert!(config.contains("# icon_foreground ="));
    assert!(config.contains("# icon_background ="));
    let rules = read(&dir.join("android/app/proguard-rules.pro"));
    assert_eq!(
        rules
            .matches("-if class androidx.work.impl.WorkDatabase")
            .count(),
        5
    );
    for class in [
        "androidx.room.RoomDatabase",
        "androidx.work.impl.WorkDatabase",
        "androidx.work.impl.WorkDatabase_Impl",
        "androidx.work.ListenableWorker",
        "androidx.startup.Initializer",
    ] {
        assert!(rules.contains(class), "missing reflective keep for {class}");
    }
    let gradle = read(&dir.join("android/app/build.gradle.kts"));
    assert!(gradle.contains(
        "val allowDebugSigning = (findProperty(\"mpAllowDebugSigning\") as String?) == \"true\""
    ));
    assert!(
        !gradle.contains("mpAllowDebugSigning\") != \"false\""),
        "debug signing opt-in must strictly equal \"true\" (rejecting false/1)"
    );
    assert!(
        gradle.contains("Use -PmpAllowDebugSigning=true only for local, non-published builds."),
        "release signing guard must fail closed when debug signing is not opted in"
    );
    assert!(gradle.contains("val localGoogleSample = allowDebugSigning && feature in setOf(\"monetization-admob\", \"monetization-levelplay\", \"play-games\")"));
    assert!(gradle.contains("if (!localGoogleSample && feature in mpFeatures"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn arcade_scaffold_ships_a_gradle_properties() {
    let dir = project_dir("2d-arcade");
    let properties = dir.join("android/gradle.properties");
    assert!(
        properties.is_file(),
        "every scaffold must ship android/gradle.properties"
    );
    assert!(read(&properties).contains("android.useAndroidX=true"));
    assert!(
        dir.join("android/app/src/main/res/xml/file_paths.xml")
            .is_file(),
        "every scaffold must ship res/xml/file_paths.xml for FileProvider"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rust_scaffold_uses_the_selected_checkout_for_dependencies_and_config() {
    struct Cleanup(PathBuf);

    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-selected-root-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _cleanup = Cleanup(dir.clone());
    let recorded = dir.join("engine checkout");
    let selected_env = dir.join("env checkout");
    let write_stub = |root: &Path, config: &str| {
        for name in [
            "mp_player",
            "mp_runtime",
            "mp_runner",
            "mp_player_host",
            "mp_android",
            "mp_schema",
        ] {
            std::fs::create_dir_all(root.join("crates").join(name)).unwrap();
        }
        std::fs::write(root.join("crates/mp_player/Cargo.toml"), "[package]\n").unwrap();
        std::fs::create_dir_all(root.join(".cargo")).unwrap();
        std::fs::write(root.join(".cargo/config.toml"), config).unwrap();
    };
    let recorded_config = "# selected engine config\n";
    let env_config = "# selected env config\n";
    write_stub(&recorded, recorded_config);
    write_stub(&selected_env, env_config);
    let scoped_command = || {
        let mut cmd = Command::new(mp());
        cmd.env_remove("MINDPALACE_HOME")
            .env("LOCALAPPDATA", &dir)
            .env("XDG_CONFIG_HOME", &dir)
            .env("HOME", &dir);
        cmd
    };
    let record = scoped_command()
        .args(["doctor", "--record-engine-path"])
        .arg(&recorded)
        .output()
        .unwrap();
    assert!(record.status.success());
    for (source, expected, expected_config) in [
        ("recorded", &recorded, recorded_config),
        ("env", &selected_env, env_config),
        ("flag", &recorded, recorded_config),
    ] {
        let expected_root = expected.canonicalize().unwrap();
        let mut cmd = scoped_command();
        match source {
            "flag" => {
                cmd.env("MINDPALACE_HOME", &selected_env)
                    .arg("--engine-path")
                    .arg(&recorded);
            }
            "env" => {
                cmd.env("MINDPALACE_HOME", &selected_env);
            }
            _ => {}
        }
        let project = dir.join(source);
        let result = cmd
            .arg("new")
            .arg(&project)
            .args(["--template", "rust"])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{source}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        for manifest in ["Cargo.toml", "core/Cargo.toml", "host/Cargo.toml"] {
            let manifest_path = project.join(manifest);
            let text = read(&manifest_path);
            let parsed: toml::Value = toml::from_str(&text).unwrap();
            let tables = [
                parsed.get("dependencies").and_then(toml::Value::as_table),
                parsed
                    .get("target")
                    .and_then(|target| target.get("cfg(target_os = \"android\")"))
                    .and_then(|target| target.get("dependencies"))
                    .and_then(toml::Value::as_table),
                parsed
                    .get("target")
                    .and_then(|target| {
                        target
                            .get(r#"cfg(not(all(target_arch = "wasm32", target_os = "unknown")))"#)
                    })
                    .and_then(|target| target.get("dependencies"))
                    .and_then(toml::Value::as_table),
            ];
            let mut selected = 0;
            for (name, dependency) in tables.into_iter().flatten().flat_map(|table| table.iter()) {
                let Some(path) = dependency.get("path").and_then(toml::Value::as_str) else {
                    continue;
                };
                if matches!(path, "core" | "../core") {
                    continue;
                }
                selected += 1;
                let resolved = manifest_path.parent().unwrap().join(path);
                assert!(
                    Path::new(path).is_relative(),
                    "{source}: {manifest} {name} path must stay relative: {path}"
                );
                assert!(
                    resolved.canonicalize().unwrap().starts_with(&expected_root),
                    "{source}: {manifest} {name} selected {} instead of {}",
                    resolved.display(),
                    expected.display()
                );
            }
            let expected_count = if manifest == "Cargo.toml" { 4 } else { 1 };
            assert_eq!(
                selected, expected_count,
                "{source}: {manifest} engine dependency count"
            );
        }
        assert_eq!(
            read(&project.join(".cargo/config.toml")),
            expected_config,
            "{source}: cargo config did not come from the selected checkout"
        );
    }
}

#[test]
fn android_build_forwards_the_debug_signing_opt_in() {
    let dir = project_dir("2d-arcade");
    let android_dir = dir.join("android");
    #[cfg(windows)]
    std::fs::write(
        android_dir.join("gradlew.bat"),
        "@echo off\r\necho %*\r\nexit /b 7\r\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let wrapper = android_dir.join("gradlew");
        std::fs::write(&wrapper, "#!/bin/sh\nprintf '%s\\n' \"$@\"\nexit 7\n").unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let fake_ndk = dir.join("fake-ndk");
    std::fs::create_dir_all(fake_ndk.join("toolchains/llvm/prebuilt")).unwrap();

    let fake_bin = dir.join("fake-bin");
    std::fs::create_dir_all(&fake_bin).unwrap();
    #[cfg(windows)]
    std::fs::write(
        fake_bin.join("rustup.cmd"),
        "@echo off\r\necho aarch64-linux-android\r\necho x86_64-linux-android\r\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let stub = fake_bin.join("rustup");
        std::fs::write(
            &stub,
            "#!/bin/sh\necho aarch64-linux-android\necho x86_64-linux-android\n",
        )
        .unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let existing_path = std::env::var_os("PATH").unwrap_or_default();
    let fake_path = std::env::join_paths(
        std::iter::once(fake_bin.clone()).chain(std::env::split_paths(&existing_path)),
    )
    .unwrap();

    let path = dir.join("mindpalace.toml");
    let manifest = read(&path);
    for (allow_debug, setting, expected) in [
        (false, "", "en"),
        (true, "locales = ['en','fr']", "en,fr"),
        (false, "locales = []", ""),
    ] {
        std::fs::write(
            &path,
            manifest.replace("[android]", &format!("[android]\n{setting}")),
        )
        .unwrap();
        let mut command = Command::new(mp());
        command
            .env("PATH", &fake_path)
            .env("ANDROID_NDK_HOME", &fake_ndk)
            .args(["build", "android", "--apk", "--json"]);
        if allow_debug {
            command.args(["--release", "--allow-debug-signing"]);
        }
        let output = command.arg(&dir).output().expect("mp binary runs");
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.code(), Some(4), "{report}");
        assert_eq!(report["error_class"], "gradle");
        let log = read(Path::new(report["log_path"].as_str().unwrap()));
        let locale_arg = format!("-PmpLocales={expected}");
        assert!(
            log.split_whitespace()
                .any(|arg| arg.trim_matches('"') == locale_arg),
            "{log}"
        );
        if allow_debug {
            assert!(
                log.contains("-PmpAllowDebugSigning=true"),
                "expected debug-signing flag when allow_debug=true: {log}"
            );
        } else {
            assert!(
                !log.contains("mpAllowDebugSigning"),
                "debug-signing flag must be absent when allow_debug=false: {log}"
            );
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn new_rejects_derived_java_keyword_before_writing() {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "mp-derived-java-keyword-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let output = Command::new(mp())
        .args(["new", dir.to_str().unwrap(), "--name", "class", "--json"])
        .output()
        .expect("mp binary runs");
    assert_eq!(output.status.code(), Some(1));
    let error: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["ok"], false);
    assert!(error["error"].as_str().unwrap().contains("game.id"));
    assert!(!dir.exists(), "rejected scaffolds must not create output");
}
