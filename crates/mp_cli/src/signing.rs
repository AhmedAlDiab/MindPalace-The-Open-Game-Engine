//! Release-signing detection for `mp build android --release`.
//!
//! The keystore lives in `android/keystore.properties` (Gradle `rootProject`),
//! or in `MP_KEYSTORE_*` environment variables. The CLI only *detects* which
//! source exists so it can report `release_signing` in `--json`. Passwords are
//! never read, logged or forwarded: Gradle loads them itself, so they cannot
//! leak into a process list.

use std::path::{Path, PathBuf};

/// Where a release build gets its signing key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SigningSource {
    /// `android/keystore.properties` with all four keys.
    Keystore,
    /// `MP_KEYSTORE_PATH`, `MP_KEYSTORE_PASSWORD`, `MP_KEY_ALIAS`,
    /// `MP_KEY_PASSWORD`.
    Env,
    /// `android/keystore.properties` had all four keys, but `storeFile` does not exist.
    MissingStoreFile(PathBuf),
    /// `android/keystore.properties` exists, but is missing or blank for one or more required keys.
    IncompleteProperties(Vec<&'static str>),
    /// No release key: Gradle signs with the debug keystore.
    DebugFallback,
}

impl SigningSource {
    /// Stable JSON token.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Keystore => "keystore",
            Self::Env => "env",
            Self::MissingStoreFile(_) | Self::IncompleteProperties(_) | Self::DebugFallback => {
                "debug-fallback"
            }
        }
    }

    /// Enforce the release-signing gate.
    ///
    /// A release build must carry a real key: an APK signed with the debug
    /// keystore cannot be uploaded and, if it reaches a device, cannot replace
    /// an earlier release because the certificate differs. The build therefore
    /// fails closed instead of quietly shipping a debug-signed artifact. A
    /// developer who consciously wants that artifact (a local size or 16 KB
    /// check) passes `--allow-debug-signing`.
    ///
    /// Returns the message to report when the gate rejects the build.
    pub fn check_release(&self, release: bool, allow_debug: bool) -> Result<(), String> {
        if !release || matches!(self, Self::Keystore | Self::Env) || allow_debug {
            return Ok(());
        }
        match self {
            Self::MissingStoreFile(path) => Err(format!(
                "android/keystore.properties references missing storeFile `{}`; \
                 create the keystore or fix storeFile (or pass --allow-debug-signing only for a \
                 local, non-published build)",
                path.display()
            )),
            Self::IncompleteProperties(missing) => Err(format!(
                "android/keystore.properties is incomplete (missing or empty: {}); \
                 fill all required keys or set MP_KEYSTORE_PATH, MP_KEYSTORE_PASSWORD, \
                 MP_KEY_ALIAS and MP_KEY_PASSWORD (or pass --allow-debug-signing only for a \
                 local, non-published build)",
                missing.join(", ")
            )),
            Self::DebugFallback => Err(
                "release build would be signed with the debug keystore: write \
                 android/keystore.properties (storeFile, storePassword, keyAlias, \
                 keyPassword) or set MP_KEYSTORE_PATH, MP_KEYSTORE_PASSWORD, \
                 MP_KEY_ALIAS and MP_KEY_PASSWORD; pass --allow-debug-signing only for a \
                 local, non-published build"
                    .to_owned(),
            ),
            Self::Keystore | Self::Env => Ok(()),
        }
    }
}

/// Keys Gradle requires in `keystore.properties`.
pub const REQUIRED_KEYS: [&str; 4] = ["storeFile", "storePassword", "keyAlias", "keyPassword"];

/// Detect the signing source for the project at `root`.
pub fn detect(root: &Path) -> SigningSource {
    detect_with(root, |name| std::env::var(name).ok())
}

/// Testable form: `env` resolves a variable name.
pub fn detect_with(root: &Path, env: impl Fn(&str) -> Option<String>) -> SigningSource {
    match read_properties(root) {
        Some(properties) => {
            let missing: Vec<&'static str> = REQUIRED_KEYS
                .iter()
                .copied()
                .filter(|key| {
                    !properties
                        .iter()
                        .any(|(name, value)| name == key && !value.is_empty())
                })
                .collect();
            if !missing.is_empty() {
                let fallback = fallback_source(&env);
                return if fallback == SigningSource::Env {
                    fallback
                } else {
                    SigningSource::IncompleteProperties(missing)
                };
            }
            let store_path = properties
                .iter()
                .find(|(name, _)| name == "storeFile")
                .map(|(_, path)| {
                    let path = Path::new(path);
                    if path.is_absolute() {
                        path.to_path_buf()
                    } else {
                        root.join("android").join(path)
                    }
                })
                .expect("storeFile checked present");
            if store_path.is_file() {
                SigningSource::Keystore
            } else {
                let fallback = fallback_source(&env);
                if fallback == SigningSource::Env {
                    fallback
                } else {
                    SigningSource::MissingStoreFile(store_path)
                }
            }
        }
        None => fallback_source(&env),
    }
}

