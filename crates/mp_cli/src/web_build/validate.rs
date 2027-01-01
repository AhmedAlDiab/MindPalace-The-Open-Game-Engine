//! `mp build web --validate-only <dir>`: offline web bundle manifest validator.

use std::path::{Component, Path};

use serde_json::json;

use super::portal::PortalTarget;
use super::validate_single::validate_single_file;
use crate::CliError;

const EXIT_INVALID_PATH: u8 = 2;
const EXIT_VALIDATION_FAILED: u8 = 3;

/// Validate an existing staged web bundle directory containing `mp_web.json`
/// (or a self-contained single-file `index.html`).
pub(crate) fn run(
    dir: &Path,
    portal: PortalTarget,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    if !dir.is_dir() {
        return emit_err(
            EXIT_INVALID_PATH,
            dir,
            &[format!(
                "web bundle directory does not exist: {}",
                dir.display()
            )],
            json_output,
            verbose,
        );
    }
    let root = match dir.canonicalize() {
        Ok(p) => p,
        Err(e) => {
            return emit_err(
                EXIT_INVALID_PATH,
                dir,
                &[format!("could not resolve {}: {e}", dir.display())],
                json_output,
                verbose,
            );
        }
    };
    let mut manifest_path = root.join(mp_web::DEFAULT_MANIFEST_PATH);
    let mut has_manifest_file = manifest_path.is_file();
    let mut html_opt = std::fs::read_to_string(root.join("index.html")).ok();
    let mut is_single_file = html_opt.as_deref().is_some_and(looks_single_file);
    let mut root = root;

    if !has_manifest_file && !is_single_file {
        let dist_web = root.join("dist").join("web");
        if dist_web.join(mp_web::DEFAULT_MANIFEST_PATH).is_file() {
            root = dist_web;
            manifest_path = root.join(mp_web::DEFAULT_MANIFEST_PATH);
            has_manifest_file = true;
            html_opt = std::fs::read_to_string(root.join("index.html")).ok();
            is_single_file = html_opt.as_deref().is_some_and(looks_single_file);
        }
    }

    if !has_manifest_file && !is_single_file {
        let msg = if root.join("mindpalace.toml").is_file() && html_opt.is_none() {
            format!(
                "could not read {} (this looks like a project root; expected bundle directory (e.g. dist/web))",
                manifest_path.display()
            )
        } else {
            format!(
                "could not read {}; expected bundle directory (e.g. dist/web)",
                manifest_path.display()
            )
        };
        return emit_err(EXIT_INVALID_PATH, dir, &[msg], json_output, verbose);
    }

    let mut errors = Vec::new();
    if html_opt.is_none() {
        errors.push("missing index.html in web bundle".to_owned());
    }
    let asset_count = if has_manifest_file {
        validate_multifile(&root, &manifest_path, html_opt.as_deref(), &mut errors)
    } else {
        validate_single_file(html_opt.as_deref().unwrap_or(""), &mut errors)
    };

    if let Some(html) = html_opt.as_deref() {
        let effective_portal = if portal != PortalTarget::None {
            portal
        } else {
            detect_portal(&root, html)
        };
        if let Err(failure) = effective_portal.verify_external_urls(html) {
            errors.push(format!("index.html: {}", failure.excerpt.join("; ")));
        }
        let cleaned = super::url_scan::strip_html_comments_and_script_comments(html);
        let lower = cleaned.to_ascii_lowercase();
        if lower.contains("\"//") || lower.contains("'//") {
            errors.push("index.html: contains disallowed protocol-relative URL".to_owned());
        }
        if html.contains("src=\"./portal.js\"") {
            check_asset(&root, "portal.js", &mut errors);
        }
    }

    if !errors.is_empty() {
        return emit_err(EXIT_VALIDATION_FAILED, dir, &errors, json_output, verbose);
    }

    if json_output {
        crate::print_json_with(
            &json!({
                "ok": true,
                "exit_code": 0,
                "command": "build web --validate-only",
                "bundle_dir": dir.display().to_string(),
                "asset_count": asset_count,
                "errors": [],
            }),
            verbose,
        );
    } else {
        println!("valid web bundle: {} ({asset_count} assets)", dir.display());
    }
    Ok(0)
}

