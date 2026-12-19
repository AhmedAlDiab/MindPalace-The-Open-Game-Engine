//! `mp build android` — drives the project-local `android/` Gradle shell.
//!
//! Gradle remains the single `cargo ndk` entry point, so there is exactly one
//! feature-passing path: the CLI only forwards `-PmpFeatures=...` and the
//! build metadata properties. Release builds run the 16 KB ELF + zipalign
//! verification in-process, and a **base** (feature-disabled) release arm64
//! APK hard-fails with exit code 4 at `>= 5,000,000 B` or `>= 5.0 MiB`.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};

use serde_json::{Value, json};

use crate::CliError;
use crate::manifest::{AndroidValidation, FeatureMapping, Manifest};

/// Decimal byte ceiling for the base arm64 release APK.
pub const SIZE_CEILING_BYTES: u64 = 5_000_000;
/// 5.0 MiB ceiling for the base arm64 release APK.
pub const SIZE_CEILING_MIB: u64 = 5 * 1024 * 1024;
/// Required LOAD segment alignment for 16 KB page sizes.
const PAGE_16K: &str = "0x4000";

/// Which kind of failure an exit-4 build report describes.
///
/// Agents triage a failed build from one token instead of parsing the whole
/// log: a `toolchain` failure means the SDK/NDK is missing, a `size_gate`
/// failure means the APK is simply too large (drop an optional SDK), and so on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorClass {
    /// Missing SDK, NDK, `cargo ndk`, Gradle wrapper or Rust target.
    Toolchain,
    /// The base release arm64 APK was missing or exceeded the size gate.
    SizeGate,
    /// A `.so` LOAD segment or APK zipalign is not 16 KB aligned.
    AlignmentGate,
    /// Gradle itself failed (compile error, manifest merge, dependency).
    Gradle,
    /// Release signing could not be resolved (no release keystore).
    Signing,
}

impl ErrorClass {
    /// Stable lowercase token used in JSON reports.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Toolchain => "toolchain",
            Self::SizeGate => "size_gate",
            Self::AlignmentGate => "alignment_gate",
            Self::Gradle => "gradle",
            Self::Signing => "signing",
        }
    }

    /// One sentence telling the reader what to do next.
    pub fn hint(self) -> &'static str {
        match self {
            Self::Toolchain => {
                "restore the project's android/ Gradle shell if missing, or run `mp doctor --json` to check the Android SDK, NDK and Rust target"
            }
            Self::SizeGate => {
                "reduce the APK's code or assets and remove or disable any optional features in mindpalace.toml"
            }
            Self::AlignmentGate => "rebuild with NDK 27+ and re-run `mp build android --release`",
            Self::Gradle => "read error_excerpt, then rerun with the log file for full output",
            Self::Signing => {
                "set android/keystore.properties or MP_KEYSTORE_PATH to a release keystore"
            }
        }
    }
}

struct Artifact {
    path: PathBuf,
    bytes: u64,
    abi: Option<String>,
    kind: &'static str,
}

/// Options for one `mp build android` invocation.
///
/// A struct keeps the flag plumbing out of the command signature: every new
/// build switch would otherwise add another positional bool.
#[derive(Clone, Copy, Debug, Default)]
pub struct AndroidBuildOptions {
    pub abi: crate::build_inputs::Abi,
    /// `--release`.
    pub release: bool,
    /// `--apk`.
    pub apk: bool,
    /// `--aab` (implies release).
    pub aab: bool,
    /// `--allow-debug-signing`: accept the debug keystore for a release build.
    pub allow_debug_signing: bool,
    /// `--json`.
    pub json: bool,
}

fn needs_apk(requested: bool, bundle: bool, base: bool) -> bool {
    requested || !bundle || base
}

fn requires_arm64_gate(is_base: bool, aab: bool, abi: crate::build_inputs::Abi) -> bool {
    is_base && (aab || abi != crate::build_inputs::Abi::X86_64)
}

