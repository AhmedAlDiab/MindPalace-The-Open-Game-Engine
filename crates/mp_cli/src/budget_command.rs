//! `mp budget`: project asset-size and preset ceiling auditor.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use clap::ValueEnum;
use serde_json::json;

use crate::{CliError, EXIT_DIVERGENCE, print_json_with};

/// Maximum allowed JSON payload size for `mp budget --json`.
pub(crate) const MAX_BUDGET_JSON_BYTES: usize = 16_384;

/// Built-in total-byte ceilings for common MindPalace shipping targets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub(crate) enum BudgetPreset {
    /// Custom ceiling provided via `--max-bytes`.
    Custom,
    /// Playable ad ceiling (`5 MiB`).
    Playable,
    /// Standard web build ceiling (`15 MiB`).
    #[default]
    Web,
    /// Android APK/AAB asset ceiling (`25 MiB`).
    Android,
}

impl BudgetPreset {
    /// Canonical lowercase identifier.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Custom => "custom",
            Self::Playable => "playable",
            Self::Web => "web",
            Self::Android => "android",
        }
    }

    /// Default total-byte ceiling for this preset.
    pub(crate) const fn default_max_bytes(self) -> Option<u64> {
        match self {
            Self::Custom => None,
            Self::Playable => Some(5 * 1024 * 1024),
            Self::Web => Some(15 * 1024 * 1024),
            Self::Android => Some(25 * 1024 * 1024),
        }
    }
}

/// Options for `mp budget`.
pub(crate) struct BudgetOptions<'a> {
    pub(crate) dir: &'a Path,
    pub(crate) preset: BudgetPreset,
    pub(crate) max_bytes: Option<u64>,
    pub(crate) top: usize,
    pub(crate) json_output: bool,
    pub(crate) verbose: bool,
}

/// Directories skipped when auditing shippable project content.
const SKIP_DIRS: &[&str] = &[".git", ".mp", "target", "dist", "node_modules", "docs"];

/// Execute `mp budget [project_dir]`.
pub(crate) fn run(opts: BudgetOptions<'_>) -> Result<u8, CliError> {
    if !opts.dir.is_dir() {
        return Err(CliError::asset(format!(
            "project directory does not exist or is not a directory: {}",
            opts.dir.display()
        )));
    }
    let root = std::fs::canonicalize(opts.dir).map_err(|error| {
        CliError::asset(format!(
            "could not resolve project directory {}: {error}",
            opts.dir.display()
        ))
    })?;
    let max_bytes = opts
        .max_bytes
        .or_else(|| opts.preset.default_max_bytes())
        .ok_or_else(|| {
            CliError::asset("--preset custom requires an explicit --max-bytes <N> ceiling")
        })?;
    let top = opts.top.clamp(1, 50);

    let mut categories: BTreeMap<&'static str, u64> = BTreeMap::from([
        ("scenes", 0),
        ("scripts", 0),
        ("textures", 0),
        ("audio", 0),
        ("fonts", 0),
        ("meshes", 0),
        ("other", 0),
    ]);
    let mut files: Vec<(String, u64, &'static str)> = Vec::new();
    let mut total_bytes: u64 = 0;

    walk_dir(&root, &root, &mut categories, &mut files, &mut total_bytes)?;

    files.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let file_count = files.len();
    let largest_files: Vec<serde_json::Value> = files
        .into_iter()
        .take(top)
        .map(|(path, bytes, category)| {
            json!({
                "path": path,
                "bytes": bytes,
                "category": category,
            })
        })
        .collect();

    let over_budget = total_bytes > max_bytes;
    let headroom_bytes = max_bytes as i128 - total_bytes as i128;
    let mut report = json!({
        "ok": !over_budget,
        "preset": opts.preset.as_str(),
        "total_bytes": total_bytes,
        "max_bytes": max_bytes,
        "headroom_bytes": headroom_bytes as i64,
        "over_budget": over_budget,
        "file_count": file_count,
        "categories": {
            "scenes": categories["scenes"],
            "scripts": categories["scripts"],
            "textures": categories["textures"],
            "audio": categories["audio"],
            "fonts": categories["fonts"],
            "meshes": categories["meshes"],
            "other": categories["other"],
        },
        "largest_files": largest_files,
    });
    if over_budget {
        crate::failure_fields(&mut report, EXIT_DIVERGENCE, "project exceeds byte budget");
    }

    if opts.json_output {
        let serialized = serde_json::to_string(&report).map_err(|error| {
            CliError::asset(format!("failed to serialize budget JSON: {error}"))
        })?;
        if serialized.len() > MAX_BUDGET_JSON_BYTES {
            return Err(CliError::asset(format!(
                "budget JSON payload {} B exceeds {MAX_BUDGET_JSON_BYTES} B ceiling",
                serialized.len()
            )));
        }
        print_json_with(&report, opts.verbose);
    } else {
        println!(
            "preset={} total={} max={} headroom={} over_budget={} files={file_count}",
            opts.preset.as_str(),
            total_bytes,
            max_bytes,
            headroom_bytes,
            over_budget
        );
    }

    Ok(if over_budget { EXIT_DIVERGENCE } else { 0 })
}

