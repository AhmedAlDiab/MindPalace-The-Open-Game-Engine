//! `mp build web` and `mp doctor --web` orchestration.

mod asset_filter;
mod assets;
mod bindgen;
mod bindgen_resolve;
mod budget;
mod cargo;
mod doctor;
mod error;
mod fs_walk;
mod gzip;
mod html;
mod inline_modules;
mod manifest_gen;
mod out_path;
mod package;
mod portal;
mod project;
mod publish;
mod publish_recover;
mod report;
mod single_file;
mod toolchain;
mod url_scan;
pub(crate) mod validate;
mod validate_single;
mod wasi_scan;
mod wasm_mem;

use std::fs;
use std::path::Path;

use self::error::{ErrorClass, Failure};
use self::out_path::{OutTarget, resolve_out};
use self::report::BuildReport;
use crate::CliError;

pub(crate) use self::portal::PortalTarget;
pub(crate) use self::single_file::PLAYABLE_DEFAULT_MAX_BYTES;

/// Parsed CLI options for `mp build web`.
pub(crate) struct WebBuildOptions<'a> {
    pub(crate) path: &'a Path,
    pub(crate) package: Option<&'a str>,
    pub(crate) out: Option<&'a Path>,
    pub(crate) release: bool,
    pub(crate) debug: bool,
    pub(crate) single_file: bool,
    pub(crate) no_shell: bool,
    pub(crate) playable: bool,
    pub(crate) max_bytes: Option<u64>,
    pub(crate) portal: PortalTarget,
    pub(crate) compress_assets: bool,
    pub(crate) validate_only: bool,
    pub(crate) max_ticks_per_frame: Option<u32>,
    pub(crate) json_output: bool,
    pub(crate) verbose: bool,
}

