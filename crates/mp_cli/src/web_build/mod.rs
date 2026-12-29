//! `mp build web` and `mp doctor --web` orchestration.

mod assets;
mod bindgen;
mod bindgen_resolve;
mod cargo;
mod doctor;
mod error;
mod fs_walk;
mod out_path;
mod portal;
mod project;
mod publish;
mod publish_recover;
mod single_file;
mod toolchain;
pub(crate) mod validate;
mod validate_single;

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;

use self::error::{ErrorClass, Failure};
use self::out_path::{OutTarget, resolve_out};
use crate::CliError;

pub(crate) use self::portal::PortalTarget;
pub(crate) use self::single_file::PLAYABLE_DEFAULT_MAX_BYTES;

/// Parsed CLI options for `mp build web`.
pub(crate) struct WebBuildOptions<'a> {
    pub(crate) path: &'a Path,
    pub(crate) out: Option<&'a Path>,
    pub(crate) release: bool,
    pub(crate) debug: bool,
    pub(crate) single_file: bool,
    pub(crate) playable: bool,
    pub(crate) max_bytes: Option<u64>,
    pub(crate) portal: PortalTarget,
    pub(crate) validate_only: bool,
    pub(crate) json_output: bool,
    pub(crate) verbose: bool,
}

struct BuildReport {
    target: PathBuf,
    profile: cargo::WebBuildProfile,
    scripting: bool,
    single_file: bool,
    single_file_bytes: Option<u64>,
    playable: bool,
    playable_max_bytes: Option<u64>,
    portal: PortalTarget,
    metrics: publish::BundleMetrics,
    cargo_wasm_bytes: u64,
    assets: Vec<String>,
    asset_bytes: u64,
    version: String,
}

pub(crate) fn cmd_build_web(opts: WebBuildOptions<'_>) -> Result<u8, CliError> {
    if opts.validate_only {
        let mut conflicts = Vec::new();
        if opts.out.is_some() {
            conflicts.push("--out");
        }
        if opts.release {
            conflicts.push("--release");
        }
        if opts.debug {
            conflicts.push("--debug");
        }
        if opts.single_file {
            conflicts.push("--single-file");
        }
        if opts.playable {
            conflicts.push("--playable");
        }
        if opts.max_bytes.is_some() {
            conflicts.push("--max-bytes");
        }
        if !conflicts.is_empty() {
            let msg = format!(
                "--validate-only cannot be combined with {}",
                conflicts.join(", ")
            );
            let failure = Failure::new(ErrorClass::Usage, msg.clone());
            if opts.json_output {
                crate::print_json_with(&failure.json("build web"), opts.verbose);
            } else {
                eprintln!("mp: {msg}");
            }
            return Ok(1);
        }
        return validate::run(opts.path, opts.portal, opts.json_output, opts.verbose);
    }
    match build_web(&opts) {
        Ok(report) => {
            if opts.json_output {
                let mut payload = json!({
                    "ok": true,
                    "exit_code": 0,
                    "command": "build web",
                    "mode": "web",
                    "profile": report.profile.as_str(),
                    "release": opts.release,
                    "scripting": report.scripting,
                    "single_file": report.single_file,
                    "portal": report.portal.as_str(),
                    "external_sdk_scripts": report.portal.external_sdk_scripts(),
                    "out_dir": report.target.display().to_string(),
                    "wasm_bytes": report.metrics.wasm_bytes,
                    "cargo_wasm_bytes": report.cargo_wasm_bytes,
                    "assets": report.assets,
                    "bundle_bytes": report.metrics.bundle_bytes,
                    "bundle_file_count": report.metrics.bundle_file_count,
                    "wasm_bindgen_version": report.version,
                });
                if let Some(sf_bytes) = report.single_file_bytes {
                    payload["single_file_bytes"] = json!(sf_bytes);
                }
                if report.playable
                    && let (Some(max_bytes), Some(sf_bytes)) =
                        (report.playable_max_bytes, report.single_file_bytes)
                {
                    payload["playable"] = json!(true);
                    payload["playable_max_bytes"] = json!(max_bytes);
                    payload["playable_headroom_bytes"] = json!(max_bytes.saturating_sub(sf_bytes));
                }
                crate::print_json_with(&payload, opts.verbose);
            } else {
                println!("out              {}", report.target.display());
                println!("profile          {}", report.profile.as_str());
                println!(
                    "wasm             {} B (cargo {} B)",
                    report.metrics.wasm_bytes, report.cargo_wasm_bytes
                );
                println!(
                    "assets           {} ({} B)",
                    report.assets.len(),
                    report.asset_bytes
                );
                println!(
                    "bundle           {} files ({} B)",
                    report.metrics.bundle_file_count, report.metrics.bundle_bytes
                );
                if report.playable
                    && let (Some(max_bytes), Some(sf_bytes)) =
                        (report.playable_max_bytes, report.single_file_bytes)
                {
                    println!(
                        "playable         {} B / {} B ({} B headroom)",
                        sf_bytes,
                        max_bytes,
                        max_bytes.saturating_sub(sf_bytes)
                    );
                }
                println!("wasm-bindgen     {}", report.version);
            }
            Ok(0)
        }
        Err(failure) => {
            if opts.json_output {
                crate::print_json_with(&failure.json("build web"), opts.verbose);
            } else {
                for line in &failure.excerpt {
                    eprintln!("{line}");
                }
            }
            Err(failure.into_cli(opts.json_output))
        }
    }
}

