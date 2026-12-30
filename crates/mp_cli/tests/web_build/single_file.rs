//! Single-file HTML bundling tests for `mp build web --single-file`.

use std::fs;
use std::path::Path;

use super::fake_tools::{FAKE_BINDGEN_OK, FAKE_CARGO_OK, path_with, run_mp, write_tool};
use super::helpers::{TempDir, base_project, stdout_json};

fn decode_base64(input: &str) -> Vec<u8> {
    let val = |b: u8| -> u8 {
        match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => 0,
        }
    };
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        if chunk.len() < 4 {
            break;
        }
        let n = ((val(chunk[0]) as u32) << 18)
            | ((val(chunk[1]) as u32) << 12)
            | ((val(chunk[2]) as u32) << 6)
            | (val(chunk[3]) as u32);
        out.push(((n >> 16) & 0xFF) as u8);
        if chunk[2] != b'=' {
            out.push(((n >> 8) & 0xFF) as u8);
        }
        if chunk[3] != b'=' {
            out.push((n & 0xFF) as u8);
        }
    }
    out
}

#[test]
fn build_web_single_file_is_deterministic_offline_and_embeds_exact_wasm() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let bin = temp.join("bin");
    write_tool(&bin, "cargo", FAKE_CARGO_OK);
    write_tool(&bin, "wasm-bindgen", FAKE_BINDGEN_OK);
    let envs = vec![("PATH", path_with(&bin))];

    // First build regular bundle to capture exact wasm bytes.
    let regular_out = temp.join("regular");
    let reg = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--out",
            regular_out.to_str().unwrap(),
            "--json",
        ],
        &envs,
    );
    assert_eq!(
        reg.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&reg.stderr)
    );
    let regular_html = fs::read_to_string(regular_out.join("index.html")).expect("regular html");
    assert!(
        regular_html.contains("mp preview --port 8080"),
        "regular bundle boot overlay should recommend `mp preview --port 8080`"
    );
    let expected_wasm = fs::read(regular_out.join("web_demo_bg.wasm")).expect("regular wasm");

    let out_a = temp.join("sf_a");
    let out_b = temp.join("sf_b");
    let run_sf = |out: &Path| {
        run_mp(
            None,
            &[
                "build",
                "web",
                project.to_str().unwrap(),
                "--out",
                out.to_str().unwrap(),
                "--single-file",
                "--json",
            ],
            &envs,
        )
    };
    let ra = run_sf(&out_a);
    let rb = run_sf(&out_b);
    assert_eq!(
        ra.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&ra.stderr)
    );
    assert_eq!(
        rb.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&rb.stderr)
    );

    let ja = stdout_json(&ra);
    assert_eq!(ja["single_file"], true);
    assert_eq!(ja["bundle_file_count"], 1);
    let entries_a: Vec<_> = fs::read_dir(&out_a)
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(entries_a, vec!["index.html"]);

    let html_a = fs::read_to_string(out_a.join("index.html")).unwrap();
    let html_b = fs::read_to_string(out_b.join("index.html")).unwrap();
    assert_eq!(html_a, html_b, "single-file output must be deterministic");
    assert_eq!(ja["single_file_bytes"].as_u64(), Some(html_a.len() as u64));
    assert!(!html_a.contains("http://"), "unexpected http:// URL");
    assert!(!html_a.contains("https://"), "unexpected https:// URL");
    assert!(
        html_a.contains("decodeURIComponent(") && html_a.contains("try {"),
        "single-file fetch shim must percent-decode keys inside try/catch"
    );
    assert!(
        html_a.contains("mp preview --port 8080"),
        "single-file boot overlay should recommend `mp preview --port 8080`"
    );

    let marker = "<script id=\"mp-wasm-b64\" type=\"application/octet-stream\">";
    let start = html_a.find(marker).expect("wasm script tag") + marker.len();
    let end = start + html_a[start..].find("</script>").expect("closing tag");
    let decoded = decode_base64(&html_a[start..end]);
    assert_eq!(
        decoded, expected_wasm,
        "embedded wasm must decode to exact bytes"
    );
}

