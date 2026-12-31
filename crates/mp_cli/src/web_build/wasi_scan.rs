//! Universal `wasi_snapshot_preview1` import scanner for web bundles.
//!
//! Parses the WebAssembly binary import section (section ID `2`) to report exact
//! imported symbol names (e.g. `poll_oneoff`) and also checks generated `.js`
//! glue text. Every `mp build web` path and `--validate-only` check fails
//! closed when any WASI import is present.

use std::path::Path;

use super::error::{ErrorClass, Failure};

/// Module name banned from browser WebAssembly bundles.
pub(crate) const WASI_MODULE: &str = "wasi_snapshot_preview1";

/// Remediation hint mentioning the pinned tested `wasi-sdk` version.
pub(crate) const WASI_REMEDIATION: &str =
    "use wasi-sdk 34.0 (newer major versions may emit unwanted wasi_snapshot_preview1 imports)";

/// Return every symbol imported from `wasi_snapshot_preview1` in a `.wasm` binary.
pub(crate) fn scan_wasm_wasi_imports(wasm: &[u8]) -> Vec<String> {
    let mut found = Vec::new();
    if wasm.len() < 8 || &wasm[..4] != b"\0asm" {
        return found;
    }
    let mut pos = 8usize;
    while pos < wasm.len() {
        let sec_id = wasm[pos];
        pos += 1;
        let Some(sec_len) = read_uleb128(wasm, &mut pos) else {
            break;
        };
        let sec_len = sec_len as usize;
        let Some(sec_end) = pos.checked_add(sec_len) else {
            break;
        };
        if sec_end > wasm.len() {
            break;
        }
        if sec_id == 2 {
            parse_import_section(&wasm[pos..sec_end], &mut found);
            break;
        }
        pos = sec_end;
    }
    found
}

fn parse_import_section(sec: &[u8], found: &mut Vec<String>) {
    let mut pos = 0usize;
    let Some(count) = read_uleb128(sec, &mut pos) else {
        return;
    };
    for _ in 0..count {
        let Some(module) = read_name(sec, &mut pos) else {
            return;
        };
        let Some(field) = read_name(sec, &mut pos) else {
            return;
        };
        if pos >= sec.len() {
            return;
        }
        let kind = sec[pos];
        pos += 1;
        if !skip_import_desc(sec, &mut pos, kind) {
            return;
        }
        if module == WASI_MODULE {
            found.push(field.to_owned());
        }
    }
}

fn skip_import_desc(sec: &[u8], pos: &mut usize, kind: u8) -> bool {
    match kind {
        0 => read_uleb128(sec, pos).is_some(), // func typeidx
        1 => {
            // table: reftype + limits
            if *pos >= sec.len() {
                return false;
            }
            *pos += 1;
            skip_limits(sec, pos)
        }
        2 => skip_limits(sec, pos), // mem: limits
        3 => {
            // global: valtype + mut
            if *pos + 2 > sec.len() {
                return false;
            }
            *pos += 2;
            true
        }
        4 => {
            // tag: attr + typeidx
            if *pos >= sec.len() {
                return false;
            }
            *pos += 1;
            read_uleb128(sec, pos).is_some()
        }
        _ => false,
    }
}

fn skip_limits(sec: &[u8], pos: &mut usize) -> bool {
    if *pos >= sec.len() {
        return false;
    }
    let flags = sec[*pos];
    *pos += 1;
    if read_uleb128(sec, pos).is_none() {
        return false;
    }
    if (flags & 1) != 0 && read_uleb128(sec, pos).is_none() {
        return false;
    }
    true
}

fn read_name<'a>(bytes: &'a [u8], pos: &mut usize) -> Option<&'a str> {
    let len = read_uleb128(bytes, pos)? as usize;
    let end = pos.checked_add(len)?;
    let slice = bytes.get(*pos..end)?;
    *pos = end;
    core::str::from_utf8(slice).ok()
}

