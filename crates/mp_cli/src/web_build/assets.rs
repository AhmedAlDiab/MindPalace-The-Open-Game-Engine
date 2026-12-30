//! Asset inventory and reserved-name validation for web bundles.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use super::error::{ErrorClass, Failure};

pub(crate) struct Inventory {
    pub(crate) assets: Vec<String>,
    pub(crate) asset_sizes: Vec<(String, u64)>,
    pub(crate) excluded_assets: usize,
    pub(crate) asset_bytes: u64,
    pub(crate) storage_bytes: u64,
}

pub(crate) fn is_reserved(path: &str, out_name: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let manifest_lower = mp_web::DEFAULT_MANIFEST_PATH.to_ascii_lowercase();
    let out_lower = out_name.to_ascii_lowercase();
    lower == "index.html"
        || lower == manifest_lower
        || lower.strip_suffix(".js") == Some(out_lower.as_str())
        || lower.strip_suffix("_bg.wasm") == Some(out_lower.as_str())
}

pub(crate) fn inventory(
    root: &Path,
    out_name: &str,
    scene: &str,
    scene_bytes: u64,
    web: &crate::manifest::WebSection,
) -> Result<Inventory, Failure> {
    let mut files = BTreeMap::new();
    let mut lower_seen = BTreeMap::<String, String>::new();
    let assets_dir = root.join("assets");
    walk_optional_dir(&assets_dir, "assets", out_name, &mut files, &mut lower_seen)?;
    let scenes_dir = root.join("scenes");
    walk_optional_dir(&scenes_dir, "scenes", out_name, &mut files, &mut lower_seen)?;
    if is_reserved(scene, out_name) {
        return Err(Failure::new(
            ErrorClass::Paths,
            format!("main scene path `{scene}` is a reserved web bundle file name"),
        ));
    }
    if let Err(error) = mp_web::validate_bundle_path(scene) {
        return Err(Failure::new(
            ErrorClass::Assets,
            format!("main scene path `{scene}` is not a valid bundle path: {error}"),
        ));
    }
    let scene_lower = scene.to_ascii_lowercase();
    if let Some(existing) = lower_seen.get(&scene_lower)
        && existing != scene
    {
        return Err(Failure::new(
            ErrorClass::Paths,
            format!("case-insensitive path collision between `{existing}` and `{scene}`"),
        ));
    }
    lower_seen.insert(scene_lower, scene.to_owned());
    files.insert(scene.to_owned(), scene_bytes);

    let excluded_assets = super::asset_filter::prune_assets(&mut files, scene, web);

    let options = mp_web::WebOptions::default();
    if files.len() > options.max_assets {
        return Err(Failure::new(
            ErrorClass::Assets,
            format!(
                "web bundle lists {} assets, above the limit of {}",
                files.len(),
                options.max_assets
            ),
        ));
    }
    let mut asset_bytes = 0u64;
    let mut storage_bytes = 0u64;
    for (path, size) in &files {
        asset_bytes = asset_bytes.checked_add(*size).ok_or_else(|| {
            Failure::new(ErrorClass::Assets, "asset payload byte count overflowed")
        })?;
        let path_bytes = u64::try_from(path.len())
            .map_err(|_| Failure::new(ErrorClass::Assets, "asset path byte length overflowed"))?;
        let entry = path_bytes.checked_add(*size).ok_or_else(|| {
            Failure::new(
                ErrorClass::Assets,
                format!("asset `{path}` storage size overflowed"),
            )
        })?;
        storage_bytes = storage_bytes.checked_add(entry).ok_or_else(|| {
            Failure::new(ErrorClass::Assets, "asset storage byte count overflowed")
        })?;
    }
    let max_bytes = u64::try_from(options.max_total_asset_bytes).unwrap_or(u64::MAX);
    if storage_bytes > max_bytes {
        return Err(Failure::new(
            ErrorClass::Assets,
            format!(
                "web bundle assets need {storage_bytes} bytes (paths + payload), above the limit of {} bytes",
                options.max_total_asset_bytes
            ),
        ));
    }
    let asset_sizes: Vec<(String, u64)> = files.iter().map(|(k, v)| (k.clone(), *v)).collect();
    Ok(Inventory {
        assets: files.into_keys().collect(),
        asset_sizes,
        excluded_assets,
        asset_bytes,
        storage_bytes,
    })
}

