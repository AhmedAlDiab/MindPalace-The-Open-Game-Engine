//! Resolve an existing `mp_web.json` or auto-generate one from `mindpalace.toml`.

use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use super::assets;
use super::error::{ErrorClass, Failure};

/// Resolved bundle manifest plus measured asset inventory metadata.
pub(crate) struct ResolvedWebManifest {
    pub(crate) manifest: mp_web::BundleManifest,
    pub(crate) assets: Vec<String>,
    pub(crate) asset_sizes: Vec<(String, u64)>,
    pub(crate) excluded_assets: usize,
    pub(crate) asset_bytes: u64,
    pub(crate) storage_bytes: u64,
    #[allow(dead_code)] // exposed for diagnostics and unit tests
    pub(crate) auto_generated: bool,
}

/// Honor an existing `mp_web.json` (validating every field and file) or
/// auto-generate a complete valid manifest from `mindpalace.toml` and project files.
#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_or_generate(
    root: &Path,
    out_name: &str,
    project_id: String,
    scene: &str,
    scene_bytes: u64,
    seed: u64,
    scripting: bool,
    script_entry: Option<String>,
    extra_scripts: Vec<(String, u64)>,
    web: &crate::manifest::WebSection,
) -> Result<ResolvedWebManifest, Failure> {
    let manifest_path = root.join(mp_web::DEFAULT_MANIFEST_PATH);
    match fs::symlink_metadata(&manifest_path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(Failure::new(
                    ErrorClass::Project,
                    format!("{} must be a regular file", manifest_path.display()),
                ));
            }
            load_existing(root, &manifest_path, out_name)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => generate_manifest(
            root,
            out_name,
            project_id,
            scene,
            scene_bytes,
            seed,
            scripting,
            script_entry,
            extra_scripts,
            web,
        ),
        Err(error) => Err(Failure::new(
            ErrorClass::Project,
            format!("could not inspect {}: {error}", manifest_path.display()),
        )),
    }
}

fn load_existing(
    root: &Path,
    manifest_path: &Path,
    out_name: &str,
) -> Result<ResolvedWebManifest, Failure> {
    let raw = fs::read_to_string(manifest_path).map_err(|error| {
        Failure::new(
            ErrorClass::Project,
            format!("could not read {}: {error}", manifest_path.display()),
        )
    })?;
    let manifest: mp_web::BundleManifest = serde_json::from_str(&raw).map_err(|error| {
        Failure::new(
            ErrorClass::Project,
            format!("invalid {}: {error}", manifest_path.display()),
        )
    })?;
    let options = mp_web::WebOptions::default();
    if let Err(error) = manifest.validate(&options) {
        return Err(Failure::new(
            classify_manifest_error(&error),
            format!("existing mp_web.json is invalid: {error}"),
        ));
    }
    let mut asset_bytes = 0u64;
    let mut storage_bytes = 0u64;
    let mut asset_sizes = Vec::with_capacity(manifest.assets.len());
    let mut lower_seen = BTreeSet::new();
    for asset in &manifest.assets {
        if assets::is_reserved(asset, out_name) {
            return Err(Failure::new(
                ErrorClass::Paths,
                format!("mp_web.json asset `{asset}` collides with a reserved bundle file"),
            ));
        }
        if !lower_seen.insert(asset.to_ascii_lowercase()) {
            return Err(Failure::new(
                ErrorClass::Paths,
                format!("mp_web.json has case-insensitive duplicate asset `{asset}`"),
            ));
        }
        let full = super::fs_walk::join_segments(root, asset);
        let meta = fs::symlink_metadata(&full).map_err(|error| {
            Failure::new(
                ErrorClass::Assets,
                format!("mp_web.json asset `{asset}` is missing: {error}"),
            )
        })?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(Failure::new(
                ErrorClass::Assets,
                format!("mp_web.json asset `{asset}` must be a regular non-symlink file"),
            ));
        }
        if asset.to_ascii_lowercase().ends_with(".luau") && manifest.scripting {
            let src = fs::read_to_string(&full)
                .map_err(|e| Failure::new(ErrorClass::Project, format!("read `{asset}`: {e}")))?;
            if let Some(diag) = mp_script::check_script_source(asset, &src)
                .into_iter()
                .next()
            {
                return Err(Failure::new(
                    ErrorClass::Project,
                    format!(
                        "script check failed at {}:{}: {}: {}",
                        diag.file, diag.line, diag.code, diag.message
                    ),
                ));
            }
        }
        asset_sizes.push((asset.clone(), meta.len()));
        accumulate_bytes(asset, meta.len(), &mut asset_bytes, &mut storage_bytes)?;
    }
    check_storage_limit(storage_bytes, options.max_total_asset_bytes)?;
    Ok(ResolvedWebManifest {
        assets: manifest.assets.clone(),
        asset_sizes,
        excluded_assets: 0,
        asset_bytes,
        storage_bytes,
        manifest,
        auto_generated: false,
    })
}

