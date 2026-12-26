//! Relocatable Cargo dependency paths, including an explicit engine checkout.
use std::path::{Component, Path, PathBuf};

/// Strip Windows extended-length verbatim prefixes (`\\?\`, `//?/`, `\\?\UNC\`)
/// and normalize backslashes to `/` so generated `Cargo.toml` path entries are
/// valid on Linux, macOS, and Windows.
pub fn normalize_manifest_path(raw: &str) -> String {
    let slashes = raw.replace('\\', "/");
    if let Some(rest) = slashes
        .strip_prefix("//?/UNC/")
        .or_else(|| slashes.strip_prefix("//?/unc/"))
    {
        format!("//{rest}")
    } else if let Some(rest) = slashes.strip_prefix("//?/") {
        rest.to_owned()
    } else {
        slashes
    }
}

/// Format a [`Path`] as a normalized Cargo manifest path string.
pub fn manifest_path_string(path: &Path) -> String {
    normalize_manifest_path(&path.to_string_lossy())
}

pub fn engine_crates(project: &Path, engine: &Path) -> String {
    let project_abs = std::path::absolute(project).unwrap_or_else(|_| project.to_path_buf());
    let engine_abs = std::path::absolute(engine)
        .unwrap_or_else(|_| engine.to_path_buf())
        .join("crates");
    let project = PathBuf::from(manifest_path_string(&project_abs));
    let engine = PathBuf::from(manifest_path_string(&engine_abs));
    let from: Vec<_> = project.components().collect();
    let to: Vec<_> = engine.components().collect();
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    if shared == 0 {
        return manifest_path_string(&engine);
    }
    let mut result = PathBuf::new();
    for component in &from[shared..] {
        if matches!(component, Component::Normal(_)) {
            result.push("..");
        }
    }
    for component in &to[shared..] {
        result.push(component.as_os_str());
    }
    manifest_path_string(&result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_strips_windows_verbatim_and_unc_prefixes() {
        assert_eq!(
            normalize_manifest_path(r"\\?\D:\a\repo\crates\mp_runtime"),
            "D:/a/repo/crates/mp_runtime"
        );
        assert_eq!(normalize_manifest_path("//?/D:/a/repo"), "D:/a/repo");
        assert_eq!(
            normalize_manifest_path(r"\\?\UNC\srv\share\repo"),
            "//srv/share/repo"
        );
        assert_eq!(
            normalize_manifest_path("//?/unc/srv/share/repo"),
            "//srv/share/repo"
        );
    }

    #[test]
    fn engine_crates_never_emits_verbatim_prefix() {
        let got = engine_crates(Path::new("/tmp/project"), Path::new(r"\\?\D:\a\repo"));
        assert!(!got.starts_with("//?/"), "got {got}");
        assert!(!got.starts_with(r"\\?\"), "got {got}");
    }
}
