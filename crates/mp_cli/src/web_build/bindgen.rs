//! wasm-bindgen CLI version checks and invocation.

use std::io::Read;
use std::path::Path;
use std::process::Command;

use super::error::{ErrorClass, Failure, excerpt_from};

/// Exact, lock-preserving remedy for the project-resolved CLI version.
pub(super) fn install_hint(required: &str) -> String {
    format!("cargo install wasm-bindgen-cli --version {required} --locked")
}

pub(crate) fn verify_cli(required: &str) -> Result<String, Failure> {
    let mut command = Command::new("wasm-bindgen");
    super::toolchain::scrub_host_env(&mut command);
    let output = command.arg("--version").output().map_err(|_| {
        Failure::new(
            ErrorClass::Toolchain,
            format!(
                "wasm-bindgen CLI is not installed or not on PATH; run `{}`",
                install_hint(required)
            ),
        )
    })?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        let excerpt = excerpt_from(&format!("{stderr}\n{stdout}"));
        return Err(Failure::new(
            ErrorClass::Bindgen,
            format!(
                "wasm-bindgen --version failed with exit status {}; run `{}`",
                output.status,
                install_hint(required)
            ),
        )
        .with_excerpt(excerpt));
    }
    let text = if stdout.trim().is_empty() {
        stderr.trim()
    } else {
        stdout.trim()
    };
    let installed = text.split_whitespace().last().unwrap_or_default();
    if installed.is_empty() {
        return Err(Failure::new(
            ErrorClass::Bindgen,
            format!(
                "could not parse the installed wasm-bindgen CLI version; run `{}`",
                install_hint(required)
            ),
        ));
    }
    if installed != required {
        return Err(Failure::new(
            ErrorClass::Bindgen,
            format!(
                "wasm-bindgen CLI version {installed} does not match required version {required}; \
                 run `{}` or download the matching prebuilt release",
                install_hint(required)
            ),
        ));
    }
    Ok(installed.to_owned())
}

pub(crate) fn run_bindgen(
    artifact: &Path,
    out_name: &str,
    stage: &Path,
    required: &str,
) -> Result<u64, Failure> {
    let mut command = Command::new("wasm-bindgen");
    super::toolchain::scrub_host_env(&mut command);
    let output = command
        .arg(artifact)
        .arg("--target")
        .arg("web")
        .arg("--out-dir")
        .arg(stage)
        .arg("--out-name")
        .arg(out_name)
        .arg("--no-typescript")
        .output()
        .map_err(|error| {
            Failure::new(
                ErrorClass::Toolchain,
                format!(
                    "could not launch wasm-bindgen: {error}; run `{}`",
                    install_hint(required)
                ),
            )
        })?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        let excerpt = excerpt_from(&format!("{stderr}\n{stdout}"));
        return Err(Failure::new(
            ErrorClass::Bindgen,
            format!(
                "wasm-bindgen failed for {} ({})",
                artifact.display(),
                crate::process_diag::failure_context(output.status)
            ),
        )
        .with_excerpt(excerpt));
    }
    let js_path = stage.join(format!("{out_name}.js"));
    let js_meta = std::fs::symlink_metadata(&js_path).map_err(|error| {
        Failure::new(
            ErrorClass::Bindgen,
            format!(
                "wasm-bindgen did not generate {}: {error}",
                js_path.display()
            ),
        )
    })?;
    if js_meta.file_type().is_symlink() || !js_meta.is_file() || js_meta.len() == 0 {
        return Err(Failure::new(
            ErrorClass::Bindgen,
            format!(
                "wasm-bindgen generated an invalid JS glue file at {}",
                js_path.display()
            ),
        ));
    }
    let wasm_path = stage.join(format!("{out_name}_bg.wasm"));
    let wasm_meta = std::fs::symlink_metadata(&wasm_path).map_err(|error| {
        Failure::new(
            ErrorClass::Bindgen,
            format!(
                "wasm-bindgen did not generate {}: {error}",
                wasm_path.display()
            ),
        )
    })?;
    if wasm_meta.file_type().is_symlink() || !wasm_meta.is_file() || wasm_meta.len() < 4 {
        return Err(Failure::new(
            ErrorClass::Bindgen,
            format!(
                "wasm-bindgen generated an invalid wasm file at {}",
                wasm_path.display()
            ),
        ));
    }
    let mut file = std::fs::File::open(&wasm_path).map_err(|error| {
        Failure::new(
            ErrorClass::Bindgen,
            format!("could not open {}: {error}", wasm_path.display()),
        )
    })?;
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic).map_err(|error| {
        Failure::new(
            ErrorClass::Bindgen,
            format!("could not read {}: {error}", wasm_path.display()),
        )
    })?;
    if &magic != b"\0asm" {
        return Err(Failure::new(
            ErrorClass::Bindgen,
            format!(
                "{} does not start with the WebAssembly magic header",
                wasm_path.display()
            ),
        ));
    }
    Ok(wasm_meta.len())
}

