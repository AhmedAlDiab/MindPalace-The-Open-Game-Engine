//! Single-file HTML payload validation helper for `mp build web --validate-only`.

use std::collections::BTreeMap;

/// Validate an inlined single-file `index.html` web bundle and return declared asset count.
pub(super) fn validate_single_file(html: &str, errors: &mut Vec<String>) -> usize {
    let wasm_ok = html
        .split_once("id=\"mp-wasm-b64\"")
        .and_then(|(_, rest)| rest.split_once('>'))
        .and_then(|(_, rest)| rest.split_once("</script>"))
        .is_some_and(|(b64, _)| !b64.trim().is_empty());
    if !wasm_ok {
        errors.push("index.html: single-file bundle missing inlined wasm payload".to_owned());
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
