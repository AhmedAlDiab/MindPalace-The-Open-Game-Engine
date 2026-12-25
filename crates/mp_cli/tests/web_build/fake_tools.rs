//! Unix fake-tool scripts and bundle snapshot helpers for web build tests.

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
    let mut paths = vec![fake_bin.to_path_buf()];
    if let Some(path) = std::env::var_os("PATH") {
        paths.extend(std::env::split_paths(&path));
    }
    std::env::join_paths(paths).expect("valid PATH")
}

pub fn write_script(bin: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(bin).expect("create fake bin dir");
    let path = bin.join(name);
    fs::write(&path, format!("#!/bin/sh\n{body}")).expect("write fake script");
    let mut permissions = fs::metadata(&path)
        .expect("fake script metadata")
        .permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&path, permissions).expect("chmod fake script");
}

pub fn run_mp(cwd: Option<&Path>, args: &[&str], envs: &[(&str, OsString)]) -> Output {
    let mut command = Command::new(mp());
    if let Some(dir) = cwd {
        command.current_dir(dir);
    }
    for (key, value) in envs {
        command.env(key, value);
    }
    command.args(args).output().expect("mp runs")
}

pub const FAKE_CARGO_OK: &str = r#"if [ -n "$MP_TEST_CARGO_ARGS" ]; then
  printf '%s\n' "$@" > "$MP_TEST_CARGO_ARGS"
fi
if [ -n "$MP_TEST_CARGO_MARKER" ]; then
  : > "$MP_TEST_CARGO_MARKER"
fi
mkdir -p artifacts
printf '\000\141\163\155\001\000\000\000' > artifacts/web_demo.wasm
printf '{"reason":"compiler-artifact","manifest_path":"Cargo.toml","target":{"kind":["cdylib"],"crate_types":["cdylib"]},"filenames":["artifacts/web_demo.wasm"]}\n'
"#;

pub const FAKE_BINDGEN_OK: &str = r#"if [ "$1" = "--version" ]; then
  printf 'wasm-bindgen 0.2.130\n'
  exit 0
fi
if [ -n "$MP_TEST_BINDGEN_MARKER" ]; then
  : > "$MP_TEST_BINDGEN_MARKER"
fi
out_dir=
out_name=
while [ "$#" -gt 0 ]; do
  case "$1" in
    --out-dir) out_dir=$2; shift 2 ;;
    --out-name) out_name=$2; shift 2 ;;
    *) shift ;;
  esac
done
if [ -z "$out_dir" ] || [ -z "$out_name" ]; then
  printf 'missing --out-dir or --out-name\n' >&2
  exit 2
fi
mkdir -p "$out_dir/snippets/$out_name"
printf 'export default async function init() {}\n' > "$out_dir/$out_name.js"
printf '\000\141\163\155\001\000\000\000EXTRA' > "$out_dir/${out_name}_bg.wasm"
printf 'export const helper = 1;\n' > "$out_dir/snippets/$out_name/helper.js"
"#;

pub const FAKE_BINDGEN_MISMATCH: &str = r#"printf 'wasm-bindgen 0.2.129\n'
"#;

pub const FAKE_BINDGEN_FAIL: &str = r#"if [ "$1" = "--version" ]; then
  printf 'wasm-bindgen 0.2.130\n'
  exit 0
fi
printf 'bindgen exploded\n' >&2
exit 3
"#;

pub const FAKE_CARGO_FAIL: &str = r#"if [ -n "$MP_TEST_CARGO_MARKER" ]; then
  : > "$MP_TEST_CARGO_MARKER"
fi
printf '%s\n' '{"reason":"compiler-message","message":{"rendered":"\u001b[31merror[E0425]\u001b[0m: fake compile failed\n"}}'
printf 'stderr from fake cargo\n' >&2
exit 101
"#;
