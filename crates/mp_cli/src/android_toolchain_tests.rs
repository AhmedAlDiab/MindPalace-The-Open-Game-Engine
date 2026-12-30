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

#[test]
fn reads_local_properties_sdk_with_escaped_paths() {
    let root = temp_dir("mp-local-props");
    let props = root.join("local.properties");
    std::fs::write(&props, "# comment\nsdk.dir=C\\:\\\\Android\\\\Sdk\n").unwrap();
    assert_eq!(
        read_local_properties_sdk(&root),
        Some(PathBuf::from("C:\\Android\\Sdk"))
    );
    std::fs::write(&props, "sdk.dir=/opt/android/my\\ sdk\n").unwrap();
    assert_eq!(
        read_local_properties_sdk(&root),
        Some(PathBuf::from("/opt/android/my sdk"))
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn validate_ndk_for_discovers_ndk_from_local_properties() {
    let root = temp_dir("mp-local-ndk");
    let sdk_dir = root.join("sdk");
    let ndk_dir = sdk_dir.join("ndk/28.2.13676358");
    std::fs::create_dir_all(ndk_dir.join("toolchains/llvm/prebuilt")).unwrap();
    let android_dir = root.join("android");
    std::fs::create_dir_all(&android_dir).unwrap();
    std::fs::write(
        android_dir.join("local.properties"),
        format!("sdk.dir={}\n", sdk_dir.display()),
    )
    .unwrap();
    let found = ndk_for_android_dir(&android_dir);
    assert!(found.is_some());
    if non_empty_env("ANDROID_NDK_HOME").is_none() && non_empty_env("ANDROID_NDK_ROOT").is_none() {
        assert_eq!(found, Some(ndk_dir));
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn probe_ndk_llvm_tools_accepts_present_and_rejects_missing() {
    let root = temp_dir("mp-ndk-llvm");
    let err = probe_ndk_llvm_tools(&root).unwrap_err();
    assert!(err.contains("ANDROID_NDK_HOME"), "{err}");

    let bin = root.join("toolchains/llvm/prebuilt/linux-x86_64/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let err = probe_ndk_llvm_tools(&root).unwrap_err();
    assert!(err.contains("aarch64-linux-android27-clang++"), "{err}");

    std::fs::write(bin.join("aarch64-linux-android27-clang++"), "").unwrap();
    assert!(probe_ndk_llvm_tools(&root).is_err());

    std::fs::write(bin.join("llvm-ar"), "").unwrap();
    assert_eq!(probe_ndk_llvm_tools(&root), Ok(()));
    std::fs::remove_dir_all(root).unwrap();
}
