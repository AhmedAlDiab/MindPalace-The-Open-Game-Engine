//! Signature, ABI coverage, and per-library ELF alignment helpers for `verify-artifacts`.

use std::collections::BTreeSet;

use serde::Serialize;

use super::{CheckItem, elf64, zip_scan};

/// Alignment status for a single native shared library entry.
#[derive(Clone, Debug, Serialize)]
pub struct LibraryStatus {
    /// Archive entry path (e.g. `lib/arm64-v8a/libgame.so`).
    pub entry: String,
    /// ABI directory component (e.g. `arm64-v8a`).
    pub abi: String,
    /// True when every `PT_LOAD` segment is `0x4000`-aligned.
    pub aligned: bool,
    /// Number of `PT_LOAD` segments inspected.
    pub load_segments: usize,
    /// Misaligned `p_align` values encountered.
    pub misaligned: Vec<u64>,
    /// Parse error if the `.so` payload was unreadable or malformed.
    pub error: Option<String>,
}

/// Extract `<abi>` from `lib/<abi>/*.so` (APK) or `base/lib/<abi>/*.so` (AAB).
pub fn extract_abi(entry_name: &str, is_aab: bool) -> Option<&str> {
    let prefix = if is_aab { "base/lib/" } else { "lib/" };
    let rest = entry_name.strip_prefix(prefix)?;
    if !rest.ends_with(".so") {
        return None;
    }
    let (abi, tail) = rest.split_once('/')?;
    if abi.is_empty() || tail.is_empty() {
        return None;
    }
    Some(abi)
}

/// Detect v1 JAR signatures (`META-INF/*.RSA|EC|DSA`) or APK Signing Block magic.
pub fn has_signature(archive: &[u8], entries: &[zip_scan::ZipEntryMeta]) -> bool {
    let has_v1 = entries.iter().any(|entry| {
        let lower = entry.name.to_ascii_lowercase();
        lower.starts_with("meta-inf/")
            && (lower.ends_with(".rsa") || lower.ends_with(".ec") || lower.ends_with(".dsa"))
    });
    if has_v1 {
        return true;
    }
    if let Ok(cd_off) = zip_scan::central_directory_offset(archive)
        && cd_off >= 16
        && &archive[cd_off - 16..cd_off] == b"APK Sig Block 42"
    {
        return true;
    }
    false
}

/// Record signature, ABI presence, and max-bytes checks for one archive.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_archive_policy(
    label: &str,
    archive_len: u64,
    signed: bool,
    abis_present: &BTreeSet<String>,
    require_abi: &[String],
    max_bytes: Option<u64>,
    require_signed: bool,
    checks: &mut Vec<CheckItem>,
    gate_failed: &mut bool,
) {
    if let Some(limit) = max_bytes {
        let passed = archive_len <= limit;
        if !passed {
            *gate_failed = true;
        }
        checks.push(CheckItem {
            name: format!("{label}_max_bytes"),
            status: if passed { "pass" } else { "fail" },
            detail: format!("{archive_len} B / <= {limit} B"),
        });
    }

    if abis_present.is_empty() {
        *gate_failed = true;
        checks.push(CheckItem {
            name: format!("{label}_native_libs"),
            status: "fail",
            detail: "no native .so libraries found".to_owned(),
        });
    } else {
        checks.push(CheckItem {
            name: format!("{label}_native_libs"),
            status: "pass",
            detail: format!(
                "{} ABI(s): {}",
                abis_present.len(),
                abis_present.iter().cloned().collect::<Vec<_>>().join(",")
            ),
        });
    }

    for req in require_abi {
        let passed = abis_present.contains(req);
        if !passed {
            *gate_failed = true;
        }
        checks.push(CheckItem {
            name: format!("{label}_require_abi:{req}"),
            status: if passed { "pass" } else { "fail" },
            detail: if passed {
                format!("ABI `{req}` present")
            } else {
                format!("required ABI `{req}` missing")
            },
        });
    }

    if require_signed {
        if !signed {
            *gate_failed = true;
        }
        checks.push(CheckItem {
            name: format!("{label}_signature"),
            status: if signed { "pass" } else { "fail" },
            detail: if signed {
                "signature present".to_owned()
            } else {
                "archive is unsigned (--require-signed)".to_owned()
            },
        });
    }
}

/// Inspect a stored `.so` entry and return its structured alignment status.
pub fn inspect_library(entry: &zip_scan::ZipEntryMeta, abi: &str, payload: &[u8]) -> LibraryStatus {
    match elf64::check_elf64_16kb(payload) {
        Ok(rep) => LibraryStatus {
            entry: entry.name.clone(),
            abi: abi.to_owned(),
            aligned: rep.aligned,
            load_segments: rep.load_segments,
            misaligned: rep.misaligned,
            error: None,
        },
        Err(err) => LibraryStatus {
            entry: entry.name.clone(),
            abi: abi.to_owned(),
            aligned: false,
            load_segments: 0,
            misaligned: Vec::new(),
            error: Some(err),
        },
    }
}

/// Audit a standalone ELF64 `.so` file and append its check result.
pub fn check_standalone_so(
    bytes: &[u8],
    checks: &mut Vec<CheckItem>,
    elf_checked: &mut usize,
    elf_segments: &mut usize,
    elf_aligned: &mut bool,
    gate_failed: &mut bool,
) {
    match elf64::check_elf64_16kb(bytes) {
        Ok(rep) => {
            *elf_checked += 1;
            *elf_segments += rep.load_segments;
            if !rep.aligned {
                *elf_aligned = false;
                *gate_failed = true;
                checks.push(CheckItem {
                    name: "so_elf_16kb".into(),
                    status: "fail",
                    detail: format!("misaligned PT_LOAD: {:?}", rep.misaligned),
                });
            } else {
                checks.push(CheckItem {
                    name: "so_elf_16kb".into(),
                    status: "pass",
                    detail: format!("{} LOAD segments aligned", rep.load_segments),
                });
            }
        }
        Err(e) => {
            *elf_aligned = false;
            *gate_failed = true;
            checks.push(CheckItem {
                name: "so_elf_16kb".into(),
                status: "fail",
                detail: e,
            });
        }
    }
}

/// Audit a native debug symbols ZIP archive for `arm64-v8a/*.so`.
pub fn check_symbols_zip(
    bytes: &[u8],
    checks: &mut Vec<CheckItem>,
    gate_failed: &mut bool,
) -> Result<(), String> {
    let entries = zip_scan::parse_central_directory(bytes)?;
    let total: usize = entries
        .iter()
        .filter(|e| e.name.starts_with("arm64-v8a/") && e.name.ends_with(".so"))
        .map(|e| e.uncompressed_size)
        .sum();
    let passed = total > 0;
    if !passed {
        *gate_failed = true;
    }
    checks.push(CheckItem {
        name: "native_debug_symbols".into(),
        status: if passed { "pass" } else { "fail" },
        detail: format!("{total} B arm64-v8a symbols"),
    });
    Ok(())
}
