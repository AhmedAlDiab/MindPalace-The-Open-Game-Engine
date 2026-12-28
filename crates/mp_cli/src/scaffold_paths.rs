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

/// Return `true` if `path` represents an absolute path on Unix, Windows drive,
/// or UNC network share after normalizing separators and verbatim prefixes.
pub fn is_manifest_path_absolute(path: &str) -> bool {
    let norm = normalize_manifest_path(path);
    let bytes = norm.as_bytes();
    let is_win_drive =
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'/';
    norm.starts_with('/') || is_win_drive || Path::new(&norm).is_absolute()
}

/// Format a [`Path`] as a normalized Cargo manifest path string.
pub fn manifest_path_string(path: &Path) -> String {
    normalize_manifest_path(&path.to_string_lossy())
}

/// Format a raw path string as a properly escaped TOML double-quoted literal
/// with no Windows verbatim prefix or raw backslashes.
pub fn toml_path_literal_str(raw: &str) -> String {
    toml::Value::String(normalize_manifest_path(raw)).to_string()
}

/// Format a [`Path`] as a properly escaped TOML double-quoted literal with no
/// Windows verbatim prefix or raw backslashes.
pub fn toml_path_literal(path: &Path) -> String {
    toml_path_literal_str(&path.to_string_lossy())
}

/// Convert a project-root engine `crates/` path into a path suitable for a
/// direct child crate (`core/` or `host/`), leaving absolute paths untouched.
pub fn child_engine_crates(engine: &str) -> String {
    let norm = normalize_manifest_path(engine);
    if is_manifest_path_absolute(&norm) {
        norm
    } else {
        format!("../{norm}")
    }
}

/// Format a dependency `path` value as a TOML string literal for an engine
/// crate directory under `base` (either from the project root or a child crate).
pub fn engine_crate_toml_path(base: &str, crate_dir: &str, child: bool) -> String {
    let prefix = if child {
        child_engine_crates(base)
    } else {
        normalize_manifest_path(base)
    };
    let joined = if prefix == "/" {
        format!("/{crate_dir}")
    } else {
        format!("{}/{crate_dir}", prefix.trim_end_matches('/'))
    };
    toml_path_literal(Path::new(&joined))
}

fn unc_root(norm: &str) -> Option<&str> {
    let rest = norm.strip_prefix("//")?;
    let mut parts = rest.split('/');
    let server = parts.next().filter(|s| !s.is_empty())?;
    let share = parts.next().filter(|s| !s.is_empty())?;
    let len = 2 + server.len() + 1 + share.len();
    Some(&norm[..len])
}

/// Compute the engine `crates/` path relative to `project` when both share a
/// root, or return a normalized absolute forward-slash path otherwise.
pub fn engine_crates(project: &Path, engine: &Path) -> String {
    let raw_proj = manifest_path_string(project);
    let raw_eng = manifest_path_string(engine);
    let proj_norm = if is_manifest_path_absolute(&raw_proj) {
        raw_proj
    } else {
        let abs = std::path::absolute(project).unwrap_or_else(|_| project.to_path_buf());
        manifest_path_string(&abs)
    };
    let eng_root = if is_manifest_path_absolute(&raw_eng) {
        raw_eng
    } else {
        let abs = std::path::absolute(engine).unwrap_or_else(|_| engine.to_path_buf());
        manifest_path_string(&abs)
    };
    let eng_crates = if eng_root == "/" {
        "/crates".to_owned()
    } else {
        format!("{}/crates", eng_root.trim_end_matches('/'))
    };
    match (unc_root(&proj_norm), unc_root(&eng_crates)) {
        (Some(a), Some(b)) if a.eq_ignore_ascii_case(b) => {}
        (Some(_), _) | (_, Some(_)) => return eng_crates,
        (None, None) => {}
    }
    let project_pb = PathBuf::from(&proj_norm);
    let engine_pb = PathBuf::from(&eng_crates);
    let from: Vec<_> = project_pb.components().collect();
    let to: Vec<_> = engine_pb.components().collect();
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    if shared == 0 {
        return eng_crates;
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

    fn assert_valid_toml_dep(lit: &str, expected: &str) {
        assert!(!lit.contains(r"\\?\"), "verbatim prefix in {lit}");
        assert!(!lit.contains("//?/"), "normalized verbatim prefix in {lit}");
        let doc: toml::Value = toml::from_str(&format!("dep = {{ path = {lit} }}"))
            .unwrap_or_else(|e| panic!("invalid TOML for {lit}: {e}"));
        let parsed = doc["dep"]["path"].as_str().expect("string path");
        assert_eq!(parsed, expected);
        assert!(!parsed.contains('\\'), "raw backslash in parsed {parsed}");
    }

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
    fn toml_path_literal_handles_synthetic_windows_and_special_paths() {
        let cases = [
            (
                r"\\?\C:\workspace\runneradmin\mindpalace",
                "C:/workspace/runneradmin/mindpalace",
            ),
            (
                r"C:\RUNNER~1\AppData\Local\Temp\mp",
                "C:/RUNNER~1/AppData/Local/Temp/mp",
            ),
            (r"\\?\UNC\server\share\mp", "//server/share/mp"),
            (
                r#"C:\work\a "quoted" dir\mp"#,
                r#"C:/work/a "quoted" dir/mp"#,
            ),
        ];
        for (raw, expected) in cases {
            assert_valid_toml_dep(&toml_path_literal(Path::new(raw)), expected);
            assert!(is_manifest_path_absolute(raw), "expected absolute: {raw}");
        }
    }

    #[test]
    fn engine_crates_never_emits_verbatim_or_dotdot_absolute_prefix() {
        let got = engine_crates(
            Path::new(r"C:\RUNNER~1\AppData\Local\Temp\mp"),
            Path::new(r"\\?\D:\a\mindpalace\mindpalace"),
        );
        assert_eq!(got, "D:/a/mindpalace/mindpalace/crates");
        assert_valid_toml_dep(
            &engine_crate_toml_path(&got, "mp_runner", true),
            "D:/a/mindpalace/mindpalace/crates/mp_runner",
        );
        assert_valid_toml_dep(
            &engine_crate_toml_path(&got, "mp_runtime", false),
            "D:/a/mindpalace/mindpalace/crates/mp_runtime",
        );
    }

    #[test]
    fn unc_engine_crates_is_never_prefixed_with_dotdot() {
        let got = engine_crates(
            Path::new(r"C:\tmp\proj"),
            Path::new(r"\\?\UNC\server\share\mp"),
        );
        assert_eq!(got, "//server/share/mp/crates");
        assert_valid_toml_dep(
            &engine_crate_toml_path(&got, "mp_runner", true),
            "//server/share/mp/crates/mp_runner",
        );
    }
}
