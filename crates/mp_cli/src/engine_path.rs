//! Engine-root resolution for standalone installs.
//!
//! Precedence (highest first):
//! 1. `--engine-path <dir>` CLI flag
//! 2. `MINDPALACE_HOME` environment variable
//! 3. Recorded checkout in the per-user config dir (written by
//!    `mp doctor --record-engine-path <dir>`): `%LOCALAPPDATA%\MindPalace`
//!    on Windows, `~/Library/Application Support/MindPalace` on macOS,
//!    `$XDG_CONFIG_HOME/mindpalace` (or `~/.config/mindpalace`) on Linux.
//! 4. Validated checkout this binary was compiled in (`CARGO_MANIFEST_DIR`).
//!
//! A directory counts as an engine root when it contains
//! `crates/mp_player/Cargo.toml`.

use std::path::{Path, PathBuf};

/// Where a resolved engine root came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineSource {
    Flag,
    Env,
    Compiled,
    Recorded,
    Discovered,
}

impl EngineSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Flag => "flag",
            Self::Env => "env",
            Self::Compiled => "compiled",
            Self::Recorded => "recorded",
            Self::Discovered => "discovered",
        }
    }
}

/// A validated engine root plus its provenance.
#[derive(Clone, Debug, PartialEq)]
pub struct EngineRoot {
    pub path: PathBuf,
    pub source: EngineSource,
}

fn is_engine_root(path: &Path) -> bool {
    path.join("crates/mp_player/Cargo.toml").is_file()
}

/// Per-user config directory that holds `engine-root.txt`.
///
/// Split from `recorded_root_path` so every desktop branch is unit-testable on
/// one host. `var` is an env lookup so tests can inject a fake environment.
fn config_dir_for(os: &str, var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    let non_empty = |name: &str| var(name).filter(|value| !value.is_empty());
    match os {
        "windows" => non_empty("LOCALAPPDATA").map(|base| PathBuf::from(base).join("MindPalace")),
        "macos" => non_empty("HOME").map(|home| {
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("MindPalace")
        }),
        // Linux and the BSDs follow the XDG base-directory spec.
        _ => match non_empty("XDG_CONFIG_HOME") {
            Some(base) => Some(PathBuf::from(base).join("mindpalace")),
            None => {
                non_empty("HOME").map(|home| PathBuf::from(home).join(".config").join("mindpalace"))
            }
        },
    }
}

/// Where `mp doctor --record-engine-path` stores the checkout path.
///
/// `…/MindPalace/engine-root.txt` on Windows,
/// `~/Library/Application Support/MindPalace/engine-root.txt` on macOS and
/// `$XDG_CONFIG_HOME/mindpalace/engine-root.txt` on Linux.
pub fn recorded_root_path() -> Option<PathBuf> {
    config_dir_for(std::env::consts::OS, |name| std::env::var_os(name))
        .map(|base| base.join("engine-root.txt"))
}

fn read_recorded() -> Option<PathBuf> {
    let path = recorded_root_path()?;
    let text = std::fs::read_to_string(path).ok()?;
    let candidate = PathBuf::from(text.trim());
    is_engine_root(&candidate).then_some(candidate)
}

/// Returns `true` when no explicit `--engine-path`, `MINDPALACE_HOME`, or
/// recorded `engine-root.txt` path was supplied (standalone crates.io usage).
pub fn is_standalone_unset(flag: Option<&Path>) -> bool {
    if flag.is_some() {
        return false;
    }
    if std::env::var("MINDPALACE_HOME").is_ok_and(|v| !v.trim().is_empty()) {
        return false;
    }
    if let Some(path) = recorded_root_path()
        && path.is_file()
    {
        return false;
    }
    true
}

/// Resolve the engine root. `flag` is the `--engine-path` value, if given.
pub fn resolve_engine_root(flag: Option<&Path>) -> Result<EngineRoot, String> {
    resolve_engine_root_with_env(flag, std::env::var("MINDPALACE_HOME").ok())
}

