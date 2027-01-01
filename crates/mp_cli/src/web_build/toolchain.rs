//! `wasi-sdk` discovery and environment configuration for scripted web builds.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Remove host search paths and generic Rust flags from one web subprocess only.
pub(super) fn scrub_host_env(command: &mut Command) {
    for key in [
        "LIBRARY_PATH",
        "PKG_CONFIG_PATH",
        "PKG_CONFIG_SYSROOT_DIR",
        "RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
    ] {
        command.env_remove(key);
    }
}

/// Validated `wasi-sdk` installation with prebuilt C++ WebAssembly exception libraries.
pub(crate) struct WebScriptingToolchain {
    pub(crate) root: PathBuf,
    pub(crate) clang: PathBuf,
    pub(crate) clangxx: PathBuf,
    pub(crate) ar: PathBuf,
    pub(crate) sysroot: PathBuf,
    pub(crate) lib_dir: PathBuf,
    pub(crate) eh_lib_dir: PathBuf,
    pub(crate) builtins_dir: PathBuf,
    pub(crate) major_version: Option<u32>,
}

impl WebScriptingToolchain {
    /// Apply the compiler, sysroot, Wasm-EH, and linker flags required to compile
    /// and link `mp_script` (`mlua` + vendored Luau C++17) for `wasm32-unknown-unknown`.
    pub(crate) fn apply_env(&self, command: &mut Command) {
        let sysroot = self.sysroot.display();
        let cxxflags = format!(
            "--target=wasm32-wasip1 --sysroot={sysroot} -fexceptions -fwasm-exceptions -mllvm -wasm-use-legacy-eh=false -include stdlib.h"
        );
        let cflags = format!("--target=wasm32-wasip1 --sysroot={sysroot}");
        let rustflags = format!(
            "-L native={} -L native={} -L native={} \
             -C link-arg=-lc++abi -C link-arg=-lunwind -C link-arg=-lc -C link-arg=-lclang_rt.builtins \
             -C link-arg=--allow-multiple-definition -C link-arg=--export-if-defined=__wasm_call_ctors",
            self.eh_lib_dir.display(),
            self.lib_dir.display(),
            self.builtins_dir.display(),
        );
        command
            .env("WASI_SDK_PATH", &self.root)
            .env("CC_wasm32_unknown_unknown", &self.clang)
            .env("CXX_wasm32_unknown_unknown", &self.clangxx)
            .env("AR_wasm32_unknown_unknown", &self.ar)
            .env("CXXSTDLIB_wasm32_unknown_unknown", "c++")
            .env("CFLAGS_wasm32_unknown_unknown", cflags)
            .env("LUAU_CXXFLAGS", &cxxflags)
            .env("CXXFLAGS_wasm32_unknown_unknown", cxxflags)
            .env("CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS", rustflags);
    }
}

/// Probe `WASI_SDK_PATH`, falling back to `/opt/wasi-sdk`.
pub(crate) fn probe_wasi_sdk() -> Result<WebScriptingToolchain, String> {
    let candidates = candidate_roots();
    if candidates.is_empty() {
        return Err(
            "wasi-sdk not found (set WASI_SDK_PATH to a wasi-sdk 34+ installation with C++ EH libs)"
                .to_owned(),
        );
    }
    let mut last_error = String::new();
    for root in candidates {
        match inspect_root(&root) {
            Ok(toolchain) => return Ok(toolchain),
            Err(error) => last_error = error,
        }
    }
    Err(last_error)
}

fn candidate_roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(env_root) = std::env::var_os("WASI_SDK_PATH")
        && !env_root.is_empty()
    {
        out.push(PathBuf::from(env_root));
    }
    let default_root = PathBuf::from("/opt/wasi-sdk");
    if default_root.is_dir() && !out.iter().any(|p| p == &default_root) {
        out.push(default_root);
    }
    out
}

fn inspect_root(root: &Path) -> Result<WebScriptingToolchain, String> {
    if !root.is_dir() {
        return Err(format!(
            "WASI_SDK_PATH {} does not exist or is not a directory",
            root.display()
        ));
    }
    let bin = root.join("bin");
    let clang = bin.join(exe_name("clang"));
    let clangxx = bin.join(exe_name("clang++"));
    let ar = bin.join(exe_name("llvm-ar"));
    for (label, path) in [("clang", &clang), ("clang++", &clangxx), ("llvm-ar", &ar)] {
        if !path.is_file() {
            return Err(format!(
                "wasi-sdk at {} is missing bin/{label} ({})",
                root.display(),
                path.display()
            ));
        }
    }
    let sysroot = root.join("share").join("wasi-sysroot");
    let lib_dir = sysroot.join("lib").join("wasm32-wasip1");
    let eh_lib_dir = lib_dir.join("eh");
    for (label, path) in [
        ("libc.a", lib_dir.join("libc.a")),
        ("eh/libc++.a", eh_lib_dir.join("libc++.a")),
        ("eh/libc++abi.a", eh_lib_dir.join("libc++abi.a")),
        ("eh/libunwind.a", eh_lib_dir.join("libunwind.a")),
    ] {
        if !path.is_file() {
            return Err(format!(
                "wasi-sdk at {} is missing {label} (requires wasi-sdk 33+ with C++ EH sysroot)",
                root.display()
            ));
        }
    }
    let builtins_dir = find_builtins_dir(root).ok_or_else(|| {
        format!(
            "wasi-sdk at {} is missing libclang_rt.builtins.a for wasm32-unknown-wasip1",
            root.display()
        )
    })?;
    let major_version = detect_wasi_sdk_major(root);
    if let Some(major) = major_version
        && major > 34
    {
        return Err(format!(
            "unsupported wasi-sdk {major} at {} (only wasi-sdk 34.0 and earlier are tested for scripted web builds; install wasi-sdk 34.0 and set WASI_SDK_PATH)",
            root.display()
        ));
    }
    Ok(WebScriptingToolchain {
        root: root.to_path_buf(),
        clang,
        clangxx,
        ar,
        sysroot,
        lib_dir,
        eh_lib_dir,
        builtins_dir,
        major_version,
    })
}

