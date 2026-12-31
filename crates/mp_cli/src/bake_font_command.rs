//! `mp bake font`: host-only TTF/OTF → MSDF atlas baker and `--inspect` auditor
//! with glyph-count and byte-size budget gates.

use std::path::PathBuf;

use serde_json::json;

use crate::{CliError, EXIT_ASSET, EXIT_DIVERGENCE, EXIT_VALIDATION, print_json_with};

/// Maximum JSON stdout size enforced for `--inspect --json`.
pub const MAX_INSPECT_JSON_BYTES: usize = 8_192;

pub struct BakeFontOptions {
    pub input: PathBuf,
    pub out: Option<PathBuf>,
    pub inspect: bool,
    pub max_glyphs: Option<usize>,
    pub max_bytes: Option<u64>,
    pub size: f32,
    pub px_range: f32,
    pub charset: String,
    pub preset: Option<String>,
    pub chars_file: Option<String>,
    pub strict: bool,
    pub json: bool,
    pub verbose: bool,
}

pub fn run(opts: BakeFontOptions) -> Result<u8, CliError> {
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
    let parsed_preset = opts
        .preset
        .as_deref()
        .map(mp_tools::font_charset::CharsetPreset::parse)
        .transpose()
        .map_err(CliError::validation)?;
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let file_chars = match opts.chars_file.as_deref() {
        Some(rel) => Some(
            mp_tools::font_charset::extract_chars_from_file(&cwd, rel)
                .map_err(CliError::validation)?,
        ),
        None => None,
    };
    let resolved_charset =
        mp_tools::font_charset::merge_charsets(parsed_preset, file_chars.as_deref(), &opts.charset)
            .map_err(CliError::validation)?;
    let options = mp_tools::FontBakeOptions {
        size: opts.size,
        px_range: opts.px_range,
        charset: resolved_charset,
    };
    let report = match mp_tools::bake_font(&opts.input, out, &options) {
        Ok(r) => r,
        Err(msg) => return fail_code(&opts, EXIT_ASSET, msg),
    };
    let total_bytes = sum_file_bytes(report.json_path.as_deref(), report.rgba_path.as_deref());
    if let Some(msg) = check_budgets(report.glyphs, total_bytes, opts.max_glyphs, opts.max_bytes) {
        return fail_budget(&opts, msg, report.glyphs, total_bytes);
    }
    if opts.strict && !report.missing.is_empty() {
        let missing: String = report.missing.iter().collect();
        let message = format!(
            "strict font bake failed: {} missing glyph(s): {missing:?}",
            report.missing.len()
        );
        if opts.json {
            print_json_with(
                &json!({
                    "ok": false,
                    "exit_code": EXIT_VALIDATION,
                    "error": message,
                    "missing": report.missing,
                }),
                opts.verbose,
            );
            return Ok(EXIT_VALIDATION);
        }
        return Err(CliError::validation(message));
    }
    if opts.json {
        print_json_with(
            &json!({
                "ok": true,
                "font_path": report.json_path.as_ref().map(|p| p.display().to_string()),
                "rgba_path": report.rgba_path.as_ref().map(|p| p.display().to_string()),
                "width": report.width,
                "height": report.height,
                "requested_chars": report.requested_chars,
                "glyphs": report.glyphs,
                "no_ink": report.no_ink,
                "missing": report.missing,
            }),
            opts.verbose,
        );
        return Ok(0);
    }
    if !report.missing.is_empty() {
        let missing: String = report.missing.iter().collect();
        eprintln!(
            "mp: WARNING — {} missing glyph(s) not present in font: {missing:?}",
            report.missing.len()
        );
    }
    println!(
        "baked {} glyphs into a {}x{} MSDF atlas",
        report.glyphs, report.width, report.height
    );
    for file in &report.files {
        println!("  {}", file.display());
    }
    Ok(0)
}

fn run_inspect(opts: &BakeFontOptions) -> Result<u8, CliError> {
    let report = match mp_tools::font_inspect::inspect_font_file(&opts.input) {
        Ok(r) => r,
        Err(msg) => return fail_code(opts, EXIT_ASSET, msg),
    };
    if let Some(msg) = check_budgets(
        report.glyph_count,
        report.total_bytes,
        opts.max_glyphs,
        opts.max_bytes,
    ) {
        return fail_budget(opts, msg, report.glyph_count, report.total_bytes);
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
            "glyph_count": report.glyph_count,
            "drawable_glyphs": report.drawable_glyphs,
            "size": report.size,
            "px_range": report.px_range,
            "codepoint_min": report.codepoint_min,
            "codepoint_max": report.codepoint_max,
            "bounds_ok": report.bounds_ok,
        });
        let encoded = serde_json::to_string(&payload)
            .map_err(|e| CliError::asset(format!("failed to serialize metadata: {e}")))?;
        if !opts.verbose && encoded.len() > MAX_INSPECT_JSON_BYTES {
            return fail_code(opts, EXIT_ASSET, "inspect JSON exceeds 8192 byte ceiling");
        }
        print_json_with(&payload, opts.verbose);
    } else {
        println!(
            "{} v{} ({} B) {}x{} glyphs={} px_range={} bounds_ok={} sha256={}",
            report.format,
            report.version,
            report.total_bytes,
            report.width,
            report.height,
            report.glyph_count,
            report.px_range,
            report.bounds_ok,
            &report.sha256[..12.min(report.sha256.len())]
        );
    }
    Ok(0)
}

fn check_budgets(
    glyph_count: usize,
    total_bytes: u64,
    max_glyphs: Option<usize>,
    max_bytes: Option<u64>,
) -> Option<String> {
    if let Some(limit) = max_glyphs
        && glyph_count > limit
    {
        return Some(format!(
            "glyph budget exceeded: {glyph_count} > max_glyphs {limit}"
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

fn sum_file_bytes(a: Option<&std::path::Path>, b: Option<&std::path::Path>) -> u64 {
    let size = |p: Option<&std::path::Path>| -> u64 {
        p.and_then(|path| std::fs::metadata(path).ok())
            .map_or(0, |m| m.len())
    };
    size(a) + size(b)
}

fn fail_code(opts: &BakeFontOptions, code: u8, msg: impl Into<String>) -> Result<u8, CliError> {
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
    opts: &BakeFontOptions,
    msg: String,
    glyph_count: usize,
    total_bytes: u64,
) -> Result<u8, CliError> {
    if opts.json {
        print_json_with(
            &json!({
                "ok": false,
                "exit_code": EXIT_DIVERGENCE,
                "error": msg,
                "glyph_count": glyph_count,
                "total_bytes": total_bytes,
                "max_glyphs": opts.max_glyphs,
                "max_bytes": opts.max_bytes,
            }),
            opts.verbose,
        );
        Ok(EXIT_DIVERGENCE)
    } else {
        let _ = EXIT_VALIDATION;
        Err(CliError::divergence(msg))
    }
}
