//! `mp build android` — drives the project-local `android/` Gradle shell.
//!
//! Gradle remains the single `cargo ndk` entry point, so there is exactly one
//! feature-passing path: the CLI only forwards `-PmpFeatures=...` and the
//! build metadata properties. Release builds run the 16 KB ELF + zipalign
//! verification in-process, and a **base** (feature-disabled) release arm64
//! APK hard-fails with exit code 4 at `>= 5,000,000 B` or `>= 5.0 MiB`.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};

use serde_json::{Value, json};

use crate::CliError;
use crate::manifest::Manifest;

/// Decimal byte ceiling for the base arm64 release APK.
pub const SIZE_CEILING_BYTES: u64 = 5_000_000;
/// 5.0 MiB ceiling for the base arm64 release APK.
pub const SIZE_CEILING_MIB: u64 = 5 * 1024 * 1024;
/// Required LOAD segment alignment for 16 KB page sizes.
const PAGE_16K: &str = "0x4000";

struct Artifact {
    path: PathBuf,
    bytes: u64,
    abi: Option<String>,
    kind: &'static str,
}

pub fn cmd_build_android(
    path: &Path,
    release: bool,
    apk: bool,
    aab: bool,
    features: Option<&str>,
    json_output: bool,
) -> Result<u8, CliError> {
    // `--aab` only exists as a release bundle.
    let release = release || aab;
    let apk = apk || !aab;

    let (root, manifest) = Manifest::find(path)?;
    let feature_list: Vec<String> = match features {
        Some(list) => Manifest::validate_feature_list(list)?,
        None => manifest
            .features
            .cargo_features()?
            .into_iter()
            .map(str::to_owned)
            .collect(),
    };
    let is_base = feature_list.is_empty();
    let signing = crate::signing::detect(&root);

    let android_dir = root.join("android");
    if !android_dir.is_dir() || !android_dir.join("settings.gradle.kts").is_file() {
        return Err(CliError::toolchain(format!(
            "{} has no android/ Gradle shell (expected android/settings.gradle.kts); \
             `mp build android` drives an existing project-local android/ directory",
            root.display()
        )));
    }

    // Two project shapes:
    //  * compiled  - the project has its own Cargo.toml with `cdylib`.
    //  * data-only - no Cargo.toml; the workspace `mp_player` crate runs the
    //                packaged scene and reads `mp_host.json`.
    let cargo_toml_path = root.join("Cargo.toml");
    let (cargo_package, repo_root) = if cargo_toml_path.is_file() {
        let cargo_toml = std::fs::read_to_string(&cargo_toml_path).map_err(|error| {
            CliError::asset(format!(
                "could not read {}: {error}",
                cargo_toml_path.display()
            ))
        })?;
        if !cargo_toml.contains("cdylib") {
            return Err(CliError::validation(format!(
                "{} must declare crate-type = [\"cdylib\"] for the Android host",
                cargo_toml_path.display()
            )));
        }
        let package = cargo_toml
            .lines()
            .find_map(|line| {
                let line = line.trim();
                line.strip_prefix("name")
                    .and_then(|rest| rest.trim_start().strip_prefix('='))
                    .map(|rest| rest.trim().trim_matches('"').to_owned())
            })
            .ok_or_else(|| {
                CliError::validation(format!("no package name in {}", cargo_toml_path.display()))
            })?;
        let repo_root = find_workspace_root(&root).ok_or_else(|| {
            CliError::toolchain(format!("no Cargo workspace found above {}", root.display()))
        })?;
        (package, repo_root)
    } else {
        let repo_root = engine_workspace_root().ok_or_else(|| {
            CliError::toolchain("could not locate the MindPalace engine workspace for mp_player")
        })?;
        ("mp_player".to_owned(), repo_root)
    };
    let package = cargo_package.clone();
    // Cargo turns `-` into `_` in the artifact name (`m5-rust` →
    // `libm5_rust.so`); Android reads the library name from the manifest.
    let library = package.replace('-', "_");

    let gradle = locate_gradle(&android_dir)?;
    let game = manifest.clone_id();

    let args: Vec<String> = vec![
        "-PmpProjectRoot=".to_owned() + &root.display().to_string(),
        "-PmpRepoRoot=".to_owned() + &repo_root.display().to_string(),
        "-PmpLibraryName=".to_owned() + &library,
        "-PmpCargoPackage=".to_owned() + &cargo_package,
        "-PmpAppId=".to_owned() + &game.app_id,
        "-PmpAppLabel=".to_owned() + &game.label,
        "-PmpVersionCode=".to_owned() + &manifest.android.version_code.to_string(),
        "-PmpVersionName=".to_owned() + &manifest.android.version_name,
        "-PmpMinSdk=".to_owned() + &manifest.android.min_sdk.to_string(),
        "-PmpTargetSdk=".to_owned() + &manifest.android.target_sdk.to_string(),
        "-PmpOrientation=".to_owned() + &manifest.game.orientation,
        "-PmpRelease=".to_owned() + &release.to_string(),
        "-PmpFeatures=".to_owned() + &feature_list.join(","),
    ];
    let build_type = if release { "release" } else { "debug" };
    if !json_output {
        println!("mp build android: {} {}", gradle.display(), args.join(" "));
    }
    // APKs are built with ABI splits enabled (one APK per ABI). AGP forbids
    // split APKs when building an app bundle, so bundleRelease runs in its own
    // Gradle invocation with -PmpSplits=false.
    if apk {
        let mut apk_args = args.clone();
        apk_args.push(
            if release {
                "assembleRelease"
            } else {
                "assembleDebug"
            }
            .to_owned(),
        );
        let status = run_gradle(&gradle, &android_dir, &apk_args, json_output)?;
        if !status.success() {
            return Err(CliError::toolchain(format!(
                "Gradle {} failed with exit code {:?}",
                apk_args.last().cloned().unwrap_or_default(),
                status.code()
            )));
        }
    }
    if aab {
        let mut bundle_args = args.clone();
        bundle_args.push("-PmpSplits=false".to_owned());
        bundle_args.push("bundleRelease".to_owned());
        let status = run_gradle(&gradle, &android_dir, &bundle_args, json_output)?;
        if !status.success() {
            return Err(CliError::toolchain(format!(
                "Gradle {} failed with exit code {:?}",
                bundle_args.last().cloned().unwrap_or_default(),
                status.code()
            )));
        }
    }

    let mut artifacts = collect_artifacts(&android_dir, build_type)?;
    artifacts.sort_by(|a, b| a.path.cmp(&b.path));

    let mut sixteen_kb = json!({ "applied": false, "passed": true });
    let mut size_gate = json!({ "applied": false, "passed": true });
    if release {
        sixteen_kb = verify_16kb(&android_dir, &library, &artifacts, json_output)?;
        if let Some(gate) = size_gate_report(&artifacts, is_base) {
            size_gate = gate.0;
            if gate.1 {
                let message = format!(
                    "base release arm64-v8a APK is {} B, at or over the < {} B / < 5.0 MiB ceiling",
                    gate.2, SIZE_CEILING_BYTES
                );
                if json_output {
                    eprintln!("mp: {message}");
                    print_json(&json!({
                        "ok": false,
                        "exit_code": 4,
                        "error": message,
                        "features": feature_list,
                        "release": release,
                        "release_signing": signing.as_str(),
                        "artifacts": artifacts_json(&artifacts),
                        "16kb": sixteen_kb,
                        "size_gate": size_gate,
                    }));
                } else {
                    eprintln!("mp: {message}");
                }
                return Err(CliError::toolchain(message));
            }
        }
    }

    if release && signing == crate::signing::SigningSource::DebugFallback {
        eprintln!(
            "mp: release build uses the debug keystore (set android/keystore.properties \
             or MP_KEYSTORE_PATH)"
        );
    }
    if json_output {
        print_json(&json!({
            "ok": true,
            "exit_code": 0,
            "command": "build android",
            "features": feature_list,
            "base": is_base,
            "release": release,
            "release_signing": signing.as_str(),
            "apk": apk,
            "aab": aab,
            "artifacts": artifacts_json(&artifacts),
            "16kb": sixteen_kb,
            "size_gate": size_gate,
            "size_gate_thresholds": {
                "decimal_bytes": SIZE_CEILING_BYTES,
                "mib_bytes": SIZE_CEILING_MIB,
                "note": "enforced only on base (default = []) release arm64-v8a APK",
            },
        }));
    } else {
        for artifact in &artifacts {
            println!(
                "artifact  {} ({} B, {})",
                artifact.path.display(),
                artifact.bytes,
                artifact.abi.as_deref().unwrap_or(artifact.kind)
            );
        }
        if release {
            println!(
                "16 KB     {}",
                if sixteen_kb["passed"].as_bool().unwrap_or(false) {
                    "PASS"
                } else {
                    "FAIL"
                }
            );
            if size_gate["applied"].as_bool().unwrap_or(false) {
                println!(
                    "size gate {} (arm64 {} B < {} B and < 5.0 MiB)",
                    if size_gate["passed"].as_bool().unwrap_or(false) {
                        "PASS"
                    } else {
                        "FAIL"
                    },
                    size_gate["arm64_bytes"].as_u64().unwrap_or(0),
                    SIZE_CEILING_BYTES
                );
            } else {
                println!("size gate not applied (feature build: sizes reported only)");
            }
        }
        println!(
            "features  {}",
            if feature_list.is_empty() {
                "(base)".to_owned()
            } else {
                feature_list.join(",")
            }
        );
    }
    Ok(0)
}

