//! Cross-OS Android artifact verifier (`mp verify-artifacts`, `EG-03`).

pub mod elf64;
pub mod feature_gate;
pub mod zip_scan;

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::CliError;

pub const BASE_APK_CEILING: u64 = 5_000_000;
pub const SCRIPTING_APK_CEILING: u64 = 6_000_000;

/// Options for `mp verify-artifacts`.
#[derive(Clone, Debug, Default)]
pub struct VerifyArtifactsOptions {
    pub apk: Option<PathBuf>,
    pub aab: Option<PathBuf>,
    pub so: Option<PathBuf>,
    pub symbols: Option<PathBuf>,
    pub expect_feature: Option<String>,
    pub skip_size_gate: bool,
    pub strict: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct CheckItem {
    pub name: String,
    pub status: &'static str,
    pub detail: String,
}

/// Run the cross-OS artifact audit and return `(report_json, exit_code)`.
pub fn run(opts: &VerifyArtifactsOptions) -> Result<(serde_json::Value, i32), CliError> {
    if opts.apk.is_none() && opts.aab.is_none() && opts.so.is_none() && opts.symbols.is_none() {
        return Err(CliError::validation(
            "pass at least one of --apk, --aab, --so, or --symbols",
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
    let mut gate_failed = false;
    let mut elf_checked = 0usize;
    let mut elf_segments = 0usize;
    let mut elf_aligned = true;
    let mut size_report = serde_json::Value::Null;
    let mut feature_report = serde_json::Value::Null;

    if let Some(so_path) = &opts.so {
        let bytes = read_artifact(so_path, "so")?;
        match elf64::check_elf64_16kb(&bytes) {
            Ok(rep) => {
                elf_checked += 1;
                elf_segments += rep.load_segments;
                if !rep.aligned {
                    elf_aligned = false;
                    gate_failed = true;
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
                elf_aligned = false;
                gate_failed = true;
                checks.push(CheckItem {
                    name: "so_elf_16kb".into(),
                    status: "fail",
                    detail: e,
                });
            }
        }
    }

    for (label, path_opt, is_aab) in [("apk", &opts.apk, false), ("aab", &opts.aab, true)] {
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
            size_report = serde_json::json!({
                "bytes": len,
                "ceiling": ceiling,
                "passed": passed,
            });
            checks.push(CheckItem {
                name: "size_gate".into(),
                status: if passed { "pass" } else { "fail" },
                detail: format!("{len} B / < {ceiling} B"),
            });
        }
        let entries = zip_scan::parse_central_directory(&bytes)
            .map_err(|e| CliError::asset(format!("{label}: {e}")))?;
        let mut dex = Vec::new();
        let mut manifest = Vec::new();
        let mut native = Vec::new();
        for entry in &entries {
            let is_so = if is_aab {
                entry.name.starts_with("base/lib/") && entry.name.ends_with(".so")
            } else {
                entry.name.starts_with("lib/") && entry.name.ends_with(".so")
            };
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
            if let Some(payload) = entry.stored_bytes(&bytes) {
                if is_so {
                    native.extend_from_slice(payload);
                    if let Ok(rep) = elf64::check_elf64_16kb(payload) {
                        elf_checked += 1;
                        elf_segments += rep.load_segments;
                        if !rep.aligned {
                            elf_aligned = false;
                            gate_failed = true;
                            checks.push(CheckItem {
                                name: format!("{label}_elf_16kb:{}", entry.name),
                                status: "fail",
                                detail: format!("misaligned PT_LOAD: {:?}", rep.misaligned),
                            });
                        }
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
                } else if is_dex {
                    dex.extend_from_slice(payload);
                } else if is_manifest {
                    manifest.extend_from_slice(payload);
                }
            }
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
        let entries = zip_scan::parse_central_directory(&bytes)
            .map_err(|e| CliError::asset(format!("symbols: {e}")))?;
        let total: usize = entries
            .iter()
            .filter(|e| e.name.starts_with("arm64-v8a/") && e.name.ends_with(".so"))
            .map(|e| e.uncompressed_size)
            .sum();
        let passed = total > 0;
        if !passed {
            gate_failed = true;
        }
        checks.push(CheckItem {
            name: "native_debug_symbols".into(),
            status: if passed { "pass" } else { "fail" },
            detail: format!("{total} B arm64-v8a symbols"),
        });
    }

    let exit_code = if gate_failed { 3 } else { 0 };
    let json = serde_json::json!({
        "ok": !gate_failed,
        "command": "verify-artifacts",
        "checks": checks,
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
