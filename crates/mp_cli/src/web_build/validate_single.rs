//! Single-file HTML payload validation helper for `mp build web --validate-only`.

use std::collections::BTreeMap;

const WASM_MAGIC_HEADER: &[u8; 8] = b"\0asm\x01\0\0\0";

/// Validate an inlined single-file `index.html` web bundle and return declared asset count.
pub(super) fn validate_single_file(html: &str, errors: &mut Vec<String>) -> usize {
    let glue = html
        .split_once("const MP_GLUE_JS = ")
        .and_then(|(_, rest)| {
            let mut values = serde_json::Deserializer::from_str(rest).into_iter::<String>();
            let glue = values.next()?.ok()?;
            rest[values.byte_offset()..]
                .trim_start_matches([' ', '\t', '\r', '\n'])
                .starts_with(';')
                .then_some(glue)
        });
    if glue.is_none() {
        errors.push("index.html: missing or invalid MP_GLUE_JS JSON string".to_owned());
    }
    match html
        .split_once("id=\"mp-wasm-b64\"")
        .and_then(|(_, rest)| rest.split_once('>'))
        .and_then(|(_, rest)| rest.split_once("</script>"))
        .map(|(b64, _)| b64.trim())
        .filter(|b64| !b64.is_empty())
    {
        None => {
            errors.push("index.html: single-file bundle missing inlined wasm payload".to_owned());
        }
        Some(wasm_b64) => match decode_base64(wasm_b64) {
            None => {
                errors.push("index.html: invalid base64 for inlined wasm payload".to_owned());
            }
            Some(bytes) => {
                let bytes = match decode_wasm(&bytes, super::single_file::MAX_INLINE_WASM_BYTES) {
                    Ok(bytes) => bytes,
                    Err(message) => {
                        errors.push(format!("index.html: {message}"));
                        Vec::new()
                    }
                };
                if !bytes.is_empty()
                    && let Err(msg) = super::wasi_scan::verify_no_wasi_imports(
                        &bytes,
                        glue.as_deref().unwrap_or(""),
                    )
                {
                    errors.push(msg);
                }
            }
        },
    }
    let Some(map_json) = html
        .split_once("const MP_BUNDLED_FILES = ")
        .and_then(|(_, rest)| rest.split_once(";\n"))
        .map(|(obj, _)| obj.trim())
    else {
        errors.push("index.html: single-file bundle missing MP_BUNDLED_FILES".to_owned());
        return 0;
    };
    let files: BTreeMap<String, String> = match serde_json::from_str(map_json) {
        Ok(m) => m,
        Err(e) => {
            errors.push(format!("index.html: invalid MP_BUNDLED_FILES JSON: {e}"));
            return 0;
        }
    };
    if let Some(glue) = &glue
        && let Err(message) = super::inline_modules::validate_glue(glue, &files)
    {
        errors.push(format!("index.html: {message}"));
    }
    let Some(manifest_b64) = files.get(mp_web::DEFAULT_MANIFEST_PATH) else {
        errors.push("index.html: single-file bundle missing inlined mp_web.json".to_owned());
        return 0;
    };
    let Some(manifest_bytes) = decode_base64(manifest_b64) else {
        errors.push("index.html: invalid base64 for inlined mp_web.json".to_owned());
        return 0;
    };
    let manifest: mp_web::BundleManifest = match serde_json::from_slice(&manifest_bytes) {
        Ok(m) => m,
        Err(e) => {
            errors.push(format!("invalid inlined mp_web.json: {e}"));
            return 0;
        }
    };
    if let Err(msg) = manifest.validate(&mp_web::WebOptions::default()) {
        errors.push(format!("mp_web.json: {msg}"));
    }
    for rel in &manifest.assets {
        if let Err(msg) = mp_web::validate_bundle_path(rel) {
            errors.push(format!("mp_web.json: invalid asset path `{rel}`: {msg}"));
        }
        if !files.contains_key(rel) {
            errors.push(format!("missing inlined asset: {rel}"));
        }
    }
    manifest.assets.len()
}

/// Decode canonical gzip, accepting only magic-identified legacy raw v1 payloads.
fn decode_wasm(bytes: &[u8], max_bytes: usize) -> Result<Vec<u8>, String> {
    if bytes.starts_with(WASM_MAGIC_HEADER) {
        if bytes.len() > max_bytes {
            return Err("inlined wasm exceeds decoded size limit".to_owned());
        }
        return Ok(bytes.to_vec());
    }
    let decoded = mp_tools::wasm_gzip::decode(bytes, max_bytes).map_err(|error| {
        format!("invalid gzip wasm payload (requires valid \\0asm v1 magic header): {error}")
    })?;
    if !decoded.starts_with(WASM_MAGIC_HEADER) {
        return Err("inlined wasm payload missing valid \\0asm v1 magic header".to_owned());
    }
    Ok(decoded)
}

