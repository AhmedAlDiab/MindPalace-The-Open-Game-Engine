//! Integration tests for auto-generated `mp_web.json` and fail-closed §0 web ceilings.

use std::fs;

use super::fake_tools::{FAKE_BINDGEN_OK, FAKE_CARGO_OK, path_with, run_mp, write_tool};
use super::helpers::{TempDir, assert_failure, base_project, stdout_json, write_file};

const FAKE_BINDGEN_LARGE_RAW: &str = r#"use std::fs;
use std::path::Path;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--version") {
        println!("wasm-bindgen 0.2.130");
        return;
    }
    let out = Path::new(&args[args.iter().position(|a| a == "--out-dir").unwrap() + 1]);
    let name = &args[args.iter().position(|a| a == "--out-name").unwrap() + 1];
    fs::write(out.join(format!("{name}.js")), "export default async function init() {}\n").unwrap();
    let mut wasm = vec![0u8; 8 * 1024 * 1024 + 64];
    wasm[..8].copy_from_slice(b"\x00asm\x01\x00\x00\x00");
    fs::write(out.join(format!("{name}_bg.wasm")), wasm).unwrap();
}
"#;

const FAKE_BINDGEN_LARGE_GZIP: &str = r#"use std::fs;
use std::path::Path;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--version") {
        println!("wasm-bindgen 0.2.130");
        return;
    }
    let out = Path::new(&args[args.iter().position(|a| a == "--out-dir").unwrap() + 1]);
    let name = &args[args.iter().position(|a| a == "--out-name").unwrap() + 1];
    fs::write(out.join(format!("{name}.js")), "export default async function init() {}\n").unwrap();
    let mut x = 0x9e37_79b9u32;
    let mut wasm = vec![0u8; 3 * 1024 * 1024 + 512 * 1024];
    for b in wasm.iter_mut() {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        *b = x as u8;
    }
    wasm[..8].copy_from_slice(b"\x00asm\x01\x00\x00\x00");
    fs::write(out.join(format!("{name}_bg.wasm")), wasm).unwrap();
}
"#;

#[test]
fn release_web_build_reports_and_enforces_raw_and_gzip_ceilings() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);

    // 1. Under-ceiling release build succeeds and reports budget metrics.
    let ok_bin = temp.join("ok_bin");
    write_tool(&ok_bin, "cargo", FAKE_CARGO_OK);
    write_tool(&ok_bin, "wasm-bindgen", FAKE_BINDGEN_OK);
    let ok_out = temp.join("ok_out");
    let ok = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--release",
            "--out",
            ok_out.to_str().unwrap(),
            "--json",
        ],
        &[("PATH", path_with(&ok_bin))],
    );
    assert_eq!(
        ok.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&ok.stdout),
        String::from_utf8_lossy(&ok.stderr)
    );
    let j = stdout_json(&ok);
    assert_eq!(j["raw_limit"], 8 * 1024 * 1024);
    assert_eq!(j["gzip_limit"], 3 * 1024 * 1024);
    assert!(j["raw_bytes"].as_u64().unwrap() > 0);
    assert!(j["gzip_bytes"].as_u64().unwrap() > 0);

    // 2. Raw overrun on release fails closed with exit 3 and does not publish.
    let raw_bin = temp.join("raw_bin");
    write_tool(&raw_bin, "cargo", FAKE_CARGO_OK);
    write_tool(&raw_bin, "wasm-bindgen", FAKE_BINDGEN_LARGE_RAW);
    let raw_out = temp.join("raw_out");
    let raw_res = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--release",
            "--out",
            raw_out.to_str().unwrap(),
            "--json",
        ],
        &[("PATH", path_with(&raw_bin))],
    );
    let jr = assert_failure(&raw_res, 3, "build web", "budget");
    assert_eq!(jr["violated"], "raw");
    assert!(jr["raw_bytes"].as_u64().unwrap() > jr["raw_limit"].as_u64().unwrap());
    assert!(!raw_out.exists(), "over-budget raw bundle must not publish");

    // 3. --debug build is exempt from §0 release ceilings.
    let dbg_out = temp.join("dbg_out");
    let dbg = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--debug",
            "--out",
            dbg_out.to_str().unwrap(),
            "--json",
        ],
        &[("PATH", path_with(&raw_bin))],
    );
    assert_eq!(dbg.status.code(), Some(0));
    assert!(dbg_out.is_dir());

    // 4. Gzip overrun on release fails closed with exit 3 and does not publish.
    let gz_bin = temp.join("gz_bin");
    write_tool(&gz_bin, "cargo", FAKE_CARGO_OK);
    write_tool(&gz_bin, "wasm-bindgen", FAKE_BINDGEN_LARGE_GZIP);
    let gz_out = temp.join("gz_out");
    let gz_res = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--release",
            "--out",
            gz_out.to_str().unwrap(),
            "--json",
        ],
        &[("PATH", path_with(&gz_bin))],
    );
    let jg = assert_failure(&gz_res, 3, "build web", "budget");
    assert_eq!(jg["violated"], "gzip");
    assert!(jg["gzip_bytes"].as_u64().unwrap() > jg["gzip_limit"].as_u64().unwrap());
    assert!(!gz_out.exists(), "over-budget gzip bundle must not publish");
}

#[test]
fn web_build_auto_generates_manifest_with_extra_scenes_and_honors_existing() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    write_file(&project.join("scenes/level2.scene.json"), "{}");
    let bin = temp.join("bin");
    write_tool(&bin, "cargo", FAKE_CARGO_OK);
    write_tool(&bin, "wasm-bindgen", FAKE_BINDGEN_OK);

    let out_auto = temp.join("out_auto");
    let auto_res = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--out",
            out_auto.to_str().unwrap(),
            "--json",
        ],
        &[("PATH", path_with(&bin))],
    );
    assert_eq!(auto_res.status.code(), Some(0));
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(out_auto.join("mp_web.json")).unwrap()).unwrap();
    let assets = manifest["assets"].as_array().unwrap();
    assert!(assets.iter().any(|v| v == "scenes/level2.scene.json"));
    assert!(assets.iter().any(|v| v == "scenes/main.scene.json"));

    let custom = r#"{"format":1,"project_id":"com.custom.override","scene":"scenes/main.scene.json","seed":7,"scripting":false,"ads":false,"billing":false,"play_games":false,"backend":"webgl2","assets":["assets/data/hello.txt","scenes/main.scene.json"]}"#;
    write_file(&project.join("mp_web.json"), custom);
    let out_custom = temp.join("out_custom");
    let custom_res = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--out",
            out_custom.to_str().unwrap(),
            "--json",
        ],
        &[("PATH", path_with(&bin))],
    );
    assert_eq!(custom_res.status.code(), Some(0));
    let emitted: serde_json::Value =
        serde_json::from_slice(&fs::read(out_custom.join("mp_web.json")).unwrap()).unwrap();
    assert_eq!(emitted["project_id"], "com.custom.override");
    assert_eq!(emitted["seed"], 7);
    assert_eq!(emitted["backend"], "webgl2");
}