fn resolve_engine_root_with_env(
    flag: Option<&Path>,
    env_home: Option<String>,
) -> Result<EngineRoot, String> {
    if let Some(dir) = flag {
        if is_engine_root(dir) {
            return Ok(EngineRoot {
                path: dir.to_path_buf(),
                source: EngineSource::Flag,
            });
        }
        return Err(format!(
            "--engine-path {0} is not a MindPalace engine checkout (expected crates/mp_player/Cargo.toml under it)",
            dir.display()
        ));
    }
    if let Some(env_root) = env_home {
        let trimmed = env_root.trim();
        if !trimmed.is_empty() {
            let dir = PathBuf::from(trimmed);
            if is_engine_root(&dir) {
                return Ok(EngineRoot {
                    path: dir,
                    source: EngineSource::Env,
                });
            }
            return Err(format!(
                "MINDPALACE_HOME=\"{env_root}\" is not a MindPalace engine checkout (expected crates/mp_player/Cargo.toml under it)"
            ));
        }
    }
    if let Some(path) = read_recorded() {
        let compiled = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .filter(|p| is_engine_root(p));
        if let Some(compiled) = compiled
            && std::fs::canonicalize(&path).ok() != std::fs::canonicalize(compiled).ok()
        {
            eprintln!(
                "mp: using recorded engine root {} (compiled checkout: {})",
                path.display(),
                compiled.display()
            );
        }
        return Ok(EngineRoot {
            path,
            source: EngineSource::Recorded,
        });
    }
    let compiled = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .filter(|root| is_engine_root(root));
    if let Some(path) = compiled {
        return Ok(EngineRoot {
            path,
            source: EngineSource::Compiled,
        });
    }
    if let Ok(cwd) = std::env::current_dir()
        && let Some(path) = crate::engine_discover::discover_from_dir(&cwd)
    {
        return Ok(EngineRoot {
            path,
            source: EngineSource::Discovered,
        });
    }
    Err(
        "could not locate the MindPalace engine checkout: pass --engine-path <dir>, \
         set MINDPALACE_HOME, or run `mp doctor --record-engine-path <dir>` once"
            .to_owned(),
    )
}

/// Validate `dir` and record it as the fallback engine root.
/// Returns the recorded file path.
pub fn record_engine_root(dir: &Path) -> Result<PathBuf, String> {
    let file = recorded_root_path().ok_or_else(|| {
        "no per-user config directory is available; cannot record engine root".to_owned()
    })?;
    record_engine_root_to(dir, &file)
}

