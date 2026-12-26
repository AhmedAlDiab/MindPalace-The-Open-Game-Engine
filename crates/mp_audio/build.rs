//! Emits the Android NDK API-level library search path for `-laaudio` without
//! overriding `RUSTFLAGS` (preserving `.cargo/config.toml` 16 KB link flags).

use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=ANDROID_NDK_HOME");
    println!("cargo:rerun-if-env-changed=ANDROID_NDK_ROOT");
    println!("cargo:rerun-if-env-changed=CARGO_NDK_ANDROID_PLATFORM");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android") {
        return;
    }

    let Some(ndk) = std::env::var_os("ANDROID_NDK_HOME")
        .or_else(|| std::env::var_os("ANDROID_NDK_ROOT"))
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
    else {
        return;
    };

    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let Some(triple) = target_triple(&arch) else {
        return;
    };

    let requested_api = std::env::var("CARGO_NDK_ANDROID_PLATFORM")
        .ok()
        .and_then(|raw| {
            raw.strip_prefix("android-")
                .unwrap_or(&raw)
                .parse::<u32>()
                .ok()
        })
        .unwrap_or(27);

    if let Some(lib_dir) = find_api_lib_dir(&ndk, triple, requested_api) {
        println!("cargo:rustc-link-search=native={}", lib_dir.display());
    }
}

fn target_triple(arch: &str) -> Option<&'static str> {
    match arch {
        "aarch64" => Some("aarch64-linux-android"),
        "x86_64" => Some("x86_64-linux-android"),
        "arm" => Some("arm-linux-androideabi"),
        "x86" => Some("i686-linux-android"),
        _ => None,
    }
}

fn find_api_lib_dir(ndk: &Path, triple: &str, requested_api: u32) -> Option<PathBuf> {
    let prebuilt = ndk.join("toolchains/llvm/prebuilt");
    let mut host_dirs: Vec<PathBuf> = std::fs::read_dir(&prebuilt)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    host_dirs.sort();

    for host_dir in host_dirs {
        let triple_dir = host_dir.join("sysroot/usr/lib").join(triple);
        if !triple_dir.is_dir() {
            continue;
        }
        let exact = triple_dir.join(requested_api.to_string());
        if exact.is_dir() {
            return Some(exact);
        }
        let mut apis: Vec<(u32, PathBuf)> = std::fs::read_dir(&triple_dir)
            .ok()?
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_dir())
            .filter_map(|entry| {
                let api = entry.file_name().to_str()?.parse::<u32>().ok()?;
                Some((api, entry.path()))
            })
            .collect();
        apis.sort_by_key(|(api, _)| *api);

        if let Some((_, path)) = apis.iter().find(|(api, _)| *api >= requested_api) {
            return Some(path.clone());
        }
        if let Some((_, path)) = apis.iter().find(|(api, _)| *api >= 27) {
            return Some(path.clone());
        }
        if let Some((_, path)) = apis.last() {
            return Some(path.clone());
        }
    }
    None
}