pub(crate) fn cmd_build_web(opts: WebBuildOptions<'_>) -> Result<u8, CliError> {
    if opts.validate_only {
        let mut conflicts = Vec::new();
        if opts.package.is_some() {
            conflicts.push("--package");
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
        if opts.no_shell {
            conflicts.push("--no-shell");
        }
        if opts.playable {
            conflicts.push("--playable");
        }
        if opts.max_bytes.is_some() {
            conflicts.push("--max-bytes");
        }
        if opts.compress_assets {
            conflicts.push("--compress-assets");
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
        return validate::run(
            opts.out.unwrap_or(opts.path),
            opts.portal,
            opts.json_output,
            opts.verbose,
        );
    }
    match build_web(&opts) {
        Ok(report) => {
            report.print(opts.json_output, opts.verbose);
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
    if opts.no_shell && (opts.playable || opts.single_file) {
        return Err(Failure::new(
            ErrorClass::Usage,
            "--no-shell cannot be combined with --playable or --single-file",
        ));
    }
    let effective_single_file = opts.single_file || opts.playable;
    let playable_max_bytes = opts
        .playable
        .then(|| opts.max_bytes.unwrap_or(PLAYABLE_DEFAULT_MAX_BYTES));

    let mut plan = project::preflight(opts.path, opts.package)?;
    if let Some(max_ticks) = opts.max_ticks_per_frame {
        if max_ticks == 0 {
            return Err(Failure::new(
                ErrorClass::Usage,
                "--max-ticks-per-frame must be at least 1",
            ));
        }
        plan.manifest.max_ticks_per_frame = Some(max_ticks);
    }
    let pkg_dir = plan.manifest_path.parent().unwrap_or(&plan.root);
    bindgen::verify_single_wasm_start(pkg_dir)?;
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
    let compress_assets = (opts.compress_assets || plan.compress_assets) && !effective_single_file;
    let (metrics, budget, single_file_bytes, wasm_memory) = match stage_and_publish(
        &stage,
        &target,
        &plan,
        &artifact,
        profile,
        effective_single_file,
        opts.no_shell,
        playable_max_bytes,
        opts.portal,
        compress_assets,
    ) {
        Ok(res) => res,
        Err(failure) => {
            let _ = fs::remove_dir_all(&stage);
            return Err(failure);
        }
    };
    let max_storage =
        u64::try_from(mp_web::WebOptions::default().max_total_asset_bytes).unwrap_or(u64::MAX);
    let mut warnings = budget::budget_warnings(
        &plan.asset_sizes,
        metrics.bundle_bytes,
        budget,
        playable_max_bytes,
        plan.storage_bytes,
        max_storage,
    );
    if let Some(mem) = wasm_memory
        && mem.initial_bytes > wasm_mem::WASM_INITIAL_MEM_WARN_BYTES
    {
        warnings.push(serde_json::json!({
            "code": "WASM_INITIAL_MEMORY_HIGH",
            "message": format!(
                "initial wasm linear memory ({} B) exceeds 64 MiB soft threshold",
                mem.initial_bytes
            ),
            "wasm_initial_memory_bytes": mem.initial_bytes,
        }));
    }
    let mut assets = plan.assets;
    assets.sort();
    let unbundled = assets::find_unbundled_scenes(&plan.root, &assets);
    if !unbundled.is_empty() {
        warnings.push(serde_json::json!({
            "code": "UNBUNDLED_SCENE",
            "message": format!(
                "scene file(s) omitted from web bundle (may 404 on swap): {}",
                unbundled.join(", ")
            ),
            "scenes": unbundled,
        }));
    }
    Ok(BuildReport {
        target: target.target,
        profile,
        release: opts.release,
        scripting: plan.scripting,
        single_file: effective_single_file,
        no_shell: opts.no_shell,
        single_file_bytes,
        playable: opts.playable,
        playable_max_bytes,
        portal: opts.portal,
        metrics,
        budget,
        wasm_memory,
        cargo_wasm_bytes: artifact.cargo_wasm_bytes,
        assets,
        excluded_assets: plan.excluded_assets,
        warnings,
        asset_bytes: plan.asset_bytes,
        version,
    })
}

#[allow(clippy::too_many_arguments)]
fn stage_and_publish(
    stage: &Path,
    target: &OutTarget,
    plan: &project::ProjectPlan,
    artifact: &cargo::CargoArtifact,
    profile: cargo::WebBuildProfile,
    single_file: bool,
    no_shell: bool,
    playable_max_bytes: Option<u64>,
    portal: PortalTarget,
    compress_assets: bool,
) -> Result<
    (
        publish::BundleMetrics,
        budget::WebBudget,
        Option<u64>,
        Option<wasm_mem::WasmMemoryLimits>,
    ),
    Failure,
> {
    let wasm_bytes = bindgen::run_bindgen(
        &artifact.path,
        &plan.out_name,
        stage,
        &plan.required_bindgen,
    )?;
    if single_file {
        single_file::check_inline_wasm_size(wasm_bytes)?;
    }
    let mut metrics = publish::finish_stage(
        stage,
        &plan.root,
        plan,
        wasm_bytes,
        portal,
        no_shell,
        compress_assets,
    )?;
    let staged_wasm_path = stage.join(format!("{}_bg.wasm", plan.out_name));
    let staged_js_path = stage.join(format!("{}.js", plan.out_name));
    wasi_scan::verify_bundle_no_wasi(&staged_wasm_path, &staged_js_path)?;
    let staged_wasm = fs::read(&staged_wasm_path).map_err(|error| {
        Failure::new(
            ErrorClass::Publish,
            format!("could not read {}: {error}", staged_wasm_path.display()),
        )
    })?;
    let wasm_memory = wasm_mem::parse_wasm_memory_limits(&staged_wasm);
    let web_budget = budget::WebBudget::measure(&staged_wasm, plan.scripting);
    let single_file_bytes = if single_file {
        let bytes = single_file::bundle_stage(
            stage,
            &plan.out_name,
            playable_max_bytes,
            portal,
            &plan.asset_sizes,
        )?;
        metrics.bundle_bytes = bytes;
        metrics.bundle_file_count = 1;
        Some(bytes)
    } else {
        None
    };
    if matches!(
        profile,
        cargo::WebBuildProfile::Release | cargo::WebBuildProfile::Web
    ) {
        web_budget.enforce(plan.scripting, &plan.asset_sizes)?;
    }
    publish::commit_stage(stage, &target.target)?;
    record_last_web_out(&plan.root, &target.target);
    Ok((metrics, web_budget, single_file_bytes, wasm_memory))
}

fn record_last_web_out(project_root: &Path, target: &Path) {
    let (Ok(root_canon), Ok(target_canon)) = (project_root.canonicalize(), target.canonicalize())
    else {
        return;
    };
    let Ok(rel) = target_canon.strip_prefix(&root_canon) else {
        return;
    };
    if rel.as_os_str().is_empty() {
        return;
    }
    let normalized = rel.to_string_lossy().replace('\\', "/");
    let marker = root_canon.join(".mp").join("last-web-out");
    if let Some(parent) = marker.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = crate::headless_env::write_atomic(&marker, normalized.as_bytes());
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
