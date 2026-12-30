//! `mp bake atlas`: host-only PNG atlas baker and `--inspect` auditor with
//! sprite-count and byte-size budget gates.

use std::collections::BTreeMap;
use std::path::PathBuf;

use mp_schema::assets::AtlasFrame;
use serde_json::json;

use crate::{CliError, EXIT_ASSET, EXIT_DIVERGENCE, EXIT_VALIDATION, print_json_with};

/// Maximum JSON stdout size enforced for `--inspect --json`.
pub const MAX_INSPECT_JSON_BYTES: usize = 8_192;

pub struct BakeAtlasOptions {
    pub input: PathBuf,
    pub out: Option<PathBuf>,
    pub inspect: bool,
    pub max_sprites: Option<usize>,
    pub max_bytes: Option<u64>,
    pub frames: Option<PathBuf>,
    pub padding: u32,
    pub extrude: u32,
    pub max_size: u32,
    pub pot: bool,
    pub no_trim: bool,
    pub scale: u32,
    pub preview_png: Option<PathBuf>,
    pub filter: mp_schema::assets::AtlasFilter,
    pub json: bool,
    pub verbose: bool,
}

pub fn run(opts: BakeAtlasOptions) -> Result<u8, CliError> {
    if opts.inspect {
        return run_inspect(&opts);
    }
    let Some(out) = opts.out.as_ref() else {
        return fail_code(
            &opts,
            EXIT_ASSET,
            "missing required --out <path> (or pass --inspect)",
        );
    };
    let mut options = mp_tools::AtlasBakeOptions {
        padding: opts.padding,
        extrude: opts.extrude,
        max_size: opts.max_size,
        pot: opts.pot,
        trim: !opts.no_trim,
        filter: opts.filter,
        scale: opts.scale,
        preview_png: opts.preview_png.clone(),
        ..mp_tools::AtlasBakeOptions::default()
    };
    if let Some(frames_path) = opts.frames.as_ref() {
        let text = match std::fs::read_to_string(frames_path) {
            Ok(t) => t,
            Err(error) => {
                return fail_code(
                    &opts,
                    EXIT_ASSET,
                    format!("could not read {}: {error}", frames_path.display()),
                );
            }
        };
        let parsed: BTreeMap<String, AtlasFrame> = match serde_json::from_str(&text) {
            Ok(p) => p,
            Err(error) => {
                return fail_code(
                    &opts,
                    EXIT_ASSET,
                    format!("invalid frames {}: {error}", frames_path.display()),
                );
            }
        };
        options.frames = parsed;
    }

    let directory = opts.input.is_dir();
    let baked = if directory {
        mp_tools::bake_atlas_directory(&opts.input, out, &options)
    } else {
        mp_tools::bake_atlas(&opts.input, out, &options)
    };
    let report = match baked {
        Ok(r) => r,
        Err(message) => return fail_code(&opts, EXIT_VALIDATION, message),
    };
    let frame_count = if directory {
        report.frame_count
    } else {
        options.frames.len().max(1)
    };
    let total_bytes: u64 = report
        .files
        .iter()
        .take(2)
        .filter_map(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .sum();
    if let Some(msg) = check_budgets(frame_count, total_bytes, opts.max_sprites, opts.max_bytes) {
        return fail_budget(&opts, msg, frame_count, total_bytes);
    }

    if opts.json {
        let atlas_path = report.files.get(1).or(report.files.first());
        let mut value = json!({
            "ok": true,
            "atlas_path": atlas_path.map(|path| path.display().to_string()),
            "rgba_path": report.files.first().map(|path| path.display().to_string()),
            "width": report.width,
            "height": report.height,
            "frame_count": frame_count,
            "occupancy": report.occupancy,
            "trimmed": report.trimmed,
            "padding": report.padding,
        });
        if opts.verbose
            && let Some(path) = atlas_path
            && let Ok(text) = std::fs::read_to_string(path)
            && let Ok(meta) = serde_json::from_str::<mp_schema::assets::AtlasMeta>(&text)
        {
            value["frames"] = json!(meta.frames);
        }
        print_json_with(&value, opts.verbose);
        return Ok(0);
    }
    println!(
        "baked a {}x{} atlas with {frame_count} frame(s)",
        report.width, report.height
    );
    for file in &report.files {
        println!("  {}", file.display());
    }
    Ok(0)
}

fn run_inspect(opts: &BakeAtlasOptions) -> Result<u8, CliError> {
    let report = match mp_tools::atlas_inspect::inspect_atlas_file(&opts.input) {
        Ok(r) => r,
        Err(msg) => return fail_code(opts, EXIT_ASSET, msg),
    };
    if let Some(msg) = check_budgets(
        report.sprite_count,
        report.total_bytes,
        opts.max_sprites,
        opts.max_bytes,
    ) {
        return fail_budget(opts, msg, report.sprite_count, report.total_bytes);
    }
    if opts.json {
        let payload = json!({
            "ok": true,
            "sha256": report.sha256,
            "format": report.format,
            "version": report.version,
            "json_bytes": report.json_bytes,
            "image_bytes": report.image_bytes,
            "total_bytes": report.total_bytes,
            "width": report.width,
            "height": report.height,
            "sprite_count": report.sprite_count,
            "utilization_pct": report.utilization_pct,
            "duplicate_rects": report.duplicate_rects,
            "out_of_bounds_rects": report.out_of_bounds_rects,
        });
        let encoded = serde_json::to_string(&payload)
            .map_err(|e| CliError::asset(format!("failed to serialize metadata: {e}")))?;
        if !opts.verbose && encoded.len() > MAX_INSPECT_JSON_BYTES {
            return fail_code(opts, EXIT_ASSET, "inspect JSON exceeds 8192 byte ceiling");
        }
        print_json_with(&payload, opts.verbose);
    } else {
        println!(
            "{} v{} ({} B) {}x{} sprites={} util={:.2}% dup={} oob={} sha256={}",
            report.format,
            report.version,
            report.total_bytes,
            report.width,
            report.height,
            report.sprite_count,
            report.utilization_pct,
            report.duplicate_rects,
            report.out_of_bounds_rects,
            &report.sha256[..12.min(report.sha256.len())]
        );
    }
    Ok(0)
}

fn check_budgets(
    sprite_count: usize,
    total_bytes: u64,
    max_sprites: Option<usize>,
    max_bytes: Option<u64>,
) -> Option<String> {
    if let Some(limit) = max_sprites
        && sprite_count > limit
    {
        return Some(format!(
            "sprite budget exceeded: {sprite_count} > max_sprites {limit}"
        ));
    }
    if let Some(limit) = max_bytes
        && total_bytes > limit
    {
        return Some(format!(
            "byte budget exceeded: {total_bytes} > max_bytes {limit}"
        ));
    }
    None
}

fn fail_code(opts: &BakeAtlasOptions, code: u8, msg: impl Into<String>) -> Result<u8, CliError> {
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
    opts: &BakeAtlasOptions,
    msg: String,
    sprite_count: usize,
    total_bytes: u64,
) -> Result<u8, CliError> {
    if opts.json {
        print_json_with(
            &json!({
                "ok": false,
                "exit_code": EXIT_DIVERGENCE,
                "error": msg,
                "sprite_count": sprite_count,
                "total_bytes": total_bytes,
                "max_sprites": opts.max_sprites,
                "max_bytes": opts.max_bytes,
            }),
            opts.verbose,
        );
        Ok(EXIT_DIVERGENCE)
    } else {
        Err(CliError::divergence(msg))
    }
}
