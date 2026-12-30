//! `mp bake spine`: host-only Spine JSON (v3.8 & v4.x) → `.spine.baked.json`
//! and `--inspect` auditor with bone, slot, and byte-size budget gates.

use std::path::{Component, Path, PathBuf};

use mp_tools::bake_spine::{SpineBakeOptions, bake_spine};
use serde_json::json;

use crate::{CliError, EXIT_ASSET, EXIT_DIVERGENCE, EXIT_VALIDATION, print_json_with};

/// Maximum JSON stdout size enforced for `--inspect --json`.
pub const MAX_INSPECT_JSON_BYTES: usize = 8_192;

pub struct BakeSpineCliOptions {
    pub input: PathBuf,
    pub out: Option<String>,
    pub inspect: bool,
    pub max_bones: Option<usize>,
    pub max_slots: Option<usize>,
    pub max_bytes: Option<u64>,
    pub fps: u32,
    pub scale: f32,
    pub json: bool,
    pub verbose: bool,
}

pub fn run(opts: BakeSpineCliOptions) -> Result<u8, CliError> {
    if opts.inspect {
        return run_inspect(&opts);
    }
    let Some(out_raw) = opts.out.as_deref() else {
        return fail_code(
            &opts,
            EXIT_ASSET,
            "missing required --out <path> (or pass --inspect)",
        );
    };
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let root = mp_platform::assets::find_project_root(&cwd).unwrap_or(cwd);
    let rel_out = match validate_rel_out(&root, out_raw) {
        Ok(p) => p,
        Err(msg) => return fail(&opts, msg),
    };
    let out_abs = root.join(&rel_out);
    let report = match bake_spine(
        &opts.input,
        &out_abs,
        &SpineBakeOptions {
            fps: opts.fps,
            scale: opts.scale,
        },
    ) {
        Ok(r) => r,
        Err(msg) => return fail(&opts, msg),
    };
    if let Some(msg) = check_budgets(
        report.bone_count,
        report.slot_count,
        report.bytes as u64,
        opts.max_bones,
        opts.max_slots,
        opts.max_bytes,
    ) {
        return fail_budget(
            &opts,
            msg,
            report.bone_count,
            report.slot_count,
            report.bytes as u64,
        );
    }
    let rel = report
        .out_path
        .strip_prefix(&root)
        .unwrap_or(&report.out_path);
    let out_str = to_forward_slash(rel);
    if opts.json {
        print_json_with(
            &json!({
                "ok": true,
                "skeleton": report.skeleton,
                "fps": report.fps,
                "animations": report.animations,
                "bone_count": report.bone_count,
                "slot_count": report.slot_count,
                "warnings": report.warnings,
                "out": out_str,
                "bytes": report.bytes,
                "digest": report.digest,
            }),
            opts.verbose,
        );
    } else {
        println!(
            "baked {} bones / {} slots / {} anims -> {out_str} ({} B)",
            report.bone_count,
            report.slot_count,
            report.animations.len(),
            report.bytes
        );
    }
    Ok(0)
}

fn run_inspect(opts: &BakeSpineCliOptions) -> Result<u8, CliError> {
    let report = match mp_tools::spine_inspect::inspect_spine_file(&opts.input) {
        Ok(r) => r,
        Err(msg) => return fail_code(opts, EXIT_ASSET, msg),
    };
    if let Some(msg) = check_budgets(
        report.bone_count,
        report.slot_count,
        report.byte_size,
        opts.max_bones,
        opts.max_slots,
        opts.max_bytes,
    ) {
        return fail_budget(
            opts,
            msg,
            report.bone_count,
            report.slot_count,
            report.byte_size,
        );
    }
    if opts.json {
        let payload = json!({
            "ok": true,
            "sha256": report.sha256,
            "format": report.format,
            "version": report.version,
            "skeleton": report.skeleton,
            "fps": report.fps,
            "byte_size": report.byte_size,
            "bone_count": report.bone_count,
            "slot_count": report.slot_count,
            "animation_count": report.animation_count,
            "animations": report.animations,
            "finite_transforms": report.finite_transforms,
        });
        let encoded = serde_json::to_string(&payload)
            .map_err(|e| CliError::asset(format!("failed to serialize metadata: {e}")))?;
        if !opts.verbose && encoded.len() > MAX_INSPECT_JSON_BYTES {
            return fail_code(opts, EXIT_ASSET, "inspect JSON exceeds 8192 byte ceiling");
        }
        print_json_with(&payload, opts.verbose);
    } else {
        println!(
            "{} v{} ({} B) bones={} slots={} anims={} finite={} sha256={}",
            report.format,
            report.version,
            report.byte_size,
            report.bone_count,
            report.slot_count,
            report.animation_count,
            report.finite_transforms,
            &report.sha256[..12.min(report.sha256.len())]
        );
    }
    Ok(0)
}

fn check_budgets(
    bones: usize,
    slots: usize,
    bytes: u64,
    max_bones: Option<usize>,
    max_slots: Option<usize>,
    max_bytes: Option<u64>,
) -> Option<String> {
    if let Some(limit) = max_bones
        && bones > limit
    {
        return Some(format!("bone budget exceeded: {bones} > max_bones {limit}"));
    }
    if let Some(limit) = max_slots
        && slots > limit
    {
        return Some(format!("slot budget exceeded: {slots} > max_slots {limit}"));
    }
    if let Some(limit) = max_bytes
        && bytes > limit
    {
        return Some(format!("byte budget exceeded: {bytes} > max_bytes {limit}"));
    }
    None
}

fn fail(opts: &BakeSpineCliOptions, msg: impl Into<String>) -> Result<u8, CliError> {
    fail_code(opts, EXIT_VALIDATION, msg)
}

fn fail_code(opts: &BakeSpineCliOptions, code: u8, msg: impl Into<String>) -> Result<u8, CliError> {
    let message = msg.into();
    if opts.json {
        print_json_with(
            &json!({ "ok": false, "exit_code": code, "error": message }),
            opts.verbose,
        );
        Ok(code)
    } else if code == EXIT_ASSET {
        Err(CliError::asset(message))
    } else {
        Err(CliError::validation(message))
    }
}

fn fail_budget(
    opts: &BakeSpineCliOptions,
    msg: String,
    bone_count: usize,
    slot_count: usize,
    byte_size: u64,
) -> Result<u8, CliError> {
    if opts.json {
        print_json_with(
            &json!({
                "ok": false,
                "exit_code": EXIT_DIVERGENCE,
                "error": msg,
                "bone_count": bone_count,
                "slot_count": slot_count,
                "byte_size": byte_size,
                "max_bones": opts.max_bones,
                "max_slots": opts.max_slots,
                "max_bytes": opts.max_bytes,
            }),
            opts.verbose,
        );
        Ok(EXIT_DIVERGENCE)
    } else {
        Err(CliError::divergence(msg))
    }
}

fn validate_rel_out(root: &Path, raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("output path must not be empty".to_owned());
    }
    let bytes = trimmed.as_bytes();
    let has_drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let path = Path::new(trimmed);
    if path.is_absolute()
        || path.has_root()
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || has_drive
    {
        return Err(format!("output path must be relative: {trimmed}"));
    }
    if trimmed.split(['/', '\\']).any(|part| part == "..") {
        return Err(format!("output path must not escape workspace: {trimmed}"));
    }
    mp_platform::assets::resolve_within(root, root, trimmed)
        .map_err(|error| format!("output path escapes project root: {error}"))
}

fn to_forward_slash(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}
