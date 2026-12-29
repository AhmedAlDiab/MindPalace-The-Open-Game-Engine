//! wasm-bindgen CLI version checks and invocation.

use std::io::Read;
use std::path::Path;
use std::process::Command;

use super::error::{ErrorClass, Failure, excerpt_from};

pub(crate) fn verify_cli(required: &str) -> Result<String, Failure> {
    let output = Command::new("wasm-bindgen")
        .arg("--version")
        .output()
        .map_err(|_| {
            Failure::new(
                ErrorClass::Toolchain,
                "wasm-bindgen CLI is not installed or not on PATH",
            )
        })?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        let excerpt = excerpt_from(&format!("{stderr}\n{stdout}"));
        return Err(Failure::new(
            ErrorClass::Bindgen,
            format!(
                "wasm-bindgen --version failed with exit status {}",
                output.status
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
            "could not parse the installed wasm-bindgen CLI version",
        ));
    }
    if installed != required {
        return Err(Failure::new(
            ErrorClass::Bindgen,
            format!(
                "wasm-bindgen CLI version {installed} does not match required version {required}; \
                 run `cargo install wasm-bindgen-cli --version {required} --locked` \
                 or download the matching prebuilt release"
            ),
        ));
    }
    Ok(installed.to_owned())
}

pub(crate) fn run_bindgen(artifact: &Path, out_name: &str, stage: &Path) -> Result<u64, Failure> {
    let output = Command::new("wasm-bindgen")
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
                format!("could not launch wasm-bindgen: {error}"),
            )
        })?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        let excerpt = excerpt_from(&format!("{stderr}\n{stdout}"));
        return Err(Failure::new(
            ErrorClass::Bindgen,
            format!("wasm-bindgen failed for {}", artifact.display()),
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
