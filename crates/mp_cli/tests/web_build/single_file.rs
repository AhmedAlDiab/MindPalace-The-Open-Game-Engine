//! Single-file HTML bundling tests for `mp build web --single-file`.

use std::fs;
use std::path::Path;

use super::fake_tools::{
    FAKE_BINDGEN_OK, FAKE_CARGO_OK, assert_no_temp_dirs, path_with, run_mp, snapshot_dir,
    write_tool,
};
use super::helpers::{TempDir, assert_failure, base_project, stdout_json};

#[test]
fn inline_modes_reject_sparse_expanded_wasm_before_compression_and_preserve_output() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let bin = temp.join("bin");
    write_tool(&bin, "cargo", FAKE_CARGO_OK);
    write_tool(
        &bin,
        "wasm-bindgen",
        r#"use std::fs;
use std::io::Write;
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
    let mut wasm = fs::File::create(out.join(format!("{name}_bg.wasm"))).unwrap();
    wasm.write_all(b"\0asm\x01\0\0\0\0\xf4\xff\xff\x1f\0").unwrap();
    wasm.set_len(67_108_865).unwrap();
}
"#,
    );
    let out = project.join("dist/web");
    fs::create_dir_all(&out).unwrap();
    fs::write(out.join("index.html"), "previous published output").unwrap();
    let previous = snapshot_dir(&out);
    for mode in ["--single-file", "--playable"] {
        let output = run_mp(
            None,
            &[
                "build",
                "web",
                project.to_str().unwrap(),
                "--debug",
                mode,
                "--json",
            ],
            &[("PATH", path_with(&bin))],
        );
        let value = assert_failure(&output, 4, "build web", "publish");
        assert_eq!(
            value["error"],
            "expanded inline WASM (67108865 B) exceeds safety limit (67108864 B)"
        );
        assert_eq!(
            snapshot_dir(&out),
            previous,
            "{mode} replaced published output"
        );
        assert_no_temp_dirs(&project.join("dist"));
    }
}

#[test]
fn inline_module_failure_preserves_published_output() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let bin = temp.join("bin");
    write_tool(&bin, "cargo", FAKE_CARGO_OK);
    let out = project.join("dist/web");
    fs::create_dir_all(out.join("assets")).unwrap();
    fs::write(out.join("index.html"), "previous published output").unwrap();
    fs::write(out.join("assets/keep.bin"), b"\0\xffprevious asset").unwrap();
    let previous = snapshot_dir(&out);
    for (from, to, reason) in [
        (
            "./snippets/{out_name}/helper.js",
            "./snippets/../helper.js",
            "invalid bindgen snippet path",
        ),
        (
            "./snippets/{out_name}/helper.js",
            "./snippets/{out_name}/missing.js",
            "missing staged bindgen snippet",
        ),
        (
            "import {{ helper }}",
            "import helper",
            "unsupported or ambiguous bindgen module syntax",
        ),
        (
            "    fs::write(snippets.join(\"helper.js\"),",
            "    fs::write(snippets.join(\"duplicate.js\"), \"export const helper = 1;\\n\").unwrap();\n    fs::write(snippets.join(\"helper.js\"),",
            "distinct bindgen snippets have identical module bytes",
        ),
    ] {
        let source = FAKE_BINDGEN_OK.replace(from, to);
        assert_ne!(source, FAKE_BINDGEN_OK, "failure fixture must change glue");
        write_tool(&bin, "wasm-bindgen", &source);
        for mode in ["--single-file", "--playable"] {
            let output = run_mp(
                None,
                &[
                    "build",
                    "web",
                    project.to_str().unwrap(),
                    "--debug",
                    mode,
                    "--json",
                ],
                &[("PATH", path_with(&bin))],
            );
            let value = assert_failure(&output, 4, "build web", "publish");
            assert_eq!(
                value["error"],
                format!("could not inline bindgen module: {reason}")
            );
            assert_eq!(snapshot_dir(&out), previous, "{mode}: {reason}");
            assert_no_temp_dirs(&project.join("dist"));
        }
    }
}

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

