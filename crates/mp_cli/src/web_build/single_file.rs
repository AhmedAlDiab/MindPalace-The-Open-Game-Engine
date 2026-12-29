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
const WASI_IMPORT: &[u8] = b"wasi_snapshot_preview1";

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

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
    let wasm_b64 = encode_base64(&wasm_bytes);
    let mut asset_map = BTreeMap::new();
    for (key, bytes) in &files {
        asset_map.insert(key.clone(), encode_base64(bytes));
    }
    let assets_json = serde_json::to_string(&asset_map)
        .map_err(|e| Failure::new(ErrorClass::Publish, format!("serialize assets: {e}")))?;
    let js_json = serde_json::to_string(&escape_script_tag(&js_text))
        .map_err(|e| Failure::new(ErrorClass::Publish, format!("serialize JS glue: {e}")))?;
    let canvas_id = mp_web::DEFAULT_CANVAS_ID;

    let portal_inline = if playable_max_bytes.is_none() {
        let mut s = String::new();
        for url in portal.external_sdk_scripts() {
            s.push_str(&format!("<script src=\"{url}\"></script>\n"));
        }
        if let Some(bridge) = portal.bridge_js() {
            let safe = escape_script_tag(bridge);
            s.push_str(&format!("<script>\n{safe}</script>\n"));
        }
        s
    } else {
        String::new()
    };
    let html = format!(
        "<!doctype html>\n\
         <html lang=\"en\">\n\
         <head>\n\
         <meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <style>\n\
         html, body {{ margin: 0; width: 100%; height: 100%; overflow: hidden; background: #000; }}\n\
         #{canvas_id} {{ display: block; width: 100vw; height: 100vh; background: #000; touch-action: none; }}\n\
         </style>\n\
         </head>\n\
         <body>\n\
         <canvas id=\"{canvas_id}\"></canvas>\n\
         {portal_inline}\
         <script id=\"mp-wasm-b64\" type=\"application/octet-stream\">{wasm_b64}</script>\n\
         <script type=\"module\">\n\
         const MP_BUNDLED_FILES = {assets_json};\n\
         const MP_WASM_KEY = \"{wasm_key}\";\n\
         const MP_GLUE_JS = {js_json};\n\
         const ERROR_STYLE = \"position:fixed;left:0;right:0;bottom:0;z-index:2147483647;margin:0;padding:12px 16px;max-height:50vh;overflow:auto;color:#ff5555;background:#000;font:13px/1.4 monospace;white-space:pre-wrap;word-break:break-word;\";\n\
         function showBootError(err) {{\n\
           console.error(err);\n\
           const message = err && err.stack ? String(err.stack) : String(err);\n\
           document.documentElement.setAttribute(\"data-mp-state\", \"error\");\n\
           const canvas = document.getElementById(\"{canvas_id}\");\n\
           if (canvas) canvas.dataset.mpState = \"error\";\n\
           let el = document.getElementById(\"mp-web-error\");\n\
           if (!el) {{\n\
             el = document.createElement(\"pre\");\n\
             el.id = \"mp-web-error\";\n\
             el.setAttribute(\"style\", ERROR_STYLE);\n\
             if (document.body) document.body.appendChild(el);\n\
           }}\n\
           el.textContent = formatBootError(message);\n\
         }}\n\
         function formatBootError(message) {{\n\
           const lower = String(message).toLowerCase();\n\
           if (location.protocol === \"file:\") {{\n\
             return \"WebAssembly cannot boot reliably from file://. Serve this bundle over HTTP with `mp preview --port 8080` instead.\\n\\n\" + message;\n\
           }}\n\
           if (lower.includes(\"wasm-unsafe-eval\") || lower.includes(\"unsafe-eval\") || lower.includes(\"content security policy\") || lower.includes(\"compileerror\")) {{\n\
             return \"WebAssembly was blocked by Content Security Policy (missing wasm-unsafe-eval / unsafe-eval) or failed to compile. Serve via `mp preview --port 8080` or an HTTP server with WASM allowed.\\n\\n\" + message;\n\
           }}\n\
           return message;\n\
         }}\n\
         if (location.protocol === \"file:\") {{\n\
           showBootError(\"Opened via file:// protocol. Use `mp preview --port 8080` or a local HTTP server.\");\n\
         }}\n\
         function decodeB64(b64) {{\n\
           const bin = atob(b64);\n\
           const out = new Uint8Array(bin.length);\n\
           for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);\n\
           return out;\n\
         }}\n\
         function normalizeKey(input) {{\n\
           const raw = typeof input === \"string\" ? input : (input && input.url ? String(input.url) : \"\");\n\
           return raw.replace(/^\\.\\//, \"\").replace(/^\\//, \"\").split(\"?\")[0].split(\"#\")[0];\n\
         }}\n\
         function mimeFor(key) {{\n\
           if (key.endsWith(\".wasm\")) return \"application/wasm\";\n\
           if (key.endsWith(\".json\")) return \"application/json\";\n\
           if (key.endsWith(\".js\")) return \"text/javascript\";\n\
           if (key.endsWith(\".png\")) return \"image/png\";\n\
           if (key.endsWith(\".wav\")) return \"audio/wav\";\n\
           if (key.endsWith(\".ogg\")) return \"audio/ogg\";\n\
           return \"application/octet-stream\";\n\
         }}\n\
         const wasmB64El = document.getElementById(\"mp-wasm-b64\");\n\
         const wasmBytes = decodeB64(wasmB64El ? wasmB64El.textContent : \"\");\n\
         const origFetch = window.fetch ? window.fetch.bind(window) : null;\n\
         window.fetch = async (input, init) => {{\n\
           let key;\n\
           try {{\n\
             key = decodeURIComponent(normalizeKey(input));\n\
           }} catch {{\n\
             if (origFetch) return origFetch(input, init);\n\
             return new Response(\"Not Found\", {{ status: 404 }});\n\
           }}\n\
           if (key === MP_WASM_KEY) return new Response(wasmBytes, {{ status: 200, headers: {{ \"content-type\": \"application/wasm\" }} }});\n\
           if (Object.prototype.hasOwnProperty.call(MP_BUNDLED_FILES, key)) {{\n\
             return new Response(decodeB64(MP_BUNDLED_FILES[key]), {{ status: 200, headers: {{ \"content-type\": mimeFor(key) }} }});\n\
           }}\n\
           if (origFetch) return origFetch(input, init);\n\
           return new Response(\"Not Found\", {{ status: 404 }});\n\
         }};\n\
         window.addEventListener(\"error\", (ev) => {{\n\
           if (!document.getElementById(\"mp-web-error\")) showBootError(ev.error || ev.message);\n\
         }});\n\
         window.addEventListener(\"unhandledrejection\", (ev) => {{\n\
           if (!document.getElementById(\"mp-web-error\")) showBootError(ev.reason);\n\
         }});\n\
         try {{\n\
           const url = URL.createObjectURL(new Blob([MP_GLUE_JS], {{ type: \"text/javascript\" }}));\n\
           const mod = await import(url);\n\
           URL.revokeObjectURL(url);\n\
           const init = mod && mod.default;\n\
           if (typeof init !== \"function\") throw new Error(\"missing default wasm init export\");\n\
           await init({{ module_or_path: wasmBytes }});\n\
         }} catch (err) {{\n\
           showBootError(err);\n\
         }}\n\
         </script>\n\
         </body>\n\
         </html>\n"
    );

    if playable_max_bytes.is_some() {
        if html.contains("http://") || html.contains("https://") {
            return Err(Failure::new(
                ErrorClass::Publish,
                "--playable bundle must not contain external http:// or https:// URLs",
            ));
        }
    } else {
        portal.verify_external_urls(&html)?;
    }
    let total_bytes = html.len() as u64;
    if let Some(limit) = playable_max_bytes {
        if total_bytes > limit {
            return Err(Failure::new(
                ErrorClass::Publish,
                format!(
                    "--playable bundle ({total_bytes} B) exceeds --max-bytes ceiling ({limit} B)"
                ),
            ));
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
