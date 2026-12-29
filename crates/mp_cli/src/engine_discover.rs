//! Fallback engine-checkout discovery from the current directory and siblings.

use std::path::{Path, PathBuf};

/// Return `true` when `path` looks like a MindPalace engine checkout root.
fn is_root(path: &Path) -> bool {
    path.join("crates/mp_player/Cargo.toml").is_file()
}

/// Discover an engine checkout relative to `cwd`:
/// 1. `cwd` and its ancestors (handles running inside a checkout subdirectory).
/// 2. Nearest `Cargo.toml` in `cwd.ancestors()` referencing an engine crate via `path = ...`.
/// 3. Immediate sibling directories of `cwd` (and nearest project root), sorted deterministically.
pub(crate) fn discover_from_dir(cwd: &Path) -> Option<PathBuf> {
    if let Some(root) = cwd.ancestors().find(|dir| is_root(dir)) {
        return Some(root.to_path_buf());
    }
    for dir in cwd.ancestors() {
        let manifest = dir.join("Cargo.toml");
        if manifest.is_file()
            && let Some(root) = engine_from_cargo_toml(&manifest)
        {
            return Some(root);
        }
    }
    let project_root = cwd
        .ancestors()
        .find(|dir| dir.join("mindpalace.toml").is_file() || dir.join("Cargo.toml").is_file());
    for anchor in [Some(cwd), project_root].into_iter().flatten() {
        if let Some(parent) = anchor.parent()
            && let Some(root) = scan_siblings(parent)
        {
            return Some(root);
        }
    }
    None
}

fn scan_siblings(parent: &Path) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(parent)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    dirs.into_iter().find(|dir| is_root(dir))
}

fn engine_from_cargo_toml(manifest_path: &Path) -> Option<PathBuf> {
    let base = manifest_path.parent()?;
    let text = std::fs::read_to_string(manifest_path).ok()?;
    let value: toml::Value = toml::from_str(&text).ok()?;
    let mut tables = Vec::new();
    for key in ["dependencies", "dev-dependencies", "build-dependencies"] {
        if let Some(table) = value.get(key).and_then(toml::Value::as_table) {
            tables.push(table);
        }
    }
    if let Some(targets) = value.get("target").and_then(toml::Value::as_table) {
        for target_cfg in targets.values() {
            if let Some(table) = target_cfg
                .get("dependencies")
                .and_then(toml::Value::as_table)
            {
                tables.push(table);
            }
        }
    }
    for table in tables {
        for (name, spec) in table {
            let pkg = spec
                .get("package")
                .and_then(toml::Value::as_str)
                .unwrap_or(name.as_str());
            if !(pkg.starts_with("mindpalace-") || pkg.starts_with("mp_")) {
                continue;
            }
            let Some(rel) = spec.get("path").and_then(toml::Value::as_str) else {
                continue;
            };
            let crate_dir = base.join(rel);
            if let Some(engine_root) = crate_dir.parent().and_then(Path::parent)
                && is_root(engine_root)
            {
                return std::fs::canonicalize(engine_root)
                    .ok()
                    .or_else(|| Some(engine_root.to_path_buf()));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_engine(dir: &Path) {
        std::fs::create_dir_all(dir.join("crates/mp_player")).unwrap();
        std::fs::write(dir.join("crates/mp_player/Cargo.toml"), "[package]\n").unwrap();
    }

    #[test]
    fn discovers_from_subdir_cargo_dep_and_sibling() {
        let base = std::env::temp_dir().join(format!("mp-eng-disc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let engine = base.join("engine_checkout");
        make_engine(&engine);
        let canon_engine = std::fs::canonicalize(&engine).unwrap();

        // 1. Subdirectory inside engine checkout.
        let sub = engine.join("crates/nested");
        std::fs::create_dir_all(&sub).unwrap();
        assert_eq!(
            std::fs::canonicalize(discover_from_dir(&sub).unwrap()).unwrap(),
            canon_engine
        );

        // 2. Sibling game project.
        let sibling_game = base.join("my_game");
        std::fs::create_dir_all(sibling_game.join("scenes")).unwrap();
        std::fs::write(sibling_game.join("mindpalace.toml"), "[project]\n").unwrap();
        assert_eq!(
            std::fs::canonicalize(discover_from_dir(&sibling_game.join("scenes")).unwrap())
                .unwrap(),
            canon_engine
        );

        // 3. Separate directory referencing the engine via Cargo path dependency.
        let other = base.join("other/app");
        std::fs::create_dir_all(&other).unwrap();
        let dep_path = engine
            .join("crates/mp_runtime")
            .to_string_lossy()
            .replace('\\', "/");
        std::fs::write(
            other.join("Cargo.toml"),
            format!("[package]\nname = \"app\"\n[dependencies]\nmp_runtime = {{ package = \"mindpalace-runtime\", path = \"{dep_path}\" }}\n"),
        )
        .unwrap();
        assert_eq!(
            std::fs::canonicalize(discover_from_dir(&other).unwrap()).unwrap(),
            canon_engine
        );

        let _ = std::fs::remove_dir_all(&base);
    }
}