fn validate_multifile(
    root: &Path,
    manifest_path: &Path,
    html: Option<&str>,
    errors: &mut Vec<String>,
) -> usize {
    let raw = match std::fs::read_to_string(manifest_path) {
        Ok(text) => text,
        Err(e) => {
            errors.push(format!("could not read mp_web.json: {e}"));
            return 0;
        }
    };
    if has_external_url(&raw) {
        errors.push("mp_web.json: contains disallowed external URL".to_owned());
    }
    let manifest: mp_web::BundleManifest = match serde_json::from_str(&raw) {
        Ok(m) => m,
        Err(e) => {
            errors.push(format!("invalid mp_web.json: {e}"));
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
        check_asset(root, rel, errors);
    }
    if let Some(html) = html
        && !looks_single_file(html)
    {
        match extract_module_entry(html) {
            Some(entry) => {
                let stem = entry.strip_suffix(".js").unwrap_or(entry);
                let wasm_rel = format!("{stem}_bg.wasm");
                check_asset(root, entry, errors);
                check_asset(root, &wasm_rel, errors);
                let wasm_bytes = std::fs::read(root.join(&wasm_rel)).unwrap_or_default();
                let js_text = std::fs::read_to_string(root.join(entry)).unwrap_or_default();
                if let Err(msg) = super::wasi_scan::verify_no_wasi_imports(&wasm_bytes, &js_text) {
                    errors.push(msg);
                }
            }
            None => errors.push("index.html: missing module import './<name>.js'".to_owned()),
        }
    }
    manifest.assets.len()
}

fn looks_single_file(html: &str) -> bool {
    html.contains("id=\"mp-wasm-b64\"")
        && html.contains("const MP_BUNDLED_FILES = ")
        && html.contains("const MP_GLUE_JS = ")
}

fn extract_module_entry(html: &str) -> Option<&str> {
    for (prefix, quote) in [("import('./", '\''), ("import(\"./", '"')] {
        if let Some((_, rest)) = html.split_once(prefix)
            && let Some((entry, _)) = rest.split_once(quote)
            && entry.ends_with(".js")
        {
            return Some(entry);
        }
    }
    None
}

fn detect_portal(root: &Path, html: &str) -> PortalTarget {
    let portal_js = std::fs::read_to_string(root.join("portal.js")).unwrap_or_default();
    let hay = if portal_js.is_empty() {
        html
    } else {
        portal_js.as_str()
    };
    if hay.contains("name: \"poki\"") {
        PortalTarget::Poki
    } else if hay.contains("name: \"crazygames\"") {
        PortalTarget::CrazyGames
    } else if hay.contains("name: \"youtube\"") {
        PortalTarget::YouTube
    } else if hay.contains("name: \"itch\"") {
        PortalTarget::Itch
    } else {
        PortalTarget::None
    }
}

fn check_asset(root: &Path, rel: &str, errors: &mut Vec<String>) {
    let rel_path = Path::new(rel);
    if rel.is_empty()
        || rel_path.is_absolute()
        || rel_path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
    {
        errors.push(format!("asset path escapes bundle root: {rel}"));
        return;
    }
    let full = root.join(rel_path);
    match full.canonicalize() {
        Ok(canon) if canon.starts_with(root) && canon.is_file() => {}
        Ok(canon) if !canon.starts_with(root) => {
            errors.push(format!("asset symlink escapes bundle root: {rel}"));
        }
        _ => errors.push(format!("missing declared asset: {rel}")),
    }
}

/// Detect HTTP(S) and quoted protocol-relative URLs in already-inspected text.
pub(super) fn has_external_url(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("http://")
        || lower.contains("https://")
        || lower.contains("\"//")
        || lower.contains("'//")
}

fn emit_err(
    code: u8,
    dir: &Path,
    errors: &[String],
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    if json_output {
        crate::print_json_with(
            &json!({
                "ok": false,
                "exit_code": code,
                "command": "build web --validate-only",
                "bundle_dir": dir.display().to_string(),
                "errors": errors,
            }),
            verbose,
        );
    } else {
        for err in errors {
            eprintln!("mp: {err}");
        }
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_only_resolves_bundle_assets_relative_to_target_dir_not_cwd() {
        let bundle = std::env::temp_dir().join(format!("mp-web-val-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&bundle);
        std::fs::create_dir_all(bundle.join("scenes")).unwrap();
        std::fs::write(bundle.join("scenes/main.scene.json"), "{}").unwrap();
        std::fs::write(bundle.join("game.js"), "export default async function() {}").unwrap();
        std::fs::write(bundle.join("game_bg.wasm"), b"\0asm\x01\0\0\0").unwrap();
        std::fs::write(
            bundle.join("index.html"),
            "<!doctype html><html><head><link rel=\"icon\" href=\"data:image/svg+xml,%3Csvg viewBox='0 0 16 16'%3E%3C/svg%3E\"></head><body><script type=\"module\">import('./game.js');</script></body></html>",
        )
        .unwrap();
        let manifest = json!({
            "format": mp_web::MANIFEST_FORMAT,
            "project_id": "com.example.valdir",
            "scene": "scenes/main.scene.json",
            "assets": ["scenes/main.scene.json"],
        });
        std::fs::write(
            bundle.join(mp_web::DEFAULT_MANIFEST_PATH),
            serde_json::to_string(&manifest).unwrap(),
        )
        .unwrap();

        let code = run(&bundle, PortalTarget::None, false, false).unwrap();
        assert_eq!(code, 0);
        let _ = std::fs::remove_dir_all(&bundle);
    }

    #[test]
    fn validate_only_rejects_folder_bundle_importing_wasi_snapshot_preview1() {
        let bundle = std::env::temp_dir().join(format!("mp-web-val-wasi-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&bundle);
        std::fs::create_dir_all(bundle.join("scenes")).unwrap();
        std::fs::write(bundle.join("scenes/main.scene.json"), "{}").unwrap();
        std::fs::write(bundle.join("game.js"), "export default async function() {}").unwrap();
        let mod_name = b"wasi_snapshot_preview1";
        let sym = b"poll_oneoff";
        let mut import_sec = vec![1u8, mod_name.len() as u8];
        import_sec.extend_from_slice(mod_name);
        import_sec.push(sym.len() as u8);
        import_sec.extend_from_slice(sym);
        import_sec.extend_from_slice(&[0u8, 0u8]);
        let mut wasm = b"\0asm\x01\0\0\0".to_vec();
        wasm.push(2u8);
        wasm.push(import_sec.len() as u8);
        wasm.extend_from_slice(&import_sec);
        std::fs::write(bundle.join("game_bg.wasm"), wasm).unwrap();
        std::fs::write(
            bundle.join("index.html"),
            "<!doctype html><html><head><link rel=\"icon\" href=\"data:image/svg+xml,%3Csvg viewBox='0 0 16 16'%3E%3C/svg%3E\"></head><body><script type=\"module\">import('./game.js');</script></body></html>",
        )
        .unwrap();
        let manifest = json!({
            "format": mp_web::MANIFEST_FORMAT,
            "project_id": "com.example.valwasi",
            "scene": "scenes/main.scene.json",
            "assets": ["scenes/main.scene.json"],
        });
        std::fs::write(
            bundle.join(mp_web::DEFAULT_MANIFEST_PATH),
            serde_json::to_string(&manifest).unwrap(),
        )
        .unwrap();

        let code = run(&bundle, PortalTarget::None, false, false).unwrap();
        assert_eq!(code, EXIT_VALIDATION_FAILED);
        let _ = std::fs::remove_dir_all(&bundle);
    }
}
