//! Filesystem walking helpers for scripts, assets, and staged bundles.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::error::{ErrorClass, Failure};

pub(crate) const MAX_WALK_DEPTH: usize = 64;

pub(crate) fn scan_scripts(root: &Path) -> Result<(), Failure> {
    let scripts = root.join("scripts");
    match fs::symlink_metadata(&scripts) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => Err(Failure::new(
            ErrorClass::Project,
            format!(
                "scripts path {} must be a real directory",
                scripts.display()
            ),
        )),
        Ok(_) => walk_scripts(&scripts, 0),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(Failure::new(
            ErrorClass::Project,
            format!("could not inspect {}: {error}", scripts.display()),
        )),
    }
}

fn walk_scripts(dir: &Path, depth: usize) -> Result<(), Failure> {
    if depth >= MAX_WALK_DEPTH {
        return Err(Failure::new(
            ErrorClass::Project,
            format!(
                "scripts directory nesting exceeds maximum depth ({MAX_WALK_DEPTH}) at {}",
                dir.display()
            ),
        ));
    }
    let entries = fs::read_dir(dir).map_err(|error| {
        Failure::new(
            ErrorClass::Project,
            format!("could not read {}: {error}", dir.display()),
        )
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            Failure::new(
                ErrorClass::Project,
                format!("could not read {}: {error}", dir.display()),
            )
        })?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|error| {
            Failure::new(
                ErrorClass::Project,
                format!("could not inspect {}: {error}", path.display()),
            )
        })?;
        let file_type = meta.file_type();
        if file_type.is_symlink() {
            return Err(Failure::new(
                ErrorClass::Project,
                format!("scripts path {} must not be a symlink", path.display()),
            ));
        }
        if file_type.is_dir() {
            walk_scripts(&path, depth + 1)?;
        } else if file_type.is_file() {
            let lower = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if lower.ends_with(".lua") || lower.ends_with(".luau") {
                return Err(Failure::new(
                    ErrorClass::Project,
                    format!(
                        "script file {} is not supported by the scriptless web host",
                        path.display()
                    ),
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn collect_scripts(root: &Path, out_name: &str) -> Result<Vec<(String, u64)>, Failure> {
    let scripts = root.join("scripts");
    let meta = fs::symlink_metadata(&scripts).map_err(|error| {
        Failure::new(
            ErrorClass::Project,
            format!(
                "scripts directory {} is required when features.scripting = true: {error}",
                scripts.display()
            ),
        )
    })?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(Failure::new(
            ErrorClass::Project,
            format!(
                "scripts path {} must be a real directory",
                scripts.display()
            ),
        ));
    }
    let mut collected = Vec::new();
    walk_collect_scripts(&scripts, "scripts", out_name, 0, &mut collected)?;
    collected.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(collected)
}

fn walk_collect_scripts(
    dir: &Path,
    relative: &str,
    out_name: &str,
    depth: usize,
    out: &mut Vec<(String, u64)>,
) -> Result<(), Failure> {
    if depth >= MAX_WALK_DEPTH {
        return Err(Failure::new(
            ErrorClass::Project,
            format!(
                "scripts directory nesting exceeds maximum depth ({MAX_WALK_DEPTH}) at {}",
                dir.display()
            ),
        ));
    }
    let entries = fs::read_dir(dir).map_err(|error| {
        Failure::new(
            ErrorClass::Project,
            format!("could not read {}: {error}", dir.display()),
        )
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            Failure::new(
                ErrorClass::Project,
                format!("could not read {}: {error}", dir.display()),
            )
        })?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            return Err(Failure::new(
                ErrorClass::Project,
                format!("script path under {} is not valid UTF-8", dir.display()),
            ));
        };
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|error| {
            Failure::new(
                ErrorClass::Project,
                format!("could not inspect {}: {error}", path.display()),
            )
        })?;
        let file_type = meta.file_type();
        if file_type.is_symlink() {
            return Err(Failure::new(
                ErrorClass::Project,
                format!("scripts path {} must not be a symlink", path.display()),
            ));
        }
        let bundle_path = format!("{relative}/{name}");
        if let Err(error) = mp_web::validate_bundle_path(&bundle_path) {
            return Err(Failure::new(
                ErrorClass::Project,
                format!("script path `{bundle_path}` is not a valid bundle path: {error}"),
            ));
        }
        if super::assets::is_reserved(&bundle_path, out_name) {
            return Err(Failure::new(
                ErrorClass::Paths,
                format!("script path `{bundle_path}` collides with a reserved web bundle file"),
            ));
        }
        if file_type.is_dir() {
            walk_collect_scripts(&path, &bundle_path, out_name, depth + 1, out)?;
        } else if file_type.is_file() {
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".lua") {
                return Err(Failure::new(
                    ErrorClass::Project,
                    format!("script `{bundle_path}` must use the .luau extension for web builds"),
                ));
            }
            if lower.ends_with(".luau") {
                out.push((bundle_path, meta.len()));
            }
        } else {
            return Err(Failure::new(
                ErrorClass::Project,
                format!("special file {} is not allowed in scripts/", path.display()),
            ));
        }
    }
    Ok(())
}