fn walk_dir(
    root: &Path,
    dir: &Path,
    categories: &mut BTreeMap<&'static str, u64>,
    files: &mut Vec<(String, u64, &'static str)>,
    total_bytes: &mut u64,
) -> Result<(), CliError> {
    let entries = std::fs::read_dir(dir).map_err(|error| {
        CliError::asset(format!(
            "could not read directory {}: {error}",
            dir.display()
        ))
    })?;
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| {
            CliError::asset(format!(
                "could not read directory entry in {}: {error}",
                dir.display()
            ))
        })?;
        paths.push(entry.path());
    }
    paths.sort();

    for path in paths {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            let Ok(target) = std::fs::canonicalize(&path) else {
                continue;
            };
            if !target.starts_with(root) {
                continue;
            }
            if target.is_dir() {
                continue;
            }
        }
        if meta.is_dir() {
            if SKIP_DIRS.contains(&name) {
                continue;
            }
            walk_dir(root, &path, categories, files, total_bytes)?;
        } else if meta.is_file() {
            let canonical = match std::fs::canonicalize(&path) {
                Ok(c) if c.starts_with(root) => c,
                _ => continue,
            };
            let rel = match canonical.strip_prefix(root) {
                Ok(r) => r.to_string_lossy().replace('\\', "/"),
                Err(_) => continue,
            };
            let bytes = meta.len();
            let category = classify_file(&rel);
            *total_bytes = total_bytes.saturating_add(bytes);
            if let Some(slot) = categories.get_mut(category) {
                *slot = slot.saturating_add(bytes);
            }
            files.push((rel, bytes, category));
        }
    }
    Ok(())
}

fn classify_file(rel_posix: &str) -> &'static str {
    let lower = rel_posix.to_ascii_lowercase();
    if lower.ends_with(".scene.json")
        || lower.ends_with(".scene3d.json")
        || (lower.starts_with("scenes/") && lower.ends_with(".json"))
    {
        return "scenes";
    }
    if lower.ends_with(".msdf.rgba") || lower.ends_with(".msdf.json") {
        return "fonts";
    }
    let ext = lower
        .rsplit('.')
        .next()
        .filter(|e| e.len() < lower.len())
        .unwrap_or("");
    match ext {
        "luau" | "lua" | "rs" => "scripts",
        "png" | "jpg" | "jpeg" | "webp" | "ktx2" | "bmp" | "tga" => "textures",
        "wav" | "ogg" | "mp3" | "flac" => "audio",
        "ttf" | "otf" | "woff" | "woff2" | "fnt" => "fonts",
        "glb" | "gltf" | "mpm" | "mpm1" | "mpm2" | "obj" => "meshes",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_msdf_font_assets_under_fonts() {
        assert_eq!(classify_file("assets/ui.msdf.rgba"), "fonts");
        assert_eq!(classify_file("assets/ui.msdf.json"), "fonts");
        assert_eq!(classify_file("assets/ui.atlas.json"), "other");
    }
}