fn inlined_gzip(html: &str) -> Vec<u8> {
    let payload = html
        .split_once("id=\"mp-wasm-b64\"")
        .unwrap()
        .1
        .split_once('>')
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    let gzip = decode_base64(payload);
    assert_eq!(&gzip[..10], &[31, 139, 8, 0, 0, 0, 0, 0, 2, 255]);
    gzip
}

fn assert_inlined_helper(html: &str) {
    let rest = html.split_once("const MP_GLUE_JS = ").unwrap().1;
    let glue = serde_json::Deserializer::from_str(rest)
        .into_iter::<String>()
        .next()
        .unwrap()
        .unwrap();
    assert!(!glue.contains("./snippets/"), "unresolved module: {glue}");
    let payload = glue
        .split_once("from 'data:text/javascript;base64,")
        .unwrap()
        .1
        .split_once('\'')
        .unwrap()
        .0;
    assert_eq!(decode_base64(payload), b"export const helper = 1;\n");
    assert_eq!(
        glue,
        format!(
            "import {{ helper }} from 'data:text/javascript;base64,{payload}';\nexport default async function init() {{ return helper; }}\n"
        )
    );
    let files: serde_json::Value = serde_json::from_str(
        html.split_once("const MP_BUNDLED_FILES = ")
            .unwrap()
            .1
            .split_once(";\n")
            .unwrap()
            .0,
    )
    .unwrap();
    assert_eq!(files["snippets/web_demo/helper.js"], payload);
}

fn encode_payload(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut result = String::new();
    for chunk in bytes.chunks(3) {
        let word = (u32::from(chunk[0]) << 16)
            | (u32::from(chunk.get(1).copied().unwrap_or(0)) << 8)
            | u32::from(chunk.get(2).copied().unwrap_or(0));
        result.push(TABLE[(word >> 18) as usize] as char);
        result.push(TABLE[((word >> 12) & 63) as usize] as char);
        result.push(if chunk.len() > 1 {
            TABLE[((word >> 6) & 63) as usize] as char
        } else {
            '='
        });
        result.push(if chunk.len() > 2 {
            TABLE[(word & 63) as usize] as char
        } else {
            '='
        });
    }
    result
}

