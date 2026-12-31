//! Web bundle manifest types, host options, and strict validation.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::backend::WebBackend;

/// Manifest format version understood by this host.
pub const MANIFEST_FORMAT: u32 = 1;
/// Manifest fetched by default, relative to the page base URL.
pub const DEFAULT_MANIFEST_PATH: &str = "mp_web.json";
/// Canvas element id used by the default HTML host.
pub const DEFAULT_CANVAS_ID: &str = "mindpalace-canvas";

const DEFAULT_SEED: u64 = 42;
const DEFAULT_MAX_TICKS_PER_FRAME: u32 = 4;
const DEFAULT_MAX_ASSETS: usize = 1024;
const DEFAULT_MAX_TOTAL_ASSET_BYTES: usize = 64 * 1024 * 1024;
const MAX_PROJECT_ID_BYTES: usize = 128;
const MAX_BUNDLE_PATH_BYTES: usize = 1024;

/// Host options shared by the browser start and fetch paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebOptions {
    /// Relative path of the manifest, encoded from the page base URL.
    pub manifest_path: String,
    /// DOM id of the canvas element used by the renderer host.
    pub canvas_id: String,
    /// Maximum fixed ticks processed in one animation frame.
    pub max_ticks_per_frame: u32,
    /// Maximum number of assets accepted in a bundle.
    pub max_assets: usize,
    /// Maximum combined UTF-8 path and payload bytes stored for assets.
    pub max_total_asset_bytes: usize,
    /// Requested browser rendering backend (`auto` defers to the manifest).
    pub backend: WebBackend,
}

impl Default for WebOptions {
    fn default() -> Self {
        Self {
            manifest_path: DEFAULT_MANIFEST_PATH.to_owned(),
            canvas_id: DEFAULT_CANVAS_ID.to_owned(),
            max_ticks_per_frame: DEFAULT_MAX_TICKS_PER_FRAME,
            max_assets: DEFAULT_MAX_ASSETS,
            max_total_asset_bytes: DEFAULT_MAX_TOTAL_ASSET_BYTES,
            backend: WebBackend::Auto,
        }
    }
}

fn default_seed() -> u64 {
    DEFAULT_SEED
}

/// Strict `mp_web.json` manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleManifest {
    /// Format.
    pub format: u32,
    /// Project identifier.
    pub project_id: String,
    /// Scene.
    pub scene: String,
    #[serde(default = "default_seed")]
    /// Seed.
    pub seed: u64,
    #[serde(default)]
    /// Whether scripting is enabled.
    pub scripting: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Script entry.
    pub script_entry: Option<String>,
    #[serde(default)]
    /// Whether ads is enabled.
    pub ads: bool,
    #[serde(default)]
    /// Whether billing is enabled.
    pub billing: bool,
    #[serde(default)]
    /// Whether play games is enabled.
    pub play_games: bool,
    #[serde(default)]
    /// Backend.
    pub backend: WebBackend,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    /// Optional per-frame fixed-tick cap overriding host defaults.
    pub max_ticks_per_frame: Option<u32>,
    #[serde(default)]
    /// Whether the host may catch up dropped fixed ticks on slow frames.
    pub catch_up: bool,
    /// Assets.
    pub assets: Vec<String>,
}