pub fn cmd_build_android(
    path: &Path,
    options: AndroidBuildOptions,
    features: Option<&str>,
    engine_flag: Option<&Path>,
) -> Result<u8, CliError> {
    // `--aab` only exists as a release bundle.
    let release = options.release || options.aab;

    let aab = options.aab;
    let allow_debug_signing = options.allow_debug_signing;
    let json_output = options.json;

    let (root, manifest) = Manifest::find(path)?;
    options.abi.validate(aab)?;
    crate::build_inputs::validate(&root, &manifest)?;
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
    // A base bundle also needs the measured ARM64 split for the size gate.
    let apk = needs_apk(options.apk, aab, is_base);
    let signing = crate::signing::detect(&root);
    let report_failure = |class, message: String| {
        if json_output {
            crate::print_json(&build_failure_json(
                class,
                &message,
                &feature_list,
                release,
                signing.as_str(),
                &manifest,
            ));
        }
        CliError::toolchain(message).reported_if(json_output)
    };

    let android_dir = root.join("android");
    if !android_dir.is_dir() || !android_dir.join("settings.gradle.kts").is_file() {
        let message = format!(
            "{} has no android/ Gradle shell (expected android/settings.gradle.kts); \
             `mp build android` drives an existing project-local android/ directory",
            root.display()
        );
        return Err(report_failure(ErrorClass::Toolchain, message));
    }

    // A release artifact must be signed with a real key: fail before Gradle
    // spends minutes producing something that cannot be published.
    if release && let Err(message) = require_generated_jni_layout(&android_dir) {
        return Err(report_failure(ErrorClass::Toolchain, message));
    }
    if !release && let Err(message) = require_generated_jni_layout(&android_dir) {
        eprintln!("warning: {message}; run `mp doctor --repair-shell`");
    }
    if let Err(message) = signing.check_release(release, allow_debug_signing) {
        return Err(report_failure(ErrorClass::Signing, message));
    }

    // Every optional SDK needs its own id; a fallback to Google's sample ids
    // would build an app that runs but earns nothing and cannot sign in.
    manifest.android.validate_features(&feature_list)?;

    // Two project shapes:
    //  * compiled  - the project has its own Cargo.toml with `cdylib`.
    //  * data-only - no Cargo.toml; the workspace `mp_player` crate runs the
    //                packaged scene and reads `mp_host.json`.
    let cargo_toml_path = root.join("Cargo.toml");
    let (cargo_package, repo_root) = if cargo_toml_path.is_file() {
        let cargo_toml = crate::cargo_manifest::CargoManifest::read(&cargo_toml_path)?;
        if !cargo_toml.is_cdylib() {
            return Err(CliError::validation(format!(
                "{} must declare crate-type = [\"cdylib\"] for the Android host",
                cargo_toml_path.display()
            )));
        }
        let package = cargo_toml.package.map(|p| p.name).ok_or_else(|| {
            CliError::validation(format!("no package name in {}", cargo_toml_path.display()))
        })?;
        let repo_root = find_workspace_root(&root).ok_or_else(|| {
            report_failure(
                ErrorClass::Toolchain,
                format!("no Cargo workspace found above {}", root.display()),
            )
        })?;
        (package, repo_root)
    } else {
        let repo_root = engine_workspace_root(engine_flag)
            .map_err(|error| report_failure(ErrorClass::Toolchain, error.message))?;
        ("mp_player".to_owned(), repo_root)
    };
    let package = cargo_package.clone();
    // Cargo turns `-` into `_` in the artifact name (`m5-rust` →
    // `libm5_rust.so`); Android reads the library name from the manifest.
    let library = package.replace('-', "_");

    manifest.android.validate()?;
    crate::icons::validate_icons(
        &root,
        manifest.android.icon_foreground.as_deref(),
        manifest.android.icon_background.as_deref(),
    )?;
    let gradle = locate_gradle(&android_dir)
        .map_err(|error| report_failure(ErrorClass::Toolchain, error.message))?;
    let _output_lock = lock_build_outputs(&android_dir)?;
    crate::icons::sync_icons(
        &android_dir.join("app/src/main/res"),
        &root,
        manifest.android.icon_foreground.as_deref(),
        manifest.android.icon_background.as_deref(),
    )?;
    let game = manifest.clone_id();
    let orientation = manifest
        .android
        .orientation
        .clone()
        .unwrap_or_else(|| manifest.game.orientation.clone());

    let mut args = vec![
        "-PmpProjectRoot=".to_owned() + &root.display().to_string(),
        "-PmpRepoRoot=".to_owned() + &repo_root.display().to_string(),
        "-PmpLibraryName=".to_owned() + &library,
        "-PmpCargoPackage=".to_owned() + &cargo_package,
        "-PmpAppId=".to_owned() + &game.app_id,
        "-PmpAppLabel=".to_owned() + &game.label,
        "-PmpAppName=".to_owned() + &game.app_name,
        "-PmpVersionCode=".to_owned() + &manifest.android.version_code.to_string(),
        "-PmpVersionName=".to_owned() + &manifest.android.version_name,
        "-PmpMinSdk=".to_owned() + &manifest.android.min_sdk.to_string(),
        "-PmpTargetSdk=".to_owned() + &manifest.android.target_sdk.to_string(),
        "-PmpNdkPlatform=".to_owned() + &manifest.android.min_sdk.to_string(),
        format!("-PmpLocales={}", manifest.android.locales.join(",")),
        "-PmpOrientation=".to_owned() + &orientation,
        "-PmpRelease=".to_owned() + &release.to_string(),
        "-PmpFeatures=".to_owned() + &feature_list.join(","),
        format!("-PmpAbis={}", options.abi.as_str()),
        format!(
            "-PmpLevelplayAdapters={}",
            manifest.ads.levelplay.adapters.join(",")
        ),
    ];
    if allow_debug_signing {
        args.push("-PmpAllowDebugSigning=true".to_owned());
    }
    // Only forward an id the manifest actually declares; the Gradle shell keeps
    // its sample default for standalone debug builds.
    for (property, value) in [
        ("admobAppId", manifest.android.admob_app_id.as_deref()),
        (
            "levelplayAppKey",
            manifest.android.levelplay_app_key.as_deref(),
        ),
        (
            "playGamesAppId",
            manifest.android.play_games_app_id.as_deref(),
        ),
    ] {
        if let Some(value) = value.map(str::trim).filter(|text| !text.is_empty()) {
            args.push(format!("-P{property}={value}"));
        }
    }
    let build_type = if release { "release" } else { "debug" };
    if !json_output {
        println!("mp build android: {} {}", gradle.display(), args.join(" "));
    }

    let outputs = android_dir.join("app/build/outputs");
    let apk_dir = apk.then(|| outputs.join("apk").join(build_type));
    let bundle_dir = aab.then(|| outputs.join("bundle/release"));
    let symbols_dir = release.then(|| outputs.join("native-debug-symbols/release"));
    // A previous Gradle run may have produced different ABIs or enabled SDKs.
    // Remove the requested outputs rather than trusting file timestamps or
    // letting an old APK pass the size gate after a successful no-op build.
    for dir in [&apk_dir, &bundle_dir, &symbols_dir].into_iter().flatten() {
        clear_output_dir(dir)?;
    }
    let invoke_gradle = |args: &[String]| -> Result<(), CliError> {
        let status = run_gradle(&gradle, &android_dir, args, json_output)
            .map_err(|error| report_failure(ErrorClass::Toolchain, error.message))?;
        if status.success() {
            return Ok(());
        }
        let task = args.last().map(String::as_str).unwrap_or_default();
        let message = format!("Gradle {task} failed with exit code {:?}", status.code());
        Err(report_failure(ErrorClass::Gradle, message))
    };
    // APKs are built with ABI splits enabled (one APK per ABI). AGP forbids
    // split APKs when building an app bundle, so bundleRelease runs in its own
    // Gradle invocation with -PmpSplits=false. The APK invocation selects the
    // variant and runs :app:verifyApk so packaged ELF files are freshly gated.
    if apk {
        let mut apk_args = args.clone();
        apk_args.push("-PmpSplits=true".to_owned());
        apk_args.push(format!("-PmpVerifyVariant={build_type}"));
        apk_args.push(":app:verifyApk".to_owned());
        invoke_gradle(&apk_args)?;
    }
    if aab {
        let mut bundle_args = args.clone();
        bundle_args.push("-PmpSplits=false".to_owned());
        bundle_args.push("bundleRelease".to_owned());
        invoke_gradle(&bundle_args)?;
    }

    let mut artifacts = collect_artifacts(
        apk_dir.as_deref(),
        bundle_dir.as_deref(),
        symbols_dir.as_deref(),
    )?;
    artifacts.sort_by(|a, b| a.path.cmp(&b.path));

    let requires_arm64 = requires_arm64_gate(is_base, aab, options.abi);
    let (size_gate, size_failure) = if release {
        size_gate_report(&artifacts, requires_arm64)
    } else {
        (json!({ "applied": false, "passed": true }), None)
    };
    let mut sixteen_kb = json!({ "applied": false, "passed": true });
    // Report a missing split even when the build produced no native files to
    // check for alignment. With a split present, keep the alignment gate first.
    if release && size_failure != Some(SizeGateFailure::MissingArm64) {
        sixteen_kb = verify_16kb(
            &android_dir,
            &library,
            build_type,
            &artifacts,
            json_output,
            apk,
        )?;
        if sixteen_kb["passed"].as_bool() != Some(true) {
            let message =
                "16 KB page-size verification failed: a packaged .so has a LOAD segment not \
                 aligned to a power-of-two multiple of 0x4000, or an APK failed \
                 `zipalign -c -P 16 4`"
                    .to_owned();
            if json_output {
                eprintln!("mp: {message}");
                print_json(&json!({
                    "ok": false,
                    "exit_code": 4,
                    "error": message,
                    "error_class": ErrorClass::AlignmentGate.as_str(),
                    "hint": ErrorClass::AlignmentGate.hint(),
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
            return Err(CliError::toolchain(message).reported_if(json_output));
        }
    }
    if let Some(failure) = size_failure {
        let (message, hint) = match failure {
            SizeGateFailure::MissingArm64 => (
                "base release size gate could not find an arm64-v8a APK in the Gradle outputs"
                    .to_owned(),
                "enable the arm64-v8a APK split and rebuild",
            ),
            SizeGateFailure::TooLarge(bytes) => (
                format!(
                    "base release arm64-v8a APK is {bytes} B, at or over the < {SIZE_CEILING_BYTES} B / < 5.0 MiB ceiling"
                ),
                ErrorClass::SizeGate.hint(),
            ),
        };
        if json_output {
            print_json(&json!({
                "ok": false,
                "exit_code": 4,
                "error": message,
                "error_class": ErrorClass::SizeGate.as_str(),
                "hint": hint,
                "features": feature_list,
                "release": release,
                "release_signing": signing.as_str(),
                "artifacts": artifacts_json(&artifacts),
                "16kb": sixteen_kb,
                "size_gate": size_gate,
            }));
        }
        return Err(CliError::toolchain(message).reported_if(json_output));
    }

    if release && signing == crate::signing::SigningSource::DebugFallback {
        eprintln!(
            "mp: warning: release build is signed with the debug keystore \
             (--allow-debug-signing); this artifact cannot be published"
        );
    }
    if json_output {
        let primary = |kind: &str, abi: Option<&str>| {
            artifacts
                .iter()
                .find(|a| a.kind == kind && abi.is_none_or(|want| a.abi.as_deref() == Some(want)))
        };
        let apk_artifact = primary("apk", Some("arm64-v8a")).or_else(|| primary("apk", None));
        let aab_artifact = primary("aab", None);
        let symbols_artifact = primary("symbols", None);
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
            "apk_path": apk_artifact.map(|a| a.path.display().to_string()),
            "apk_bytes": apk_artifact.map(|a| a.bytes),
            "aab_path": aab_artifact.map(|a| a.path.display().to_string()),
            "aab_bytes": aab_artifact.map(|a| a.bytes),
            "symbols_path": symbols_artifact.map(|a| a.path.display().to_string()),
            "symbols_bytes": symbols_artifact.map(|a| a.bytes),
            "version_code": manifest.android.version_code,
            "version_name": manifest.android.version_name,
            "artifacts": artifacts_json(&artifacts),
            "16kb": sixteen_kb,
            "size_gate": size_gate,
            "size_gate_thresholds": {
                "decimal_bytes": SIZE_CEILING_BYTES,
                "mib_bytes": SIZE_CEILING_MIB,
                "note": "enforced only on base (default = []) release arm64-v8a APK (or AAB); x86_64-only APK is exempt",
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
                println!("size gate not applied (feature build or non-arm64 ABI)");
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
    app_name: String,
}

impl Manifest {
    fn clone_id(&self) -> GameIdentity {
        let label = self
            .game
            .name
            .clone()
            .or_else(|| self.project.name.clone())
            .unwrap_or_else(|| "MindPalace Game".to_owned());
        GameIdentity {
            app_id: self
                .game
                .id
                .clone()
                .unwrap_or_else(|| "com.mindpalace.game".to_owned()),
            app_name: self
                .android
                .app_name
                .clone()
                .unwrap_or_else(|| label.clone()),
            label,
        }
    }
}

/// Engine workspace root for data-only projects (see `engine_path`).
fn engine_workspace_root(engine_flag: Option<&Path>) -> Result<PathBuf, CliError> {
    crate::engine_path::resolve_engine_root(engine_flag)
        .map(|root| root.path)
        .map_err(CliError::toolchain)
}

fn find_workspace_root(start: &Path) -> Option<PathBuf> {
    let mut dir = Some(start.to_path_buf());
    while let Some(current) = dir {
        let manifest = current.join("Cargo.toml");
        if manifest.is_file()
            && crate::cargo_manifest::CargoManifest::read(&manifest)
                .is_ok_and(|m| m.workspace.is_some())
        {
            return Some(current);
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

fn build_failure_json(
    class: ErrorClass,
    message: &str,
    feature_list: &[String],
    release: bool,
    signing: &str,
    manifest: &Manifest,
) -> Value {
    let log_path = crate::build_log::take();
    let excerpt = log_path.as_ref().and_then(|path| {
        std::fs::read_to_string(path)
            .ok()
            .map(|text| crate::build_log::error_excerpt(&text))
    });
    json!({
        "ok": false,
        "exit_code": 4,
        "command": "build android",
        "error": message,
        "error_class": class.as_str(),
        "hint": class.hint(),
        "log_path": log_path.map(|p| p.display().to_string()),
        "error_excerpt": excerpt.unwrap_or_default(),
        "features": feature_list,
        "release": release,
        "release_signing": signing,
        "version_code": manifest.android.version_code,
        "version_name": manifest.android.version_name,
    })
}

/// Run Gradle. With `--json`, output is captured quietly to a temp log so
/// stdout carries only the structured JSON report.
fn run_gradle(
    gradle: &Path,
    android_dir: &Path,
    args: &[String],
    json_output: bool,
) -> Result<std::process::ExitStatus, CliError> {
    // The APK and AAB run separately; a launch failure must not show a log
    // from the preceding invocation.
    let _ = crate::build_log::take();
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
    if std::env::var_os("ANDROID_HOME").is_none()
        && std::env::var_os("ANDROID_SDK_ROOT").is_none()
        && let Some(local) = std::env::var_os("LOCALAPPDATA")
    {
        let sdk = PathBuf::from(local).join("Android").join("Sdk");
        if sdk.is_dir() {
            command.env("ANDROID_HOME", &sdk);
        }
    }
    if std::env::var_os("ANDROID_NDK_HOME").is_none()
        && std::env::var_os("ANDROID_NDK_ROOT").is_none()
        && let Some(ndk) = crate::android_toolchain::ndk()
    {
        command.env("ANDROID_NDK_HOME", &ndk);
        command.env("ANDROID_NDK_ROOT", &ndk);
    }
    if json_output {
        // Quiet mode: capture both streams to an exclusive log; nothing is
        // forwarded on success. Failures surface via `log_path` +
        // `error_excerpt` in the JSON report (see `build_failure_json`), and
        // `crate::build_log::create` guarantees a second build cannot share the file.
        let (log_file, log_path) =
            crate::build_log::create(if args.iter().any(|a| a == "bundleRelease") {
                "aab"
            } else {
                "apk"
            })
            .map_err(|error| {
                CliError::toolchain(format!("could not create the Gradle build log: {error}"))
            })?;
        let log_file_err = log_file.try_clone().map_err(|error| {
            CliError::toolchain(format!("could not clone build log handle: {error}"))
        })?;
        command.stdout(Stdio::from(log_file));
        command.stderr(Stdio::from(log_file_err));
        let status = command.status().map_err(|error| {
            CliError::toolchain(format!("could not run {}: {error}", gradle.display()))
        })?;
        crate::build_log::remember(log_path);
        Ok(status)
    } else {
        command.stdout(Stdio::inherit());
        command.status().map_err(|error| {
            CliError::toolchain(format!("could not launch {}: {error}", gradle.display()))
        })
    }
}

fn lock_build_outputs(android_dir: &Path) -> Result<File, CliError> {
    // Keep the lock file in Gradle's local state, outside the output trees.
    // Closing the handle releases the lock; removing the file could race
    // another builder that has already opened it.
    let dir = android_dir.join(".gradle");
    let path = dir.join("mp-build.lock");
    let lock = || -> std::io::Result<File> {
        fs::create_dir_all(dir)?;
        let file = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                eprintln!(
                    "mp: waiting for another build to release {}...",
                    path.display()
                );
                file.lock()?;
            }
            Err(std::fs::TryLockError::Error(error)) => return Err(error),
        }
        Ok(file)
    };
    lock().map_err(|error| CliError::asset(format!("could not lock {}: {error}", path.display())))
}

fn clear_output_dir(dir: &Path) -> Result<(), CliError> {
    match fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(CliError::asset(format!(
            "could not clear old build outputs at {}: {error}",
            dir.display()
        ))),
    }
}

fn collect_artifacts(
    apk_dir: Option<&Path>,
    bundle_dir: Option<&Path>,
    symbols_dir: Option<&Path>,
) -> Result<Vec<Artifact>, CliError> {
    let mut artifacts = Vec::new();
    for (dir, kind) in [(apk_dir, "apk"), (bundle_dir, "aab")] {
        let Some(dir) = dir.filter(|path| path.is_dir()) else {
            continue;
        };
        for entry in fs::read_dir(dir).map_err(|error| {
            CliError::asset(format!("could not read {}: {error}", dir.display()))
        })? {
            let entry = entry.map_err(|error| CliError::asset(format!("I/O failed: {error}")))?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some(kind) {
                continue;
            }
            let metadata = entry.metadata().map_err(|error| {
                CliError::asset(format!("could not inspect {}: {error}", path.display()))
            })?;
            if !metadata.is_file() {
                continue;
            }
            let abi = if kind == "apk" {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                ["arm64-v8a", "x86_64", "armeabi-v7a", "x86"]
                    .iter()
                    .find(|abi| name.contains(**abi))
                    .map(|abi| abi.to_string())
            } else {
                None
            };
            artifacts.push(Artifact {
                path,
                bytes: metadata.len(),
                abi,
                kind,
            });
        }
    }
    if let Some(dir) = symbols_dir.filter(|path| path.is_dir()) {
        collect_symbols(dir, &mut artifacts)?;
    }
    Ok(artifacts)
}

fn collect_symbols(dir: &Path, artifacts: &mut Vec<Artifact>) -> Result<(), CliError> {
    for entry in std::fs::read_dir(dir)
        .map_err(|error| CliError::asset(format!("could not read {}: {error}", dir.display())))?
    {
        let entry = entry.map_err(|error| CliError::asset(format!("I/O failed: {error}")))?;
        let path = entry.path();
        if path.is_dir() {
            collect_symbols(&path, artifacts)?;
        } else if path.file_name().and_then(|n| n.to_str()) == Some("native-debug-symbols.zip") {
            let bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
            artifacts.push(Artifact {
                path,
                bytes,
                abi: None,
                kind: "symbols",
            });
        }
    }
    Ok(())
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
/// Reject old shells before Gradle can package a stale shared library.
fn require_generated_jni_layout(android_dir: &Path) -> Result<(), String> {
    let script = fs::read_to_string(android_dir.join("app/build.gradle.kts")).unwrap_or_default();
    if !script.contains("generated/mpJniLibs") {
        return Err(legacy_jni_message());
    }
    Ok(())
}

fn legacy_jni_message() -> String {
    "unsupported legacy Android JNI layout; upgrade android/app/build.gradle.kts to the current generated mpJniLibs/debug and mpJniLibs/release shell (create a temporary project with `mp new` for the template). src/main/jniLibs cannot certify a release build".to_owned()
}

fn contains_shared_library(directory: &Path) -> bool {
    fs::read_dir(directory).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let path = entry.path();
            path.extension().is_some_and(|ext| ext == "so")
                || path.is_dir() && contains_shared_library(&path)
        })
    })
}

/// LOAD segments must align to a power-of-two multiple of `0x4000`, and every
/// APK must pass `zipalign -c -P 16 4`; missing tools fail closed.
fn verify_16kb(
    android_dir: &Path,
    package: &str,
    variant: &str,
    artifacts: &[Artifact],
    json_output: bool,
    require_zipalign: bool,
) -> Result<Value, CliError> {
    // Native outputs are variant-scoped. Never inspect the old source-set path:
    // a stale ignored `.so` there must not be certifiable or packageable.
    let jni_libs = android_dir
        .join("app/build/generated/mpJniLibs")
        .join(variant);
    let expected = format!("lib{package}.so");
    let mut sos = Vec::new();
    if jni_libs.is_dir() {
        for abi_entry in std::fs::read_dir(&jni_libs).map_err(|error| {
            CliError::asset(format!("could not read {}: {error}", jni_libs.display()))
        })? {
            let abi_entry =
                abi_entry.map_err(|error| CliError::asset(format!("I/O failed: {error}")))?;
            let abi_path = abi_entry.path();
            if !abi_path.is_dir() {
                continue;
            }
            let abi = abi_entry.file_name().to_string_lossy().into_owned();
            for so_entry in std::fs::read_dir(&abi_path).map_err(|error| {
                CliError::asset(format!("could not read {}: {error}", abi_path.display()))
            })? {
                let so_entry =
                    so_entry.map_err(|error| CliError::asset(format!("I/O failed: {error}")))?;
                let so_path = so_entry.path();
                if so_path.extension().and_then(|ext| ext.to_str()) == Some("so") {
                    sos.push((abi.clone(), so_path));
                }
            }
        }
    }
    if sos.is_empty() {
        if require_generated_jni_layout(android_dir).is_err()
            || contains_shared_library(&android_dir.join("app/src/main/jniLibs"))
        {
            return Err(CliError::toolchain(legacy_jni_message()));
        }
        return Err(CliError::toolchain(format!(
            "no .so files under {} (expected {expected}); the cargo-ndk build did not run",
            jni_libs.display()
        )));
    }
    sos.sort_by(|a, b| a.1.cmp(&b.1));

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
        check_readelf_status(output.status.success(), &output.stderr, so)?;
        let text = String::from_utf8_lossy(&output.stdout);
        let alignments = crate::elf_align::load_segment_alignments(&text);
        if alignments.is_empty() {
            return Err(CliError::toolchain(format!(
                "no LOAD segments in {}",
                so.display()
            )));
        }
        let abi_ok = crate::elf_align::all_load_segments_aligned(&text);
        if !json_output {
            println!(
                "16 KB     {abi}: {} LOAD segments, align {} ({})",
                alignments.len(),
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
            "load_segments": alignments.len(),
            "load_aligns": alignments.iter().map(|align| align.map(|v| format!("0x{v:x}"))).collect::<Vec<_>>(),
            "aligned_0x4000": abi_ok,
        }));
    }

    let mut zipalign_ok = true;
    let mut zipalign_details = Vec::new();
    let zipalign = match locate_zipalign() {
        Some(path) => Some(path),
        None if require_zipalign => {
            let searched: Vec<String> = zipalign_candidates()
                .iter()
                .map(|path| path.display().to_string())
                .collect();
            return Err(CliError::toolchain(format!(
                "zipalign not found; a release APK 16 KB check cannot be skipped. Searched: {}",
                searched.join(", ")
            )));
        }
        None => None,
    };
    if let Some(zipalign) = zipalign {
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
    let ndk_dir = crate::android_toolchain::ndk();
    if let Some(ndk) = ndk_dir
        && ndk.is_dir()
    {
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
    locate_zipalign_with(zipalign_candidates(), |exe| {
        ProcessCommand::new(exe)
            .arg("-h")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .is_ok()
    })
}

fn locate_zipalign_with(
    candidates: Vec<PathBuf>,
    mut probe_path: impl FnMut(&Path) -> bool,
) -> Option<PathBuf> {
    candidates.into_iter().find(|path| {
        if path.components().count() == 1 {
            probe_path(path)
        } else {
            path.is_file()
        }
    })
}

fn check_readelf_status(success: bool, stderr: &[u8], so: &Path) -> Result<(), CliError> {
    if success {
        return Ok(());
    }
    let detail = String::from_utf8_lossy(stderr).trim().to_owned();
    Err(CliError::toolchain(format!(
        "llvm-readelf failed for {}{}",
        so.display(),
        if detail.is_empty() {
            String::new()
        } else {
            format!(": {detail}")
        }
    )))
}

/// Every location the 16 KB gate probes for `zipalign`, most specific first.
fn zipalign_candidates() -> Vec<PathBuf> {
    zipalign_candidates_in(crate::android_toolchain::sdk().as_deref())
}

fn zipalign_candidates_in(sdk: Option<&Path>) -> Vec<PathBuf> {
    let exe = if cfg!(windows) {
        "zipalign.exe"
    } else {
        "zipalign"
    };
    let mut candidates = Vec::new();
    if let Some(sdk) = sdk {
        candidates.extend(
            crate::android_toolchain::build_tools_dirs(sdk)
                .into_iter()
                .map(|version| version.join(exe)),
        );
        candidates.push(sdk.join("build-tools").join(exe));
    }
    candidates.push(PathBuf::from(exe));
    candidates
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SizeGateFailure {
    MissingArm64,
    TooLarge(u64),
}

/// A base release APK request must produce an arm64 split below both ceilings.
/// Other release requests report the size if a split is available.
fn size_gate_report(
    artifacts: &[Artifact],
    requires_arm64_apk: bool,
) -> (Value, Option<SizeGateFailure>) {
    if !requires_arm64_apk {
        return (json!({ "applied": false, "passed": true }), None);
    }
    let arm64_bytes = artifacts
        .iter()
        .find(|a| a.kind == "apk" && a.abi.as_deref() == Some("arm64-v8a"))
        .map(|a| a.bytes);
    // Both ceilings are enforced explicitly: 5,000,000 B (decimal) is the
    // stricter one, 5.0 MiB (5,242,880 B) is the traditional check.
    let passed = arm64_bytes.is_some_and(|bytes| {
        [SIZE_CEILING_BYTES, SIZE_CEILING_MIB]
            .into_iter()
            .all(|ceiling| bytes < ceiling)
    });
    let failure = match (requires_arm64_apk, arm64_bytes) {
        (true, None) => Some(SizeGateFailure::MissingArm64),
        (true, Some(bytes)) if !passed => Some(SizeGateFailure::TooLarge(bytes)),
        _ => None,
    };
    (
        json!({
            "applied": requires_arm64_apk,
            "passed": passed,
            "arm64_bytes": arm64_bytes,
            "decimal_ceiling_bytes": SIZE_CEILING_BYTES,
            "mib_ceiling_bytes": SIZE_CEILING_MIB,
        }),
        failure,
    )
}

fn print_json(value: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).expect("JSON values are serialisable")
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readelf_failure_returns_stderr_instead_of_parsing_empty_stdout() {
        let error = check_readelf_status(false, b"invalid ELF header", Path::new("libgame.so"))
            .unwrap_err();
        assert_eq!(error.code, crate::EXIT_TOOLCHAIN);
        assert!(error.message.contains("libgame.so"));
        assert!(error.message.contains("invalid ELF header"));
    }

    #[test]
    fn bare_zipalign_is_probed_through_the_command_lookup_path() {
        let bare = PathBuf::from(if cfg!(windows) {
            "zipalign.exe"
        } else {
            "zipalign"
        });
        let nested = PathBuf::from("missing/sdk/build-tools/zipalign.exe");
        let mut probed = false;
        let found = locate_zipalign_with(vec![nested, bare.clone()], |exe| {
            probed = exe == bare;
            probed
        });
        assert_eq!(found, Some(bare));
        assert!(probed);
    }

    #[test]
    fn zipalign_candidates_prefer_highest_numeric_build_tools() {
        let exe = if cfg!(windows) {
            "zipalign.exe"
        } else {
            "zipalign"
        };
        let root = std::env::temp_dir().join(format!("mp-zipalign-order-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for v in [
            "9.0.0",
            "35.0.2",
            "35.0.10",
            "35.0.0-rc1",
            "35.0.0",
            "36.0.0",
        ] {
            fs::create_dir_all(root.join("build-tools").join(v)).unwrap();
        }
        let candidates = zipalign_candidates_in(Some(&root));
        let expected: Vec<PathBuf> = [
            "36.0.0",
            "35.0.10",
            "35.0.2",
            "35.0.0",
            "35.0.0-rc1",
            "9.0.0",
        ]
        .into_iter()
        .map(|v| root.join("build-tools").join(v).join(exe))
        .chain([root.join("build-tools").join(exe), PathBuf::from(exe)])
        .collect();
        assert_eq!(candidates, expected);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_jni_shell_fails_with_upgrade_guidance_before_gradle() {
        let root = std::env::temp_dir().join(format!("mp-legacy-jni-{}", std::process::id()));
        fs::create_dir_all(root.join("app/src/main/jniLibs")).unwrap();
        fs::write(root.join("app/build.gradle.kts"), "// src/main/jniLibs").unwrap();
        let message = require_generated_jni_layout(&root).unwrap_err();
        assert!(message.contains("legacy Android JNI layout"));
        assert!(message.contains("upgrade"));
        assert!(!message.contains("the cargo-ndk build did not run"));
        let error = verify_16kb(&root, "demo", "release", &[], true, true).unwrap_err();
        assert_eq!(error.message, message);
        fs::write(root.join("app/build.gradle.kts"), "// generated/mpJniLibs").unwrap();
        let error = verify_16kb(&root, "demo", "release", &[], true, true).unwrap_err();
        assert!(error.message.contains("the cargo-ndk build did not run"));
        fs::create_dir_all(root.join("app/src/main/jniLibs/arm64-v8a")).unwrap();
        fs::write(root.join("app/src/main/jniLibs/arm64-v8a/libdemo.so"), []).unwrap();
        let error = verify_16kb(&root, "demo", "release", &[], true, true).unwrap_err();
        assert_eq!(error.message, message);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn size_gate_hint_names_the_manifest_and_valid_options() {
        let hint = ErrorClass::SizeGate.hint();
        assert!(hint.contains("mindpalace.toml"));
        assert!(!hint.contains("--features none"));
    }

    #[test]
    fn stale_release_outputs_cannot_satisfy_the_size_gate() {
        let root = std::env::temp_dir().join(format!("mp-stale-output-{}", std::process::id()));
        let apk_dir = root.join("apk/release");
        let bundle_dir = root.join("bundle/release");
        let arm64 = apk_dir.join("app-arm64-v8a-release.apk");
        fs::create_dir_all(&apk_dir).unwrap();
        fs::create_dir_all(&bundle_dir).unwrap();
        fs::write(&arm64, b"stale APK").unwrap();
        fs::write(bundle_dir.join("app-release.aab"), b"stale bundle").unwrap();

        let before = collect_artifacts(Some(&apk_dir), Some(&bundle_dir), None).unwrap();
        assert_eq!(before.len(), 2);
        assert_eq!(size_gate_report(&before, true).1, None);

        clear_output_dir(&apk_dir).unwrap();
        clear_output_dir(&bundle_dir).unwrap();
        fs::create_dir_all(&apk_dir).unwrap();
        fs::write(apk_dir.join("app-x86_64-release.apk"), b"fresh APK").unwrap();
        let after = collect_artifacts(Some(&apk_dir), Some(&bundle_dir), None).unwrap();
        fs::remove_dir_all(&root).unwrap();

        assert_eq!(after.len(), 1);
        assert_eq!(after[0].abi.as_deref(), Some("x86_64"));
        assert_eq!(
            size_gate_report(&after, true).1,
            Some(SizeGateFailure::MissingArm64)
        );
    }

    #[test]
    fn base_aab_requires_measured_companion_split() {
        assert!(needs_apk(false, true, true));
        assert!(!needs_apk(false, true, false));
        assert!(needs_apk(true, true, false));
        let bundle = Artifact {
            path: "app.aab".into(),
            bytes: 8988740,
            abi: None,
            kind: "aab",
        };
        let split = Artifact {
            path: "app-arm64-v8a.apk".into(),
            bytes: 4553594,
            abi: Some("arm64-v8a".into()),
            kind: "apk",
        };
        assert_eq!(
            size_gate_report(std::slice::from_ref(&bundle), true).1,
            Some(SizeGateFailure::MissingArm64)
        );
        assert_eq!(size_gate_report(&[bundle, split], true).1, None);
    }
    #[test]
    fn base_release_apk_size_gate_fails_when_arm64_is_missing() {
        let x86_apk = Artifact {
            path: "app-x86_64-release.apk".into(),
            bytes: 4_000_000,
            abi: Some("x86_64".to_owned()),
            kind: "apk",
        };
        for artifacts in [&[][..], &[x86_apk][..]] {
            let (report, failure) = size_gate_report(artifacts, true);
            assert_eq!(failure, Some(SizeGateFailure::MissingArm64));
            assert_eq!(report["applied"], true);
            assert_eq!(report["passed"], false);
            assert!(report["arm64_bytes"].is_null());

            let (report, failure) = size_gate_report(artifacts, false);
            assert_eq!(failure, None);
            assert_eq!(report, json!({ "applied": false, "passed": true }));
        }
    }

    #[test]
    fn base_release_apk_size_gate_enforces_strict_ceiling() {
        let mut artifacts = [Artifact {
            path: "app-arm64-v8a-release.apk".into(),
            bytes: SIZE_CEILING_BYTES - 1,
            abi: Some("arm64-v8a".to_owned()),
            kind: "apk",
        }];
        let (report, failure) = size_gate_report(&artifacts, true);
        assert_eq!(failure, None);
        assert_eq!(report["passed"], true);

        artifacts[0].bytes = SIZE_CEILING_BYTES;
        let (report, failure) = size_gate_report(&artifacts, true);
        assert_eq!(failure, Some(SizeGateFailure::TooLarge(SIZE_CEILING_BYTES)));
        assert_eq!(report["passed"], false);
        assert_eq!(
            size_gate_report(&artifacts, false),
            (json!({"applied": false, "passed": true}), None)
        );
    }

    #[test]
    fn base_x86_only_release_apk_is_exempt_from_the_arm64_gate() {
        let x86 = Artifact {
            path: "app-x86_64-release.apk".into(),
            bytes: 4_500_000,
            abi: Some("x86_64".to_owned()),
            kind: "apk",
        };
        let (report, failure) = size_gate_report(std::slice::from_ref(&x86), false);
        assert_eq!(failure, None);
        assert_eq!(report, json!({ "applied": false, "passed": true }));
        let (report, failure) = size_gate_report(&[x86], true);
        assert_eq!(failure, Some(SizeGateFailure::MissingArm64));
        assert_eq!(report["applied"], true);
        assert_eq!(report["passed"], false);
    }

    #[test]
    fn requires_arm64_gate_covers_every_reachable_selection() {
        use crate::build_inputs::Abi;
        assert!(requires_arm64_gate(true, false, Abi::All));
        assert!(requires_arm64_gate(true, false, Abi::Arm64V8a));
        assert!(!requires_arm64_gate(true, false, Abi::X86_64));
        assert!(requires_arm64_gate(true, true, Abi::All));
        assert!(!requires_arm64_gate(false, true, Abi::All));
        assert!(!requires_arm64_gate(false, false, Abi::All));
    }
}
