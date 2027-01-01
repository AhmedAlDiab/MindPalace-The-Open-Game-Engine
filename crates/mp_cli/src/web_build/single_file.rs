//! Self-contained single-file HTML bundler for `mp build web --single-file`.
//!
//! Uses a pure-Rust RFC 4648 base64 encoder (zero new crates) to inline the
//! JS glue, `.wasm` binary, and staged scene/asset files into one deterministic
//! `index.html` with a virtual `fetch` shim and `0` external URLs.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use super::error::{ErrorClass, Failure};

/// Maximum permitted size for a single-file HTML bundle (`64 MiB`).
pub(crate) const MAX_SINGLE_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// Default maximum permitted size for a `--playable` HTML bundle (`5 MiB`).
pub(crate) const PLAYABLE_DEFAULT_MAX_BYTES: u64 = 5 * 1024 * 1024;
/// Maximum expanded WASM payload accepted by inline producers and validators.
pub(super) const MAX_INLINE_WASM_BYTES: usize = 64 * 1024 * 1024;
const WASI_IMPORT: &[u8] = b"wasi_snapshot_preview1";

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Reject expanded inline WASM above the shared safety cap before compression.
pub(super) fn check_inline_wasm_size(bytes: u64) -> Result<(), Failure> {
    if bytes > MAX_INLINE_WASM_BYTES as u64 {
        return Err(Failure::new(
            ErrorClass::Publish,
            format!(
                "expanded inline WASM ({bytes} B) exceeds safety limit ({MAX_INLINE_WASM_BYTES} B)"
            ),
        ));
    }
    Ok(())
}

