//! Cross-platform native fake-tool executables and bundle snapshot helpers for web build tests.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

use super::helpers::mp;

pub fn assert_bounded_excerpt(value: &Value, needle: &str) {
    let lines = value["error_excerpt"]
        .as_array()
        .unwrap_or_else(|| panic!("error_excerpt must be an array: {value}"));
    assert!(!lines.is_empty(), "error_excerpt must be nonempty: {value}");
    assert!(
        lines.len() <= 20,
        "error_excerpt must be capped at 20 lines: {value}"
    );
    let mut texts = Vec::with_capacity(lines.len());
    for line in lines {
        let text = line.as_str().expect("excerpt line string");
        assert!(
            text.chars().count() <= 300,
            "excerpt line is too long: {text:?}"
        );
        assert!(
            !text.contains('\u{1b}'),
            "ANSI escape must be stripped: {text:?}"
        );
        texts.push(text);
    }
    assert!(
        texts.iter().any(|line| line.contains(needle)),
        "excerpt must contain `{needle}`: {texts:?}"
    );
}

/// Snapshot every file under `root` keyed by slash-separated relative path.
pub fn snapshot_dir(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in fs::read_dir(dir).expect("read snapshot dir") {
            let entry = entry.expect("snapshot entry");
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let relative = path.strip_prefix(root).expect("snapshot path under root");
                let key = relative.to_string_lossy().replace('\\', "/");
                out.insert(key, fs::read(&path).expect("read snapshot file"));
            }
        }
    }
    let mut files = BTreeMap::new();
    walk(root, root, &mut files);
    files
}

pub fn assert_no_temp_dirs(parent: &Path) {
    if !parent.exists() {
        return;
    }
    for entry in fs::read_dir(parent).expect("read output parent") {
        let name = entry
            .expect("output parent entry")
            .file_name()
            .to_string_lossy()
            .into_owned();
        assert!(
            !name.starts_with(".mp-web-stage-"),
            "staging directory left behind: {name}"
        );
        assert!(
            !name.starts_with(".mp-web-backup-"),
            "backup directory left behind: {name}"
        );
    }
}

pub fn path_with(fake_bin: &Path) -> OsString {
    super::fake_exe::prepend_path(fake_bin)
}

pub fn isolated_path(fake_bin: &Path) -> OsString {
    super::fake_exe::isolated_path(fake_bin)
}

pub fn write_tool(bin: &Path, name: &str, rust_source: &str) {
    super::fake_exe::compile(bin, name, rust_source);
}

pub fn run_mp(cwd: Option<&Path>, args: &[&str], envs: &[(&str, OsString)]) -> Output {
    let mut command = Command::new(mp());
    if let Some(dir) = cwd {
        command.current_dir(dir);
    }
    let has_env = |key: &str| envs.iter().any(|(k, _)| *k == key);
    if !has_env("CARGO") {
        command.env_remove("CARGO");
    }
    if !has_env("RUSTC_WRAPPER") {
        command.env_remove("RUSTC_WRAPPER");
    }
    for (key, value) in envs {
        command.env(key, value);
    }
    command.args(args).output().expect("mp runs")
}

pub const FAKE_CARGO_OK: &str = r##"use std::fs;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(path) = std::env::var_os("MP_TEST_CARGO_ARGS") {
        fs::write(path, format!("{}\n", args.join("\n"))).expect("write cargo args");
    }
    if let Some(path) = std::env::var_os("MP_TEST_CARGO_MARKER") {
        fs::write(path, b"").expect("write cargo marker");
    }
    fs::create_dir_all("artifacts").expect("create artifacts");
    fs::write("artifacts/web_demo.wasm", b"\x00asm\x01\x00\x00\x00").expect("write wasm");
    println!("{}", r#"{"reason":"compiler-artifact","manifest_path":"Cargo.toml","target":{"kind":["cdylib"],"crate_types":["cdylib"]},"filenames":["artifacts/web_demo.wasm"]}"#);
}
"##;

pub const FAKE_BINDGEN_OK: &str = r#"use std::fs;
use std::path::Path;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--version") {
        println!("wasm-bindgen 0.2.130");
        return;
    }
    if let Some(path) = std::env::var_os("MP_TEST_BINDGEN_MARKER") {
        fs::write(path, b"").expect("write bindgen marker");
    }
    let mut out_dir = None;
    let mut out_name = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--out-dir" if i + 1 < args.len() => { out_dir = Some(args[i + 1].clone()); i += 2; }
            "--out-name" if i + 1 < args.len() => { out_name = Some(args[i + 1].clone()); i += 2; }
            _ => i += 1,
        }
    }
    let (Some(out_dir), Some(out_name)) = (out_dir, out_name) else {
        eprintln!("missing --out-dir or --out-name");
        std::process::exit(2);
    };
    let out = Path::new(&out_dir);
    let snippets = out.join("snippets").join(&out_name);
    fs::create_dir_all(&snippets).expect("create snippets dir");
    fs::write(out.join(format!("{out_name}.js")), format!("import {{ helper }} from './snippets/{out_name}/helper.js';\nexport default async function init() {{ return helper; }}\n")).expect("write js");
    fs::write(out.join(format!("{out_name}_bg.wasm")), b"\x00asm\x01\x00\x00\x00EXTRA").expect("write bg wasm");
    fs::write(snippets.join("helper.js"), "export const helper = 1;\n").expect("write helper");
}
"#;

pub const FAKE_BINDGEN_MISMATCH: &str = r#"fn main() {
    println!("wasm-bindgen 0.2.129");
}
"#;

pub const FAKE_BINDGEN_FAIL: &str = r#"fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--version") {
        println!("wasm-bindgen 0.2.130");
        return;
    }
    eprintln!("bindgen exploded");
    std::process::exit(3);
}
"#;

pub const FAKE_CARGO_FAIL: &str = r##"fn main() {
    if let Some(path) = std::env::var_os("MP_TEST_CARGO_MARKER") {
        std::fs::write(path, b"").expect("write cargo marker");
    }
    println!("{}", r#"{"reason":"compiler-message","message":{"rendered":"\u001b[31merror[E0425]\u001b[0m: fake compile failed\n"}}"#);
    eprintln!("stderr from fake cargo");
    std::process::exit(101);
}
"##;
