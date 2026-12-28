//! Cross-OS Android artifact verifier (`mp verify-artifacts`, `EG-03`).

pub mod audit;
pub mod elf64;
pub mod feature_gate;
pub mod zip_scan;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::CliError;

pub const BASE_APK_CEILING: u64 = 5_000_000;
pub const SCRIPTING_APK_CEILING: u64 = 6_000_000;

/// Options for `mp verify-artifacts`.
#[derive(Clone, Debug, Default)]
pub struct VerifyArtifactsOptions {
    /// Positional `.apk` or `.aab` path (auto-detected by extension).
    pub path: Option<PathBuf>,
    /// Explicit APK archive path.
    pub apk: Option<PathBuf>,
    /// Explicit AAB archive path.
    pub aab: Option<PathBuf>,
    /// Standalone ELF64 `.so` path.
    pub so: Option<PathBuf>,
    /// Debug symbols ZIP archive path.
    pub symbols: Option<PathBuf>,
    /// Expected feature gate (`none`, `admob`, `levelplay`, `billing`, `playgames`, `scripting`).
    pub expect_feature: Option<String>,
    /// Skip the default APK size ceiling gate.
    pub skip_size_gate: bool,
    /// Require stored dex/manifest bytes for strict feature scanning.
    pub strict: bool,
    /// Explicit archive byte ceiling (`--max-bytes`).
    pub max_bytes: Option<u64>,
    /// Required ABI names (`--require-abi`, repeatable).
    pub require_abi: Vec<String>,
    /// Allow unsigned archives explicitly.
    pub allow_unsigned: bool,
    /// Fail closed with exit `3` when the archive is unsigned.
    pub require_signed: bool,
}

/// One structured check entry in the `verify-artifacts` report.
#[derive(Clone, Debug, Serialize)]
pub struct CheckItem {
    /// Identifier of the check.
    pub name: String,
    /// `"pass"` or `"fail"`.
    pub status: &'static str,
    /// Human-readable check detail.
    pub detail: String,
}