#[allow(clippy::too_many_arguments)]
fn generate_manifest(
    root: &Path,
    out_name: &str,
    project_id: String,
    scene: &str,
    scene_bytes: u64,
    seed: u64,
    scripting: bool,
    script_entry: Option<String>,
    extra_scripts: Vec<(String, u64)>,
    web: &crate::manifest::WebSection,
) -> Result<ResolvedWebManifest, Failure> {
    let mut inv = assets::inventory(root, out_name, scene, scene_bytes, web)?;
    let mut combined: BTreeSet<String> = inv.assets.into_iter().collect();
    let mut sizes_map: std::collections::BTreeMap<String, u64> =
        inv.asset_sizes.into_iter().collect();
    for (script, bytes) in extra_scripts {
        if combined.insert(script.clone()) {
            sizes_map.insert(script.clone(), bytes);
            accumulate_bytes(&script, bytes, &mut inv.asset_bytes, &mut inv.storage_bytes)?;
        }
    }
    let options = mp_web::WebOptions::default();
    if combined.len() > options.max_assets {
        return Err(Failure::new(
            ErrorClass::Assets,
            format!(
                "web bundle lists {} assets, above the limit of {}",
                combined.len(),
                options.max_assets
            ),
        ));
    }
    check_storage_limit(inv.storage_bytes, options.max_total_asset_bytes)?;
    let assets: Vec<String> = combined.into_iter().collect();
    let manifest = mp_web::BundleManifest {
        format: mp_web::MANIFEST_FORMAT,
        project_id,
        scene: scene.to_owned(),
        seed,
        scripting,
        script_entry,
        ads: false,
        billing: false,
        play_games: false,
        backend: mp_web::WebBackend::Auto,
        max_ticks_per_frame: web.max_ticks_per_frame,
        catch_up: web.catch_up,
        assets: assets.clone(),
    };
    if let Err(error) = manifest.validate(&options) {
        return Err(Failure::new(
            classify_manifest_error(&error),
            format!("generated web manifest is invalid: {error}"),
        ));
    }
    Ok(ResolvedWebManifest {
        manifest,
        assets,
        asset_sizes: sizes_map.into_iter().collect(),
        excluded_assets: inv.excluded_assets,
        asset_bytes: inv.asset_bytes,
        storage_bytes: inv.storage_bytes,
        auto_generated: true,
    })
}

fn accumulate_bytes(
    path: &str,
    size: u64,
    asset_bytes: &mut u64,
    storage_bytes: &mut u64,
) -> Result<(), Failure> {
    *asset_bytes = asset_bytes
        .checked_add(size)
        .ok_or_else(|| Failure::new(ErrorClass::Assets, "asset payload byte count overflowed"))?;
    let path_bytes = u64::try_from(path.len())
        .map_err(|_| Failure::new(ErrorClass::Assets, "asset path byte length overflowed"))?;
    let entry = path_bytes
        .checked_add(size)
        .ok_or_else(|| Failure::new(ErrorClass::Assets, format!("asset `{path}` overflowed")))?;
    *storage_bytes = storage_bytes
        .checked_add(entry)
        .ok_or_else(|| Failure::new(ErrorClass::Assets, "asset storage byte count overflowed"))?;
    Ok(())
}

fn check_storage_limit(storage_bytes: u64, limit: usize) -> Result<(), Failure> {
    let max_bytes = u64::try_from(limit).unwrap_or(u64::MAX);
    if storage_bytes > max_bytes {
        return Err(Failure::new(
            ErrorClass::Assets,
            format!(
                "web bundle assets need {storage_bytes} bytes, above the limit of {limit} bytes"
            ),
        ));
    }
    Ok(())
}

fn classify_manifest_error(error: &str) -> ErrorClass {
    if error.contains("project_id")
        || error.contains("scene")
        || error.contains("ads")
        || error.contains("billing")
        || error.contains("play_games")
        || error.contains("scripting")
        || error.contains("script_entry")
    {
        ErrorClass::Project
    } else {
        ErrorClass::Assets
    }
}

#[cfg(test)]
#[path = "manifest_gen_tests.rs"]
mod tests;
