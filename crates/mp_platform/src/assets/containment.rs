//! Filesystem-aware asset containment, kept separate from virtual path parsing.

use std::path::{Path, PathBuf};

use super::{AssetPathError, normalize_asset_path};

pub(super) fn resolve_within(
    root: &Path,
    base: &Path,
    reference: &str,
) -> Result<PathBuf, AssetPathError> {
    let reference = slash(reference);
    if absolute_reference(&reference) {
        return Err(AssetPathError::Absolute);
    }
    let mut parts = root_relative_base(root, base)?;
    for part in reference.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err(AssetPathError::Escapes);
                }
            }
            value => parts.push(value.to_owned()),
        }
    }
    let relative = PathBuf::from(parts.join("/"));
    check_prefixes(root, &relative)?;
    Ok(relative)
}

fn check_prefixes(root: &Path, relative: &Path) -> Result<(), AssetPathError> {
    // An empty root is an in-memory/APK namespace; host filesystem links have
    // no meaning there, so only the lexical checks above apply.
    if root.as_os_str().is_empty() {
        return Ok(());
    }
    let absolute_root = if root.is_absolute() {
        root.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|_| AssetPathError::Escapes)?
            .join(root)
    };
    // Find unresolved links in the root spelling as well. Looking up only the
    // root would conflate a missing directory with a dangling ancestor link.
    let mut canonical_root = None;
    for prefix in absolute_root
        .ancestors()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let Some(canonical) = canonical_prefix(prefix)? else {
            return Ok(());
        };
        canonical_root = Some(canonical);
    }
    let canonical_root = canonical_root.ok_or(AssetPathError::Escapes)?;

    let mut prefix = absolute_root;
    for component in relative.components() {
        prefix.push(component.as_os_str());
        let Some(canonical) = canonical_prefix(&prefix)? else {
            break;
        };
        if !canonical.starts_with(&canonical_root) {
            return Err(AssetPathError::Symlink);
        }
    }
    Ok(())
}

fn canonical_prefix(path: &Path) -> Result<Option<PathBuf>, AssetPathError> {
    if !path.has_root() {
        // A Windows drive prefix alone is not the drive root.
        return Ok(Some(path.to_path_buf()));
    }
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(AssetPathError::Escapes),
    };
    path.canonicalize().map(Some).map_err(|_| {
        if metadata.file_type().is_symlink() {
            AssetPathError::Symlink
        } else {
            AssetPathError::Escapes
        }
    })
}

fn root_relative_base(root: &Path, base: &Path) -> Result<Vec<String>, AssetPathError> {
    let root_text = lexical(&normalize_extended(&slash(&root.to_string_lossy())));
    let base_text = normalize_extended(&slash(&base.to_string_lossy()));
    if base_text.is_empty() || base_text == "." {
        return Ok(Vec::new());
    }
    if !absolute_reference(&base_text) {
        let mut parts = Vec::new();
        for part in names(&base_text) {
            if part == ".." {
                if parts.pop().is_none() {
                    return Err(AssetPathError::Escapes);
                }
            } else {
                parts.push(part);
            }
        }
        return Ok(parts);
    }
    let base_text = lexical(&base_text);
    if base_text == root_text {
        return Ok(Vec::new());
    }
    let prefix = format!("{}/", root_text.trim_end_matches('/'));
    if let Some(relative) = base_text.strip_prefix(&prefix) {
        return Ok(names(relative));
    }
    // Existing aliases (including Windows short names) can differ even
    // after removing extended prefixes. Never consult disk for APK paths.
    if root.as_os_str().is_empty() || !base.is_absolute() {
        return Err(AssetPathError::Escapes);
    }
    let root = root.canonicalize().map_err(|_| AssetPathError::Escapes)?;
    let base = base.canonicalize().map_err(|_| AssetPathError::Escapes)?;
    let relative = base
        .strip_prefix(root)
        .map_err(|_| AssetPathError::Escapes)?;
    Ok(names(&slash(&relative.to_string_lossy())))
}

fn normalize_extended(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("//?/UNC/") {
        format!("//{rest}")
    } else if let Some(rest) = path.strip_prefix("//?/") {
        rest.to_owned()
    } else {
        path.to_owned()
    }
}

fn names(text: &str) -> Vec<String> {
    text.split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .map(str::to_owned)
        .collect()
}

fn slash(text: &str) -> String {
    super::slash_text(text)
}

fn lexical(text: &str) -> String {
    normalize_asset_path(Path::new(""), text)
        .to_string_lossy()
        .replace('\\', "/")
}

fn absolute_reference(reference: &str) -> bool {
    reference.starts_with('/')
        || reference
            .split('/')
            .any(|part| part.get(..2).is_some_and(super::is_drive_prefix))
}

#[test]
fn rejects_drive_relative_asset_references() {
    for path in ["C:foo", "./D:foo", "assets/c:file"] {
        assert!(matches!(
            resolve_within(Path::new(""), Path::new(""), path),
            Err(AssetPathError::Absolute)
        ));
    }
}
