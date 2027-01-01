//! Shared HTML/CSS/JS shell fragments for multi-file and single-file web bundles.
//!
//! Keeps `#mp-loading` accessible (`role="status"`, `aria-live="polite"`) with
//! zero text nodes so `document.body.innerText` stays empty during boot and after
//! ready (matching automated smoke assertions) while showing a clean CSS spinner.

/// Inline stylesheet shared by multi-file and single-file generated `index.html`.
pub(crate) fn base_style(canvas_id: &str) -> String {
    format!(
        "html, body {{ margin: 0; width: 100%; height: 100%; overflow: hidden; background: #000; }}\n\
         #{canvas_id} {{ display: block; width: 100vw; height: 100vh; background: #000; touch-action: none; }}\n\
         #mp-loading {{ position: fixed; inset: 0; z-index: 2147483646; display: flex; align-items: center; justify-content: center; background: #000; }}\n\
         #mp-loading[hidden], html[data-mp-state=\"ready\"] #mp-loading, html[data-mp-state=\"error\"] #mp-loading {{ display: none; pointer-events: none; }}\n\
         .mp-spinner {{ width: 32px; height: 32px; border: 3px solid #2b2b2b; border-top-color: #d8d8d8; border-radius: 50%; animation: mp-spin 0.8s linear infinite; }}\n\
         @keyframes mp-spin {{ to {{ transform: rotate(360deg); }} }}\n"
    )
}

/// Accessible loading overlay markup (zero text nodes, zero external URLs).
pub(crate) const LOADING_HTML: &str = "<div id=\"mp-loading\" role=\"status\" aria-live=\"polite\" aria-label=\"Loading\"><div class=\"mp-spinner\" aria-hidden=\"true\"></div></div>\n";

/// Inline boot-error overlay script shared by multi-file and single-file bundles.
pub(crate) fn boot_error_js(canvas_id: &str) -> String {
    format!(
        "const ERROR_STYLE = \"position:fixed;left:0;right:0;bottom:0;z-index:2147483647;margin:0;padding:12px 16px;max-height:50vh;overflow:auto;color:#ff5555;background:#000;font:13px/1.4 monospace;white-space:pre-wrap;word-break:break-word;\";\n\
         function showBootError(err) {{\n\
           console.error(err);\n\
           const message = err && err.stack ? String(err.stack) : String(err);\n\
           document.documentElement.setAttribute(\"data-mp-state\", \"error\");\n\
           const loading = document.getElementById(\"mp-loading\");\n\
           if (loading) loading.hidden = true;\n\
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
         }}\n"
    )
}

/// Render the multi-file web bundle `index.html`.
pub(crate) fn render_multifile_html(canvas_id: &str, out_name: &str, portal_tags: &str) -> String {
    let style = base_style(canvas_id);
    let boot_js = boot_error_js(canvas_id);
    format!(
        "<!doctype html>\n\
         <html lang=\"en\">\n\
         <head>\n\
         <meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <link rel=\"icon\" href=\"data:image/svg+xml,%3Csvg viewBox='0 0 16 16'%3E%3Crect width='16' height='16' rx='3' fill='%23111'/%3E%3Ccircle cx='8' cy='8' r='4' fill='%23eee'/%3E%3C/svg%3E\">\n\
         <style>\n\
         {style}\
         </style>\n\
         </head>\n\
         <body>\n\
         <canvas id=\"{canvas_id}\"></canvas>\n\
         {LOADING_HTML}\
         {portal_tags}<script type=\"module\">\n\
         {boot_js}\
         window.addEventListener(\"error\", (ev) => {{\n\
           if (!document.getElementById(\"mp-web-error\")) showBootError(ev.error || ev.message);\n\
         }});\n\
         window.addEventListener(\"unhandledrejection\", (ev) => {{\n\
           if (!document.getElementById(\"mp-web-error\")) showBootError(ev.reason);\n\
         }});\n\
         try {{\n\
           const mod = await import('./{out_name}.js');\n\
           const init = mod && mod.default;\n\
           if (typeof init !== \"function\") {{\n\
             throw new Error(\"missing default wasm init export in ./{out_name}.js\");\n\
           }}\n\
           await init();\n\
         }} catch (err) {{\n\
           showBootError(err);\n\
         }}\n\
         </script>\n\
         </body>\n\
         </html>\n"
    )
}