struct GameIdentity {
    app_id: String,
    label: String,
}

impl Manifest {
    fn clone_id(&self) -> GameIdentity {
        GameIdentity {
            app_id: self
                .game
                .id
                .clone()
                .unwrap_or_else(|| "com.mindpalace.game".to_owned()),
            label: self
                .game
                .name
                .clone()
                .or_else(|| self.project.name.clone())
                .unwrap_or_else(|| "MindPalace Game".to_owned()),
        }
    }
}

/// Engine workspace root, derived from this crate's location. Used to build
/// `mp_player` for data-only projects.
fn engine_workspace_root() -> Option<PathBuf> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .filter(|root| root.join("crates/mp_player/Cargo.toml").is_file())
}

fn find_workspace_root(start: &Path) -> Option<PathBuf> {
    let mut dir = Some(start.to_path_buf());
    while let Some(current) = dir {
        let manifest = current.join("Cargo.toml");
        if manifest.is_file() {
            if let Ok(text) = std::fs::read_to_string(&manifest) {
                if text.contains("[workspace]") {
                    return Some(current);
                }
            }
        }
        dir = current.parent().map(Path::to_path_buf);
    }
    None
}

fn locate_gradle(android_dir: &Path) -> Result<PathBuf, CliError> {
    let wrapper = if cfg!(windows) {
        android_dir.join("gradlew.bat")
    } else {
        android_dir.join("gradlew")
    };
    if wrapper.is_file() {
        return Ok(wrapper);
    }
    // Fall back to a Gradle on PATH.
    let probe = if cfg!(windows) {
        "gradle.bat"
    } else {
        "gradle"
    };
    let found = ProcessCommand::new(probe)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false);
    if found {
        Ok(PathBuf::from(probe))
    } else {
        Err(CliError::toolchain(format!(
            "no Gradle wrapper at {} and no `gradle` on PATH",
            wrapper.display()
        )))
    }
}

