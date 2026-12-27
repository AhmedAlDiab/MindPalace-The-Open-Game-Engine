//! Shared SDK/NDK discovery for doctor, Gradle and ELF verification.
use std::path::{Path, PathBuf};

pub fn sdk() -> Option<PathBuf> {
    std::env::var_os("ANDROID_HOME")
        .or_else(|| std::env::var_os("ANDROID_SDK_ROOT"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Android/Sdk")))
}

/// Resolve the `adb` binary, honoring `MP_ADB_BIN` for deterministic testing.
pub fn adb() -> Option<PathBuf> {
    if let Some(override_bin) = std::env::var_os("MP_ADB_BIN") {
        let path = PathBuf::from(override_bin);
        if path.is_file() {
            return Some(path);
        }
        return None;
    }
    let exe = if cfg!(windows) { "adb.exe" } else { "adb" };
    if let Some(sdk_dir) = sdk() {
        let candidate = sdk_dir.join("platform-tools").join(exe);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|dir| dir.join(exe))
            .find(|p| p.is_file())
    })
}

pub fn ndk() -> Option<PathBuf> {
    std::env::var_os("ANDROID_NDK_HOME")
        .or_else(|| std::env::var_os("ANDROID_NDK_ROOT"))
        .map(PathBuf::from)
        .or_else(|| sdk().and_then(|sdk| highest_ndk(&sdk)))
}

const NDK_MISSING_MESSAGE: &str = "Android NDK not found (ANDROID_NDK_HOME is unset or invalid); \
install NDK 28.2.13676358 (or NDK 27+) and export ANDROID_NDK_HOME=<sdk>/ndk/<version>, or run `mp doctor --json`";

/// Validate that the resolved Android NDK directory exists and contains
/// `toolchains/llvm/prebuilt`.
pub fn validate_ndk() -> Result<PathBuf, String> {
    validate_ndk_dir(ndk())
}

pub(crate) fn validate_ndk_dir(ndk: Option<PathBuf>) -> Result<PathBuf, String> {
    let Some(path) = ndk else {
        return Err(NDK_MISSING_MESSAGE.to_owned());
    };
    if !path.is_dir() || !path.join("toolchains/llvm/prebuilt").is_dir() {
        return Err(NDK_MISSING_MESSAGE.to_owned());
    }
    Ok(path)
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct SdkVersion {
    core: Vec<u32>,
    is_stable: bool,
    pre_prefix: String,
    pre_num: Option<u64>,
}

fn parse_sdk_version(name: &str) -> Option<SdkVersion> {
    let (core_str, pre_str) = match name.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (name, None),
    };
    if core_str.is_empty() {
        return None;
    }
    let core = core_str
        .split('.')
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let (is_stable, pre_prefix, pre_num) = match pre_str {
        None => (true, String::new(), None),
        Some(pre) => {
            let split = pre
                .rfind(|c: char| !c.is_ascii_digit())
                .map_or(0, |idx| idx + 1);
            let (prefix, digits) = pre.split_at(split);
            let num = (!digits.is_empty())
                .then(|| digits.parse::<u64>().ok())
                .flatten();
            (false, prefix.to_ascii_lowercase(), num)
        }
    };
    Some(SdkVersion {
        core,
        is_stable,
        pre_prefix,
        pre_num,
    })
}

/// Returns installed `build-tools/*` directories sorted descending numerically.
/// Stable releases sort above pre-releases of the same core version, and
/// non-version directory names are placed deterministically last.
pub fn build_tools_dirs(sdk: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<(Option<SdkVersion>, String, PathBuf)> =
        match std::fs::read_dir(sdk.join("build-tools")) {
            Ok(entries) => entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.is_dir())
                .map(|path| {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or_default()
                        .to_owned();
                    let parsed = parse_sdk_version(&name);
                    (parsed, name, path)
                })
                .collect(),
            Err(_) => return Vec::new(),
        };
    dirs.sort_by(|a, b| match (&a.0, &b.0) {
        (Some(va), Some(vb)) => vb.cmp(va).then_with(|| b.1.cmp(&a.1)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.1.cmp(&b.1),
    });
    dirs.into_iter().map(|(_, _, path)| path).collect()
}

fn highest_ndk(sdk: &Path) -> Option<PathBuf> {
    let preferred = sdk.join("ndk").join("28.2.13676358");
    if preferred.is_dir() {
        return Some(preferred);
    }
    std::fs::read_dir(sdk.join("ndk"))
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| {
            let name = entry.file_name();
            let parsed = parse_sdk_version(name.to_str()?)?;
            (parsed.core.len() >= 3).then(|| (parsed, entry.path()))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "{prefix}-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn discovers_highest_numeric_installed_ndk() {
        let root = temp_dir("mp-ndk-discovery");
        for version in ["9.0.999", "28.1.13356709", "30.0.14904198", "broken"] {
            std::fs::create_dir_all(root.join("ndk").join(version)).unwrap();
        }
        std::fs::write(root.join("ndk/99.0.0"), "not a directory").unwrap();
        assert_eq!(highest_ndk(&root), Some(root.join("ndk/30.0.14904198")));
        assert_eq!(highest_ndk(&root.join("absent")), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn sorts_build_tools_numerically_with_prereleases() {
        let root = temp_dir("mp-bt-sort");
        for version in [
            "9.0.0",
            "35.0.2",
            "35.0.10",
            "35.0.0-rc1",
            "35.0.0-rc2",
            "35.0.0",
            "36.0.0",
            "broken",
        ] {
            std::fs::create_dir_all(root.join("build-tools").join(version)).unwrap();
        }
        let names: Vec<String> = build_tools_dirs(&root)
            .into_iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            vec![
                "36.0.0",
                "35.0.10",
                "35.0.2",
                "35.0.0",
                "35.0.0-rc2",
                "35.0.0-rc1",
                "9.0.0",
                "broken",
            ]
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn validate_ndk_dir_rejects_missing_or_incomplete_layout() {
        assert!(
            validate_ndk_dir(None)
                .unwrap_err()
                .contains("ANDROID_NDK_HOME")
        );

        let missing = temp_dir("mp-ndk-missing");
        let absent = missing.join("does-not-exist");
        assert!(validate_ndk_dir(Some(absent)).is_err());

        assert!(validate_ndk_dir(Some(missing.clone())).is_err());

        let prebuilt = missing.join("toolchains/llvm/prebuilt");
        std::fs::create_dir_all(&prebuilt).unwrap();
        assert_eq!(validate_ndk_dir(Some(missing.clone())), Ok(missing.clone()));
        std::fs::remove_dir_all(missing).unwrap();
    }
}
