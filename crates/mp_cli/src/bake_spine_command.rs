//! `mp bake spine`: host-only Spine JSON (v3.8 & v4.x) → `.spine.baked.json`.

use std::path::{Component, Path, PathBuf};

use mp_tools::bake_spine::{SpineBakeOptions, bake_spine};
use serde_json::json;

use crate::{CliError, EXIT_VALIDATION, print_json_with};

pub struct BakeSpineCliOptions {
    pub input: PathBuf,
    pub out: String,
    pub fps: u32,
    pub scale: f32,
    pub json: bool,
    pub verbose: bool,
}

pub fn run(opts: BakeSpineCliOptions) -> Result<u8, CliError> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let root = mp_platform::assets::find_project_root(&cwd).unwrap_or(cwd);
    let rel_out = match validate_rel_out(&root, &opts.out) {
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

fn fail(opts: &BakeSpineCliOptions, msg: impl Into<String>) -> Result<u8, CliError> {
    let message = msg.into();
    if opts.json {
        print_json_with(
            &json!({
                "ok": false,
                "exit_code": EXIT_VALIDATION,
                "error": message,
            }),
            opts.verbose,
        );
        Ok(EXIT_VALIDATION)
    } else {
        Err(CliError::validation(message))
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