/// Run Gradle. With `--json`, stdout is streamed to stderr so stdout carries
/// only the structured JSON report.
fn run_gradle(
    gradle: &Path,
    android_dir: &Path,
    args: &[String],
    json_output: bool,
) -> Result<std::process::ExitStatus, CliError> {
    let mut command = ProcessCommand::new(gradle);
    // `--no-daemon` is required: on Windows the Gradle daemon inherits the
    // client's stdout/stderr handles, so redirection pipes stay open after the
    // build completes and the caller (and any capturing shell) hangs forever
    // even though Gradle already printed BUILD SUCCESSFUL.
    command
        .arg("--no-daemon")
        .args(args)
        .current_dir(android_dir)
        .stderr(Stdio::inherit());
    // Gradle needs the SDK location; derive the conventional per-user path when
    // ANDROID_HOME is not already exported (same fallback as scripts/*.ps1).
    if std::env::var_os("ANDROID_HOME").is_none() && std::env::var_os("ANDROID_SDK_ROOT").is_none()
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            let sdk = PathBuf::from(local).join("Android").join("Sdk");
            if sdk.is_dir() {
                command.env("ANDROID_HOME", &sdk);
            }
        }
    }
    if std::env::var_os("ANDROID_NDK_HOME").is_none()
        && std::env::var_os("ANDROID_NDK_ROOT").is_none()
    {
        let sdk = std::env::var_os("ANDROID_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("LOCALAPPDATA")
                    .map(|local| PathBuf::from(local).join("Android").join("Sdk"))
            });
        if let Some(sdk) = sdk {
            let ndk = sdk.join("ndk").join("28.2.13676358");
            if ndk.is_dir() {
                command.env("ANDROID_NDK_HOME", &ndk);
                command.env("ANDROID_NDK_ROOT", &ndk);
            }
        }
    }
    if json_output {
        command.stdout(Stdio::piped());
        let mut child = command.spawn().map_err(|error| {
            CliError::toolchain(format!("could not launch {}: {error}", gradle.display()))
        })?;
        let mut stdout = child.stdout.take().expect("stdout piped");
        let pump = std::thread::spawn(move || {
            let mut buffer = [0u8; 8192];
            let mut stderr = std::io::stderr().lock();
            loop {
                match stdout.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        let _ = stderr.write_all(&buffer[..n]);
                        let _ = stderr.flush();
                    }
                }
            }
        });
        let status = child.wait().map_err(|error| {
            CliError::toolchain(format!("could not wait on {}: {error}", gradle.display()))
        })?;
        let _ = pump.join();
        Ok(status)
    } else {
        command.stdout(Stdio::inherit());
        command.status().map_err(|error| {
            CliError::toolchain(format!("could not launch {}: {error}", gradle.display()))
        })
    }
}