fn read_uleb128(bytes: &[u8], pos: &mut usize) -> Option<u32> {
    let mut result = 0u32;
    let mut shift = 0u32;
    loop {
        let byte = *bytes.get(*pos)?;
        *pos += 1;
        result |= u32::from(byte & 0x7f) << shift;
        if (byte & 0x80) == 0 {
            return Some(result);
        }
        shift += 7;
        if shift >= 35 {
            return None;
        }
    }
}

/// Format a consistent error message when WASI imports are detected.
pub(crate) fn format_wasi_error(symbols: &[String], js_has_wasi: bool) -> String {
    if !symbols.is_empty() {
        format!(
            "web bundle imports forbidden {WASI_MODULE} symbol(s): {}; {WASI_REMEDIATION}",
            symbols.join(", ")
        )
    } else if js_has_wasi {
        format!("web bundle JS glue references forbidden {WASI_MODULE}; {WASI_REMEDIATION}")
    } else {
        format!("web bundle imports forbidden {WASI_MODULE}; {WASI_REMEDIATION}")
    }
}

/// Scan `.wasm` bytes and `.js` glue text; fail closed if any WASI import is present.
pub(crate) fn verify_no_wasi_imports(wasm: &[u8], js_text: &str) -> Result<(), String> {
    let symbols = scan_wasm_wasi_imports(wasm);
    let raw_bytes_hit = wasm
        .windows(WASI_MODULE.len())
        .any(|w| w == WASI_MODULE.as_bytes());
    let js_hit = js_text.contains(WASI_MODULE);
    if !symbols.is_empty() || raw_bytes_hit || js_hit {
        return Err(format_wasi_error(&symbols, js_hit));
    }
    Ok(())
}

/// Convenience wrapper returning a [`Failure`] for `mp build web`.
pub(crate) fn verify_bundle_no_wasi(wasm_path: &Path, js_path: &Path) -> Result<(), Failure> {
    let wasm = std::fs::read(wasm_path).map_err(|e| {
        Failure::new(
            ErrorClass::Publish,
            format!("could not read wasm output {}: {e}", wasm_path.display()),
        )
    })?;
    let js = std::fs::read_to_string(js_path).map_err(|e| {
        Failure::new(
            ErrorClass::Publish,
            format!("could not read JS glue {}: {e}", js_path.display()),
        )
    })?;
    verify_no_wasi_imports(&wasm, &js).map_err(|msg| Failure::new(ErrorClass::Publish, msg))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wasm_with_wasi_import(symbol: &str) -> Vec<u8> {
        let mod_name = b"wasi_snapshot_preview1";
        let sym = symbol.as_bytes();
        let mut import_sec = vec![1u8]; // 1 import
        import_sec.push(mod_name.len() as u8);
        import_sec.extend_from_slice(mod_name);
        import_sec.push(sym.len() as u8);
        import_sec.extend_from_slice(sym);
        import_sec.push(0u8); // func import
        import_sec.push(0u8); // typeidx 0

        let mut wasm = b"\0asm\x01\0\0\0".to_vec();
        wasm.push(2u8); // import section id
        wasm.push(import_sec.len() as u8);
        wasm.extend_from_slice(&import_sec);
        wasm
    }

    #[test]
    fn scans_exact_wasi_import_symbol_and_remediation() {
        let wasm = wasm_with_wasi_import("poll_oneoff");
        assert_eq!(scan_wasm_wasi_imports(&wasm), vec!["poll_oneoff"]);
        let err = verify_no_wasi_imports(&wasm, "").unwrap_err();
        assert!(err.contains("poll_oneoff"), "err: {err}");
        assert!(err.contains("wasi-sdk 34.0"), "err: {err}");
    }

    #[test]
    fn rejects_js_glue_referencing_wasi_snapshot_preview1() {
        let err =
            verify_no_wasi_imports(b"\0asm\x01\0\0\0", "import * from 'wasi_snapshot_preview1'")
                .unwrap_err();
        assert!(err.contains("wasi_snapshot_preview1"), "err: {err}");
        assert!(err.contains("wasi-sdk 34.0"), "err: {err}");
    }

    #[test]
    fn accepts_clean_wasm_and_js() {
        assert!(verify_no_wasi_imports(b"\0asm\x01\0\0\0", "export default function() {}").is_ok());
    }
}
