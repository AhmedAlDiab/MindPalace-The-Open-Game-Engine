//! Output path normalization and safety checks for `mp build web`.

use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use super::error::{ErrorClass, Failure};
use super::fs_walk;

pub(super) struct OutTarget {
    pub(super) target: PathBuf,
    pub(super) parent: PathBuf,
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::Normal(part) => normalized.push(part),
        }
    }
    normalized
}

pub(super) fn resolve_out(root: &Path, out: Option<&Path>) -> Result<OutTarget, Failure> {
    let raw_target = match out {
        None => root.join("dist").join("web"),
        Some(path) if path.is_absolute() => path.to_path_buf(),
        Some(path) => std::env::current_dir()
            .map_err(|error| {
                Failure::new(
                    ErrorClass::Paths,
                    format!(
                        "could not resolve current directory for --out {}: {error}",
                        path.display()
                    ),
                )
            })?
            .join(path),
    };
    let root = lexical_normalize(root);
    let target = lexical_normalize(&raw_target);
    if !target.is_absolute() {
        return Err(Failure::new(
            ErrorClass::Paths,
            format!("output directory {} is not absolute", target.display()),
        ));
    }
    check_output_path(&target)?;
    let canonical_root = fs_walk::canonicalize_existing_prefix(&root);
    let canonical_target = fs_walk::canonicalize_existing_prefix(&target);
    if target == root
        || root.starts_with(&target)
        || canonical_target == canonical_root
        || canonical_root.starts_with(&canonical_target)
    {
        return Err(Failure::new(
            ErrorClass::Paths,
            format!(
                "output directory {} must not be the project root or an ancestor of it",
                target.display()
            ),
        ));
    }
    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            Failure::new(
                ErrorClass::Paths,
                format!(
                    "output directory {} has no parent directory",
                    target.display()
                ),
            )
        })?;
    Ok(OutTarget { target, parent })
}

fn check_output_path(target: &Path) -> Result<(), Failure> {
    match fs::symlink_metadata(target) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(Failure::new(
                    ErrorClass::Paths,
                    format!("output path {} must not be a symlink", target.display()),
                ));
            }
            if !meta.is_dir() {
                return Err(Failure::new(
                    ErrorClass::Paths,
                    format!(
                        "output path {} exists and is not a directory",
                        target.display()
                    ),
                ));
            }
            return Ok(());
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => {
            return Err(Failure::new(
                ErrorClass::Paths,
                format!(
                    "could not inspect output path {}: {error}",
                    target.display()
                ),
            ));
        }
    }
    let mut ancestor = target.parent();
    while let Some(directory) = ancestor {
        match fs::symlink_metadata(directory) {
            Ok(meta) => {
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    return Err(Failure::new(
                        ErrorClass::Paths,
                        format!(
                            "output ancestor {} is not a real directory",
                            directory.display()
                        ),
                    ));
                }
                return Ok(());
            }
            Err(error) if error.kind() == ErrorKind::NotFound => ancestor = directory.parent(),
            Err(error) => {
                return Err(Failure::new(
                    ErrorClass::Paths,
                    format!("could not inspect {}: {error}", directory.display()),
                ));
            }
        }
    }
    Ok(())
}
