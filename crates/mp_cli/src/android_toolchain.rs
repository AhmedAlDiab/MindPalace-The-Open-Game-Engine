//! Shared SDK/NDK discovery for doctor, Gradle and ELF verification.
use std::path::{Path, PathBuf};

fn non_empty_env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.to_string_lossy().trim().is_empty())
        .map(PathBuf::from)
}

fn unescape_properties_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub(crate) fn read_local_properties_sdk(android_dir: &Path) -> Option<PathBuf> {
    let content = std::fs::read_to_string(android_dir.join("local.properties")).ok()?;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=').or_else(|| trimmed.split_once(':')) else {
            continue;
        };
        if key.trim() == "sdk.dir" {
            let decoded = unescape_properties_value(value.trim());
            if !decoded.is_empty() {
                return Some(PathBuf::from(decoded));
            }
        }
    }
    None
}

fn sdk_candidates(android_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dir) = android_dir
        && let Some(sdk_dir) = read_local_properties_sdk(dir)
    {
        candidates.push(sdk_dir);
    }
    if let Some(path) = non_empty_env("ANDROID_HOME") {
        candidates.push(path);
    }
    if let Some(path) = non_empty_env("ANDROID_SDK_ROOT") {
        candidates.push(path);
    }
    if let Some(path) = non_empty_env("LOCALAPPDATA") {
        candidates.push(path.join("Android/Sdk"));
    }
    if let Some(path) = non_empty_env("HOME") {
        candidates.push(path.join("Android/Sdk"));
    }
    candidates
}

pub fn sdk() -> Option<PathBuf> {
    let candidates = sdk_candidates(None);
    candidates
        .iter()
        .find(|p| p.is_dir())
        .cloned()
        .or_else(|| candidates.into_iter().next())
}

pub(crate) fn sdk_for_android_dir(android_dir: &Path) -> Option<PathBuf> {
    let candidates = sdk_candidates(Some(android_dir));
    candidates
        .iter()
        .find(|p| p.is_dir())
        .cloned()
        .or_else(|| candidates.into_iter().next())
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
    non_empty_env("ANDROID_NDK_HOME")
        .or_else(|| non_empty_env("ANDROID_NDK_ROOT"))
        .or_else(|| {
            sdk_candidates(None)
                .into_iter()
                .find_map(|sdk| highest_ndk(&sdk))
        })
}

pub(crate) fn ndk_for_android_dir(android_dir: &Path) -> Option<PathBuf> {
    non_empty_env("ANDROID_NDK_HOME")
        .or_else(|| non_empty_env("ANDROID_NDK_ROOT"))
        .or_else(|| {
            sdk_candidates(Some(android_dir))
                .into_iter()
                .find_map(|sdk| highest_ndk(&sdk))
        })
}

const NDK_MISSING_MESSAGE: &str = "Android NDK not found (ANDROID_NDK_HOME is unset or invalid); \
install NDK 28.2.13676358 (or NDK 27+) and export ANDROID_NDK_HOME=<sdk>/ndk/<version>, or run `mp doctor --json`";

/// Validate that the resolved Android NDK directory exists and contains
/// `toolchains/llvm/prebuilt`.
#[allow(dead_code)]
pub fn validate_ndk() -> Result<PathBuf, String> {
    validate_ndk_dir(ndk())
}

/// Validate the Android NDK using the same `local.properties` and SDK fallback
/// order as the Gradle shell.
pub(crate) fn validate_ndk_for(android_dir: &Path) -> Result<PathBuf, String> {
    validate_ndk_dir(ndk_for_android_dir(android_dir))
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

/// Probe `<ndk>/toolchains/llvm/prebuilt/<host>/bin` for `aarch64-linux-android27-clang++`
/// and `llvm-ar`, returning an actionable error when either tool is missing.
pub(crate) fn probe_ndk_llvm_tools(ndk: &Path) -> Result<(), String> {
    let prebuilt = ndk.join("toolchains/llvm/prebuilt");
    if !prebuilt.is_dir() {
        return Err(format!(
            "Android NDK LLVM prebuilt directory missing under {}: reinstall NDK 28.2.13676358 or verify ANDROID_NDK_HOME",
            ndk.display()
        ));
    }
    let hosts: Vec<PathBuf> = std::fs::read_dir(&prebuilt)
        .map_err(|e| format!("failed to read {}: {e}", prebuilt.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    if hosts.is_empty() {
        return Err(format!(
            "Android NDK LLVM prebuilt host directory missing under {}: reinstall NDK 28.2.13676358",
            prebuilt.display()
        ));
    }
    let has_tools = hosts.iter().any(|host| {
        let bin = host.join("bin");
        let clang = bin.join("aarch64-linux-android27-clang++").is_file()
            || bin.join("aarch64-linux-android27-clang++.cmd").is_file();
        let ar = bin.join("llvm-ar").is_file() || bin.join("llvm-ar.exe").is_file();
        clang && ar
    });
    if has_tools {
        Ok(())
    } else {
        Err(format!(
            "Android NDK LLVM tools (aarch64-linux-android27-clang++, llvm-ar) missing under {}: reinstall NDK 28.2.13676358 or verify ANDROID_NDK_HOME",
            prebuilt.display()
        ))
    }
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
#[path = "android_toolchain_tests.rs"]
mod tests;