/// Decode bundle payloads; inline modules additionally enforce canonical encoding.
pub(super) fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let val = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.as_chunks::<4>().0 {
        let a = val(chunk[0])?;
        let b = val(chunk[1])?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2])?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3])?;
                out.push((c << 6) | d);
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html_with_wasm(wasm_b64: &str) -> String {
        let manifest = r#"{"format":1,"project_id":"demo","scene":"scenes/main.scene.json","seed":42,"assets":["scenes/main.scene.json"]}"#;
        let manifest_b64 = super::super::single_file::encode_base64(manifest.as_bytes());
        let scene_b64 = super::super::single_file::encode_base64(b"{}");
        format!(
            "<script id=\"mp-wasm-b64\" type=\"text/plain\">{wasm_b64}</script>\n\
             <script>const MP_GLUE_JS = \"\";\nconst MP_BUNDLED_FILES = {{\"{}\": \"{manifest_b64}\", \"scenes/main.scene.json\": \"{scene_b64}\"}};\n</script>",
            mp_web::DEFAULT_MANIFEST_PATH
        )
    }

    #[test]
    fn validates_inlined_wasm_base64_and_magic_header() {
        let mut errors = Vec::new();
        let valid_b64 = super::super::single_file::encode_base64(WASM_MAGIC_HEADER);
        validate_single_file(&html_with_wasm(&valid_b64), &mut errors);
        assert!(errors.is_empty(), "valid wasm rejected: {errors:?}");

        let mut bad_b64_errors = Vec::new();
        validate_single_file(&html_with_wasm("!!!not-base64!!!"), &mut bad_b64_errors);
        assert!(
            bad_b64_errors.iter().any(|e| e.contains("invalid base64")),
            "{bad_b64_errors:?}"
        );

        let mut bad_magic_errors = Vec::new();
        let not_wasm = super::super::single_file::encode_base64(b"not-a-wasm-binary");
        validate_single_file(&html_with_wasm(&not_wasm), &mut bad_magic_errors);
        assert!(
            bad_magic_errors.iter().any(|e| e.contains("magic header")),
            "{bad_magic_errors:?}"
        );
    }

    #[test]
    fn glue_assignment_requires_json_string_and_terminator() {
        let wasm = super::super::single_file::encode_base64(WASM_MAGIC_HEADER);
        let html = html_with_wasm(&wasm);
        for glue in [
            "",
            "export default function init() {}",
            "const x = ';\\\"\\\\n';\n",
        ] {
            let json = serde_json::to_string(glue).unwrap();
            for whitespace in ["", " \t\r\n"] {
                let assignment = format!("const MP_GLUE_JS = {json}{whitespace};");
                let fixture = html.replace("const MP_GLUE_JS = \"\";", &assignment);
                let mut errors = Vec::new();
                validate_single_file(&fixture, &mut errors);
                assert!(errors.is_empty(), "{assignment}: {errors:?}");
            }
        }
        for expression in [
            "\"\" + \"import('./another.js')\";",
            "\"\"",
            "\"\" * 2;",
            "\"\" /* comment */;",
            "\"\" // comment\n;",
            "42;",
        ] {
            let assignment = format!("const MP_GLUE_JS = {expression}");
            let fixture = html.replace("const MP_GLUE_JS = \"\";", &assignment);
            let mut errors = Vec::new();
            validate_single_file(&fixture, &mut errors);
            assert!(
                errors
                    .iter()
                    .any(|e| e == "index.html: missing or invalid MP_GLUE_JS JSON string"),
                "{assignment}: {errors:?}"
            );
        }
    }

    #[test]
    fn gzip_validation_checks_corruption_expansion_and_compressed_wasi() {
        let gzip = mp_tools::wasm_gzip::encode(WASM_MAGIC_HEADER).unwrap();
        assert_eq!(decode_wasm(&gzip, 8).unwrap(), WASM_MAGIC_HEADER);
        assert_eq!(
            decode_wasm(WASM_MAGIC_HEADER, 8).unwrap(),
            WASM_MAGIC_HEADER
        );
        assert!(decode_wasm(&gzip, 7).is_err());
        assert!(decode_wasm(WASM_MAGIC_HEADER, 7).is_err());
        for index in [0, 10, gzip.len() - 8, gzip.len() - 1] {
            let mut corrupt = gzip.clone();
            corrupt[index] ^= 1;
            assert!(decode_wasm(&corrupt, 1024).is_err());
        }
        assert!(decode_wasm(&gzip[..gzip.len() - 1], 1024).is_err());
        let mut wasm = WASM_MAGIC_HEADER.to_vec();
        wasm.extend_from_slice(b"\x02\x24\x01\x16wasi_snapshot_preview1\x09proc_exit\x00\x00");
        let gzip = mp_tools::wasm_gzip::encode(&wasm).unwrap();
        let b64 = super::super::single_file::encode_base64(&gzip);
        let mut errors = Vec::new();
        validate_single_file(&html_with_wasm(&b64), &mut errors);
        assert!(
            errors.iter().any(|error| error.contains("proc_exit")),
            "{errors:?}"
        );
    }
}
