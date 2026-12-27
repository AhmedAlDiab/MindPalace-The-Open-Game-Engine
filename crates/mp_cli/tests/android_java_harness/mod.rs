//! Single-compile JDK 21 test harness for the real Android Java templates.

mod drivers;
mod stubs_admob;
mod stubs_billing;
mod stubs_games;
mod stubs_input;
mod stubs_json;
mod stubs_levelplay;
mod stubs_os;
mod stubs_screenshot;
mod stubs_views;
mod stubs_widgets;

use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("{prefix}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct CompiledHarness {
    _root: TempDir,
    classes_dir: PathBuf,
}

static HARNESS: OnceLock<Result<CompiledHarness, String>> = OnceLock::new();

const TEMPLATE_FILES: &[&str] = &[
    "templates/android/app/src/main/java/MainActivity.java",
    "templates/android/app/src/main/java/EngineShim.java",
    "templates/android/app/src/main/java/EventIds.java",
    "templates/android/app/src/main/java/InputBridgeHelper.java",
    "templates/android/app/src/main/java/ScreenshotHelper.java",
    "templates/android/app/src/main/java/StorageCrypto.java",
    "templates/android/app/src/main/java/AdBridge.java",
    "templates/android/app/src/main/java/BillingBridge.java",
    "templates/android/app/src/main/java/GamesBridge.java",
    "templates/android/app/src/main/java/ConsentBridge.java",
    "templates/android/app/src/features/ads-common/java/AdLifecycle.java",
    "templates/android/app/src/features/ads-common/java/ConsentAdapter.java",
    "templates/android/app/src/features/admob/java/AdMobAdapter.java",
    "templates/android/app/src/features/levelplay/java/LevelPlayAdapter.java",
    "templates/android/app/src/features/billing/java/BillingAdapter.java",
    "templates/android/app/src/features/playgames/java/PlayGamesAdapter.java",
];

fn write_files(root: &Path, files: &[(&str, &str)]) {
    for (rel, content) in files {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
}

fn compile_all() -> Result<CompiledHarness, String> {
    if Command::new("javac").arg("-version").output().is_err() {
        return Err("javac not found on PATH".to_owned());
    }
    let root = TempDir::new("mp-java-harness");
    let src_dir = root.0.join("src");
    let classes_dir = root.0.join("classes");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&classes_dir).unwrap();

    for group in [
        stubs_os::files(),
        stubs_input::files(),
        stubs_screenshot::files(),
        stubs_views::files(),
        stubs_widgets::files(),
        stubs_json::files(),
        stubs_billing::files(),
        stubs_games::files(),
        stubs_admob::files(),
        stubs_levelplay::files(),
    ] {
        write_files(&src_dir, group);
    }
    drivers::write_drivers(&src_dir);

    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let pkg_dir = src_dir.join("mp/harness");
    std::fs::create_dir_all(&pkg_dir).unwrap();
    for rel in TEMPLATE_FILES {
        let raw = std::fs::read_to_string(manifest.join(rel))
            .map_err(|e| format!("read {rel}: {e}"))?
            .replace("\r\n", "\n")
            .replace("package __PACKAGE__;", "package mp.harness;")
            .replace(
                "static native void nativeOnEvent(long generation, int id, byte[] payload);",
                "static void nativeOnEvent(long generation, int id, byte[] payload) { TestSink.record(id, payload); }",
            );
        let file_name = Path::new(rel).file_name().unwrap();
        std::fs::write(pkg_dir.join(file_name), raw).unwrap();
    }

    let mut java_files = Vec::new();
    collect_java(&src_dir, &mut java_files);
    let output = Command::new("javac")
        .arg("-d")
        .arg(&classes_dir)
        .args(&java_files)
        .output()
        .map_err(|e| format!("failed to run javac: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "javac failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(CompiledHarness {
        _root: root,
        classes_dir,
    })
}

fn collect_java(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_java(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("java") {
            out.push(path);
        }
    }
}

pub fn run_scenario(name: &str) {
    let compiled = match HARNESS.get_or_init(compile_all) {
        Ok(h) => h,
        Err(reason) => {
            if std::env::var_os("MP_REQUIRE_JAVA").is_some() {
                panic!("MP_REQUIRE_JAVA is set but Java harness failed: {reason}");
            }
            eprintln!("skipping Java harness ({reason})");
            return;
        }
    };
    let output = Command::new("java")
        .arg("-cp")
        .arg(&compiled.classes_dir)
        .arg("mp.harness.Drivers")
        .arg(name)
        .output()
        .expect("failed to execute java");
    assert!(
        output.status.success(),
        "Java scenario `{name}` failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
