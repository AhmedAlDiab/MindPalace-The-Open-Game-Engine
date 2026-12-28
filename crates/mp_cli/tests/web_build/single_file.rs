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

    let marker = "<script id=\"mp-wasm-b64\" type=\"application/octet-stream\">";
    let start = html_a.find(marker).expect("wasm script tag") + marker.len();
    let end = start + html_a[start..].find("</script>").expect("closing tag");
    let decoded = decode_base64(&html_a[start..end]);
    assert_eq!(
        decoded, expected_wasm,
        "embedded wasm must decode to exact bytes"
    );
}
