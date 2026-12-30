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
const SKIP_DIRS: &[&str] = &[
    ".git",
    ".mp",
    ".gradle",
    "target",
    "dist",
    "node_modules",
    "docs",
];
const SKIP_REL_DIRS: &[&str] = &["android/app/build", "android/.gradle"];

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

    let ignore_rules = load_ignore_rules(&root);
    let mut excluded_by_ignore: usize = 0;

    walk_dir(
        &root,
        &root,
        &ignore_rules,
        &mut excluded_by_ignore,
        &mut categories,
        &mut files,
        &mut total_bytes,
    )?;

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
    let headroom_bytes =
        (max_bytes as i128 - total_bytes as i128).clamp(i64::MIN as i128, i64::MAX as i128) as i64;
    let mut report = json!({
        "ok": !over_budget,
        "preset": opts.preset.as_str(),
        "total_bytes": total_bytes,
        "max_bytes": max_bytes,
        "headroom_bytes": headroom_bytes,
        "over_budget": over_budget,
        "file_count": file_count,
        "excluded_by_ignore": excluded_by_ignore,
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

fn load_ignore_rules(root: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(root.join(".mpbudgetignore")) else {
        return Vec::new();
    };
    parse_ignore_rules(&text)
}

fn parse_ignore_rules(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            line.replace('\\', "/")
                .trim_start_matches("./")
                .trim_start_matches('/')
                .to_owned()
        })
        .filter(|rule| !rule.is_empty())
        .collect()
}

fn is_ignored(rel_posix: &str, is_dir: bool, rules: &[String]) -> bool {
    let rel = rel_posix.trim_end_matches('/');
    let rel_lower = rel.to_ascii_lowercase();
    for rule in rules {
        if let Some(ext) = rule.strip_prefix("*.") {
            if !is_dir && rel_lower.ends_with(&format!(".{}", ext.to_ascii_lowercase())) {
                return true;
            }
            continue;
        }
        let pat = rule.trim_end_matches('/');
        if rel == pat || rel.starts_with(&format!("{pat}/")) {
            return true;
        }
    }
    false
}

fn walk_dir(
    root: &Path,
    dir: &Path,
    ignore_rules: &[String],
    excluded_by_ignore: &mut usize,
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
        let mut meta = match std::fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            let Ok(target) = std::fs::canonicalize(&path) else {
                continue;
            };
            if !target.starts_with(root) || target.is_dir() {
                continue;
            }
            meta = match std::fs::metadata(&path) {
                Ok(m) => m,
                Err(_) => continue,
            };
        }
        if meta.is_dir() {
            if SKIP_DIRS.contains(&name) {
                continue;
            }
            if let Ok(rel_dir) = path.strip_prefix(root) {
                let rel_posix = rel_dir.to_string_lossy().replace('\\', "/");
                if SKIP_REL_DIRS.contains(&rel_posix.as_str()) {
                    continue;
                }
                if !ignore_rules.is_empty() && is_ignored(&rel_posix, true, ignore_rules) {
                    *excluded_by_ignore = excluded_by_ignore.saturating_add(1);
                    continue;
                }
            }
            walk_dir(
                root,
                &path,
                ignore_rules,
                excluded_by_ignore,
                categories,
                files,
                total_bytes,
            )?;
        } else if meta.is_file() {
            let canonical = match std::fs::canonicalize(&path) {
                Ok(c) if c.starts_with(root) => c,
                _ => continue,
            };
            let rel = match canonical.strip_prefix(root) {
                Ok(r) => r.to_string_lossy().replace('\\', "/"),
                Err(_) => continue,
            };
            if is_ignored(&rel, false, ignore_rules) {
                *excluded_by_ignore = excluded_by_ignore.saturating_add(1);
                continue;
            }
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

    #[test]
    fn budget_ignore_excludes_prefixes_exact_paths_and_suffixes() {
        let rules = parse_ignore_rules("# comment\nart_source/\n*.psd\nscratch/tmp.bin\n");
        assert!(is_ignored("art_source/hero.png", false, &rules));
        assert!(is_ignored("art_source", true, &rules));
        assert!(is_ignored("assets/bg.PSD", false, &rules));
        assert!(is_ignored("scratch/tmp.bin", false, &rules));
        assert!(!is_ignored("assets/bg.png", false, &rules));
    }
}