pub(crate) fn record_engine_root_to(dir: &Path, file: &Path) -> Result<PathBuf, String> {
    if !is_engine_root(dir) {
        return Err(format!(
            "{0} is not a MindPalace engine checkout (expected crates/mp_player/Cargo.toml under it)",
            dir.display()
        ));
    }
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            format!(
                "could not record engine root to {} (failed to create {}): {error}; set XDG_CONFIG_HOME to a writable directory",
                file.display(),
                parent.display()
            )
        })?;
    }
    let absolute =
        std::path::absolute(dir).map_err(|error| format!("invalid engine root: {error}"))?;
    std::fs::write(file, format!("{}\n", absolute.display())).map_err(|error| {
        format!(
            "could not record engine root to {} (write failed): {error}; set XDG_CONFIG_HOME to a writable directory",
            file.display()
        )
    })?;
    Ok(file.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_validation_requires_mp_player_manifest() {
        let dir = std::env::temp_dir().join(format!("mp-engine-path-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!is_engine_root(&dir));
        std::fs::create_dir_all(dir.join("crates/mp_player")).unwrap();
        std::fs::write(dir.join("crates/mp_player/Cargo.toml"), "[package]\n").unwrap();
        assert!(is_engine_root(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn flag_beats_everything_and_validates() {
        let dir = std::env::temp_dir().join(format!("mp-engine-flag-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("crates/mp_player")).unwrap();
        std::fs::write(dir.join("crates/mp_player/Cargo.toml"), "[package]\n").unwrap();
        let root = resolve_engine_root(Some(&dir)).unwrap();
        assert_eq!(root.source, EngineSource::Flag);
        assert_eq!(root.path, dir);
        let bad = resolve_engine_root(Some(Path::new("Z:/no/such/place")));
        assert!(bad.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<std::ffi::OsString> {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| std::ffi::OsString::from(value))
        }
    }

    #[test]
    fn recorded_root_follows_each_desktop_platform() {
        // Built from parts so the shipped source never contains a real
        // user-profile path (the public-mirror hygiene gate rejects those).
        let windows_base = PathBuf::from("C:")
            .join("Users")
            .join("me")
            .join("AppData")
            .join("Local");
        let pairs = [("LOCALAPPDATA", windows_base.to_str().unwrap())];
        let windows = lookup(&pairs);
        assert_eq!(
            config_dir_for("windows", windows),
            Some(windows_base.join("MindPalace"))
        );

        let macos = lookup(&[("HOME", "/Users/me")]);
        assert_eq!(
            config_dir_for("macos", macos),
            Some(PathBuf::from(
                "/Users/me/Library/Application Support/MindPalace"
            ))
        );

        // Linux: XDG wins when set, `~/.config` is the documented fallback.
        let xdg = lookup(&[("HOME", "/u/me"), ("XDG_CONFIG_HOME", "/cfg")]);
        assert_eq!(
            config_dir_for("linux", xdg),
            Some(PathBuf::from("/cfg/mindpalace"))
        );
        let home_only = lookup(&[("HOME", "/u/me")]);
        assert_eq!(
            config_dir_for("linux", home_only),
            Some(PathBuf::from("/u/me/.config/mindpalace"))
        );
    }

    #[test]
    fn recorded_root_is_none_without_a_config_base() {
        let empty: &[(&str, &str)] = &[];
        assert_eq!(config_dir_for("windows", lookup(empty)), None);
        assert_eq!(config_dir_for("macos", lookup(empty)), None);
        assert_eq!(config_dir_for("linux", lookup(empty)), None);
        // An empty `XDG_CONFIG_HOME` must not produce a relative path.
        let blank = lookup(&[("HOME", "/u/me"), ("XDG_CONFIG_HOME", "")]);
        assert_eq!(
            config_dir_for("linux", blank),
            Some(PathBuf::from("/u/me/.config/mindpalace"))
        );
    }

    #[test]
    fn record_engine_root_error_names_target_path_and_os_reason() {
        let base = std::env::temp_dir().join(format!("mp-rec-err-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let engine = base.join("engine");
        std::fs::create_dir_all(engine.join("crates/mp_player")).unwrap();
        std::fs::write(engine.join("crates/mp_player/Cargo.toml"), "[package]\n").unwrap();
        let blocker = base.join("config_file");
        std::fs::write(&blocker, "not a directory").unwrap();
        let target = blocker.join("mindpalace/engine-root.txt");
        let err = record_engine_root_to(&engine, &target).unwrap_err();
        assert!(err.contains(&target.display().to_string()), "{err}");
        assert!(err.contains("failed to create"), "{err}");
        assert!(
            err.contains("set XDG_CONFIG_HOME to a writable directory"),
            "{err}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn empty_mindpalace_home_is_unset_and_invalid_value_is_quoted() {
        let ok = resolve_engine_root_with_env(None, Some(String::new()));
        assert!(
            ok.is_ok(),
            "empty MINDPALACE_HOME must fall through: {ok:?}"
        );
        let err = resolve_engine_root_with_env(None, Some("/no/such engine dir".to_owned()))
            .expect_err("invalid non-empty MINDPALACE_HOME must error");
        assert!(
            err.contains("MINDPALACE_HOME=\"/no/such engine dir\""),
            "expected quoted value in error: {err}"
        );
    }
}
