//! Batch store screenshot specification parser and preset resolver.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

/// Maximum tick count allowed in a batch screenshot spec.
/// Kept in lockstep with `mp_runtime::MAX_SIM_TICKS` (verified by contract test).
pub const MAX_SHOT_TICKS: u64 = 1_000_000;

/// Maximum image dimension on either axis for a screenshot shot.
pub const MAX_SHOT_DIMENSION: u32 = 16_384;

/// Built-in Google Play Console screenshot and feature-graphic presets.
pub const STORE_PRESETS: &[(&str, u32, u32)] = &[
    ("play-phone-1080x1920", 1080, 1920),
    ("play-phone-1080x2340", 1080, 2340),
    ("play-tablet-7-1200x1920", 1200, 1920),
    ("play-tablet-10-1600x2560", 1600, 2560),
    ("play-feature-1024x500", 1024, 500),
];

/// Look up a named store preset's `(width, height)` dimensions.
pub fn resolve_preset(name: &str) -> Option<(u32, u32)> {
    STORE_PRESETS
        .iter()
        .find(|(preset, _, _)| *preset == name)
        .map(|(_, w, h)| (*w, *h))
}

/// Top-level JSON specification passed to `mp snap --shots <spec.json>`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShotsSpec {
    /// Output directory relative to the project root (created if missing).
    pub out_dir: String,
    /// Optional default scene path relative to the project root.
    #[serde(default)]
    pub scene: Option<String>,
    /// Optional default preset name applied to shots without explicit size/preset.
    #[serde(default)]
    pub preset: Option<String>,
    /// Optional default deterministic RNG seed.
    #[serde(default)]
    pub seed: Option<u64>,
    /// Optional default UTC date (`YYYY-MM-DD`).
    #[serde(default)]
    pub date: Option<String>,
    /// Optional default safe-area insets `[left, top, right, bottom]` in canvas units.
    #[serde(default)]
    pub safe_area: Option<[f32; 4]>,
    /// List of screenshot entries to render.
    pub shots: Vec<ShotEntry>,
}

/// One screenshot entry inside [`ShotsSpec`].
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShotEntry {
    /// Output file stem (no path separators; `.png` is appended automatically).
    pub name: String,
    /// Optional scene override relative to the project root.
    #[serde(default)]
    pub scene: Option<String>,
    /// Optional preset name override (see [`STORE_PRESETS`]).
    #[serde(default)]
    pub preset: Option<String>,
    /// Optional explicit output width in pixels (`1..=16384`).
    #[serde(default)]
    pub width: Option<u32>,
    /// Optional explicit output height in pixels (`1..=16384`).
    #[serde(default)]
    pub height: Option<u32>,
    /// Simulation tick to capture (`0..=MAX_SHOT_TICKS`).
    #[serde(default)]
    pub tick: u64,
    /// Optional deterministic RNG seed override.
    #[serde(default)]
    pub seed: Option<u64>,
    /// Optional UTC date override (`YYYY-MM-DD`).
    #[serde(default)]
    pub date: Option<String>,
    /// Optional recorded input script path relative to the project root.
    #[serde(default)]
    pub input: Option<String>,
    /// Optional safe-area insets override `[left, top, right, bottom]`.
    #[serde(default)]
    pub safe_area: Option<[f32; 4]>,
    /// Hide the styled UI overlay when rendering this shot.
    #[serde(default)]
    pub hide_ui: bool,
}

/// Fully validated, project-root-resolved shot ready for headless rendering.
#[derive(Clone, Debug)]
pub struct ResolvedShot {
    /// Name.
    pub name: String,
    /// Scene.
    pub scene: PathBuf,
    /// Out path.
    pub out_path: PathBuf,
    /// Width in pixels, or `None` to default to the scene canvas width.
    pub width: Option<u32>,
    /// Height in pixels, or `None` to default to the scene canvas height.
    pub height: Option<u32>,
    /// Tick.
    pub tick: u64,
    /// Seed.
    pub seed: Option<u64>,
    /// Date.
    pub date: Option<String>,
    /// Input.
    pub input: Option<PathBuf>,
    /// Safe area.
    pub safe_area: Option<[f32; 4]>,
    /// Whether hide ui is enabled.
    pub hide_ui: bool,
}

/// Validate and resolve a relative path strictly beneath `project_root`.
pub fn resolve_project_path(
    project_root: &Path,
    raw: &str,
    field: &str,
) -> Result<PathBuf, String> {
    if raw.is_empty() {
        return Err(format!("{field} must not be empty"));
    }
    let path = Path::new(raw);
    if path.is_absolute()
        || path.has_root()
        || raw.starts_with('/')
        || raw.starts_with('\\')
        || raw
            .split(['/', '\\'])
            .any(|part| part.get(..2).is_some_and(is_drive_prefix))
    {
        return Err(format!(
            "{field} must be relative to the project root: {raw}"
        ));
    }
    for component in path.components() {
        match component {
            Component::ParentDir | Component::Prefix(_) | Component::RootDir => {
                return Err(format!("{field} must not escape the project root: {raw}"));
            }
            Component::CurDir | Component::Normal(_) => {}
        }
    }
    Ok(project_root.join(path))
}

