//! Pure-Rust visual PNG comparator and diff image generator for `mp diff`.

use std::fs::File;
use std::path::Path;

use mp_tools::png_ops::{PngImage, read_png};
use serde_json::json;

use crate::{CliError, EXIT_DIVERGENCE, print_json_with};

/// Maximum allowed JSON payload size for `mp diff --json`.
pub(crate) const MAX_DIFF_JSON_BYTES: usize = 8_192;

/// PNG file signature bytes.
const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Options for visual PNG diffing.
pub(crate) struct DiffPngOptions<'a> {
    pub(crate) baseline: &'a Path,
    pub(crate) candidate: &'a Path,
    pub(crate) out: Option<&'a Path>,
    pub(crate) threshold: u8,
    pub(crate) max_diff_pct: Option<f64>,
    pub(crate) json_output: bool,
    pub(crate) verbose: bool,
}

/// Returns `true` when `a` or `b` looks like a PNG file (extension or magic bytes).
pub(crate) fn looks_like_png(a: &Path, b: &Path) -> bool {
    is_png_path(a) || is_png_path(b)
}

fn is_png_path(path: &Path) -> bool {
    if path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
    {
        return true;
    }
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut header = [0u8; 8];
    use std::io::Read;
    file.read_exact(&mut header).is_ok() && &header == PNG_MAGIC
}

