//! `mp build android` — drives the project-local `android/` Gradle shell.
//!
//! Gradle remains the single `cargo ndk` entry point, so there is exactly one
//! feature-passing path: the CLI only forwards `-PmpFeatures=...` and the
//! build metadata properties. Release builds run the 16 KB ELF + zipalign
//! verification in-process, and a **base** (feature-disabled) release arm64
//! APK hard-fails with exit code 4 at `>= 5,000,000 B` or `>= 5.0 MiB`.

use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Stdio};

use serde_json::{Value, json};

use crate::CliError;
use crate::build_inputs::Abi;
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
#[derive(Clone, Debug, Default)]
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
    /// `--low-memory`: cap Gradle heap at `1g` and set `CARGO_BUILD_JOBS=1`.
    pub low_memory: bool,
    /// `--gradle-heap <SIZE>`: explicit `-Xmx<SIZE>` (`512m..=8g`).
    pub gradle_heap: Option<String>,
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
    crate::host_settings::validate_project_host_settings(path)?;
    // `--aab` only exists as a release bundle.
    let release = options.release || options.aab;

    let aab = options.aab;
    let allow_debug_signing = options.allow_debug_signing;
    let low_memory = options.low_memory;
    let gradle_jvm_arg =
        crate::android_heap::resolve_gradle_jvm_arg(low_memory, options.gradle_heap.as_deref())?;
    let json_output = options.json;

    let (root, manifest) = Manifest::find(path)?;
    options.abi.validate(aab)?;
    crate::build_inputs::validate(&root, &manifest)?;
    manifest.validate_scripting_cargo_feature(&root)?;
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
            crate::print_json_with(
                &build_failure_json(
                    class,
                    &message,
                    &feature_list,
                    release,
                    signing.as_str(),
                    &manifest,
                ),
                false,
            );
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
    let validated_ndk = crate::android_toolchain::validate_ndk_for(&android_dir)
        .map_err(|message| report_failure(ErrorClass::Toolchain, message))?;
    crate::toolchain_preflight::check_android_targets(options.abi)
        .map_err(|message| report_failure(ErrorClass::Toolchain, message))?;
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
    if let Some(jvm_arg) = gradle_jvm_arg {
        args.push(jvm_arg);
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
        let status = run_gradle(
            &gradle,
            &android_dir,
            &validated_ndk,
            args,
            low_memory,
            json_output,
        )
        .map_err(|error| report_failure(ErrorClass::Toolchain, error.message))?;
        if status.success() {
            return Ok(());
        }
        let task = args.last().map(String::as_str).unwrap_or_default();
        let message = format!("Gradle {task} failed with exit code {:?}", status.code());
        let class = if task == ":app:verifyApk" {
            match verify_apk_failure_class() {
                Ok(class) => class,
                Err(error) => {
                    return Err(report_failure(ErrorClass::Gradle, error.message));
                }
            }
        } else {
            ErrorClass::Gradle
        };
        Err(report_failure(class, message))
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
    )
    .map_err(|error| {
        if error.code == crate::EXIT_TOOLCHAIN {
            report_failure(ErrorClass::Toolchain, error.message)
        } else {
            error
        }
    })?;
    artifacts.sort_by(|a, b| a.path.cmp(&b.path));
    if aab && !artifacts.iter().any(|artifact| artifact.kind == "aab") {
        return Err(report_failure(
            ErrorClass::Gradle,
            "Gradle completed without emitting the requested AAB".to_owned(),
        ));
    }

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
        sixteen_kb = match verify_16kb(
            &android_dir,
            &library,
            options.abi,
            &artifacts,
            json_output,
            apk,
        ) {
            Ok(report) => report,
            Err(error) => {
                let class = verify_16kb_failure_class(&error.message);
                return Err(report_failure(class, error.message));
            }
        };
        if sixteen_kb["passed"].as_bool() != Some(true) {
            let message =
                "16 KB page-size verification failed: a packaged .so has a LOAD segment not \
                 aligned to a power-of-two multiple of 0x4000, or an APK failed \
                 `zipalign -c -P 16 4`"
                    .to_owned();
            if json_output {
                eprintln!("mp: {message}");
                crate::print_json_with(
                    &json!({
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
                    }),
                    false,
                );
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
            crate::print_json_with(
                &json!({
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
                }),
                false,
            );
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
        let apk_artifact = if release {
            largest_arm64_apk(&artifacts)
        } else {
            primary("apk", Some("arm64-v8a"))
        }
        .or_else(|| primary("apk", None));
        let aab_artifact = primary("aab", None);
        let symbols_artifact = primary("symbols", None);
        crate::print_json_with(
            &json!({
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
            }),
            false,
        );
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

fn verify_16kb_failure_class(message: &str) -> ErrorClass {
    if message.contains("mp-verify: toolchain") {
        return ErrorClass::Toolchain;
    }
    if message.contains("mp-verify: alignment") {
        return ErrorClass::AlignmentGate;
    }
    if message.starts_with("could not run ") {
        return ErrorClass::Toolchain;
    }
    if message.contains("no LOAD segments") || message.contains("zipalign not found") {
        ErrorClass::AlignmentGate
    } else {
        ErrorClass::Toolchain
    }
}

fn read_gradle_log(path: &Path) -> Result<String, CliError> {
    fs::read_to_string(path).map_err(|error| {
        CliError::toolchain(format!(
            "failed to read Gradle build log {}: {error}",
            path.display()
        ))
    })
}

fn verify_apk_failure_class() -> Result<ErrorClass, CliError> {
    let Some(path) = crate::build_log::take() else {
        return Ok(ErrorClass::Gradle);
    };
    let log = read_gradle_log(&path)?;
    crate::build_log::remember(path);
    // The log also includes prerequisite tasks, transfer sizes and cache limits.
    // Match the verifier's diagnostics, not an earlier task banner plus a size.
    let structural = [
        "corrupt ELF",
        "truncated section headers",
        "PT_LOAD",
        "exact 1 MiB truncation",
        "no APK files",
        "no .so entries",
    ];
    if log
        .lines()
        .any(|line| line.contains("mp-verify: toolchain"))
    {
        return Ok(ErrorClass::Toolchain);
    }
    if log
        .lines()
        .any(|line| line.contains("mp-verify: alignment"))
    {
        return Ok(ErrorClass::AlignmentGate);
    }
    if log.lines().any(|line| {
        line.contains("mp-verify: structural")
            || structural.iter().any(|marker| line.contains(marker))
            || ((line.contains("1048576") || line.contains("1 MiB"))
                && line.contains("truncat")
                && (line.contains(".so:") || line.contains("ELF") || line.contains("verifyApk:")))
    }) {
        Ok(ErrorClass::AlignmentGate)
    } else {
        Ok(ErrorClass::Gradle)
    }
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
    ndk: &Path,
    args: &[String],
    low_memory: bool,
    json_output: bool,
) -> Result<std::process::ExitStatus, CliError> {
    // The APK and AAB run separately; a launch failure must not show a log
    // from the preceding invocation.
    let _ = crate::build_log::take();
    let mut command = ProcessCommand::new(gradle);
    command.arg("--no-daemon").args(args);
    // `--no-daemon` is required: on Windows the Gradle daemon inherits the
    // client's stdout/stderr handles, so redirection pipes stay open after the
    // build completes and the caller (and any capturing shell) hangs forever
    // even though Gradle already printed BUILD SUCCESSFUL.
    command.current_dir(android_dir).stderr(Stdio::inherit());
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
    if std::env::var_os("ANDROID_NDK_HOME").is_none() {
        command.env("ANDROID_NDK_HOME", ndk);
    }
    if std::env::var_os("ANDROID_NDK_ROOT").is_none() {
        command.env("ANDROID_NDK_ROOT", ndk);
    }
    if low_memory {
        command.env("CARGO_BUILD_JOBS", "1");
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
                apk_abi_from_entries(&path)?.or_else(|| {
                    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    let matches: Vec<_> = ["arm64-v8a", "x86_64", "armeabi-v7a", "x86"]
                        .into_iter()
                        .filter(|abi| name.contains(abi))
                        .filter(|abi| *abi != "x86" || !name.contains("x86_64"))
                        .collect();
                    (matches.len() == 1).then(|| matches[0].to_owned())
                })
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

// Use the Android JDK in source-file mode, once per archive pass. Only the
// trusted source goes on the class path. NUL framing preserves literal names
// (including newlines); only numeric ordinals are ever used as output paths.
const ZIP_READER: &str = r#"
import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.zip.*;
import static java.nio.charset.StandardCharsets.UTF_8;

class MpZipReader {
    public static void main(String[] args) throws IOException {
        boolean bundle = args[1].equals("aab");
        boolean list = args[1].equals("list");
        Set<String> seen = new HashSet<>();
        byte[] buffer = new byte[65536];
        long remaining = 2L << 30;
        int listing = 0;
        Path listingFile = Path.of(args[2], "members.bin");
        try (ZipFile zip = new ZipFile(args[0]);
             OutputStream names = new BufferedOutputStream(
                 Files.newOutputStream(listingFile, StandardOpenOption.CREATE_NEW))) {
            for (var entries = zip.entries(); entries.hasMoreElements();) {
                ZipEntry entry = entries.nextElement();
                String name = entry.getName();
                int start = bundle ? name.indexOf('/') + 1 : 0;
                if ((bundle && start == 0) || !name.startsWith("lib/", start)
                        || !name.endsWith(".so")) continue;
                byte[] encoded = name.getBytes(UTF_8);
                listing += encoded.length + 1;
                if (listing > (16 << 20) || seen.size() >= 65535 || name.indexOf(0) >= 0
                        || !seen.add(name)) throw new IOException("invalid or duplicate entry: " + name);
                if (!list) {
                    long limit = Math.min(512L << 20, remaining);
                    if (entry.getSize() < 0 || entry.getSize() > limit)
                        throw new IOException("native entry exceeds staging limit: " + name);
                    Path file = Path.of(args[2], (seen.size() - 1) + ".so");
                    CRC32 crc = new CRC32();
                    long size = 0;
                    try (InputStream in = zip.getInputStream(entry);
                         OutputStream out = Files.newOutputStream(file, StandardOpenOption.CREATE_NEW)) {
                        for (int n; (n = in.read(buffer)) != -1;) {
                            size += n;
                            if (size > entry.getSize()) throw new IOException("invalid size");
                            crc.update(buffer, 0, n);
                            out.write(buffer, 0, n);
                        }
                    } catch (IOException error) {
                        throw new IOException("cannot extract " + name, error);
                    }
                    if (size != entry.getSize() || crc.getValue() != entry.getCrc())
                        throw new IOException("invalid size or CRC: " + name);
                    remaining -= size;
                }
                names.write(encoded);
                names.write(0);
            }
        }
    }
}
"#;

/// Own the private source and any numbered libraries until inspection finishes.
struct ZipStage {
    dir: PathBuf,
    names: String,
}

impl Drop for ZipStage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl ZipStage {
    fn create() -> std::io::Result<Self> {
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut b = fs::DirBuilder::new();
            b.mode(0o700);
            b
        };
        #[cfg(not(unix))]
        let builder = fs::DirBuilder::new();
        for attempt in 0..128 {
            let dir = std::env::temp_dir().join(format!("mp-zip-{}-{attempt}", std::process::id()));
            match builder.create(&dir) {
                Ok(()) => {
                    return Ok(Self {
                        dir,
                        names: String::new(),
                    });
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(ErrorKind::AlreadyExists.into())
    }

    fn open(path: &Path, mode: &str) -> Result<Self, CliError> {
        Self::open_with_jvm_args(path, mode, &[])
    }

    fn open_with_jvm_args(path: &Path, mode: &str, args: &[&str]) -> Result<Self, CliError> {
        const MAX_LISTING: u64 = 16 << 20;
        let failure = |error: std::io::Error| {
            CliError::toolchain(format!(
                "could not inspect {} with Java: {error}",
                path.display()
            ))
        };
        let mut stage = Self::create().map_err(failure)?;
        let source = stage.dir.join("MpZipReader.java");
        File::create_new(&source)
            .and_then(|mut file| file.write_all(ZIP_READER.as_bytes()))
            .map_err(failure)?;
        let java = std::env::var_os("JAVA_HOME")
            .filter(|home| !home.is_empty())
            .map(|home| PathBuf::from(home).join("bin").join("java"))
            .unwrap_or_else(|| PathBuf::from("java"));
        // Synchronous output waits for the JDK even on a rejected member; no
        // live child holds files when the stage is dropped on an early return.
        let output = ProcessCommand::new(java)
            .env_remove("JAVA_TOOL_OPTIONS")
            .env_remove("JDK_JAVA_OPTIONS")
            .env_remove("_JAVA_OPTIONS")
            .args(args)
            .args(["-Xmx128m", "--class-path"])
            .arg(&stage.dir)
            .arg(source)
            .arg(std::path::absolute(path).map_err(failure)?)
            .arg(mode)
            .arg(&stage.dir)
            .stdin(Stdio::null())
            .output()
            .map_err(failure)?;
        if !output.status.success() {
            return Err(CliError::toolchain(format!(
                "could not read ZIP {} with the Android JDK ({}): {}",
                path.display(),
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        // JVM startup messages can appear on stdout even on success. Only the
        // closed, private listing contains the NUL-framed UTF-8 member names.
        File::open(stage.dir.join("members.bin"))
            .and_then(|file| file.take(MAX_LISTING + 1).read_to_string(&mut stage.names))
            .map_err(failure)?;
        if stage.names.len() as u64 > MAX_LISTING
            || (!stage.names.is_empty() && !stage.names.ends_with('\0'))
        {
            return Err(CliError::toolchain(format!(
                "invalid or oversized ZIP member listing for {}",
                path.display()
            )));
        }
        Ok(stage)
    }
}

fn apk_abi_from_entries(path: &Path) -> Result<Option<String>, CliError> {
    let mut abis = ZipStage::open(path, "list")?
        .names
        .split_terminator('\0')
        .filter_map(|entry| {
            let mut parts = entry.split('/');
            (parts.next() == Some("lib"))
                .then(|| parts.next())
                .flatten()
                .filter(|_| parts.next().is_some_and(|name| name.ends_with(".so")))
                .map(str::to_owned)
        })
        .collect::<Vec<_>>();
    abis.sort();
    abis.dedup();
    Ok((abis.len() == 1).then(|| abis.remove(0)))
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

/// Only the locked, cleared package outputs establish provenance. Gradle may
/// legitimately reuse native intermediates older than every package.
fn visit_packaged_libraries(
    artifacts: &[Artifact],
    package: &str,
    selection: Abi,
    require_apk: bool,
    mut inspect: impl FnMut(&str, &str, &Path) -> Result<(), CliError>,
) -> Result<(), CliError> {
    let abis: &[&str] = match selection {
        Abi::All => &["arm64-v8a", "x86_64"],
        Abi::Arm64V8a => &["arm64-v8a"],
        Abi::X86_64 => &["x86_64"],
    };
    // A bundle cannot stand in for a missing APK split, or vice versa.
    let mut missing_splits = abis.to_vec();
    let expected = format!("lib{package}.so");
    let mut saw_bundle = false;
    for artifact in artifacts {
        let path = &artifact.path;
        let split = match artifact.kind {
            "apk" => Some(artifact.abi.as_deref().ok_or_else(|| {
                CliError::toolchain(format!("unknown APK split ABI in {}", path.display()))
            })?),
            "aab" => {
                saw_bundle = true;
                None
            }
            _ => continue,
        };
        let mut missing = split.map_or_else(|| abis.to_vec(), |abi| vec![abi]);
        let stage = ZipStage::open(path, artifact.kind)?;
        for (index, entry) in stage.names.split_terminator('\0').enumerate() {
            let Some((module, abi, name)) = parse_native_split_entry(entry, split, path)? else {
                continue;
            };
            if module == "base" && name == expected {
                missing.retain(|want| *want != abi);
            }
            let label = format!("{}!{entry}", path.display());
            inspect(&abi, &label, &stage.dir.join(format!("{index}.so")))?;
        }
        if let Some(abi) = missing.first() {
            return Err(CliError::toolchain(format!(
                "missing {expected} for {abi} in {}",
                path.display()
            )));
        }
        if let Some(abi) = split {
            missing_splits.retain(|want| *want != abi);
        }
    }
    if require_apk && let Some(abi) = missing_splits.first() {
        return Err(CliError::toolchain(format!("missing {abi} APK split")));
    }
    if !require_apk && !saw_bundle {
        return Err(CliError::toolchain("missing release bundle"));
    }
    Ok(())
}

fn parse_native_split_entry(
    entry: &str,
    split: Option<&str>,
    path: &Path,
) -> Result<Option<(String, String, String)>, CliError> {
    let (module, relative) = if split.is_some() {
        ("base", entry)
    } else if let Some(parts) = entry.split_once('/') {
        parts
    } else if entry.contains(".so") {
        return Err(CliError::toolchain(format!(
            "invalid or ambiguous native entry {}!{entry}",
            path.display()
        )));
    } else {
        return Ok(None);
    };
    let Some(native) = relative.strip_prefix("lib/") else {
        return Ok(None);
    };
    let Some((abi, name)) = native.split_once('/') else {
        return Err(CliError::toolchain(format!(
            "invalid or ambiguous native entry {}!{entry}",
            path.display()
        )));
    };
    if module.is_empty()
        || abi.is_empty()
        || name.is_empty()
        || name.contains('/')
        || split.is_some_and(|want| want != abi)
    {
        return Err(CliError::toolchain(format!(
            "invalid or ambiguous native entry {}!{entry}",
            path.display()
        )));
    }
    Ok(Some((module.to_owned(), abi.to_owned(), name.to_owned())))
}

/// LOAD segments must align to a power-of-two multiple of `0x4000`, and every
/// APK must pass `zipalign -c -P 16 4`; missing tools fail closed.
fn verify_16kb(
    android_dir: &Path,
    package: &str,
    selection: Abi,
    artifacts: &[Artifact],
    json_output: bool,
    require_zipalign: bool,
) -> Result<Value, CliError> {
    if !artifacts.iter().any(|a| matches!(a.kind, "apk" | "aab")) {
        if require_generated_jni_layout(android_dir).is_err()
            || contains_shared_library(&android_dir.join("app/src/main/jniLibs"))
        {
            return Err(CliError::toolchain(legacy_jni_message()));
        }
        return Err(CliError::toolchain(format!(
            "no packaged .so files (expected lib{package}.so); the cargo-ndk build did not run"
        )));
    }

    let readelf = locate_llvm_readelf(android_dir)?;
    let mut passed = true;
    let mut details = Vec::new();
    let inspect = |abi: &str, label: &str, so: &Path| {
        let output = ProcessCommand::new(&readelf)
            .args(["-lW"])
            .arg(so)
            .output()
            .map_err(|error| {
                CliError::toolchain(format!("could not run {}: {error}", readelf.display()))
            })?;
        check_readelf_status(output.status.success(), &output.stderr, label)?;
        let text = String::from_utf8_lossy(&output.stdout);
        let alignments = crate::elf_align::load_segment_alignments(&text);
        if alignments.is_empty() {
            return Err(CliError::toolchain(format!("no LOAD segments in {label}")));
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
            "so": label,
            "load_segments": alignments.len(),
            "load_aligns": alignments
                .iter()
                .map(|align| align.map(|v| format!("0x{v:x}")))
                .collect::<Vec<_>>(),
            "aligned_0x4000": abi_ok,
        }));
        Ok(())
    };
    visit_packaged_libraries(artifacts, package, selection, require_zipalign, inspect)?;

    let mut zipalign_ok = true;
    let mut zipalign_details = Vec::new();
    let zipalign = match locate_zipalign(android_dir) {
        Some(path) => Some(path),
        None if require_zipalign => {
            let searched: Vec<String> = zipalign_candidates_for(android_dir)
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

fn locate_llvm_readelf(android_dir: &Path) -> Result<PathBuf, CliError> {
    // Same fallback chain as run_gradle and Gradle local.properties.
    let ndk_dir = crate::android_toolchain::ndk_for_android_dir(android_dir);
    if let Some(ndk) = ndk_dir
        && ndk.is_dir()
    {
        for host in [
            "windows-x86_64",
            "linux-x86_64",
            "darwin-arm64",
            "darwin-x86_64",
        ] {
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

fn locate_zipalign(android_dir: &Path) -> Option<PathBuf> {
    locate_zipalign_with(zipalign_candidates_for(android_dir), |exe| {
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

fn check_readelf_status(success: bool, stderr: &[u8], so: &str) -> Result<(), CliError> {
    if success {
        return Ok(());
    }
    let detail = String::from_utf8_lossy(stderr).trim().to_owned();
    Err(CliError::toolchain(format!(
        "llvm-readelf failed for {so}{}",
        if detail.is_empty() {
            String::new()
        } else {
            format!(": {detail}")
        }
    )))
}

/// Every location the 16 KB gate probes for `zipalign`, most specific first.
fn zipalign_candidates_for(android_dir: &Path) -> Vec<PathBuf> {
    zipalign_candidates_in(crate::android_toolchain::sdk_for_android_dir(android_dir).as_deref())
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

/// Use the same worst-case split for the size gate and primary release report.
fn largest_arm64_apk(artifacts: &[Artifact]) -> Option<&Artifact> {
    artifacts
        .iter()
        .filter(|a| a.kind == "apk" && a.abi.as_deref() == Some("arm64-v8a"))
        .min_by_key(|a| std::cmp::Reverse(a.bytes))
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
    let arm64_bytes = largest_arm64_apk(artifacts).map(|a| a.bytes);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readelf_failure_returns_stderr_instead_of_parsing_empty_stdout() {
        let error = check_readelf_status(false, b"invalid ELF header", "libgame.so").unwrap_err();
        assert_eq!(error.code, crate::EXIT_TOOLCHAIN);
        assert!(error.message.contains("libgame.so"));
        assert!(error.message.contains("invalid ELF header"));
    }

    // Small stored ZIP fixtures with real CRCs, readable by both -Z1 and -p.
    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        write_zip_encoded(path, entries, None);
    }

    fn write_zip_encoded(path: &Path, entries: &[(&str, &[u8])], deflated: Option<&[u8]>) {
        let mut zip = Vec::new();
        let mut central = Vec::new();
        for &(name, bytes) in entries {
            let method = if deflated.is_some() { 8 } else { 0 };
            let payload = deflated.unwrap_or(bytes);
            let offset = zip.len() as u32;
            let mut crc = u32::MAX;
            for &byte in bytes {
                crc ^= u32::from(byte);
                for _ in 0..8 {
                    crc = (crc >> 1) ^ if crc & 1 == 1 { 0xedb8_8320 } else { 0 };
                }
            }
            zip.extend_from_slice(b"PK\x03\x04");
            central.extend_from_slice(b"PK\x01\x02\x14\x00");
            for header in [&mut zip, &mut central] {
                header.extend_from_slice(&[20, 0, 0, 0, method, 0, 0, 0, 33, 0]);
                header.extend_from_slice(&(!crc).to_le_bytes());
                header.extend_from_slice(&(payload.len() as u32).to_le_bytes());
                header.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                header.extend_from_slice(&(name.len() as u16).to_le_bytes());
                header.extend_from_slice(&[0; 2]);
            }
            zip.extend_from_slice(name.as_bytes());
            zip.extend_from_slice(payload);
            central.extend_from_slice(&[0; 10]);
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let offset = zip.len() as u32;
        zip.extend_from_slice(&central);
        zip.extend_from_slice(b"PK\x05\x06");
        zip.extend_from_slice(&[0; 4]);
        zip.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        zip.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        zip.extend_from_slice(&(central.len() as u32).to_le_bytes());
        zip.extend_from_slice(&offset.to_le_bytes());
        zip.extend_from_slice(&[0; 2]);
        fs::write(path, zip).unwrap();
    }

    #[test]
    fn jvm_stdout_does_not_prefix_first_native_member() {
        let root = ZipStage::create().unwrap();
        let apk = root.dir.join("game.apk");
        let first = "lib/arm64-v8a/libgame.so";
        write_zip(&apk, &[(first, b"game")]);
        // Enable JVM startup logging on this child only, not the test process.
        let stage = ZipStage::open_with_jvm_args(&apk, "apk", &["-Xlog:gc=info:stdout"]).unwrap();
        assert_eq!(stage.names, format!("{first}\0"));
        assert_eq!(fs::read(stage.dir.join("0.so")).unwrap(), b"game");
    }

    #[test]
    fn deflated_native_members_keep_literal_names_and_clean_up() {
        let root = ZipStage::create().unwrap();
        let apk = root.dir.join("game [debug].apk");
        let sdk = "lib/x86_64/lib extra[*]?\n.so";
        // Raw DEFLATE stream for "hello" (ZIP method 8, no zlib wrapper).
        write_zip_encoded(
            &apk,
            &[("lib/x86_64/libgame.so", b"hello"), (sdk, b"hello")],
            Some(&[0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x07, 0x00]),
        );
        let artifacts = collect_artifacts(Some(&root.dir), None, None).unwrap();
        assert_eq!(artifacts[0].abi.as_deref(), Some("x86_64"));
        let mut paths = Vec::new();
        let inspect = |_: &str, label: &str, file: &Path| {
            assert_eq!(fs::read(file).unwrap(), b"hello");
            paths.push(file.to_owned());
            if label.ends_with(sdk) {
                return Err(CliError::toolchain("literal SDK member"));
            }
            Ok(())
        };
        let error =
            visit_packaged_libraries(&artifacts, "game", Abi::X86_64, true, inspect).unwrap_err();
        assert_eq!(error.message, "literal SDK member");
        assert_eq!(paths.len(), 2);
        assert_ne!(paths[0], paths[1]);
        assert!(paths.iter().all(|path| !path.parent().unwrap().exists()));
    }

    #[test]
    fn ambiguous_apk_filename_does_not_guess_abi() {
        let root = std::env::temp_dir().join(format!("mp-abi-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let apk = root.join("game-arm64-v8a-x86_64.apk");
        let collect = || collect_artifacts(Some(&root), None, None).unwrap();
        write_zip(&apk, &[("classes.dex", b"dex")]);
        let artifacts = collect();
        assert_eq!(artifacts.len(), 1);
        assert_eq!(artifacts[0].abi, None);
        write_zip(&apk, &[("lib/x86_64/libgame.so", b"game")]);
        assert_eq!(collect()[0].abi.as_deref(), Some("x86_64"));
        fs::remove_file(apk).unwrap();
        write_zip(&root.join("game-x86_64.apk"), &[("classes.dex", b"dex")]);
        assert_eq!(collect()[0].abi.as_deref(), Some("x86_64"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn packaged_libraries_ignore_old_intermediates_and_check_every_so() {
        let root = std::env::temp_dir().join(format!("mp-packaged-{}", std::process::id()));
        let generated = root.join("app/build/generated/mpJniLibs/release");
        for abi in ["arm64-v8a", "x86_64"] {
            fs::create_dir_all(generated.join(abi)).unwrap();
            let so = generated.join(abi).join("libgame.so");
            fs::write(&so, b"old").unwrap();
            File::options()
                .write(true)
                .open(so)
                .unwrap()
                .set_modified(std::time::UNIX_EPOCH)
                .unwrap();
        }
        let dir = root.join("app/build/outputs/apk/release");
        fs::create_dir_all(&dir).unwrap();
        let apk = dir.join("app-arm64-v8a.apk");
        write_zip(
            &apk,
            &[
                ("lib/arm64-v8a/libgame.so", b"packaged"),
                ("lib/arm64-v8a/libsdk.so", b"sdk"),
                ("assets/unused.so", b"unused"),
            ],
        );
        let artifacts = collect_artifacts(Some(&dir), None, None).unwrap();
        let mut checked = Vec::new();
        let inspect = |abi: &str, _: &str, so: &Path| {
            assert_eq!(abi, "arm64-v8a");
            checked.push(fs::read_to_string(so).unwrap());
            Ok(())
        };
        visit_packaged_libraries(&artifacts, "game", Abi::Arm64V8a, true, inspect).unwrap();
        assert_eq!(checked, ["packaged", "sdk"]);
        let check_all =
            || visit_packaged_libraries(&artifacts, "game", Abi::All, true, |_, _, _| Ok(()));
        let error = check_all().unwrap_err();
        assert!(error.message.contains("missing x86_64 APK split"));
        let reject_sdk = |_: &str, label: &str, _: &Path| {
            if label.ends_with("libsdk.so") {
                return Err(CliError::toolchain("bad SDK library"));
            }
            Ok(())
        };
        let error = visit_packaged_libraries(&artifacts, "game", Abi::Arm64V8a, true, reject_sdk)
            .unwrap_err();
        assert_eq!(error.message, "bad SDK library");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        // A readable listing is not enough: corrupt the payload, not the CRC.
        let mut bytes = fs::read(&apk).unwrap();
        let index = bytes.windows(8).position(|w| w == b"packaged").unwrap();
        bytes[index] ^= 1;
        fs::write(&apk, bytes).unwrap();
        let error = check_all().unwrap_err();
        assert!(error.message.contains("lib/arm64-v8a/libgame.so"));
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bundle_and_splits_require_independent_game_library_coverage() {
        let root = std::env::temp_dir().join(format!("mp-coverage-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let bundle = root.join("app.aab");
        let arm = root.join("app-arm64-v8a.apk");
        let x86 = root.join("app-x86_64.apk");
        let check = |apk: bool| {
            let artifacts = collect_artifacts(apk.then_some(root.as_path()), Some(&root), None)?;
            visit_packaged_libraries(&artifacts, "game", Abi::All, apk, |_, _, _| Ok(()))
        };
        write_zip(
            &bundle,
            &[
                ("base/lib/arm64-v8a/libgame.so", b"arm"),
                ("base/lib/x86_64/libsdk.so", b"sdk"),
            ],
        );
        let error = check(false).unwrap_err();
        assert!(error.message.contains("libgame.so for x86_64"));
        write_zip(
            &bundle,
            &[
                ("base/lib/arm64-v8a/libgame.so", b"arm"),
                ("base/lib/x86_64/libgame.so", b"x86"),
            ],
        );
        check(false).unwrap();
        write_zip(&arm, &[("lib/arm64-v8a/libgame.so", b"arm")]);
        let error = check(true).unwrap_err();
        assert!(error.message.contains("missing x86_64 APK"));
        write_zip(&x86, &[("lib/x86_64/libsdk.so", b"sdk")]);
        let error = check(true).unwrap_err();
        assert!(error.message.contains("libgame.so for x86_64"));
        write_zip(&x86, &[("lib/x86_64/libgame.so", b"x86")]);
        check(true).unwrap();
        fs::write(&bundle, b"not a ZIP").unwrap();
        assert!(check(true).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn verify_apk_structural_markers_are_alignment_failures() {
        let root = std::env::temp_dir().join(format!("mp-apk-marker-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let log_path = root.join("gradle.log");
        let classify = |log: &str| {
            fs::write(&log_path, log).unwrap();
            crate::build_log::remember(log_path.clone());
            let class = verify_apk_failure_class().unwrap();
            assert_eq!(crate::build_log::take().as_ref(), Some(&log_path));
            class
        };
        for marker in [
            "corrupt ELF",
            "truncated section headers",
            "PT_LOAD",
            "PT_LOAD segment out of bounds",
            "no PT_LOAD segments",
            "exact 1 MiB truncation",
            "lib/arm64-v8a/libgame.so: truncated at 1048576 bytes",
            "no APK files",
            "no .so entries",
            "no .so entries under lib/",
        ] {
            let log = format!("Execution failed for task ':app:verifyApk'.\n> {marker}");
            assert_eq!(classify(&log), ErrorClass::AlignmentGate, "{marker}");
        }
        assert_eq!(
            classify("mp-verify: structural: opaque failure"),
            ErrorClass::AlignmentGate
        );
        assert_eq!(
            classify("mp-verify: alignment: bad LOAD segment"),
            ErrorClass::AlignmentGate
        );
        assert_eq!(
            classify("mp-verify: toolchain: Android NDK not found"),
            ErrorClass::Toolchain
        );
        for diagnostic in [
            "Could not resolve dependency",
            "Download failed after 1048576 bytes",
            "Cache limit exceeded: 1 MiB",
            "Gradle log truncated at 1 MiB (1048576 bytes)",
        ] {
            let log = format!(
                "> Task :app:verifyApk UP-TO-DATE\n> Task :app:compile FAILED\n{diagnostic}"
            );
            assert_eq!(classify(&log), ErrorClass::Gradle, "{diagnostic}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bare_alignment_errors_have_json_class_and_hint() {
        let manifest = Manifest::default();
        let report_for = |message: &str| {
            let class = verify_16kb_failure_class(message);
            build_failure_json(class, message, &[], true, "debug", &manifest)
        };
        for message in ["no LOAD segments", "zipalign not found"] {
            let report = report_for(message);
            assert_eq!(report["error_class"], "alignment_gate");
            assert_eq!(report["hint"], ErrorClass::AlignmentGate.hint());
            assert!(!report["hint"].as_str().unwrap().is_empty());
        }
        for message in [
            "could not run llvm-readelf",
            "could not run llvm-readelf: permission denied",
            "could not run /Android SDK/ndk/bin/llvm-readelf: permission denied",
            r"could not run C:\Android SDK\ndk\bin\llvm-readelf.exe: access denied",
            "could not run llvm-readelf-wrapper: permission denied",
            "could not run /Android SDK/bin/clang: llvm-readelf unavailable",
        ] {
            assert_eq!(report_for(message)["error_class"], "toolchain");
        }
        assert_eq!(
            report_for("mp-verify: alignment: misaligned segment")["error_class"],
            "alignment_gate"
        );
        assert_eq!(
            report_for("mp-verify: toolchain: missing readelf")["error_class"],
            "toolchain"
        );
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
        let error = verify_16kb(&root, "demo", Abi::All, &[], true, true).unwrap_err();
        assert_eq!(error.message, message);
        fs::write(root.join("app/build.gradle.kts"), "// generated/mpJniLibs").unwrap();
        let error = verify_16kb(&root, "demo", Abi::All, &[], true, true).unwrap_err();
        assert!(error.message.contains("the cargo-ndk build did not run"));
        fs::create_dir_all(root.join("app/src/main/jniLibs/arm64-v8a")).unwrap();
        fs::write(root.join("app/src/main/jniLibs/arm64-v8a/libdemo.so"), []).unwrap();
        let error = verify_16kb(&root, "demo", Abi::All, &[], true, true).unwrap_err();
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
        write_zip(&arm64, &[("lib/arm64-v8a/libgame.so", b"stale")]);
        fs::write(bundle_dir.join("app-release.aab"), b"stale bundle").unwrap();

        let before = collect_artifacts(Some(&apk_dir), Some(&bundle_dir), None).unwrap();
        assert_eq!(before.len(), 2);
        assert_eq!(size_gate_report(&before, true).1, None);

        clear_output_dir(&apk_dir).unwrap();
        clear_output_dir(&bundle_dir).unwrap();
        fs::create_dir_all(&apk_dir).unwrap();
        write_zip(
            &apk_dir.join("app-x86_64-release.apk"),
            &[("lib/x86_64/libgame.so", b"fresh")],
        );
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
    fn largest_arm64_split_controls_release_size_and_path_in_either_order() {
        let root = ZipStage::create().unwrap();
        let small = root.dir.join("a.apk");
        let large = root.dir.join("app-arm64-v8a-release.apk");
        let game = "lib/arm64-v8a/libgame.so";
        write_zip(&small, &[(game, b"game")]);
        write_zip(&large, &[(game, &vec![0; SIZE_CEILING_BYTES as usize])]);
        let bytes = fs::metadata(&large).unwrap().len();
        let mut artifacts = collect_artifacts(Some(&root.dir), None, None).unwrap();
        artifacts.sort_by(|a, b| a.path.cmp(&b.path));
        assert_eq!(artifacts.len(), 2);
        assert_eq!(artifacts[0].path, small);
        assert_eq!(artifacts[0].abi.as_deref(), Some("arm64-v8a"));
        assert!(artifacts[0].bytes < SIZE_CEILING_BYTES);
        assert!(bytes > SIZE_CEILING_BYTES);
        for _ in 0..2 {
            let primary = largest_arm64_apk(&artifacts).unwrap();
            assert_eq!(primary.path, large);
            assert_eq!(primary.bytes, bytes);
            let (report, failure) = size_gate_report(&artifacts, true);
            assert_eq!(report["arm64_bytes"], bytes);
            assert_eq!(report["passed"], false);
            assert_eq!(failure, Some(SizeGateFailure::TooLarge(bytes)));
            artifacts.reverse();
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
        assert!(requires_arm64_gate(true, false, Abi::All));
        assert!(requires_arm64_gate(true, false, Abi::Arm64V8a));
        assert!(!requires_arm64_gate(true, false, Abi::X86_64));
        assert!(requires_arm64_gate(true, true, Abi::All));
        assert!(!requires_arm64_gate(false, true, Abi::All));
        assert!(!requires_arm64_gate(false, false, Abi::All));
    }
}