/// Fail closed if more than one `.rs` file under `src/` or `android/` exports
/// `#[wasm_bindgen(start)]` (skipping comments and symlinks).
pub(crate) fn verify_single_wasm_start(pkg_dir: &Path) -> Result<(), Failure> {
    let mut hits = Vec::new();
    for sub in ["src", "android"] {
        let dir = pkg_dir.join(sub);
        if dir.is_dir() {
            collect_wasm_start_files(pkg_dir, &dir, &mut hits);
        }
    }
    hits.sort();
    if hits.len() > 1 {
        return Err(Failure::new(
            ErrorClass::Bindgen,
            format!(
                "duplicate #[wasm_bindgen(start)] exports found in: {}; keep exactly one",
                hits.join(", ")
            ),
        ));
    }
    Ok(())
}

fn collect_wasm_start_files(root: &Path, dir: &Path, hits: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_wasm_start_files(root, &path, hits);
        } else if meta.is_file()
            && path.extension().and_then(|e| e.to_str()) == Some("rs")
            && let Ok(src) = std::fs::read_to_string(&path)
        {
            let count = count_wasm_start_attrs(&src);
            if count > 0 {
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                for _ in 0..count {
                    hits.push(rel.clone());
                }
            }
        }
    }
}

fn count_wasm_start_attrs(src: &str) -> usize {
    let stripped = super::url_scan::strip_js_css_comments(src);
    stripped
        .lines()
        .filter(|line| {
            let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
            compact.contains("wasm_bindgen(start)")
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_duplicate_wasm_bindgen_start_and_accepts_single() {
        let root = std::env::temp_dir().join(format!("mp-wasm-start-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("android")).unwrap();
        std::fs::write(
            root.join("src/web.rs"),
            "#[wasm_bindgen(start)]\npub fn start() {}\n",
        )
        .unwrap();
        assert!(verify_single_wasm_start(&root).is_ok());

        std::fs::write(
            root.join("android/entry.rs"),
            "// #[wasm_bindgen(start)] comment only\n",
        )
        .unwrap();
        assert!(verify_single_wasm_start(&root).is_ok());

        std::fs::write(
            root.join("android/entry.rs"),
            "#[wasm_bindgen::prelude::wasm_bindgen(start)]\npub fn start() {}\n",
        )
        .unwrap();
        let err = verify_single_wasm_start(&root).unwrap_err();
        let msg = err.message;
        assert!(msg.contains("android/entry.rs"), "{msg}");
        assert!(msg.contains("src/web.rs"), "{msg}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn all_scaffold_templates_have_exactly_one_wasm_start() {
        for template in ["rust", "luau", "3d", "slice"] {
            let root = std::env::temp_dir().join(format!(
                "mp-tpl-start-{}-{}",
                template,
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&root);
            let mode = crate::scaffold::EngineDepMode::CratesIo("0.22.0");
            crate::project::scaffold(&root, "demo").unwrap();
            match template {
                "rust" => {
                    crate::scaffold::write_rust_project_with_mode(&root, "demo", mode).unwrap()
                }
                "luau" => {
                    crate::scaffold_luau::write_luau_project_with_mode(&root, "demo", mode).unwrap()
                }
                "3d" => {
                    crate::scaffold_3d::write_3d_project_with_mode(&root, "demo", mode).unwrap()
                }
                "slice" => {
                    crate::scaffold_slice::write_slice_project_with_mode(&root, "demo", mode)
                        .unwrap()
                }
                _ => unreachable!(),
            }
            let mut hits = Vec::new();
            for sub in ["src", "android"] {
                let dir = root.join(sub);
                if dir.is_dir() {
                    collect_wasm_start_files(&root, &dir, &mut hits);
                }
            }
            assert_eq!(
                hits.len(),
                1,
                "template `{template}` must have exactly 1 #[wasm_bindgen(start)], found: {hits:?}"
            );
            let _ = std::fs::remove_dir_all(&root);
        }
    }
}
