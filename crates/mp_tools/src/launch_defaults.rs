//! Host-only launch settings shared by the CLI and standalone game runner.

use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
/// Sim section.
pub struct SimSection {
    /// Default seed.
    pub default_seed: u64,
    /// Default date.
    pub default_date: Option<String>,
}
impl Default for SimSection {
    fn default() -> Self {
        Self {
            default_seed: 42,
            default_date: None,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
/// Window section.
pub struct WindowSection {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}
impl Default for WindowSection {
    fn default() -> Self {
        Self {
            width: 1080,
            height: 2400,
        }
    }
}

/// Effective seed.
pub fn effective_seed(flag: Option<u64>, sim: Option<&SimSection>) -> u64 {
    flag.or_else(|| sim.map(|s| s.default_seed)).unwrap_or(42)
}

/// Initial window.
pub fn initial_window(window: Option<&WindowSection>) -> Result<(u32, u32), &'static str> {
    let size = window.map(|w| (w.width, w.height)).unwrap_or((360, 800));
    if size.0 == 0 || size.1 == 0 {
        return Err("window width and height must be positive");
    }
    Ok(size)
}

/// Both entry points deserialize the same complete, strict manifest schema.
pub type LaunchDefaults = crate::manifest::Manifest;
impl LaunchDefaults {
    /// Load.
    pub fn load(input: &Path) -> Result<Self, String> {
        let Some(root) = mp_platform::assets::find_project_root(input) else {
            return Ok(Self::default());
        };
        let path = root.join("mindpalace.toml");
        if !path.is_file() {
            return Ok(Self::default());
        }
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        toml::from_str(&text).map_err(|e| format!("invalid {}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_and_explicit_zero_are_preserved() {
        assert_eq!(effective_seed(None, None), 42);
        assert_eq!(
            effective_seed(
                None,
                Some(&SimSection {
                    default_seed: 7,
                    ..SimSection::default()
                })
            ),
            7
        );
        assert_eq!(
            effective_seed(
                Some(0),
                Some(&SimSection {
                    default_seed: 7,
                    ..SimSection::default()
                })
            ),
            0
        );
        assert_eq!(initial_window(None), Ok((360, 800)));
        assert_eq!(
            initial_window(Some(&WindowSection::default())),
            Ok((1080, 2400))
        );
        assert!(
            initial_window(Some(&WindowSection {
                width: 0,
                height: 1
            }))
            .is_err()
        );
    }

    #[test]
    fn nearest_boundary_and_partial_window_are_respected() {
        let root = std::env::temp_dir().join(format!("mp-m11-defaults-{}", std::process::id()));
        let nested = root.join("scenes/nested");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(
            root.join("mindpalace.toml"),
            "[sim]\ndefault_seed=7\ndefault_date='2024-03-04'\n[window]\nwidth=123\n",
        )
        .unwrap();
        let path = nested.join("a.json");
        std::fs::write(&path, "{}").unwrap();
        let defaults = LaunchDefaults::load(&path).unwrap();
        assert_eq!(initial_window(defaults.window.as_ref()), Ok((123, 2400)));
        assert_eq!(effective_seed(None, defaults.sim.as_ref()), 7);
        assert_eq!(
            defaults
                .sim
                .as_ref()
                .and_then(|sim| sim.default_date.as_deref()),
            Some("2024-03-04")
        );
        std::fs::write(nested.join("Cargo.toml"), "[package]\nname='boundary'\n").unwrap();
        let defaults = LaunchDefaults::load(&path).unwrap();
        assert_eq!(effective_seed(None, defaults.sim.as_ref()), 42);
        assert_eq!(initial_window(defaults.window.as_ref()), Ok((360, 800)));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unknown_top_level_tables_are_rejected() {
        let root = std::env::temp_dir().join(format!("mp-m11-strict-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("mindpalace.toml"), "[featurs]\nname='typo'\n").unwrap();
        let scene = root.join("scene.json");
        std::fs::write(&scene, "{}").unwrap();
        let error = LaunchDefaults::load(&scene).expect_err("typo table must fail");
        assert!(
            error.contains("unknown field") || error.contains("featurs"),
            "{error}"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