fn build_web(opts: &WebBuildOptions<'_>) -> Result<BuildReport, Failure> {
    if opts.debug && opts.release {
        return Err(Failure::new(
            ErrorClass::Usage,
            "--debug and --release cannot be combined",
        ));
    }
    if !opts.playable && opts.max_bytes.is_some() {
        return Err(Failure::new(
            ErrorClass::Usage,
            "--max-bytes requires --playable",
        ));
    }
    opts.portal.validate(opts.playable)?;
    let effective_single_file = opts.single_file || opts.playable;
    let playable_max_bytes = opts
        .playable
        .then(|| opts.max_bytes.unwrap_or(PLAYABLE_DEFAULT_MAX_BYTES));

    let plan = project::preflight(opts.path)?;
    let target = resolve_out(&plan.root, opts.out)?;
    let version = bindgen::verify_cli(&plan.required_bindgen)?;
    let scripting_toolchain = if plan.scripting {
        Some(toolchain::probe_wasi_sdk().map_err(|msg| Failure::new(ErrorClass::Toolchain, msg))?)
    } else {
        None
    };
    let profile = if opts.debug {
        cargo::WebBuildProfile::Dev
    } else if opts.release {
        cargo::WebBuildProfile::Release
    } else if plan.has_web_profile {
        cargo::WebBuildProfile::Web
    } else {
        cargo::WebBuildProfile::Dev
    };
    let artifact = cargo::build_wasm(&plan, profile, scripting_toolchain.as_ref())?;
    publish_recover::recover_backup(&target.target);
    let stage = publish::create_stage(&target.parent)?;
    let (metrics, single_file_bytes) = match stage_and_publish(
        &stage,
        &target,
        &plan,
        &artifact,
        effective_single_file,
        playable_max_bytes,
        opts.portal,
    ) {
        Ok(res) => res,
        Err(failure) => {
            let _ = fs::remove_dir_all(&stage);
            return Err(failure);
        }
    };
    let mut assets = plan.assets;
    assets.sort();
    Ok(BuildReport {
        target: target.target,
        profile,
        scripting: plan.scripting,
        single_file: effective_single_file,
        single_file_bytes,
        playable: opts.playable,
        playable_max_bytes,
        portal: opts.portal,
        metrics,
        cargo_wasm_bytes: artifact.cargo_wasm_bytes,
        assets,
        asset_bytes: plan.asset_bytes,
        version,
    })
}

fn stage_and_publish(
    stage: &Path,
    target: &OutTarget,
    plan: &project::ProjectPlan,
    artifact: &cargo::CargoArtifact,
    single_file: bool,
    playable_max_bytes: Option<u64>,
    portal: PortalTarget,
) -> Result<(publish::BundleMetrics, Option<u64>), Failure> {
    let wasm_bytes = bindgen::run_bindgen(&artifact.path, &plan.out_name, stage)?;
    let mut metrics = publish::finish_stage(stage, &plan.root, plan, wasm_bytes, portal)?;
    let single_file_bytes = if single_file {
        let bytes = single_file::bundle_stage(stage, &plan.out_name, playable_max_bytes, portal)?;
        metrics.bundle_bytes = bytes;
        metrics.bundle_file_count = 1;
        Some(bytes)
    } else {
        None
    };
    publish::commit_stage(stage, &target.target)?;
    Ok((metrics, single_file_bytes))
}

pub(crate) fn doctor_usage(
    message: &str,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    let failure = Failure::new(ErrorClass::Usage, message);
    if json_output {
        crate::print_json_with(&failure.json("doctor"), verbose);
    } else {
        eprintln!("mp: {message}");
    }
    Ok(1)
}

pub(crate) fn cmd_doctor_web(
    path: Option<&Path>,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    doctor::run(path, json_output, verbose)
}
