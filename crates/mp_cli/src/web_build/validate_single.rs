//! Single-file HTML payload validation helper for `mp build web --validate-only`.

use std::collections::BTreeMap;

const WASM_MAGIC_HEADER: &[u8; 8] = b"\0asm\x01\0\0\0";

/// Validate an inlined single-file `index.html` web bundle and return declared asset count.
pub(super) fn validate_single_file(html: &str, errors: &mut Vec<String>) -> usize {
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
            Some(bytes) if !bytes.starts_with(WASM_MAGIC_HEADER) => {
                errors.push(
                    "index.html: inlined wasm payload missing valid \\0asm v1 magic header"
                        .to_owned(),
                );
            }
            Some(bytes) => {
                let js_text = html
                    .split_once("const MP_GLUE_JS = ")
                    .map(|(_, rest)| rest)
                    .unwrap_or("");
                if let Err(msg) = super::wasi_scan::verify_no_wasi_imports(&bytes, js_text) {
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

fn decode_base64(input: &str) -> Option<Vec<u8>> {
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
             <script>const MP_BUNDLED_FILES = {{\"{}\": \"{manifest_b64}\", \"scenes/main.scene.json\": \"{scene_b64}\"}};\n</script>",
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
}
