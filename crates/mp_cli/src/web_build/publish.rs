//! Output path resolution, staging, manifest emission, and atomic publish.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::error::{ErrorClass, Failure};
use super::project::ProjectPlan;

pub(crate) struct BundleMetrics {
    pub(crate) wasm_bytes: u64,
    pub(crate) bundle_bytes: u64,
    pub(crate) bundle_file_count: usize,
}

pub(crate) fn create_stage(parent: &Path) -> Result<PathBuf, Failure> {
    fs::create_dir_all(parent).map_err(|error| {
        Failure::new(
            ErrorClass::Publish,
            format!(
                "could not create output parent {}: {error}",
                parent.display()
            ),
        )
    })?;
    let pid = std::process::id();
    for attempt in 0..64 {
        let stage = parent.join(format!(".mp-web-stage-{pid}-{attempt}"));
        match fs::create_dir(&stage) {
            Ok(()) => return Ok(stage),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(Failure::new(
                    ErrorClass::Publish,
                    format!(
                        "could not create staging directory {}: {error}",
                        stage.display()
                    ),
                ));
            }
        }
    }
    Err(Failure::new(
        ErrorClass::Publish,
        format!(
            "could not create a unique staging directory in {}",
            parent.display()
        ),
    ))
}

pub(crate) fn finish_stage(
    stage: &Path,
    root: &Path,
    plan: &ProjectPlan,
    wasm_bytes: u64,
    portal: super::portal::PortalTarget,
) -> Result<BundleMetrics, Failure> {
    debug_assert!(
        plan.out_name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
        "invalid out_name charset: {}",
        plan.out_name
    );
    let options = mp_web::WebOptions::default();
    if let Err(error) = plan.manifest.validate(&options) {
        let class = if error.contains("project_id") || error.contains("scene") {
            ErrorClass::Project
        } else {
            ErrorClass::Assets
        };
        return Err(Failure::new(
            class,
            format!("generated web manifest is invalid: {error}"),
        ));
    }
    let max_bytes = u64::try_from(options.max_total_asset_bytes).unwrap_or(u64::MAX);
    if plan.assets.len() > options.max_assets || plan.storage_bytes > max_bytes {
        return Err(Failure::new(
            ErrorClass::Assets,
            "project asset inventory exceeds web bundle limits",
        ));
    }
    let mut asset_paths = plan.assets.clone();
    asset_paths.sort();
    for asset in &asset_paths {
        let destination = super::fs_walk::join_segments(stage, asset);
        match fs::symlink_metadata(&destination) {
            Ok(_) => {
                return Err(Failure::new(
                    ErrorClass::Paths,
                    format!("asset `{asset}` collides with a generated web bundle file"),
                ));
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => {
                return Err(Failure::new(
                    ErrorClass::Publish,
                    format!("could not inspect destination for `{asset}`: {error}"),
                ));
            }
        }
        let source = super::fs_walk::join_segments(root, asset);
        copy_asset(&source, &destination, asset)?;
    }
    let manifest_text = serde_json::to_string_pretty(&plan.manifest).map_err(|error| {
        Failure::new(
            ErrorClass::Publish,
            format!("could not serialize web manifest: {error}"),
        )
    })?;
    let manifest_path = stage.join(mp_web::DEFAULT_MANIFEST_PATH);
    fs::write(&manifest_path, format!("{manifest_text}\n")).map_err(|error| {
        Failure::new(
            ErrorClass::Publish,
            format!("could not write {}: {error}", manifest_path.display()),
        )
    })?;
    if let Some(bridge) = portal.bridge_js() {
        let portal_path = stage.join("portal.js");
        fs::write(&portal_path, bridge).map_err(|error| {
            Failure::new(
                ErrorClass::Publish,
                format!("could not write {}: {error}", portal_path.display()),
            )
        })?;
    }
    let portal_tags = portal.html_script_tags();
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
         {portal_tags}<script type=\"module\">\n\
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
         </html>\n",
        canvas_id = mp_web::DEFAULT_CANVAS_ID,
        out_name = plan.out_name,
    );
    portal.verify_external_urls(&html)?;
    let html_path = stage.join("index.html");
    fs::write(&html_path, html).map_err(|error| {
        Failure::new(
            ErrorClass::Publish,
            format!("could not write {}: {error}", html_path.display()),
        )
    })?;
    let (bundle_bytes, bundle_file_count) = super::fs_walk::stage_inventory(stage)?;
    Ok(BundleMetrics {
        wasm_bytes,
        bundle_bytes,
        bundle_file_count,
    })
}

