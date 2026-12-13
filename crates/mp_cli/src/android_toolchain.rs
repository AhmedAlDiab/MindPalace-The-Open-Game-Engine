//! Shared SDK/NDK discovery for doctor, Gradle and ELF verification.
use std::path::{Path, PathBuf};

pub fn sdk() -> Option<PathBuf> {
    std::env::var_os("ANDROID_HOME")
        .or_else(|| std::env::var_os("ANDROID_SDK_ROOT"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Android/Sdk")))
}

pub fn ndk() -> Option<PathBuf> {
    std::env::var_os("ANDROID_NDK_HOME")
        .or_else(|| std::env::var_os("ANDROID_NDK_ROOT"))
        .map(PathBuf::from)
        .or_else(|| sdk().and_then(|sdk| highest_ndk(&sdk)))
}

fn highest_ndk(sdk: &Path) -> Option<PathBuf> {
    std::fs::read_dir(sdk.join("ndk"))
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| {
            let name = entry.file_name();
            let parts = name
                .to_str()?
                .split('.')
                .map(str::parse::<u32>)
                .collect::<Result<Vec<_>, _>>()
                .ok()?;
            (parts.len() >= 3).then(|| (parts, entry.path()))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discovers_highest_numeric_installed_ndk() {
        let root = std::env::temp_dir().join(format!("mp-ndk-discovery-{}", std::process::id()));
        for version in ["9.0.999", "28.2.13676358", "30.0.14904198", "broken"] {
            std::fs::create_dir_all(root.join("ndk").join(version)).unwrap();
        }
        std::fs::write(root.join("ndk/99.0.0"), "not a directory").unwrap();
        assert_eq!(highest_ndk(&root), Some(root.join("ndk/30.0.14904198")));
        assert_eq!(highest_ndk(&root.join("absent")), None);
        std::fs::remove_dir_all(root).unwrap();
    }
}