pub(crate) fn stage_inventory(stage: &Path) -> Result<(u64, usize), Failure> {
    let mut bytes = 0u64;
    let mut count = 0usize;
    walk_stage(stage, 0, &mut bytes, &mut count)?;
    Ok((bytes, count))
}

fn walk_stage(dir: &Path, depth: usize, bytes: &mut u64, count: &mut usize) -> Result<(), Failure> {
    if depth >= MAX_WALK_DEPTH {
        return Err(Failure::new(
            ErrorClass::Publish,
            format!(
                "stage directory nesting exceeds maximum depth ({MAX_WALK_DEPTH}) at {}",
                dir.display()
            ),
        ));
    }
    let mut entries = fs::read_dir(dir)
        .map_err(|error| {
            Failure::new(
                ErrorClass::Publish,
                format!("could not read stage directory {}: {error}", dir.display()),
            )
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| {
            Failure::new(
                ErrorClass::Publish,
                format!("could not read stage directory {}: {error}", dir.display()),
            )
        })?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|error| {
            Failure::new(
                ErrorClass::Publish,
                format!("could not inspect staged file {}: {error}", path.display()),
            )
        })?;
        let file_type = meta.file_type();
        if file_type.is_symlink() {
            return Err(Failure::new(
                ErrorClass::Publish,
                format!("staged path {} must not be a symlink", path.display()),
            ));
        }
        if file_type.is_dir() {
            walk_stage(&path, depth + 1, bytes, count)?;
        } else if file_type.is_file() {
            *bytes = bytes.checked_add(meta.len()).ok_or_else(|| {
                Failure::new(ErrorClass::Publish, "staged bundle byte count overflowed")
            })?;
            *count = count.checked_add(1).ok_or_else(|| {
                Failure::new(ErrorClass::Publish, "staged bundle file count overflowed")
            })?;
        } else {
            return Err(Failure::new(
                ErrorClass::Publish,
                format!("staged special file {} is not allowed", path.display()),
            ));
        }
    }
    Ok(())
}

pub(crate) fn join_segments(base: &Path, relative: &str) -> PathBuf {
    let mut path = base.to_path_buf();
    for segment in relative.split('/') {
        path.push(segment);
    }
    path
}

/// Canonicalize the longest existing prefix of `path` and re-append any missing tail.
/// Ensures verbatim/8.3 differences on Windows do not bypass root/ancestor checks.
pub(crate) fn canonicalize_existing_prefix(path: &Path) -> PathBuf {
    let mut tail = Vec::new();
    let mut cursor = path;
    loop {
        if let Ok(canonical) = fs::canonicalize(cursor) {
            let mut result = canonical;
            for part in tail.into_iter().rev() {
                result.push(part);
            }
            return result;
        }
        let Some(name) = cursor.file_name() else {
            return path.to_path_buf();
        };
        tail.push(name.to_os_string());
        let Some(parent) = cursor.parent() else {
            return path.to_path_buf();
        };
        cursor = parent;
    }
}