fn copy_asset(source: &Path, destination: &Path, asset: &str) -> Result<(), Failure> {
    let meta = fs::symlink_metadata(source).map_err(|error| {
        Failure::new(
            ErrorClass::Assets,
            format!("could not inspect asset `{asset}`: {error}"),
        )
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err(Failure::new(
            ErrorClass::Assets,
            format!("asset `{asset}` is not a regular file"),
        ));
    }
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            Failure::new(
                ErrorClass::Publish,
                format!("could not create directory for `{asset}`: {error}"),
            )
        })?;
    }
    let mut source_file = fs::File::open(source).map_err(|error| {
        Failure::new(
            ErrorClass::Assets,
            format!("could not read asset `{asset}`: {error}"),
        )
    })?;
    let mut destination_file = fs::File::create(destination).map_err(|error| {
        Failure::new(
            ErrorClass::Publish,
            format!("could not write asset `{asset}`: {error}"),
        )
    })?;
    let copied = std::io::copy(&mut source_file, &mut destination_file).map_err(|error| {
        Failure::new(
            ErrorClass::Publish,
            format!("could not copy asset `{asset}`: {error}"),
        )
    })?;
    if copied != meta.len() {
        return Err(Failure::new(
            ErrorClass::Publish,
            format!(
                "asset `{asset}` size changed while copying ({copied} != {})",
                meta.len()
            ),
        ));
    }
    Ok(())
}

pub(crate) fn commit_stage(stage: &Path, target: &Path) -> Result<(), Failure> {
    super::publish_recover::recover_backup(target);
    match fs::symlink_metadata(target) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(Failure::new(
                    ErrorClass::Publish,
                    format!("output path {} is not a real directory", target.display()),
                ));
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return fs::rename(stage, target).map_err(|error| {
                Failure::new(
                    ErrorClass::Publish,
                    format!(
                        "could not publish web bundle to {}: {error}",
                        target.display()
                    ),
                )
            });
        }
        Err(error) => {
            return Err(Failure::new(
                ErrorClass::Publish,
                format!(
                    "could not inspect output path {}: {error}",
                    target.display()
                ),
            ));
        }
    }
    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or_else(|| {
            Failure::new(
                ErrorClass::Publish,
                format!("output path {} has no parent directory", target.display()),
            )
        })?;
    let pid = std::process::id();
    let mut backup = None;
    for attempt in 0..64 {
        let candidate = parent.join(format!(".mp-web-backup-{pid}-{attempt}"));
        if fs::symlink_metadata(&candidate).is_err() {
            backup = Some(candidate);
            break;
        }
    }
    let backup = backup.ok_or_else(|| {
        Failure::new(
            ErrorClass::Publish,
            format!("could not reserve a backup path in {}", parent.display()),
        )
    })?;
    fs::rename(target, &backup).map_err(|error| {
        Failure::new(
            ErrorClass::Publish,
            format!(
                "could not move existing output {} aside: {error}",
                target.display()
            ),
        )
    })?;
    if let Err(error) = fs::rename(stage, target) {
        let restored = fs::rename(&backup, target);
        return Err(Failure::new(
            ErrorClass::Publish,
            match restored {
                Ok(()) => format!(
                    "could not publish web bundle to {}: {error}",
                    target.display()
                ),
                Err(restore_error) => format!(
                    "could not publish web bundle to {}: {error}; restore of previous output failed: {restore_error}",
                    target.display()
                ),
            },
        ));
    }
    let _ = fs::remove_dir_all(&backup);
    Ok(())
}