fn collect_artifacts(android_dir: &Path, build_type: &str) -> Result<Vec<Artifact>, CliError> {
    let mut artifacts = Vec::new();
    let apk_dir = android_dir.join(format!("app/build/outputs/apk/{build_type}"));
    if apk_dir.is_dir() {
        for entry in std::fs::read_dir(&apk_dir).map_err(|error| {
            CliError::asset(format!("could not read {}: {error}", apk_dir.display()))
        })? {
            let entry = entry.map_err(|error| CliError::asset(format!("I/O failed: {error}")))?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("apk") {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                let abi = ["arm64-v8a", "x86_64", "armeabi-v7a", "x86"]
                    .iter()
                    .find(|abi| name.contains(**abi))
                    .map(|abi| abi.to_string());
                let bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
                artifacts.push(Artifact {
                    path,
                    bytes,
                    abi,
                    kind: "apk",
                });
            }
        }
    }
    let bundle_dir = android_dir.join("app/build/outputs/bundle/release");
    if bundle_dir.is_dir() {
        for entry in std::fs::read_dir(&bundle_dir).map_err(|error| {
            CliError::asset(format!("could not read {}: {error}", bundle_dir.display()))
        })? {
            let entry = entry.map_err(|error| CliError::asset(format!("I/O failed: {error}")))?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("aab") {
                let bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
                artifacts.push(Artifact {
                    path,
                    bytes,
                    abi: None,
                    kind: "aab",
                });
            }
        }
    }
    Ok(artifacts)
}