/// Whether `part` is a Windows drive prefix such as `C:`.
fn is_drive_prefix(part: &str) -> bool {
    let b = part.as_bytes();
    b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

fn validate_shot_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 80 {
        return Err(format!("shot name `{name}` must be 1..=80 characters"));
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!(
            "shot name `{name}` may only contain ASCII letters, digits, '-' or '_'"
        ));
    }
    Ok(())
}

fn validate_safe_area(insets: [f32; 4], field: &str) -> Result<[f32; 4], String> {
    for value in insets {
        if !value.is_finite() || value < 0.0 {
            return Err(format!(
                "{field} insets [left, top, right, bottom] must be finite and >= 0"
            ));
        }
    }
    Ok(insets)
}

/// Parse a JSON spec file and resolve every shot relative to `project_root`.
pub fn load_shots_spec(spec_path: &Path, project_root: &Path) -> Result<Vec<ResolvedShot>, String> {
    let raw = std::fs::read_to_string(spec_path)
        .map_err(|e| format!("could not read {}: {e}", spec_path.display()))?;
    parse_shots_spec(&raw, project_root)
}

/// Parse a JSON spec string and resolve every shot relative to `project_root`.
pub fn parse_shots_spec(json: &str, project_root: &Path) -> Result<Vec<ResolvedShot>, String> {
    let spec: ShotsSpec =
        serde_json::from_str(json).map_err(|e| format!("invalid shots spec JSON: {e}"))?;
    if spec.shots.is_empty() {
        return Err("shots spec must contain at least one shot".into());
    }
    let out_dir = resolve_project_path(project_root, &spec.out_dir, "out_dir")?;
    let default_safe_area = match spec.safe_area {
        Some(v) => Some(validate_safe_area(v, "safe_area")?),
        None => None,
    };
    let default_preset = match spec.preset.as_deref() {
        Some(name) => {
            Some(resolve_preset(name).ok_or_else(|| format!("unknown store preset `{name}`"))?)
        }
        None => None,
    };

    let mut seen = BTreeSet::new();
    let mut resolved = Vec::with_capacity(spec.shots.len());
    for entry in spec.shots {
        validate_shot_name(&entry.name)?;
        if !seen.insert(entry.name.clone()) {
            return Err(format!("duplicate shot name `{}`", entry.name));
        }
        if entry.tick > MAX_SHOT_TICKS {
            return Err(format!(
                "shot `{}` tick {} exceeds maximum {MAX_SHOT_TICKS}",
                entry.name, entry.tick
            ));
        }
        let scene_raw = entry
            .scene
            .as_deref()
            .or(spec.scene.as_deref())
            .ok_or_else(|| {
                format!(
                    "shot `{}` has no scene and spec has no default scene",
                    entry.name
                )
            })?;
        let scene = resolve_project_path(project_root, scene_raw, "scene")?;
        let preset_dims = match entry.preset.as_deref() {
            Some(name) => Some(
                resolve_preset(name)
                    .ok_or_else(|| format!("shot `{}` uses unknown preset `{name}`", entry.name))?,
            ),
            None => default_preset,
        };
        let (width, height) = match (entry.width, entry.height, preset_dims) {
            (Some(w), Some(h), _) => (Some(w), Some(h)),
            (Some(w), None, Some((_, h))) => (Some(w), Some(h)),
            (None, Some(h), Some((w, _))) => (Some(w), Some(h)),
            (None, None, Some((w, h))) => (Some(w), Some(h)),
            (None, None, None) => (None, None),
            _ => {
                return Err(format!(
                    "shot `{}` must specify a preset or both width and height",
                    entry.name
                ));
            }
        };
        if let (Some(w), Some(h)) = (width, height)
            && (!(1..=MAX_SHOT_DIMENSION).contains(&w) || !(1..=MAX_SHOT_DIMENSION).contains(&h))
        {
            return Err(format!(
                "shot `{}` size {w}x{h} is outside 1..={MAX_SHOT_DIMENSION}",
                entry.name
            ));
        }
        let input = match entry.input.as_deref() {
            Some(raw) => Some(resolve_project_path(project_root, raw, "input")?),
            None => None,
        };
        let safe_area = match entry.safe_area {
            Some(v) => Some(validate_safe_area(v, "safe_area")?),
            None => default_safe_area,
        };
        resolved.push(ResolvedShot {
            out_path: out_dir.join(format!("{}.png", entry.name)),
            name: entry.name,
            scene,
            width,
            height,
            tick: entry.tick,
            seed: entry.seed.or(spec.seed),
            date: entry.date.or_else(|| spec.date.clone()),
            input,
            safe_area,
            hide_ui: entry.hide_ui,
        });
    }
    Ok(resolved)
}

#[cfg(test)]
#[path = "shots_tests.rs"]
mod tests;