/// Render the self-contained single-file `index.html`.
pub(crate) fn render_single_file_html(
    canvas_id: &str,
    portal_inline: &str,
    wasm_b64: &str,
    assets_json: &str,
    wasm_key: &str,
    js_json: &str,
) -> String {
    let style = base_style(canvas_id);
    let boot_js = boot_error_js(canvas_id);
    let normalize_js = r#"function normalizeKey(input) {
  const raw = typeof input === "string" ? input :
    (input instanceof URL ? input.href : (input && typeof input.url === "string" ? input.url : null));
  if (raw === null) return undefined;
  let path = raw.split(/[?#]/, 1)[0];
  if (raw.trim() !== raw || /[\\\x00-\x20\x7f]/.test(path)) return null;
  const absolute = /^(?:[a-z][a-z0-9+.-]*:)?\/\//i.test(path);
  if (!absolute && /^[a-z][a-z0-9+.-]*:/i.test(path)) return undefined;
  let directory = null;
  if (absolute || path.startsWith("/")) {
    const doc = new URL(location.href);
    const url = new URL(raw, doc);
    if (!/^https?:$/.test(url.protocol) || url.origin !== doc.origin) return undefined;
    path = path.replace(/^(?:[a-z][a-z0-9+.-]*:)?\/\/[^/]*/i, "");
    directory = decodeURIComponent(doc.pathname.slice(0, doc.pathname.lastIndexOf("/") + 1));
  } else {
    path = path.replace(/^\.\//, "");
  }
   if (/%2f|%5c/i.test(path)) return null;
   path = decodeURIComponent(path);
    if (directory !== null) {
     if (!path.startsWith(directory)) return undefined;
      path = path.slice(directory.length);
    }
    const segments = path.split("/");
    if (segments.some(s => !s || s === "." || s === "..")) return null;
   if (/[\\:#?\x00-\x1f\x7f]/.test(path)) return null;
  return path || null;
}
"#;
    format!(
        "<!doctype html>\n\
         <html lang=\"en\">\n\
         <head>\n\
         <meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <link rel=\"icon\" href=\"data:image/svg+xml,%3Csvg viewBox='0 0 16 16'%3E%3Crect width='16' height='16' rx='3' fill='%23111'/%3E%3Ccircle cx='8' cy='8' r='4' fill='%23eee'/%3E%3C/svg%3E\">\n\
         <style>\n\
         {style}\
         </style>\n\
         </head>\n\
         <body>\n\
         <canvas id=\"{canvas_id}\"></canvas>\n\
         {LOADING_HTML}\
         {portal_inline}\
         <script id=\"mp-wasm-b64\" type=\"application/octet-stream\">{wasm_b64}</script>\n\
         <script type=\"module\">\n\
         const MP_BUNDLED_FILES = {assets_json};\n\
         const MP_WASM_KEY = \"{wasm_key}\";\n\
         const MP_GLUE_JS = {js_json};\n\
         {boot_js}\
         function decodeB64(b64) {{\n\
           const bin = atob(b64);\n\
           const out = new Uint8Array(bin.length);\n\
           for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);\n\
           return out;\n\
         }}\n\
          {normalize_js}\
         function mimeFor(key) {{\n\
           if (key.endsWith(\".wasm\")) return \"application/wasm\";\n\
           if (key.endsWith(\".json\")) return \"application/json\";\n\
           if (key.endsWith(\".js\")) return \"text/javascript\";\n\
           if (key.endsWith(\".png\")) return \"image/png\";\n\
           if (key.endsWith(\".wav\")) return \"audio/wav\";\n\
           if (key.endsWith(\".ogg\")) return \"audio/ogg\";\n\
           return \"application/octet-stream\";\n\
         }}\n\
          try {{\n\
          const wasmB64El = document.getElementById(\"mp-wasm-b64\");\n\
          const compressed = decodeB64(wasmB64El ? wasmB64El.textContent : \"\");\n\
          if (typeof DecompressionStream !== \"function\") throw new Error(\"This bundle requires native gzip DecompressionStream support\");\n\
          const wasmBytes = new Uint8Array(await new Response(new Blob([compressed]).stream().pipeThrough(new DecompressionStream('gzip'))).arrayBuffer());\n\
         const origFetch = window.fetch ? window.fetch.bind(window) : null;\n\
         window.fetch = async (input, init) => {{\n\
           let key;\n\
           try {{\n\
              key = normalizeKey(input);\n\
            }} catch {{\n\
              key = null;\n\
            }}\n\
             if (key === null) return new Response(\"Not Found\", {{ status: 404 }});\n\
             const method = String((init && init.method) || (input && input.method) || \"GET\").toUpperCase();\n\
            if (method !== \"GET\" || key === undefined) {{\n\
              if (origFetch) return origFetch(input, init);\n\
              return new Response(\"Not Found\", {{ status: 404 }});\n\
            }}\n\
           if (key === MP_WASM_KEY) return new Response(wasmBytes, {{ status: 200, headers: {{ \"content-type\": \"application/wasm\" }} }});\n\
           if (Object.prototype.hasOwnProperty.call(MP_BUNDLED_FILES, key)) {{\n\
             return new Response(decodeB64(MP_BUNDLED_FILES[key]), {{ status: 200, headers: {{ \"content-type\": mimeFor(key) }} }});\n\
           }}\n\
            return new Response(\"Not Found\", {{ status: 404 }});\n\
         }};\n\
         window.addEventListener(\"error\", (ev) => {{\n\
           if (!document.getElementById(\"mp-web-error\")) showBootError(ev.error || ev.message);\n\
         }});\n\
         window.addEventListener(\"unhandledrejection\", (ev) => {{\n\
           if (!document.getElementById(\"mp-web-error\")) showBootError(ev.reason);\n\
         }});\n\
            const url = URL.createObjectURL(new Blob([MP_GLUE_JS], {{ type: \"text/javascript\" }}));\n\
            let mod;\n\
            try {{ mod = await import(url); }} finally {{ URL.revokeObjectURL(url); }}\n\
           const init = mod && mod.default;\n\
           if (typeof init !== \"function\") throw new Error(\"missing default wasm init export\");\n\
           await init({{ module_or_path: wasmBytes }});\n\
         }} catch (err) {{\n\
           showBootError(err);\n\
         }}\n\
         </script>\n\
         </body>\n\
         </html>\n"
    )
}