fn walk_optional_dir(
    dir: &Path,
    label: &str,
    out_name: &str,
    files: &mut BTreeMap<String, u64>,
    lower_seen: &mut BTreeMap<String, String>,
) -> Result<(), Failure> {
    match fs::symlink_metadata(dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(Failure::new(
                    ErrorClass::Assets,
                    format!("{label} directory {} must not be a symlink", dir.display()),
                ));
            }
            if !meta.is_dir() {
                return Err(Failure::new(
                    ErrorClass::Assets,
                    format!("{} must be a directory", dir.display()),
                ));
            }
            walk(dir, label, out_name, 0, files, lower_seen)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(Failure::new(
            ErrorClass::Assets,
            format!("could not inspect {}: {error}", dir.display()),
        )),
    }
}

fn walk(
    dir: &Path,
    relative: &str,
    out_name: &str,
    depth: usize,
    files: &mut BTreeMap<String, u64>,
    lower_seen: &mut BTreeMap<String, String>,
) -> Result<(), Failure> {
    if depth >= super::fs_walk::MAX_WALK_DEPTH {
        return Err(Failure::new(
            ErrorClass::Assets,
            format!(
                "asset directory nesting exceeds maximum depth ({}) at {}",
                super::fs_walk::MAX_WALK_DEPTH,
                dir.display()
            ),
        ));
    }
    let entries = fs::read_dir(dir).map_err(|error| {
        Failure::new(
            ErrorClass::Assets,
            format!("could not read {}: {error}", dir.display()),
        )
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            Failure::new(
                ErrorClass::Assets,
                format!("could not read {}: {error}", dir.display()),
            )
        })?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            return Err(Failure::new(
                ErrorClass::Assets,
                format!("asset path under {} is not valid UTF-8", dir.display()),
            ));
        };
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|error| {
            Failure::new(
                ErrorClass::Assets,
                format!("could not inspect {}: {error}", path.display()),
            )
        })?;
        let file_type = meta.file_type();
        if file_type.is_symlink() {
            return Err(Failure::new(
                ErrorClass::Assets,
                format!(
                    "symlink `{}` is not allowed in web bundle assets",
                    path.display()
                ),
            ));
        }
        let bundle_path = format!("{relative}/{name}");
        if let Err(error) = mp_web::validate_bundle_path(&bundle_path) {
            return Err(Failure::new(
                ErrorClass::Assets,
                format!("asset path `{bundle_path}` is not a valid bundle path: {error}"),
            ));
        }
        if is_reserved(&bundle_path, out_name) {
            return Err(Failure::new(
                ErrorClass::Paths,
                format!("asset path `{bundle_path}` collides with a reserved web bundle file"),
            ));
        }
        if file_type.is_dir() {
            walk(&path, &bundle_path, out_name, depth + 1, files, lower_seen)?;
        } else if file_type.is_file() {
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".lua") || lower.ends_with(".luau") {
                return Err(Failure::new(
                    ErrorClass::Project,
                    format!(
                        "script asset `{bundle_path}` is not supported by the scriptless web host"
                    ),
                ));
            }
            let path_lower = bundle_path.to_ascii_lowercase();
            if let Some(existing) = lower_seen.get(&path_lower)
                && existing != &bundle_path
            {
                return Err(Failure::new(
                    ErrorClass::Paths,
                    format!(
                        "case-insensitive path collision between `{existing}` and `{bundle_path}`"
                    ),
                ));
            }
            lower_seen.insert(path_lower, bundle_path.clone());
            files.insert(bundle_path, meta.len());
        } else {
            return Err(Failure::new(
                ErrorClass::Assets,
                format!(
                    "special file `{}` is not allowed in web bundle assets",
                    path.display()
                ),
            ));
        }
    }
    Ok(())
}

/// Find `.scene.json` / `.scene3d.json` files under `scenes/` or `assets/` that
/// are absent from the final bundled `assets` list.
pub(crate) fn find_unbundled_scenes(root: &Path, bundled_assets: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for (dir_name, rel) in [("scenes", "scenes"), ("assets", "assets")] {
        let dir = root.join(dir_name);
        if !dir.is_dir() {
            continue;
        }
        collect_scenes(&dir, rel, 0, &mut found);
    }
    found.sort();
    found.retain(|path| !bundled_assets.iter().any(|b| b == path));
    found
}

fn collect_scenes(dir: &Path, relative: &str, depth: usize, out: &mut Vec<String>) {
    if depth >= super::fs_walk::MAX_WALK_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        let rel = format!("{relative}/{name}");
        if meta.file_type().is_dir() {
            collect_scenes(&path, &rel, depth + 1, out);
        } else if meta.file_type().is_file() {
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".scene.json") || lower.ends_with(".scene3d.json") {
                out.push(rel);
            }
        }
    }
}
