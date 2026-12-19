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
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-selected-root-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let engine = dir.join("engine checkout");
    std::fs::create_dir_all(engine.join("crates/mp_player")).unwrap();
    for name in [
        "mp_runtime",
        "mp_runner",
        "mp_player_host",
        "mp_android",
        "mp_schema",
    ] {
        std::fs::create_dir_all(engine.join("crates").join(name)).unwrap();
    }
    std::fs::write(engine.join("crates/mp_player/Cargo.toml"), "[package]\n").unwrap();
    std::fs::create_dir_all(engine.join(".cargo")).unwrap();
    let config = "# selected engine config\n";
    std::fs::write(engine.join(".cargo/config.toml"), config).unwrap();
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
        .arg(&engine)
        .output()
        .unwrap();
    assert!(record.status.success());
    for source in ["recorded", "env", "flag"] {
        let mut cmd = scoped_command();
        match source {
            "flag" => {
                cmd.env("MINDPALACE_HOME", dir.join("invalid"))
                    .arg("--engine-path")
                    .arg(&engine);
            }
            "env" => {
                cmd.env("MINDPALACE_HOME", &engine);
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
            for dependency in parsed["dependencies"].as_table().unwrap().values() {
                if let Some(path) = dependency.get("path").and_then(toml::Value::as_str) {
                    let resolved = manifest_path.parent().unwrap().join(path);
                    if path.contains("engine checkout") {
                        assert!(
                            resolved
                                .canonicalize()
                                .unwrap()
                                .starts_with(engine.canonicalize().unwrap())
                        );
                        assert!(!Path::new(path).is_absolute());
                    }
                }
            }
        }
        assert_eq!(read(&project.join(".cargo/config.toml")), config);
    }
    std::fs::remove_dir_all(dir).unwrap();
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
        command.args(["build", "android", "--apk", "--json"]);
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
        assert_eq!(
            log.contains("-PmpAllowDebugSigning=true"),
            allow_debug,
            "{log}"
        );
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
