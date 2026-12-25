//! Asset inventory and reserved-name validation for web bundles.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use super::error::{ErrorClass, Failure};

pub(crate) struct Inventory {
    pub(crate) assets: Vec<String>,
    pub(crate) asset_bytes: u64,
    pub(crate) storage_bytes: u64,
}

pub(crate) fn is_reserved(path: &str, out_name: &str) -> bool {
    path == "index.html"
        || path == mp_web::DEFAULT_MANIFEST_PATH
        || path.strip_suffix(".js") == Some(out_name)
        || path.strip_suffix("_bg.wasm") == Some(out_name)
}

pub(crate) fn inventory(
    root: &Path,
    out_name: &str,
    scene: &str,
    scene_bytes: u64,
) -> Result<Inventory, Failure> {
    let mut files = BTreeMap::new();
    let assets_dir = root.join("assets");
    match fs::symlink_metadata(&assets_dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(Failure::new(
                    ErrorClass::Assets,
                    format!(
                        "assets directory {} must not be a symlink",
                        assets_dir.display()
                    ),
                ));
            }
            if !meta.is_dir() {
                return Err(Failure::new(
                    ErrorClass::Assets,
                    format!("{} must be a directory", assets_dir.display()),
                ));
            }
            walk(&assets_dir, "assets", out_name, &mut files)?;
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => {
            return Err(Failure::new(
                ErrorClass::Assets,
                format!("could not inspect {}: {error}", assets_dir.display()),
            ));
        }
    }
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
    files.insert(scene.to_owned(), scene_bytes);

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
    Ok(Inventory {
        assets: files.into_keys().collect(),
        asset_bytes,
        storage_bytes,
    })
}

fn walk(
    dir: &Path,
    relative: &str,
    out_name: &str,
    files: &mut BTreeMap<String, u64>,
) -> Result<(), Failure> {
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
            walk(&path, &bundle_path, out_name, files)?;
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