impl BundleManifest {
    /// Validate manifest format, project id, feature flags, paths, and caps.
    pub fn validate(&self, options: &WebOptions) -> Result<(), String> {
        if self.format != MANIFEST_FORMAT {
            return Err(format!(
                "unsupported manifest format {} (expected {MANIFEST_FORMAT})",
                self.format
            ));
        }
        validate_project_id(&self.project_id)?;
        for (field, enabled) in [
            ("ads", self.ads),
            ("billing", self.billing),
            ("play_games", self.play_games),
        ] {
            if enabled {
                return Err(format!(
                    "manifest field `{field}` is true, but the web host does not support it"
                ));
            }
        }
        if !self.scripting && self.script_entry.is_some() {
            return Err("manifest sets `script_entry` while `scripting` is false".to_owned());
        }
        if self.scripting {
            let entry = self
                .script_entry
                .as_deref()
                .ok_or_else(|| "manifest enables `scripting` without `script_entry`".to_owned())?;
            validate_bundle_path(entry).map_err(|error| format!("script_entry path: {error}"))?;
            if !entry.starts_with("scripts/") || !entry.ends_with(".luau") {
                return Err(format!(
                    "script_entry `{entry}` must live under scripts/ and end with .luau"
                ));
            }
        }
        if options.max_ticks_per_frame == 0 {
            return Err("WebOptions.max_ticks_per_frame must be at least 1".to_owned());
        }
        if self.max_ticks_per_frame == Some(0) {
            return Err("manifest max_ticks_per_frame must be at least 1".to_owned());
        }
        if options.backend != WebBackend::Auto
            && self.backend != WebBackend::Auto
            && options.backend != self.backend
        {
            return Err(format!(
                "browser backend conflict: options request `{}` but manifest requests `{}`",
                options.backend, self.backend
            ));
        }
        if self.assets.is_empty() {
            return Err("manifest assets must not be empty".to_owned());
        }
        if self.assets.len() > options.max_assets {
            return Err(format!(
                "manifest lists {} assets, above the limit of {}",
                self.assets.len(),
                options.max_assets
            ));
        }
        validate_bundle_path(&self.scene).map_err(|error| format!("scene path: {error}"))?;
        let mut seen = BTreeSet::new();
        let mut path_bytes = 0usize;
        for asset in &self.assets {
            validate_bundle_path(asset)
                .map_err(|error| format!("asset path {asset:?}: {error}"))?;
            if !seen.insert(asset.as_str()) {
                return Err(format!("duplicate asset path {asset:?}"));
            }
            path_bytes = path_bytes
                .checked_add(asset.len())
                .ok_or_else(|| "asset path byte budget overflow".to_owned())?;
        }
        if path_bytes > options.max_total_asset_bytes {
            return Err(format!(
                "asset paths total {path_bytes} bytes, above the limit of {}",
                options.max_total_asset_bytes
            ));
        }
        if !seen.contains(self.scene.as_str()) {
            return Err(format!(
                "manifest scene {:?} is not listed in assets",
                self.scene
            ));
        }
        if self.scripting
            && let Some(entry) = self.script_entry.as_deref()
            && !seen.contains(entry)
        {
            return Err(format!(
                "manifest script_entry {entry:?} is not listed in assets"
            ));
        }
        Ok(())
    }
}

fn validate_project_id(project_id: &str) -> Result<(), String> {
    if project_id.is_empty() || project_id.len() > MAX_PROJECT_ID_BYTES {
        return Err(format!(
            "project_id must be 1..={MAX_PROJECT_ID_BYTES} bytes"
        ));
    }
    if !project_id
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err(
            "project_id must contain only ASCII letters, digits, '.', '_' or '-'".to_owned(),
        );
    }
    Ok(())
}

/// Validate a relative, slash-separated bundle path safe for URL encoding.
pub fn validate_bundle_path(path: &str) -> Result<(), String> {
    if path.is_empty() {
        return Err("path is empty".to_owned());
    }
    if path.len() > MAX_BUNDLE_PATH_BYTES {
        return Err(format!("path is longer than {MAX_BUNDLE_PATH_BYTES} bytes"));
    }
    if path.starts_with('/') || path.starts_with('\\') {
        return Err("path must be relative".to_owned());
    }
    if path.contains('\\') {
        return Err("path must not contain backslashes".to_owned());
    }
    if path.contains(':') {
        return Err("path must not contain ':'".to_owned());
    }
    if path.contains('?') {
        return Err("path must not contain a query string".to_owned());
    }
    if path.contains('#') {
        return Err("path must not contain a fragment".to_owned());
    }
    if path.chars().any(char::is_control) {
        return Err("path must not contain control characters".to_owned());
    }
    for segment in path.split('/') {
        if segment.is_empty() {
            return Err("path must not contain empty segments".to_owned());
        }
        if segment == "." || segment == ".." {
            return Err("path must not contain traversal segments".to_owned());
        }
    }
    Ok(())
}

/// Map a staged bundle asset path to its logical runtime lookup key.
///
/// Assets compressed for web delivery with a trailing `.gz` suffix (such as
/// `assets/textures/art.atlas.rgba.gz`) are inflated during fetch and inserted
/// under their original logical key without `.gz`.
#[allow(dead_code)]
pub(crate) fn logical_asset_key(path: &str) -> &str {
    path.strip_suffix(".gz").unwrap_or(path)
}

#[cfg(test)]
#[path = "bundle_tests.rs"]
mod tests;