/// Best-effort detection of the `wasi-sdk` major version from `VERSION` or root directory name.
pub(crate) fn detect_wasi_sdk_major(root: &Path) -> Option<u32> {
    if let Ok(text) = fs::read_to_string(root.join("VERSION"))
        && let Some(major) = parse_leading_u32(text.trim())
    {
        return Some(major);
    }
    let name = root.file_name()?.to_str()?;
    name.strip_prefix("wasi-sdk-").and_then(parse_leading_u32)
}

fn parse_leading_u32(s: &str) -> Option<u32> {
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        digits.parse::<u32>().ok()
    }
}

fn find_builtins_dir(root: &Path) -> Option<PathBuf> {
    let clang_lib = root.join("lib").join("clang");
    let entries = fs::read_dir(clang_lib).ok()?;
    let mut dirs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path().join("lib").join("wasm32-unknown-wasip1"))
        .filter(|dir| dir.join("libclang_rt.builtins.a").is_file())
        .collect();
    dirs.sort();
    dirs.pop()
}

fn exe_name(base: &str) -> String {
    if cfg!(windows) {
        format!("{base}.exe")
    } else {
        base.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_preserves_target_and_scripting_environment() {
        let mut command = Command::new("cargo");
        command.env("LIBRARY_PATH", "host").env("RUSTFLAGS", "host");
        for key in [
            "WASI_SDK_PATH",
            "LUAU_CXXFLAGS",
            "CC_wasm32_unknown_unknown",
        ] {
            command.env(key, "target");
        }
        scrub_host_env(&mut command);
        let env: std::collections::BTreeMap<_, _> = command.get_envs().collect();
        for key in [
            "LIBRARY_PATH",
            "PKG_CONFIG_PATH",
            "PKG_CONFIG_SYSROOT_DIR",
            "RUSTFLAGS",
            "CARGO_ENCODED_RUSTFLAGS",
        ] {
            assert_eq!(env[std::ffi::OsStr::new(key)], None);
        }
        for key in [
            "WASI_SDK_PATH",
            "LUAU_CXXFLAGS",
            "CC_wasm32_unknown_unknown",
        ] {
            assert_eq!(
                env[std::ffi::OsStr::new(key)],
                Some(std::ffi::OsStr::new("target"))
            );
        }
        let toolchain = WebScriptingToolchain {
            root: "sdk".into(),
            clang: "clang".into(),
            clangxx: "clang++".into(),
            ar: "llvm-ar".into(),
            sysroot: "sysroot".into(),
            lib_dir: "lib".into(),
            eh_lib_dir: "eh".into(),
            builtins_dir: "builtins".into(),
            major_version: Some(34),
        };
        toolchain.apply_env(&mut command);
        let env: std::collections::BTreeMap<_, _> = command.get_envs().collect();
        assert_eq!(env[std::ffi::OsStr::new("RUSTFLAGS")], None);
        assert_eq!(env[std::ffi::OsStr::new("CARGO_ENCODED_RUSTFLAGS")], None);
        for key in ["LUAU_CXXFLAGS", "CXXFLAGS_wasm32_unknown_unknown"] {
            let flags = env[std::ffi::OsStr::new(key)].unwrap().to_str().unwrap();
            assert!(flags.contains("-fwasm-exceptions") && flags.contains("--sysroot=sysroot"));
        }
        let flags = env[std::ffi::OsStr::new("CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS")]
            .unwrap()
            .to_str()
            .unwrap();
        assert!(flags.contains("-lc++abi") && flags.contains("-L native=eh"));
    }

    #[test]
    fn inspect_root_fails_closed_on_wasi_sdk_above_34() {
        let root = std::env::temp_dir().join(format!("mp-wasi-35-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let bin = root.join("bin");
        let eh = root.join("share/wasi-sysroot/lib/wasm32-wasip1/eh");
        let builtins = root.join("lib/clang/20/lib/wasm32-unknown-wasip1");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&eh).unwrap();
        fs::create_dir_all(&builtins).unwrap();
        for tool in ["clang", "clang++", "llvm-ar"] {
            fs::write(bin.join(exe_name(tool)), b"").unwrap();
        }
        fs::write(
            root.join("share/wasi-sysroot/lib/wasm32-wasip1/libc.a"),
            b"",
        )
        .unwrap();
        for lib in ["libc++.a", "libc++abi.a", "libunwind.a"] {
            fs::write(eh.join(lib), b"").unwrap();
        }
        fs::write(builtins.join("libclang_rt.builtins.a"), b"").unwrap();
        fs::write(root.join("VERSION"), "35.0\n").unwrap();

        let err = match inspect_root(&root) {
            Ok(_) => panic!("wasi-sdk 35 must fail closed"),
            Err(e) => e,
        };
        assert!(err.contains("unsupported wasi-sdk 35"), "{err}");
        assert!(err.contains("34.0"), "{err}");
        let _ = fs::remove_dir_all(&root);
    }
}
