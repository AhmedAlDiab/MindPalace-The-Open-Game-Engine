//! `mp build web` and `mp doctor --web` orchestration.

mod assets;
mod bindgen;
mod bindgen_resolve;
mod cargo;
mod doctor;
mod error;
mod fs_walk;
mod project;
mod publish;
mod publish_recover;
mod single_file;
mod toolchain;

use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use serde_json::json;

use self::error::{ErrorClass, Failure};
use crate::CliError;

struct OutTarget {
    target: PathBuf,
    parent: PathBuf,
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::Normal(part) => normalized.push(part),
        }
    }
    normalized
}

fn resolve_out(root: &Path, out: Option<&Path>) -> Result<OutTarget, Failure> {
    let raw_target = match out {
        None => root.join("dist").join("web"),
        Some(path) if path.is_absolute() => path.to_path_buf(),
        Some(path) => std::env::current_dir()
            .map_err(|error| {
                Failure::new(
                    ErrorClass::Paths,
                    format!(
                        "could not resolve current directory for --out {}: {error}",
                        path.display()
                    ),
                )
            })?
            .join(path),
    };
    let root = lexical_normalize(root);
    let target = lexical_normalize(&raw_target);
    if !target.is_absolute() {
        return Err(Failure::new(
            ErrorClass::Paths,
            format!("output directory {} is not absolute", target.display()),
        ));
    }
    check_output_path(&target)?;
    let canonical_root = fs_walk::canonicalize_existing_prefix(&root);
    let canonical_target = fs_walk::canonicalize_existing_prefix(&target);
    if target == root
        || root.starts_with(&target)
        || canonical_target == canonical_root
        || canonical_root.starts_with(&canonical_target)
    {
        return Err(Failure::new(
            ErrorClass::Paths,
            format!(
                "output directory {} must not be the project root or an ancestor of it",
                target.display()
            ),
        ));
    }
    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            Failure::new(
                ErrorClass::Paths,
                format!(
                    "output directory {} has no parent directory",
                    target.display()
                ),
            )
        })?;
    Ok(OutTarget { target, parent })
}

fn check_output_path(target: &Path) -> Result<(), Failure> {
    match fs::symlink_metadata(target) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(Failure::new(
                    ErrorClass::Paths,
                    format!("output path {} must not be a symlink", target.display()),
                ));
            }
            if !meta.is_dir() {
                return Err(Failure::new(
                    ErrorClass::Paths,
                    format!(
                        "output path {} exists and is not a directory",
                        target.display()
                    ),
                ));
            }
            return Ok(());
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => {
            return Err(Failure::new(
                ErrorClass::Paths,
                format!(
                    "could not inspect output path {}: {error}",
                    target.display()
                ),
            ));
        }
    }
    let mut ancestor = target.parent();
    while let Some(directory) = ancestor {
        match fs::symlink_metadata(directory) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(Failure::new(
                        ErrorClass::Paths,
                        format!(
                            "output ancestor {} is not a real directory",
                            directory.display()
                        ),
                    ));
                }
                return Ok(());
            }
            Err(error) if error.kind() == ErrorKind::NotFound => ancestor = directory.parent(),
            Err(error) => {
                return Err(Failure::new(
                    ErrorClass::Paths,
                    format!("could not inspect {}: {error}", directory.display()),
                ));
            }
        }
    }
    Ok(())
}

struct BuildReport {
    target: PathBuf,
    scripting: bool,
    single_file: bool,
    single_file_bytes: Option<u64>,
    metrics: publish::BundleMetrics,
    cargo_wasm_bytes: u64,
    assets: Vec<String>,
    asset_bytes: u64,
    version: String,
}

pub(crate) fn cmd_build_web(
    path: &Path,
    out: Option<&Path>,
    release: bool,
    single_file: bool,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    match build_web(path, out, release, single_file) {
        Ok(report) => {
            if json_output {
                let mut payload = json!({
                    "ok": true,
                    "exit_code": 0,
                    "command": "build web",
                    "mode": "web",
                    "release": release,
                    "scripting": report.scripting,
                    "single_file": report.single_file,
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
                crate::print_json_with(&payload, verbose);
            } else {
                println!("out              {}", report.target.display());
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
                println!("wasm-bindgen     {}", report.version);
            }
            Ok(0)
        }
        Err(failure) => {
            if json_output {
                crate::print_json_with(&failure.json("build web"), verbose);
            } else {
                for line in &failure.excerpt {
                    eprintln!("{line}");
                }
            }
            Err(failure.into_cli(json_output))
        }
    }
}

fn build_web(
    path: &Path,
    out: Option<&Path>,
    release: bool,
    single_file: bool,
) -> Result<BuildReport, Failure> {
    let plan = project::preflight(path)?;
    let target = resolve_out(&plan.root, out)?;
    let version = bindgen::verify_cli(&plan.required_bindgen)?;
    let scripting_toolchain = if plan.scripting {
        Some(toolchain::probe_wasi_sdk().map_err(|msg| Failure::new(ErrorClass::Toolchain, msg))?)
    } else {
        None
    };
    let artifact = cargo::build_wasm(&plan, release, scripting_toolchain.as_ref())?;
    publish_recover::recover_backup(&target.target);
    let stage = publish::create_stage(&target.parent)?;
    let (metrics, single_file_bytes) =
        match stage_and_publish(&stage, &target, &plan, &artifact, single_file) {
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
        scripting: plan.scripting,
        single_file,
        single_file_bytes,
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
) -> Result<(publish::BundleMetrics, Option<u64>), Failure> {
    let wasm_bytes = bindgen::run_bindgen(&artifact.path, &plan.out_name, stage)?;
    let mut metrics = publish::finish_stage(stage, &plan.root, plan, wasm_bytes)?;
    let single_file_bytes = if single_file {
        let bytes = single_file::bundle_stage(stage, &plan.out_name)?;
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