#[test]
fn build_web_playable_enforces_budget_and_offline_gates() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let bin = temp.join("bin");
    write_tool(&bin, "cargo", FAKE_CARGO_OK);
    write_tool(&bin, "wasm-bindgen", FAKE_BINDGEN_OK);
    let envs = vec![("PATH", path_with(&bin))];

    // 1. Passing --playable implies --single-file and reports headroom.
    let out_ok = temp.join("playable_ok");
    let ok = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--out",
            out_ok.to_str().unwrap(),
            "--playable",
            "--json",
        ],
        &envs,
    );
    assert_eq!(
        ok.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let jo = stdout_json(&ok);
    let sf_bytes = jo["single_file_bytes"].as_u64().expect("single_file_bytes");
    let default_max = 5u64 * 1024 * 1024;
    assert_eq!(jo["single_file"], true);
    assert_eq!(jo["playable"], true);
    assert_eq!(jo["playable_max_bytes"], default_max);
    assert_eq!(jo["playable_headroom_bytes"], default_max - sf_bytes);
    assert_eq!(jo["bundle_file_count"], 1);
    assert_eq!(
        fs::canonicalize(jo["out_dir"].as_str().unwrap()).unwrap(),
        fs::canonicalize(&out_ok).unwrap()
    );
    let html = fs::read_to_string(out_ok.join("index.html")).unwrap();
    assert!(!html.contains("http://"));
    assert!(!html.contains("https://"));
    assert!(!html.contains("wasi_snapshot_preview1"));

    // 2. Failing closed when --max-bytes is exceeded.
    let out_over = temp.join("playable_over");
    let over = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--out",
            out_over.to_str().unwrap(),
            "--playable",
            "--max-bytes",
            "128",
            "--json",
        ],
        &envs,
    );
    assert_eq!(over.status.code(), Some(4));
    let jover = stdout_json(&over);
    assert_eq!(jover["ok"], false);
    assert_eq!(jover["error_class"], "publish");
    assert!(jover["error"].as_str().unwrap().contains("exceeds"));
    assert!(
        !out_over.exists(),
        "oversized playable must not be published"
    );

    // 3. Reject --max-bytes without --playable.
    let bad_flag = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--max-bytes",
            "1024",
            "--json",
        ],
        &envs,
    );
    assert_eq!(bad_flag.status.code(), Some(1));

    // 4. Failing closed on wasi_snapshot_preview1 import in wasm.
    let wasi_bin = temp.join("wasi_bin");
    write_tool(&wasi_bin, "cargo", FAKE_CARGO_OK);
    write_tool(
        &wasi_bin,
        "wasm-bindgen",
        r#"use std::fs;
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
    fs::write(out.join(format!("{name}_bg.wasm")), b"\x00asm\x01\x00\x00\x00wasi_snapshot_preview1").unwrap();
}
"#,
    );
    let wasi_res = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--out",
            temp.join("playable_wasi").to_str().unwrap(),
            "--playable",
            "--json",
        ],
        &[("PATH", path_with(&wasi_bin))],
    );
    assert_eq!(wasi_res.status.code(), Some(4));
    let jwasi = stdout_json(&wasi_res);
    assert_eq!(jwasi["error_class"], "publish");
    assert!(
        jwasi["error"]
            .as_str()
            .unwrap()
            .contains("wasi_snapshot_preview1")
    );

    // 5. Failing closed on external https:// URL in JS glue.
    let url_bin = temp.join("url_bin");
    write_tool(&url_bin, "cargo", FAKE_CARGO_OK);
    write_tool(
        &url_bin,
        "wasm-bindgen",
        r#"use std::fs;
use std::path::Path;
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--version") {
        println!("wasm-bindgen 0.2.130");
        return;
    }
    let out = Path::new(&args[args.iter().position(|a| a == "--out-dir").unwrap() + 1]);
    let name = &args[args.iter().position(|a| a == "--out-name").unwrap() + 1];
    fs::write(out.join(format!("{name}.js")), "export const u = 'https://example.com'; export default async function init() {}\n").unwrap();
    fs::write(out.join(format!("{name}_bg.wasm")), b"\x00asm\x01\x00\x00\x00").unwrap();
}
"#,
    );
    let url_res = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--out",
            temp.join("playable_url").to_str().unwrap(),
            "--playable",
            "--json",
        ],
        &[("PATH", path_with(&url_bin))],
    );
    assert_eq!(url_res.status.code(), Some(4));
    assert_eq!(stdout_json(&url_res)["error_class"], "publish");
}

#[test]
fn web_build_no_shell_omits_index_html_and_emits_wasm_js_manifest() {
    let temp = TempDir::new();
    let project = temp.join("proj");
    let out_dir = temp.join("out_no_shell");
    base_project(&project);
    let bin = temp.join("bin");
    write_tool(&bin, "cargo", FAKE_CARGO_OK);
    write_tool(&bin, "wasm-bindgen", FAKE_BINDGEN_OK);
    let envs = [("PATH", path_with(&bin))];

    let res = run_mp(
        None,
        &[
            "build",
            "web",
            project.to_str().unwrap(),
            "--out",
            out_dir.to_str().unwrap(),
            "--no-shell",
            "--json",
        ],
        &envs,
    );
    assert_eq!(
        res.status.code(),
        Some(0),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&res.stdout),
        String::from_utf8_lossy(&res.stderr)
    );
    let json = stdout_json(&res);
    assert_eq!(json["ok"], true);
    assert_eq!(json["shell"], false);
    assert!(!out_dir.join("index.html").exists());
    assert!(out_dir.join("mp_web.json").is_file());
    assert!(
        out_dir.join("demo_bg.wasm").is_file()
            || out_dir
                .read_dir()
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().ends_with(".wasm"))
    );
    assert!(
        out_dir
            .read_dir()
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().ends_with(".js"))
    );
}