/// Encode `input` as standard RFC 4648 base64.
pub(crate) fn encode_base64(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(B64_TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn collect_files(
    root: &Path,
    dir: &Path,
    out: &mut BTreeMap<String, Vec<u8>>,
) -> Result<(), Failure> {
    let entries = fs::read_dir(dir).map_err(|error| {
        Failure::new(
            ErrorClass::Publish,
            format!("could not read staged directory {}: {error}", dir.display()),
        )
    })?;
    for entry in entries {
        let entry = entry.map_err(|error| {
            Failure::new(
                ErrorClass::Publish,
                format!("could not read dir entry: {error}"),
            )
        })?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path).map_err(|error| {
            Failure::new(
                ErrorClass::Publish,
                format!("could not inspect {}: {error}", path.display()),
            )
        })?;
        if meta.is_dir() {
            collect_files(root, &path, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|_| Failure::new(ErrorClass::Publish, "staged path escaped stage root"))?;
            let key = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            if key == "index.html" {
                continue;
            }
            let bytes = fs::read(&path).map_err(|error| {
                Failure::new(
                    ErrorClass::Publish,
                    format!("could not read staged file `{key}`: {error}"),
                )
            })?;
            out.insert(key, bytes);
        }
    }
    Ok(())
}

fn escape_script_tag(js: &str) -> String {
    js.replace("</script", "<\\/script")
        .replace("</SCRIPT", "<\\/SCRIPT")
}

/// Collapse a staged web output directory into a single deterministic `index.html`.
pub(crate) fn bundle_stage(
    stage: &Path,
    out_name: &str,
    playable_max_bytes: Option<u64>,
    portal: super::portal::PortalTarget,
    asset_sizes: &[(String, u64)],
) -> Result<u64, Failure> {
    let mut files = BTreeMap::new();
    collect_files(stage, stage, &mut files)?;

    let js_key = format!("{out_name}.js");
    let wasm_key = format!("{out_name}_bg.wasm");
    let js_bytes = files.remove(&js_key).ok_or_else(|| {
        Failure::new(
            ErrorClass::Publish,
            format!("missing staged JS glue `{js_key}`"),
        )
    })?;
    let wasm_bytes = files.remove(&wasm_key).ok_or_else(|| {
        Failure::new(
            ErrorClass::Publish,
            format!("missing staged wasm `{wasm_key}`"),
        )
    })?;
    let js_text = String::from_utf8(js_bytes).map_err(|_| {
        Failure::new(
            ErrorClass::Publish,
            format!("staged JS glue `{js_key}` is not valid UTF-8"),
        )
    })?;
    if playable_max_bytes.is_some()
        && (wasm_bytes
            .windows(WASI_IMPORT.len())
            .any(|w| w == WASI_IMPORT)
            || js_text.contains("wasi_snapshot_preview1"))
    {
        return Err(Failure::new(
            ErrorClass::Publish,
            "--playable bundle must not import wasi_snapshot_preview1",
        ));
    }
    check_inline_wasm_size(wasm_bytes.len() as u64)?;
    let inspection = super::inline_modules::strip_lexed_comments(&js_text);
    if inspection.contains("\"//") || inspection.contains("'//") {
        return Err(Failure::new(
            ErrorClass::Publish,
            "bindgen glue contains disallowed protocol-relative URL",
        ));
    }
    if playable_max_bytes.is_some() {
        if super::validate::has_external_url(&inspection) {
            let stripped = super::url_scan::strip_js_css_comments(&js_text);
            let detail = super::url_scan::first_external_url_snippet(&stripped)
                .map(|s| format!(": `{s}`"))
                .unwrap_or_default();
            return Err(Failure::new(
                ErrorClass::Publish,
                format!(
                    "--playable bundle must not contain external http:// or https:// URLs{detail}"
                ),
            ));
        }
        for (key, bytes) in &files {
            if super::url_scan::is_license_asset(key) {
                continue;
            }
            if let Ok(text) = std::str::from_utf8(bytes) {
                let lower = key.to_ascii_lowercase();
                let (found, scan_text) = if lower.ends_with(".js") || lower.ends_with(".css") {
                    let s = super::url_scan::strip_js_css_comments(text);
                    let found = if lower.ends_with(".css") {
                        super::url_scan::contains_external_url_in_css(text)
                    } else {
                        super::url_scan::contains_external_url_in_js(text)
                    };
                    (found, s)
                } else {
                    let t = text.to_ascii_lowercase();
                    (
                        t.contains("http://") || t.contains("https://"),
                        text.to_owned(),
                    )
                };
                if found {
                    let detail = super::url_scan::first_external_url_snippet(&scan_text)
                        .map(|s| format!(": `{s}`"))
                        .unwrap_or_default();
                    return Err(Failure::new(
                        ErrorClass::Publish,
                        format!(
                            "--playable asset `{key}` must not contain external http:// or https:// URLs{detail}"
                        ),
                    ));
                }
            }
        }
    } else {
        portal.verify_external_urls(&inspection)?;
    }
    drop(inspection);
    let rewritten = super::inline_modules::rewrite_glue(&js_text, &files).map_err(|message| {
        Failure::new(
            ErrorClass::Publish,
            format!("could not inline bindgen module: {message}"),
        )
    })?;
    let compressed = mp_tools::wasm_gzip::encode(&wasm_bytes).map_err(|error| {
        Failure::new(ErrorClass::Publish, format!("could not gzip wasm: {error}"))
    })?;
    let wasm_b64 = encode_base64(&compressed);
    let mut asset_map = BTreeMap::new();
    for (key, bytes) in &files {
        asset_map.insert(key.clone(), encode_base64(bytes));
    }
    let assets_json = serde_json::to_string(&asset_map)
        .map_err(|e| Failure::new(ErrorClass::Publish, format!("serialize assets: {e}")))?;
    let js_json = serde_json::to_string(&rewritten)
        .map_err(|e| Failure::new(ErrorClass::Publish, format!("serialize JS glue: {e}")))?
        .replace('<', "\\u003c");
    let canvas_id = mp_web::DEFAULT_CANVAS_ID;
    let portal_inline = {
        let mut s = String::new();
        if playable_max_bytes.is_none() {
            for url in portal.external_sdk_scripts() {
                s.push_str(&format!("<script src=\"{url}\"></script>\n"));
            }
        }
        if let Some(bridge) = portal.bridge_js() {
            let safe = escape_script_tag(bridge);
            s.push_str(&format!("<script>\n{safe}</script>\n"));
        }
        s
    };
    let html = super::html::render_single_file_html(
        canvas_id,
        &portal_inline,
        &wasm_b64,
        &assets_json,
        &wasm_key,
        &js_json,
    );
    if playable_max_bytes.is_some() {
        let cleaned_html = super::url_scan::strip_html_comments_and_script_comments(&html);
        if cleaned_html.contains("http://") || cleaned_html.contains("https://") {
            let detail = super::url_scan::first_external_url_snippet(&cleaned_html)
                .map(|s| format!(": `{s}`"))
                .unwrap_or_default();
            return Err(Failure::new(
                ErrorClass::Publish,
                format!(
                    "--playable bundle must not contain external http:// or https:// URLs{detail}"
                ),
            ));
        }
    } else {
        portal.verify_external_urls(&html)?;
    }
    let total_bytes = html.len() as u64;
    if let Some(limit) = playable_max_bytes {
        if total_bytes > limit {
            let top = super::budget::top_largest_assets(asset_sizes, 3);
            let mut extra = serde_json::Map::new();
            extra.insert("bundle_bytes".to_owned(), serde_json::json!(total_bytes));
            extra.insert("playable_max_bytes".to_owned(), serde_json::json!(limit));
            if !top.is_empty() {
                let top_json: Vec<serde_json::Value> = top
                    .iter()
                    .map(|(p, b)| serde_json::json!({ "path": p, "bytes": b }))
                    .collect();
                extra.insert("largest_assets".to_owned(), serde_json::json!(top_json));
                extra.insert(
                    "warnings".to_owned(),
                    serde_json::json!([super::budget::largest_assets_warning(
                        &top,
                        "playable bundle exceeds max_bytes ceiling"
                    )]),
                );
            }
            return Err(Failure::new(
                ErrorClass::Publish,
                format!(
                    "--playable bundle ({total_bytes} B) exceeds --max-bytes ceiling ({limit} B)"
                ),
            )
            .with_extra(extra));
        }
    } else if total_bytes > MAX_SINGLE_FILE_BYTES {
        return Err(Failure::new(
            ErrorClass::Publish,
            format!(
                "--single-file bundle ({total_bytes} B) exceeds safety limit ({MAX_SINGLE_FILE_BYTES} B)"
            ),
        ));
    }

    // Remove every sibling entry so only `index.html` remains in the staged dir.
    let entries = fs::read_dir(stage).map_err(|error| {
        Failure::new(
            ErrorClass::Publish,
            format!("could not clean stage: {error}"),
        )
    })?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.file_name().and_then(|n| n.to_str()) == Some("index.html") {
            continue;
        }
        let _ = if path.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
    }

    let html_path = stage.join("index.html");
    fs::write(&html_path, html).map_err(|error| {
        Failure::new(
            ErrorClass::Publish,
            format!("could not write {}: {error}", html_path.display()),
        )
    })?;
    Ok(total_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_wasm_size_guard_accepts_cap_and_rejects_larger_counts() {
        let cap = MAX_INLINE_WASM_BYTES as u64;
        assert!(check_inline_wasm_size(cap - 1).is_ok());
        assert!(check_inline_wasm_size(cap).is_ok());
        for bytes in [cap + 1, u64::MAX] {
            let failure = check_inline_wasm_size(bytes).unwrap_err();
            assert_eq!(failure.class, ErrorClass::Publish);
            assert_eq!(failure.class.exit_code(), 4);
            assert_eq!(
                failure.message,
                format!("expanded inline WASM ({bytes} B) exceeds safety limit (67108864 B)")
            );
        }
    }
}