fn artifacts_json(artifacts: &[Artifact]) -> Value {
    json!(
        artifacts
            .iter()
            .map(|artifact| json!({
                "path": artifact.path.display().to_string(),
                "bytes": artifact.bytes,
                "abi": artifact.abi,
                "kind": artifact.kind,
            }))
            .collect::<Vec<_>>()
    )
}

/// 16 KB verification on release builds: every packaged `.so` must have all
/// LOAD segments at `Align 0x4000`, and every APK must pass
/// `zipalign -c -P 16 4`.
fn verify_16kb(
    android_dir: &Path,
    package: &str,
    artifacts: &[Artifact],
    json_output: bool,
) -> Result<Value, CliError> {
    let jni_libs = android_dir.join("app/src/main/jniLibs");
    let lib_name = format!("lib{package}.so");
    let mut sos = Vec::new();
    if jni_libs.is_dir() {
        for abi_entry in std::fs::read_dir(&jni_libs).map_err(|error| {
            CliError::asset(format!("could not read {}: {error}", jni_libs.display()))
        })? {
            let abi_entry =
                abi_entry.map_err(|error| CliError::asset(format!("I/O failed: {error}")))?;
            let candidate = abi_entry.path().join(&lib_name);
            if candidate.is_file() {
                sos.push((
                    abi_entry.file_name().to_string_lossy().into_owned(),
                    candidate,
                ));
            }
        }
    }
    if sos.is_empty() {
        return Err(CliError::toolchain(format!(
            "no {lib_name} under {}; the cargo-ndk build did not run",
            jni_libs.display()
        )));
    }

    let readelf = locate_llvm_readelf()?;
    let mut passed = true;
    let mut details = Vec::new();
    for (abi, so) in &sos {
        let output = ProcessCommand::new(&readelf)
            .args(["-lW"])
            .arg(so)
            .output()
            .map_err(|error| {
                CliError::toolchain(format!("could not run {}: {error}", readelf.display()))
            })?;
        let text = String::from_utf8_lossy(&output.stdout);
        let load_lines: Vec<&str> = text
            .lines()
            .filter(|line| line.trim_start().starts_with("LOAD"))
            .collect();
        if load_lines.is_empty() {
            return Err(CliError::toolchain(format!(
                "no LOAD segments in {}",
                so.display()
            )));
        }
        let abi_ok = load_lines.iter().all(|line| line.contains(PAGE_16K));
        if !json_output {
            println!(
                "16 KB     {abi}: {} LOAD segments, align {} ({})",
                load_lines.len(),
                if abi_ok { PAGE_16K } else { "BAD" },
                if abi_ok { "PASS" } else { "FAIL" }
            );
        }
        if !abi_ok {
            passed = false;
        }
        details.push(json!({
            "abi": abi,
            "so": so.display().to_string(),
            "load_segments": load_lines.len(),
            "aligned_0x4000": abi_ok,
        }));
    }

    let mut zipalign_ok = true;
    let mut zipalign_details = Vec::new();
    if let Some(zipalign) = locate_zipalign() {
        for artifact in artifacts.iter().filter(|a| a.kind == "apk") {
            let output = ProcessCommand::new(&zipalign)
                .args(["-c", "-P", "16", "4"])
                .arg(&artifact.path)
                .output()
                .map_err(|error| CliError::toolchain(format!("could not run zipalign: {error}")))?;
            let ok = output.status.success();
            if !json_output {
                println!(
                    "zipalign  {} ({})",
                    artifact.path.display(),
                    if ok { "PASS" } else { "FAIL" }
                );
            }
            if !ok {
                zipalign_ok = false;
            }
            zipalign_details.push(json!({
                "apk": artifact.path.display().to_string(),
                "bytes": artifact.bytes,
                "pass": ok,
            }));
        }
    }

    Ok(json!({
        "applied": true,
        "passed": passed && zipalign_ok,
        "load_alignment": details,
        "zipalign": zipalign_details,
    }))
}