#[test]
fn single_file_validation_rejects_corrupt_oversized_and_wasi_gzip() {
    let temp = TempDir::new();
    let manifest = encode_payload(br#"{"format":1,"project_id":"demo","scene":"main.scene.json","seed":42,"assets":["main.scene.json"]}"#);
    let original = b"\0asm\x01\0\0\0";
    let gzip = mp_tools::wasm_gzip::encode(original).unwrap();
    let mut corrupt = gzip.clone();
    corrupt[10] ^= 1;
    let mut oversized = gzip.clone();
    let length = oversized.len();
    oversized[length - 4..].copy_from_slice(&(64 * 1024 * 1024 + 1u32).to_le_bytes());
    let mut wasi = original.to_vec();
    wasi.extend_from_slice(b"\x02\x24\x01\x16wasi_snapshot_preview1\x09proc_exit\x00\x00");
    let cases = [
        ("gzip", gzip.clone(), 0),
        ("legacy", original.to_vec(), 0),
        ("corrupt", corrupt, 3),
        ("truncated", gzip[..gzip.len() - 1].to_vec(), 3),
        ("oversized", oversized, 3),
        ("wasi", mp_tools::wasm_gzip::encode(&wasi).unwrap(), 3),
    ];
    for (name, bytes, expected) in cases {
        let payload = encode_payload(&bytes);
        let html = format!(
            "<!doctype html><script id=\"mp-wasm-b64\" type=\"application/octet-stream\">{payload}</script>\n<script>const MP_BUNDLED_FILES = {{\"mp_web.json\":\"{manifest}\",\"main.scene.json\":\"e30=\"}};\nconst MP_GLUE_JS = \"\";\n</script>"
        );
        fs::write(temp.join("index.html"), html).unwrap();
        let output = run_mp(
            None,
            &[
                "build",
                "web",
                temp.path().to_str().unwrap(),
                "--validate-only",
                "--json",
            ],
            &[],
        );
        let value = stdout_json(&output);
        assert_eq!(output.status.code(), Some(expected), "{name}: {value}");
        if name == "wasi" {
            assert!(value.to_string().contains("proc_exit"), "{value}");
        }
    }
}

#[test]
fn single_file_validation_rejects_tampered_inline_modules() {
    let temp = TempDir::new();
    let manifest = encode_payload(br#"{"format":1,"project_id":"demo","scene":"main.scene.json","seed":42,"assets":["main.scene.json"]}"#);
    let wasm = encode_payload(&mp_tools::wasm_gzip::encode(b"\0asm\x01\0\0\0").unwrap());
    let helper = encode_payload(b"export const helper = 1;\n");
    let other = encode_payload(b"export const helper = 2;\n");
    for (specifier, bundled, expected_error) in [
        (
            format!("data:text/javascript;base64,{helper}"),
            helper.as_str(),
            None,
        ),
        (
            "./snippets/web_demo/helper.js".to_owned(),
            helper.as_str(),
            Some("unresolved bindgen module"),
        ),
        (
            format!("data:text/javascript;base64,{other}"),
            helper.as_str(),
            Some("inline bindgen module does not match a bundled snippet"),
        ),
        (
            "data:text/javascript;base64,!!!!".to_owned(),
            "!!!!",
            Some("invalid inline module base64"),
        ),
    ] {
        let glue =
            serde_json::to_string(&format!("import {{ helper }} from '{specifier}';\n")).unwrap();
        let html = format!(
            "<!doctype html><script id=\"mp-wasm-b64\" type=\"application/octet-stream\">{wasm}</script>\n<script>const MP_BUNDLED_FILES = {{\"mp_web.json\":\"{manifest}\",\"main.scene.json\":\"e30=\",\"snippets/web_demo/helper.js\":\"{bundled}\"}};\nconst MP_GLUE_JS = {glue};\n</script>"
        );
        fs::write(temp.join("index.html"), html).unwrap();
        let output = run_mp(
            None,
            &[
                "build",
                "web",
                temp.path().to_str().unwrap(),
                "--validate-only",
                "--json",
            ],
            &[],
        );
        let value = stdout_json(&output);
        assert_eq!(
            output.status.code(),
            Some(if expected_error.is_some() { 3 } else { 0 }),
            "{specifier}: {value}"
        );
        if let Some(error) = expected_error {
            let message = format!("index.html: {error}");
            assert!(
                value["errors"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|entry| entry.as_str() == Some(message.as_str())),
                "{value}"
            );
        }
    }
}

#[test]
fn single_file_validation_rejects_concatenated_glue() {
    let temp = TempDir::new();
    let manifest = encode_payload(br#"{"format":1,"project_id":"demo","scene":"main.scene.json","seed":42,"assets":["main.scene.json"]}"#);
    let wasm = encode_payload(&mp_tools::wasm_gzip::encode(b"\0asm\x01\0\0\0").unwrap());
    for (assignment, expected) in [("\"\";", 0), ("\"\" + \"import('./another.js');\";", 3)] {
        let html = format!(
            "<!doctype html><script id=\"mp-wasm-b64\" type=\"application/octet-stream\">{wasm}</script>\n<script>const MP_BUNDLED_FILES = {{\"mp_web.json\":\"{manifest}\",\"main.scene.json\":\"e30=\"}};\nconst MP_GLUE_JS = {assignment}\n</script>"
        );
        fs::write(temp.join("index.html"), html).unwrap();
        let output = run_mp(
            None,
            &[
                "build",
                "web",
                temp.path().to_str().unwrap(),
                "--validate-only",
                "--json",
            ],
            &[],
        );
        let value = stdout_json(&output);
        assert_eq!(output.status.code(), Some(expected), "{value}");
        if expected == 3 {
            assert_eq!(
                value["errors"],
                serde_json::json!(["index.html: missing or invalid MP_GLUE_JS JSON string"])
            );
        }
    }
}

#[test]
fn validate_only_rejects_matching_leaf_url_after_line_terminator() {
    let temp = TempDir::new();
    let manifest = encode_payload(br#"{"format":1,"project_id":"demo","scene":"main.scene.json","seed":42,"assets":["main.scene.json"]}"#);
    let wasm = encode_payload(b"\0asm\x01\0\0\0");
    for end in ["\n", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
        for (source, forbidden) in [
            (
                format!("// attribution é{end}fetch('https://forbidden.invalid');"),
                true,
            ),
            (
                format!("// attribution é https://ignored.invalid{end}export const helper = 1;"),
                false,
            ),
            (
                format!("export const helper = /'/g; // https://example.org/license{end}"),
                false,
            ),
            (
                format!(
                    "export const helper = /'/g; // https://example.org/license{end}fetch('https://forbidden.invalid');"
                ),
                true,
            ),
            (
                format!("// attribution{end}const s = `outer ${{`https://example.invalid`}}`;"),
                true,
            ),
            (
                format!("// attribution{end}fetch(\"//forbidden.invalid\");"),
                true,
            ),
            (
                format!("// attribution{end}fetch('//forbidden.invalid');"),
                true,
            ),
            (
                format!(
                    "const s = `outer ${{`inner`}}`; // https://ignored.invalid \"//ignored\" '//ignored'{end}export const helper = 1;"
                ),
                false,
            ),
            (
                format!("// attribution{end}export const helper = 'assets/a//b';"),
                false,
            ),
            (
                format!(
                    "let b=2,g=1;if(false){{}}else /a//b/g;fetch('https://evil.example/x');{end}export const helper = 1;"
                ),
                true,
            ),
            (
                format!(
                    "let b=2,g=1;if(false){{}}else /a//b/g;import('./another.js');{end}export const helper = 1;"
                ),
                true,
            ),
        ] {
            let payload = encode_payload(source.as_bytes());
            let glue = serde_json::to_string(&format!(
                "import {{ helper }} from 'data:text/javascript;base64,{payload}';\n"
            ))
            .unwrap();
            let html = format!(
                "<!doctype html><script id=\"mp-wasm-b64\" type=\"application/octet-stream\">{wasm}</script>\n<script>const MP_BUNDLED_FILES = {{\"mp_web.json\":\"{manifest}\",\"main.scene.json\":\"e30=\",\"snippets/helper.js\":\"{payload}\"}};\nconst MP_GLUE_JS = {glue};\n</script>"
            );
            fs::write(temp.join("index.html"), html).unwrap();
            let output = run_mp(
                None,
                &[
                    "build",
                    "web",
                    temp.path().to_str().unwrap(),
                    "--validate-only",
                    "--json",
                ],
                &[],
            );
            let value = stdout_json(&output);
            assert_eq!(
                output.status.code(),
                Some(if forbidden { 3 } else { 0 }),
                "{end:?}: {value}"
            );
            if forbidden {
                let error = if source.contains("/a//b/g") {
                    "unsupported or ambiguous bindgen module syntax"
                } else {
                    "bindgen snippet contains forbidden URL or WASI source"
                };
                assert_eq!(
                    value["errors"],
                    serde_json::json!([format!("index.html: {error}")])
                );
            }
        }
    }
}

#[test]
fn single_file_rejects_hidden_dynamic_imports() {
    let temp = TempDir::new();
    let project = temp.join("project");
    base_project(&project);
    let bin = temp.join("bin");
    write_tool(&bin, "cargo", FAKE_CARGO_OK);
    let marker = "    fs::write(snippets.join(\"helper.js\"),";
    let replacement = format!(
        "    fs::write(out.join(format!(\"{{out_name}}.js\")), std::env::var(\"MP_TEST_GLUE\").unwrap()).unwrap();\n{marker}"
    );
    let source = FAKE_BINDGEN_OK.replace(marker, &replacement);
    assert_ne!(source, FAKE_BINDGEN_OK);
    write_tool(&bin, "wasm-bindgen", &source);
    let out = project.join("dist/web");
    fs::create_dir_all(&out).unwrap();
    fs::write(out.join("index.html"), "previous published output").unwrap();
    let ambiguous_url_errors = [
        "bundle for --portal none contains disallowed external URL: https://evil.example/x",
        "--playable bundle must not contain external http:// or https:// URLs",
    ];
    let mut cases: Vec<_> = [
        ("const n = 1.\nimport('./another.js');", None),
        ("// hidden\rimport('./another.js');", None),
        ("// hidden\u{2028}import('./another.js');", None),
        ("// hidden\u{2029}import('./another.js');", None),
        ("const x = {...import('./another.js')};", None),
        (
            "const y = [... /* comment */ import('./another.js')];",
            None,
        ),
        (
            "let b=2,g=1;if(false){}else /a//b/g;fetch('https://evil.example/x');",
            Some(ambiguous_url_errors),
        ),
        (
            "let b=2,g=1;if(false){}else /a//b/g;import('./another.js');",
            None,
        ),
        (
            "let b=2,g=1;do /a//b/g;while(false);fetch('https://evil.example/x');",
            Some(ambiguous_url_errors),
        ),
    ]
    .into_iter()
    .map(|(glue, expected_errors)| (glue.to_owned(), true, expected_errors))
    .collect();
    for quote in ['\'', '"'] {
        cases.push((
            format!(
                "export default function init() {{ return fetch({quote}//example.invalid{quote}); }}"
            ),
            true,
            None,
        ));
    }
    for end in ["\n", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
        cases.extend([
            (
                format!(
                    "// attribution https://ignored.invalid{end}export default function init() {{}}"
                ),
                false,
                None,
            ),
            (
                format!(
                    "const s = `outer ${{`inner`}}`; // https://ignored.invalid{end}export default function init() {{}}"
                ),
                false,
                None,
            ),
            (
                format!("// attribution{end}fetch('https://forbidden.invalid');"),
                true,
                None,
            ),
            (
                format!("// attribution{end}const s = `outer ${{`https://example.invalid`}}`;"),
                true,
                None,
            ),
            (
                format!(
                    "let b=2,g=1;debugger /* statement */{end}/a//b/g;fetch('https://evil.example/x');"
                ),
                true,
                Some(ambiguous_url_errors),
            ),
            (
                format!(
                    "let b=2,g=1;label:{{break label /* restricted */{end}/a//b/g;fetch('https://evil.example/x');{end}}}"
                ),
                true,
                Some(ambiguous_url_errors),
            ),
            (
                format!(
                    "let b=2,g=1;label:while(false){{continue label /* restricted */{end}/a//b/g;fetch('https://evil.example/x');{end}}}"
                ),
                true,
                Some(ambiguous_url_errors),
            ),
        ]);
        cases.push((
            format!(
                "// attribution '//ignored.invalid' \"//ignored.invalid\"{end}export default function init() {{}}"
            ),
            false,
            None,
        ));
        for quote in ['\'', '"'] {
            cases.extend([
                (
                    format!(
                        "// attribution{end}export default function init() {{ return fetch({quote}//example.invalid{quote}); }}"
                    ),
                    true,
                    None,
                ),
                (
                    format!(
                        "// attribution{end}export default function init() {{ return {quote}assets/a//b{quote}; }}"
                    ),
                    false,
                    None,
                ),
            ]);
        }
    }
    for (glue, forbidden, expected_errors) in cases {
        for (mode_index, mode) in ["--single-file", "--playable"].into_iter().enumerate() {
            let previous = snapshot_dir(&out);
            let output = run_mp(
                None,
                &[
                    "build",
                    "web",
                    project.to_str().unwrap(),
                    "--debug",
                    mode,
                    "--json",
                ],
                &[
                    ("PATH", path_with(&bin)),
                    ("MP_TEST_GLUE", glue.clone().into()),
                ],
            );
            if forbidden {
                let value = assert_failure(&output, 4, "build web", "publish");
                if let Some(errors) = expected_errors {
                    assert_eq!(value["error"], errors[mode_index], "{mode}: {glue:?}");
                } else if glue.contains("import(") {
                    assert_eq!(
                        value["error"],
                        "could not inline bindgen module: unsupported or ambiguous bindgen module syntax"
                    );
                } else if glue.contains("fetch('//") || glue.contains("fetch(\"//") {
                    assert_eq!(
                        value["error"],
                        "bindgen glue contains disallowed protocol-relative URL"
                    );
                } else {
                    assert!(value["error"].as_str().unwrap().contains("https://"));
                }
                assert_eq!(snapshot_dir(&out), previous, "{mode}: {glue:?}");
            } else {
                assert_eq!(output.status.code(), Some(0), "{}", stdout_json(&output));
                let html = fs::read_to_string(out.join("index.html")).unwrap();
                let rest = html.split_once("const MP_GLUE_JS = ").unwrap().1;
                let decoded = serde_json::Deserializer::from_str(rest)
                    .into_iter::<String>()
                    .next()
                    .unwrap()
                    .unwrap();
                assert_eq!(decoded.as_bytes(), glue.as_bytes(), "{mode}: {glue:?}");
                let validated = run_mp(
                    None,
                    &[
                        "build",
                        "web",
                        out.to_str().unwrap(),
                        "--validate-only",
                        "--json",
                    ],
                    &[],
                );
                assert_eq!(
                    validated.status.code(),
                    Some(0),
                    "{}",
                    stdout_json(&validated)
                );
                assert_eq!(stdout_json(&validated)["ok"], true);
            }
            assert_no_temp_dirs(&project.join("dist"));
        }
    }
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
    let regular_glue = fs::read_to_string(regular_out.join("web_demo.js")).unwrap();
    assert_eq!(
        regular_glue,
        "import { helper } from './snippets/web_demo/helper.js';\nexport default async function init() { return helper; }\n"
    );
    assert_eq!(
        fs::read(regular_out.join("snippets/web_demo/helper.js")).unwrap(),
        b"export const helper = 1;\n"
    );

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
    assert_inlined_helper(&html_a);
    assert_eq!(ja["single_file_bytes"].as_u64(), Some(html_a.len() as u64));
    assert!(!html_a.contains("http://"), "unexpected http:// URL");
    assert!(!html_a.contains("https://"), "unexpected https:// URL");
    assert!(
        html_a.contains("decodeURIComponent(") && html_a.contains("try {"),
        "single-file fetch shim must percent-decode keys inside try/catch"
    );
    let shim = html_a.split_once("function normalizeKey(input)").unwrap().1;
    let shim = shim.split_once("function mimeFor(key)").unwrap().0;
    let decoded = shim.find("path = decodeURIComponent(path);").unwrap();
    let membership = shim
        .find("if (!path.startsWith(directory)) return undefined;")
        .unwrap();
    let stripped = shim.find("path = path.slice(directory.length);").unwrap();
    let segments = shim.find("const segments = path.split(\"/\");").unwrap();
    let validated = shim
        .find(r"if (/[\\:#?\x00-\x1f\x7f]/.test(path)) return null;")
        .unwrap();
    assert!(
        decoded < membership
            && membership < stripped
            && stripped < segments
            && segments < validated
    );
    for contract in [
        "directory = decodeURIComponent(doc.pathname.slice(0, doc.pathname.lastIndexOf(\"/\") + 1));",
        "if (/%2f|%5c/i.test(path)) return null;",
        "url.origin !== doc.origin",
        "path = path.replace(/^\\.\\//, \"\");",
        "if (segments.some(s => !s || s === \".\" || s === \"..\")) return null;",
    ] {
        assert!(
            shim.contains(contract),
            "missing fetch-key contract: {contract}"
        );
    }
    assert!(
        html_a.contains("mp preview --port 8080"),
        "single-file boot overlay should recommend `mp preview --port 8080`"
    );

    let gzip = inlined_gzip(&html_a);
    assert_eq!(gzip, mp_tools::wasm_gzip::encode(&expected_wasm).unwrap());
    let decoded = mp_tools::wasm_gzip::decode(&gzip, 64 * 1024 * 1024).unwrap();
    assert_eq!(
        decoded, expected_wasm,
        "embedded wasm must decode to exact bytes"
    );
    for needle in [
        "typeof DecompressionStream !== \"function\"",
        "new DecompressionStream('gzip')",
        "new Response(wasmBytes",
        "module_or_path: wasmBytes",
    ] {
        assert!(html_a.contains(needle), "missing boot contract: {needle}");
    }
    assert!(html_a.find("try {\nconst wasmB64El").is_some());
    let validated = run_mp(
        None,
        &[
            "build",
            "web",
            out_a.to_str().unwrap(),
            "--validate-only",
            "--json",
        ],
        &[],
    );
    assert_eq!(
        validated.status.code(),
        Some(0),
        "{}",
        stdout_json(&validated)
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
    assert_inlined_helper(&html);
    assert!(!html.contains("http://"));
    assert!(!html.contains("https://"));
    assert!(!html.contains("wasi_snapshot_preview1"));
    assert_eq!(
        mp_tools::wasm_gzip::decode(&inlined_gzip(&html), 1024).unwrap(),
        b"\0asm\x01\0\0\0EXTRA"
    );
    assert_eq!(
        inlined_gzip(&html),
        mp_tools::wasm_gzip::encode(b"\0asm\x01\0\0\0EXTRA").unwrap()
    );
    let validated = run_mp(
        None,
        &[
            "build",
            "web",
            out_ok.to_str().unwrap(),
            "--validate-only",
            "--json",
        ],
        &[],
    );
    assert_eq!(
        validated.status.code(),
        Some(0),
        "{}",
        stdout_json(&validated)
    );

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

    let marker = "    fs::write(snippets.join(\"helper.js\"),";
    let replacement = format!(
        "    fs::write(out.join(std::env::var(\"MP_TEST_ASSET_KEY\").unwrap()), std::env::var(\"MP_TEST_ASSET\").unwrap()).unwrap();\n{marker}"
    );
    let source = FAKE_BINDGEN_OK.replace(marker, &replacement);
    assert_ne!(source, FAKE_BINDGEN_OK);
    write_tool(&url_bin, "wasm-bindgen", &source);
    for (key, declaration, code) in [
        (
            "unreferenced.js",
            "const n = 16 / 4; ",
            "fetch('https://forbidden.invalid');",
        ),
        (
            "unreferenced.css",
            "body { font: 16px/1.5 sans-serif; } ",
            "body { background: url('https://forbidden.invalid'); }",
        ),
    ] {
        for end in ["\n", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
            let mut cases = vec![
                (format!("// attribution{end}{code}"), true),
                (
                    format!("// attribution https://ignored.invalid{end}"),
                    false,
                ),
                (
                    format!("{declaration}// https://example.org/license{end}"),
                    false,
                ),
                (format!("{declaration}// attribution{end}{code}"), true),
                (
                    format!("{declaration}/* https://example.org/license */"),
                    false,
                ),
            ];
            if key.ends_with(".css") {
                cases.push((
                    format!(
                        "{declaration}body {{ background: url(https://forbidden.invalid/x); }}"
                    ),
                    true,
                ));
            }
            for (asset, forbidden) in cases {
                let previous = snapshot_dir(&out_ok);
                let output = run_mp(
                    None,
                    &[
                        "build",
                        "web",
                        project.to_str().unwrap(),
                        "--debug",
                        "--playable",
                        "--out",
                        out_ok.to_str().unwrap(),
                        "--json",
                    ],
                    &[
                        ("PATH", path_with(&url_bin)),
                        ("MP_TEST_ASSET_KEY", key.into()),
                        ("MP_TEST_ASSET", asset.clone().into()),
                    ],
                );
                if forbidden {
                    let value = assert_failure(&output, 4, "build web", "publish");
                    assert!(value["error"].as_str().unwrap().starts_with(&format!(
                        "--playable asset `{key}` must not contain external http:// or https:// URLs"
                    )), "{key} {end:?}: {value}");
                    assert_eq!(snapshot_dir(&out_ok), previous, "{key} {end:?}");
                } else {
                    assert_eq!(output.status.code(), Some(0), "{}", stdout_json(&output));
                    let html = fs::read_to_string(out_ok.join("index.html")).unwrap();
                    assert!(html.contains(&encode_payload(asset.as_bytes())));
                }
                assert_no_temp_dirs(temp.path());
            }
        }
    }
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