/// Execute visual PNG diffing for `mp diff <baseline_png> <candidate_png>`.
pub(crate) fn run(opts: DiffPngOptions<'_>) -> Result<u8, CliError> {
    if let Some(pct) = opts.max_diff_pct
        && (!pct.is_finite() || !(0.0..=100.0).contains(&pct))
    {
        return Err(CliError::asset(format!(
            "--max-diff-pct must be between 0.0 and 100.0, got {pct}"
        )));
    }
    let baseline = read_png(opts.baseline).map_err(CliError::asset)?;
    let candidate = read_png(opts.candidate).map_err(CliError::asset)?;

    if baseline.width != candidate.width || baseline.height != candidate.height {
        let mut report = json!({
            "ok": false,
            "identical": false,
            "width": baseline.width,
            "height": baseline.height,
            "candidate_width": candidate.width,
            "candidate_height": candidate.height,
            "dimension_mismatch": true,
            "threshold": opts.threshold,
            "total_pixels": u64::from(baseline.width) * u64::from(baseline.height),
            "changed_pixels": 0u64,
            "changed_pct": 0.0,
            "max_channel_delta": 0u8,
            "changed_bbox": null,
            "diff_out": null,
        });
        crate::failure_fields(&mut report, EXIT_DIVERGENCE, "PNG dimensions differ");
        if opts.json_output {
            print_json_with(&report, opts.verbose);
        } else {
            println!(
                "dimension mismatch: {}x{} vs {}x{}",
                baseline.width, baseline.height, candidate.width, candidate.height
            );
        }
        return Ok(EXIT_DIVERGENCE);
    }

    let width = baseline.width;
    let height = baseline.height;
    let total_pixels = u64::from(width) * u64::from(height);
    let mut changed_pixels = 0u64;
    let mut max_channel_delta = 0u8;
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0u32;
    let mut max_y = 0u32;

    for y in 0..height {
        let row_off = (y as usize) * (width as usize) * 4;
        for x in 0..width {
            let i = row_off + (x as usize) * 4;
            let dr = baseline.rgba[i].abs_diff(candidate.rgba[i]);
            let dg = baseline.rgba[i + 1].abs_diff(candidate.rgba[i + 1]);
            let db = baseline.rgba[i + 2].abs_diff(candidate.rgba[i + 2]);
            let da = baseline.rgba[i + 3].abs_diff(candidate.rgba[i + 3]);
            let delta = dr.max(dg).max(db).max(da);
            if delta > max_channel_delta {
                max_channel_delta = delta;
            }
            if delta > opts.threshold {
                changed_pixels += 1;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }

    let changed_pct = if total_pixels == 0 {
        0.0
    } else {
        ((changed_pixels as f64 * 100.0 / total_pixels as f64) * 10_000.0).round() / 10_000.0
    };
    let changed_bbox =
        (changed_pixels > 0).then(|| [min_x, min_y, max_x - min_x + 1, max_y - min_y + 1]);
    let identical = changed_pixels == 0;
    let failed = match opts.max_diff_pct {
        Some(max_pct) => changed_pct > max_pct,
        None => !identical,
    };

    let diff_out = if let Some(out_path) = opts.out {
        write_diff_png(
            &baseline,
            &candidate,
            opts.threshold,
            changed_bbox,
            out_path,
        )?;
        Some(out_path.to_string_lossy().replace('\\', "/"))
    } else {
        None
    };

    let mut report = json!({
        "ok": !failed,
        "identical": identical,
        "width": width,
        "height": height,
        "dimension_mismatch": false,
        "threshold": opts.threshold,
        "total_pixels": total_pixels,
        "changed_pixels": changed_pixels,
        "changed_pct": changed_pct,
        "max_channel_delta": max_channel_delta,
        "changed_bbox": changed_bbox,
        "diff_out": diff_out,
    });
    if failed {
        crate::failure_fields(&mut report, EXIT_DIVERGENCE, "PNG images differ");
    }

    if opts.json_output {
        let serialized = serde_json::to_string(&report)
            .map_err(|error| CliError::asset(format!("failed to serialize diff JSON: {error}")))?;
        if serialized.len() > MAX_DIFF_JSON_BYTES {
            return Err(CliError::asset(format!(
                "diff JSON payload {} B exceeds {MAX_DIFF_JSON_BYTES} B ceiling",
                serialized.len()
            )));
        }
        print_json_with(&report, opts.verbose);
    } else {
        println!(
            "identical={identical} changed={changed_pixels}/{total_pixels} ({changed_pct}%) max_delta={max_channel_delta}"
        );
    }

    Ok(if failed { EXIT_DIVERGENCE } else { 0 })
}

fn write_diff_png(
    baseline: &PngImage,
    candidate: &PngImage,
    threshold: u8,
    bbox: Option<[u32; 4]>,
    out_path: &Path,
) -> Result<(), CliError> {
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|error| {
            CliError::asset(format!(
                "could not create diff output dir {}: {error}",
                parent.display()
            ))
        })?;
    }
    let width = baseline.width;
    let height = baseline.height;
    let mut out = vec![0u8; (width as usize) * (height as usize) * 4];
    for y in 0..height {
        let row_off = (y as usize) * (width as usize) * 4;
        for x in 0..width {
            let i = row_off + (x as usize) * 4;
            let dr = baseline.rgba[i].abs_diff(candidate.rgba[i]);
            let dg = baseline.rgba[i + 1].abs_diff(candidate.rgba[i + 1]);
            let db = baseline.rgba[i + 2].abs_diff(candidate.rgba[i + 2]);
            let da = baseline.rgba[i + 3].abs_diff(candidate.rgba[i + 3]);
            if dr.max(dg).max(db).max(da) > threshold {
                out[i] = 255;
                out[i + 1] = 0;
                out[i + 2] = 128;
                out[i + 3] = 255;
            } else {
                let luma = (u32::from(baseline.rgba[i]) * 77
                    + u32::from(baseline.rgba[i + 1]) * 150
                    + u32::from(baseline.rgba[i + 2]) * 29)
                    >> 8;
                let dimmed = (luma / 2) as u8;
                out[i] = dimmed;
                out[i + 1] = dimmed;
                out[i + 2] = dimmed;
                out[i + 3] = 255;
            }
        }
    }

    if let Some([bx, by, bw, bh]) = bbox {
        let x1 = bx.saturating_add(bw.saturating_sub(1)).min(width - 1);
        let y1 = by.saturating_add(bh.saturating_sub(1)).min(height - 1);
        for x in bx..=x1 {
            set_cyan(&mut out, width, x, by);
            set_cyan(&mut out, width, x, y1);
        }
        for y in by..=y1 {
            set_cyan(&mut out, width, bx, y);
            set_cyan(&mut out, width, x1, y);
        }
    }

    mp_tools::write_png(out_path, width, height, &out).map_err(|error| {
        CliError::asset(format!(
            "could not write diff PNG {}: {error}",
            out_path.display()
        ))
    })
}

fn set_cyan(buf: &mut [u8], width: u32, x: u32, y: u32) {
    let i = ((y as usize) * (width as usize) + (x as usize)) * 4;
    buf[i] = 0;
    buf[i + 1] = 255;
    buf[i + 2] = 255;
    buf[i + 3] = 255;
}
