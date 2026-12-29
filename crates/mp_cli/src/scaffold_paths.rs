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

/// Lexically normalize `.` and `..` segments without touching the filesystem.
fn lexical_normalize(path: &str) -> String {
    let norm = normalize_manifest_path(path);
    let unc = unc_root(&norm).map(str::to_owned);
    let (prefix, rest) = if let Some(ref root) = unc {
        (root.as_str(), norm[root.len()..].trim_start_matches('/'))
    } else if let Some(stripped) = norm.strip_prefix('/') {
        ("/", stripped)
    } else {
        let bytes = norm.as_bytes();
        if bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'/'
        {
            (&norm[..3], &norm[3..])
        } else {
            ("", norm.as_str())
        }
    };
    let mut parts: Vec<&str> = Vec::new();
    for seg in rest.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if let Some(last) = parts.last()
                    && *last != ".."
                {
                    parts.pop();
                } else if prefix.is_empty() {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    let body = parts.join("/");
    if prefix.is_empty() {
        body
    } else if prefix.ends_with('/') {
        format!("{prefix}{body}")
    } else if body.is_empty() {
        prefix.to_owned()
    } else {
        format!("{prefix}/{body}")
    }
}

/// Compute the engine `crates/` path relative to `project` when both share a
/// real directory ancestor, or return a normalized absolute forward-slash path otherwise.
pub fn engine_crates(project: &Path, engine: &Path) -> String {
    let raw_proj = manifest_path_string(project);
    let raw_eng = manifest_path_string(engine);
    let proj_norm = if is_manifest_path_absolute(&raw_proj) {
        lexical_normalize(&raw_proj)
    } else {
        let abs = std::path::absolute(project).unwrap_or_else(|_| project.to_path_buf());
        lexical_normalize(&manifest_path_string(&abs))
    };
    let eng_root = if is_manifest_path_absolute(&raw_eng) {
        lexical_normalize(&raw_eng)
    } else {
        let abs = std::path::absolute(engine).unwrap_or_else(|_| engine.to_path_buf());
        lexical_normalize(&manifest_path_string(&abs))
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
    let has_shared_dir = from[..shared]
        .iter()
        .any(|c| matches!(c, Component::Normal(_)));
    if !has_shared_dir {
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

    #[test]
    fn engine_paths_resolve_from_root_and_child_in_temp_and_sibling_layouts() {
        let base = std::env::temp_dir().join(format!("mp-scaffold-paths-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let engine = base.join("engine");
        let crate_dir = engine.join("crates/mp_runtime");
        let sibling_proj = base.join("game");
        let nested_proj = base.join("a/b/game");
        std::fs::create_dir_all(&crate_dir).unwrap();
        std::fs::create_dir_all(sibling_proj.join("core")).unwrap();
        std::fs::create_dir_all(nested_proj.join("core")).unwrap();
        std::fs::create_dir_all(nested_proj.join("host")).unwrap();

        let expected = std::fs::canonicalize(&crate_dir).unwrap();
        for proj in [&sibling_proj, &nested_proj] {
            let rel_base = engine_crates(proj, &engine);
            let root_lit = engine_crate_toml_path(&rel_base, "mp_runtime", false);
            let child_lit = engine_crate_toml_path(&rel_base, "mp_runtime", true);
            let root_str: String = toml::from_str::<toml::Value>(&format!("p = {root_lit}"))
                .unwrap()["p"]
                .as_str()
                .unwrap()
                .to_owned();
            let child_str: String = toml::from_str::<toml::Value>(&format!("p = {child_lit}"))
                .unwrap()["p"]
                .as_str()
                .unwrap()
                .to_owned();
            assert_eq!(
                std::fs::canonicalize(proj.join(&root_str)).unwrap(),
                expected
            );
            assert_eq!(
                std::fs::canonicalize(proj.join("core").join(&child_str)).unwrap(),
                expected
            );
        }
        // Distinct top-level directories stay absolute (never `../../../../...`).
        let disj = engine_crates(Path::new("/tmp/my_game"), Path::new("/opt/mp_engine"));
        assert_eq!(disj, "/opt/mp_engine/crates");
        assert_eq!(child_engine_crates(&disj), "/opt/mp_engine/crates");
        let _ = std::fs::remove_dir_all(&base);
    }
}