fn locate_llvm_readelf() -> Result<PathBuf, CliError> {
    // Same fallback chain as run_gradle: env vars, then the conventional
    // per-user SDK layout under LOCALAPPDATA.
    let ndk_dir = std::env::var("ANDROID_NDK_HOME")
        .ok()
        .or_else(|| std::env::var("ANDROID_NDK_ROOT").ok())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("LOCALAPPDATA").map(|local| {
                PathBuf::from(local)
                    .join("Android")
                    .join("Sdk")
                    .join("ndk")
                    .join("28.2.13676358")
            })
        });
    if let Some(ndk) = ndk_dir {
        if ndk.is_dir() {
            for host in ["windows-x86_64", "linux-x86_64", "darwin-x86_64"] {
                let candidate = Path::new(&ndk)
                    .join("toolchains/llvm/prebuilt")
                    .join(host)
                    .join("bin")
                    .join(if cfg!(windows) {
                        "llvm-readelf.exe"
                    } else {
                        "llvm-readelf"
                    });
                if candidate.is_file() {
                    return Ok(candidate);
                }
            }
        }
    }
    // Fall back to PATH.
    let probe = if cfg!(windows) {
        "llvm-readelf.exe"
    } else {
        "llvm-readelf"
    };
    let found = ProcessCommand::new(probe)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false);
    if found {
        Ok(PathBuf::from(probe))
    } else {
        Err(CliError::toolchain(
            "llvm-readelf not found; set ANDROID_NDK_HOME for the 16 KB release check",
        ))
    }
}

fn locate_zipalign() -> Option<PathBuf> {
    let sdk = std::env::var("ANDROID_HOME")
        .ok()
        .or_else(|| std::env::var("ANDROID_SDK_ROOT").ok())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("LOCALAPPDATA")
                .ok()
                .map(|local| PathBuf::from(local).join("Android").join("Sdk"))
        });
    let sdk = sdk?;
    let build_tools = sdk.join("build-tools");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(&build_tools)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    versions.sort();
    versions.into_iter().rev().find_map(|version| {
        let candidate = version.join(if cfg!(windows) {
            "zipalign.exe"
        } else {
            "zipalign"
        });
        if candidate.is_file() {
            Some(candidate)
        } else {
            None
        }
    })
}

/// Base release arm64 size gate. Returns `(report, hard_fail, arm64_bytes)`
/// where `hard_fail` is true only when the gate **applies** (base build) and
/// the APK is at or over a ceiling. Feature builds report sizes only.
fn size_gate_report(artifacts: &[Artifact], is_base: bool) -> Option<(Value, bool, u64)> {
    let arm64 = artifacts
        .iter()
        .find(|a| a.kind == "apk" && a.abi.as_deref() == Some("arm64-v8a"))?;
    // Both ceilings are enforced explicitly: 5,000,000 B (decimal) is the
    // stricter one, 5.0 MiB (5,242,880 B) is the traditional check.
    let under_decimal = arm64.bytes < SIZE_CEILING_BYTES;
    let under_mib = arm64.bytes < SIZE_CEILING_MIB;
    let passed = under_decimal && under_mib;
    let applied = is_base;
    Some((
        json!({
            "applied": applied,
            "passed": passed,
            "arm64_bytes": arm64.bytes,
            "decimal_ceiling_bytes": SIZE_CEILING_BYTES,
            "mib_ceiling_bytes": SIZE_CEILING_MIB,
        }),
        applied && !passed,
        arm64.bytes,
    ))
}

fn print_json(value: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).expect("JSON values are serialisable")
    );
}