fn fallback_source(env: &impl Fn(&str) -> Option<String>) -> SigningSource {
    let complete = [
        "MP_KEYSTORE_PATH",
        "MP_KEYSTORE_PASSWORD",
        "MP_KEY_ALIAS",
        "MP_KEY_PASSWORD",
    ]
    .iter()
    .all(|name| env(name).is_some_and(|value| !value.trim().is_empty()));
    if complete {
        SigningSource::Env
    } else {
        SigningSource::DebugFallback
    }
}

/// Parse `android/keystore.properties` into `(key, value)` pairs.
fn read_properties(root: &Path) -> Option<Vec<(String, String)>> {
    let text = std::fs::read_to_string(root.join("android/keystore.properties")).ok()?;
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        let (key, value) = match line.split_once('=').or_else(|| line.split_once(':')) {
            Some(pair) => pair,
            None => continue,
        };
        out.push((key.trim().to_owned(), value.trim().to_owned()));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mp-signing-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("android")).unwrap();
        dir
    }

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn complete_properties_select_the_keystore() {
        let dir = scratch("keystore");
        std::fs::write(
            dir.join("android/keystore.properties"),
            "storeFile=release.jks\nstorePassword=a\nkeyAlias=b\nkeyPassword=c\n",
        )
        .unwrap();
        std::fs::write(dir.join("android/release.jks"), b"keystore").unwrap();
        assert_eq!(detect_with(&dir, no_env), SigningSource::Keystore);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_blank_value_reports_incomplete_properties() {
        let dir = scratch("blank");
        std::fs::write(
            dir.join("android/keystore.properties"),
            "storeFile=release.jks\nstorePassword=\nkeyAlias=b\nkeyPassword=c\n",
        )
        .unwrap();
        let detected = detect_with(&dir, no_env);
        assert_eq!(
            detected,
            SigningSource::IncompleteProperties(vec!["storePassword"])
        );
        assert_eq!(detected.as_str(), "debug-fallback");
        let msg = detected
            .check_release(true, false)
            .expect_err("incomplete properties must fail release");
        assert!(msg.contains("storePassword"), "{msg}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_store_file_is_named_distinctly() {
        let dir = scratch("missing-jks");
        std::fs::write(
            dir.join("android/keystore.properties"),
            "storeFile=absent-release.jks\nstorePassword=a\nkeyAlias=b\nkeyPassword=c\n",
        )
        .unwrap();
        let expected = dir.join("android/absent-release.jks");
        let detected = detect_with(&dir, no_env);
        assert_eq!(detected, SigningSource::MissingStoreFile(expected.clone()));
        assert_eq!(detected.as_str(), "debug-fallback");
        let msg = detected
            .check_release(true, false)
            .expect_err("missing storeFile must fail release");
        assert!(msg.contains("absent-release.jks"), "{msg}");
        assert!(msg.contains(&expected.display().to_string()), "{msg}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn complete_environment_selects_env() {
        let dir = scratch("env");
        let env = |name: &str| match name {
            "MP_KEYSTORE_PATH" => Some("/keys/release.jks".to_owned()),
            "MP_KEYSTORE_PASSWORD" => Some("a".to_owned()),
            "MP_KEY_ALIAS" => Some("b".to_owned()),
            "MP_KEY_PASSWORD" => Some("c".to_owned()),
            _ => None,
        };
        assert_eq!(detect_with(&dir, env), SigningSource::Env);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_configured_means_debug() {
        let dir = scratch("none");
        assert_eq!(detect_with(&dir, no_env), SigningSource::DebugFallback);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tokens_are_stable() {
        assert_eq!(SigningSource::Keystore.as_str(), "keystore");
        assert_eq!(SigningSource::Env.as_str(), "env");
        assert_eq!(SigningSource::DebugFallback.as_str(), "debug-fallback");
    }

    #[test]
    fn a_release_build_without_a_key_fails_closed() {
        let message = SigningSource::DebugFallback
            .check_release(true, false)
            .expect_err("a debug-signed release must be refused");
        assert!(message.contains("android/keystore.properties"), "{message}");
        assert!(message.contains("--allow-debug-signing"), "{message}");
    }

    #[test]
    fn real_keys_and_debug_builds_pass_the_gate() {
        assert_eq!(SigningSource::Keystore.check_release(true, false), Ok(()));
        assert_eq!(SigningSource::Env.check_release(true, false), Ok(()));
        // A debug build is expected to use the debug keystore.
        assert_eq!(
            SigningSource::DebugFallback.check_release(false, false),
            Ok(())
        );
    }

    #[test]
    fn the_opt_in_flag_allows_a_debug_signed_release() {
        assert_eq!(
            SigningSource::DebugFallback.check_release(true, true),
            Ok(())
        );
    }
}