/// Run the cross-OS artifact audit and return `(report_json, exit_code)`.
pub fn run(opts: &VerifyArtifactsOptions) -> Result<(serde_json::Value, i32), CliError> {
    let (mut apk_path, mut aab_path) = (opts.apk.clone(), opts.aab.clone());
    if let Some(pos) = &opts.path {
        let ext = pos
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        match ext.as_deref() {
            Some("apk") => apk_path = Some(pos.clone()),
            Some("aab") => aab_path = Some(pos.clone()),
            _ => {
                return Err(CliError::asset(format!(
                    "unsupported artifact extension for `{}` (expected .apk or .aab)",
                    pos.display()
                )));
            }
        }
    }
    if apk_path.is_none() && aab_path.is_none() && opts.so.is_none() && opts.symbols.is_none() {
        return Err(CliError::asset(
            "pass an artifact <PATH> (.apk/.aab) or at least one of --apk, --aab, --so, or --symbols",
        ));
    }
    let expect = opts.expect_feature.as_deref().unwrap_or("none");
    if !matches!(
        expect,
        "none" | "admob" | "levelplay" | "billing" | "playgames" | "scripting"
    ) {
        return Err(CliError::validation(format!(
            "invalid --expect-feature `{expect}`"
        )));
    }

    let mut checks = Vec::new();
    let mut libraries = Vec::new();
    let mut abis_seen = BTreeSet::new();
    let mut signed_any: Option<bool> = None;
    let mut gate_failed = false;
    let mut elf_checked = 0usize;
    let mut elf_segments = 0usize;
    let mut elf_aligned = true;
    let mut size_report = serde_json::Value::Null;
    let mut feature_report = serde_json::Value::Null;

    if let Some(so_path) = &opts.so {
        let bytes = read_artifact(so_path, "so")?;
        audit::check_standalone_so(
            &bytes,
            &mut checks,
            &mut elf_checked,
            &mut elf_segments,
            &mut elf_aligned,
            &mut gate_failed,
        );
    }

    for (label, path_opt, is_aab) in [("apk", &apk_path, false), ("aab", &aab_path, true)] {
        let Some(path) = path_opt else { continue };
        let bytes = read_artifact(path, label)?;
        if !is_aab && !opts.skip_size_gate {
            let ceiling = if expect == "scripting" {
                SCRIPTING_APK_CEILING
            } else {
                BASE_APK_CEILING
            };
            let len = bytes.len() as u64;
            let passed = len < ceiling;
            if !passed {
                gate_failed = true;
            }
            size_report = serde_json::json!({ "bytes": len, "ceiling": ceiling, "passed": passed });
            checks.push(CheckItem {
                name: "size_gate".into(),
                status: if passed { "pass" } else { "fail" },
                detail: format!("{len} B / < {ceiling} B"),
            });
        }
        let entries = zip_scan::parse_central_directory(&bytes)
            .map_err(|e| CliError::asset(format!("{label}: {e}")))?;
        let signed = audit::has_signature(&bytes, &entries);
        signed_any = Some(signed_any.map_or(signed, |prev| prev && signed));
        let mut archive_abis = BTreeSet::new();
        let (mut dex, mut manifest, mut native) = (Vec::new(), Vec::new(), Vec::new());

        for entry in &entries {
            let abi = audit::extract_abi(&entry.name, is_aab);
            let is_dex = if is_aab {
                entry.name.starts_with("base/dex/") && entry.name.ends_with(".dex")
            } else {
                entry.name.starts_with("classes") && entry.name.ends_with(".dex")
            };
            let is_manifest = if is_aab {
                entry.name == "base/manifest/AndroidManifest.xml"
            } else {
                entry.name == "AndroidManifest.xml"
            };
            if let Some(abi) = abi {
                archive_abis.insert(abi.to_owned());
                abis_seen.insert(abi.to_owned());
                if let Some(payload) = entry.stored_bytes(&bytes) {
                    native.extend_from_slice(payload);
                    let status = audit::inspect_library(entry, abi, payload);
                    elf_checked += 1;
                    elf_segments += status.load_segments;
                    if !status.aligned {
                        elf_aligned = false;
                        gate_failed = true;
                        checks.push(CheckItem {
                            name: format!("{label}_elf_16kb:{}", entry.name),
                            status: "fail",
                            detail: status.error.clone().unwrap_or_else(|| {
                                format!("misaligned PT_LOAD: {:?}", status.misaligned)
                            }),
                        });
                    }
                    libraries.push(status);
                }
                if !is_aab
                    && let Some(off) = entry.data_offset(&bytes)
                    && off % (elf64::PAGE_16K as usize) != 0
                {
                    gate_failed = true;
                    checks.push(CheckItem {
                        name: format!("zip_16kb:{}", entry.name),
                        status: "fail",
                        detail: format!("data offset 0x{off:x} not 0x4000-aligned"),
                    });
                }
            } else if let Some(payload) = entry.stored_bytes(&bytes) {
                if is_dex {
                    dex.extend_from_slice(payload);
                } else if is_manifest {
                    manifest.extend_from_slice(payload);
                }
            }
        }

        if opts.path.is_some()
            || opts.max_bytes.is_some()
            || !opts.require_abi.is_empty()
            || opts.require_signed
            || opts.allow_unsigned
        {
            audit::evaluate_archive_policy(
                label,
                bytes.len() as u64,
                signed,
                &archive_abis,
                &opts.require_abi,
                opts.max_bytes,
                opts.require_signed,
                &mut checks,
                &mut gate_failed,
            );
        }

        if opts.expect_feature.is_some() || (!dex.is_empty() && !manifest.is_empty()) {
            match feature_gate::evaluate_feature_gate(&dex, &manifest, &native, expect) {
                Ok((detected, passed)) => {
                    if !passed {
                        gate_failed = true;
                    }
                    feature_report = serde_json::json!({
                        "expected": expect,
                        "detected": detected,
                        "passed": passed,
                    });
                    checks.push(CheckItem {
                        name: format!("{label}_feature_gate"),
                        status: if passed { "pass" } else { "fail" },
                        detail: format!("expected={expect}"),
                    });
                }
                Err(e) => {
                    gate_failed = true;
                    checks.push(CheckItem {
                        name: format!("{label}_feature_gate"),
                        status: "fail",
                        detail: e,
                    });
                }
            }
        } else if opts.strict {
            gate_failed = true;
            checks.push(CheckItem {
                name: format!("{label}_feature_gate"),
                status: "fail",
                detail: "stored dex/manifest bytes unavailable for strict scan".into(),
            });
        }
    }

    if let Some(sym_path) = &opts.symbols {
        let bytes = read_artifact(sym_path, "symbols")?;
        audit::check_symbols_zip(&bytes, &mut checks, &mut gate_failed)
            .map_err(|e| CliError::asset(format!("symbols: {e}")))?;
    }

    let exit_code = if gate_failed { 3 } else { 0 };
    let json = serde_json::json!({
        "ok": !gate_failed,
        "command": "verify-artifacts",
        "checks": checks,
        "libraries": libraries,
        "abis": abis_seen.into_iter().collect::<Vec<_>>(),
        "signed": signed_any,
        "elf_16kb": {
            "checked": elf_checked,
            "load_segments": elf_segments,
            "aligned": elf_aligned,
        },
        "size_gate": size_report,
        "feature_gate": feature_report,
        "exit_code": exit_code,
    });
    Ok((json, exit_code))
}

fn read_artifact(path: &Path, label: &str) -> Result<Vec<u8>, CliError> {
    std::fs::read(path)
        .map_err(|e| CliError::asset(format!("could not read {label} `{}`: {e}", path.display())))
}
