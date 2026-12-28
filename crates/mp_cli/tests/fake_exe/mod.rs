#![allow(dead_code)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn exe_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

pub fn compile(dir: &Path, name: &str, rust_source: &str) -> PathBuf {
    std::fs::create_dir_all(dir).expect("create fake exe dir");
    let src = dir.join(format!("{name}_shim.rs"));
    let out = exe_path(dir, name);
    std::fs::write(&src, rust_source).expect("write fake exe source");
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| OsString::from("rustc"));
    let crate_name = name.replace('-', "_");
    let output = Command::new(rustc)
        .args(["--edition=2021", "-C", "debuginfo=0", "--crate-name"])
        .arg(crate_name)
        .arg(&src)
        .arg("-o")
        .arg(&out)
        .output()
        .expect("invoke rustc for fake exe");
    let _ = std::fs::remove_file(&src);
    assert!(
        output.status.success(),
        "failed to compile fake exe {name}: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    out
}

pub fn prepend_path(fake_bin: &Path) -> OsString {
    std::env::join_paths(
        std::iter::once(fake_bin.to_path_buf()).chain(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        )),
    )
    .expect("join PATH")
}

pub fn isolated_path(dir: &Path) -> OsString {
    std::env::join_paths([dir]).expect("join isolated PATH")
}
