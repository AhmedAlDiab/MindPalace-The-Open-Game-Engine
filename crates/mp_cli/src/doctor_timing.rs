//! `mp doctor --timing`: per-probe wall-clock toolchain timing and optimization hints.

use std::path::Path;
use std::process::Command;
use std::time::Instant;

use serde_json::{Map, Value, json};

use crate::{CliError, EXIT_TOOLCHAIN, print_json_with, toolchain_preflight};

const PROBES: &[(&str, &str, &str)] = &[
    ("rustc", "rustc", "--version"),
    ("cargo", "cargo", "--version"),
    ("javac", "javac", "-version"),
    ("sccache", "sccache", "--version"),
    ("wasm-bindgen", "wasm-bindgen", "--version"),
    ("luau-analyze", "luau-analyze", "--version"),
    ("adb", "adb", "version"),
];

struct ProbeResult {
    name: &'static str,
    available: bool,
    version: Option<String>,
    ms: u64,
}

fn run_probe(name: &'static str, program: &Path, arg: &str) -> ProbeResult {
    let start = Instant::now();
    let output = Command::new(program).arg(arg).output();
    let ms = start.elapsed().as_millis() as u64;
    match output {
        Ok(out) if out.status.success() => {
            let stdout = String::from_utf8_lossy(&out.stdout);
            let stderr = String::from_utf8_lossy(&out.stderr);
            let line = stdout
                .lines()
                .chain(stderr.lines())
                .map(str::trim)
                .find(|l| !l.is_empty())
                .map(str::to_owned);
            ProbeResult {
                name,
                available: true,
                version: line,
                ms,
            }
        }
        _ => ProbeResult {
            name,
            available: false,
            version: None,
            ms,
        },
    }
}

fn build_hints(results: &[ProbeResult], shared_target_dir: Option<&str>) -> Vec<&'static str> {
    let has = |key: &str| results.iter().any(|r| r.name == key && r.available);
    let mut hints = Vec::new();
    if !has("sccache") {
        hints.push("install sccache and set RUSTC_WRAPPER=sccache to speed up rebuilds");
    }
    if shared_target_dir.is_none() && std::env::var_os("CARGO_TARGET_DIR").is_none() {
        hints.push("set CARGO_TARGET_DIR to a shared cache directory to reuse compiled artifacts");
    }
    if !has("javac") {
        hints.push("install JDK 17 or 21 to enable Android Gradle builds and Java tests");
    }
    if !has("wasm-bindgen") {
        hints.push("install wasm-bindgen-cli matching Cargo.lock to enable `mp build web`");
    }
    if !has("luau-analyze") {
        hints.push("install luau-analyze to enable strict Luau script analysis");
    }
    if !has("adb") {
        hints.push("install Android platform-tools (adb) for device deployment and logcat");
    }
    hints
}

pub(crate) fn run(
    _engine_flag: Option<&Path>,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    let total_start = Instant::now();
    let javac = toolchain_preflight::resolve_javac_executable();
    let results: Vec<ProbeResult> = PROBES
        .iter()
        .map(|&(name, bin, arg)| {
            let program = if name == "javac" {
                javac.as_deref().unwrap_or(Path::new(bin))
            } else {
                Path::new(bin)
            };
            run_probe(name, program, arg)
        })
        .collect();
    let total_ms = total_start.elapsed().as_millis() as u64;

    let rustc_ok = results.iter().any(|r| r.name == "rustc" && r.available);
    let cargo_ok = results.iter().any(|r| r.name == "cargo" && r.available);
    let sccache_ok = results.iter().any(|r| r.name == "sccache" && r.available);
    let shared_dir = toolchain_preflight::shared_target_dir().map(|p| p.display().to_string());
    let hints = build_hints(&results, shared_dir.as_deref());
    let ok = rustc_ok && cargo_ok;

    if json_output {
        let mut timings = Map::new();
        let mut probes = Map::new();
        for r in &results {
            timings.insert(r.name.to_owned(), json!(r.ms));
            probes.insert(
                r.name.to_owned(),
                json!({
                    "available": r.available,
                    "version": r.version,
                    "ms": r.ms,
                }),
            );
        }
        timings.insert("total".to_owned(), json!(total_ms));
        let mut report = json!({
            "ok": ok,
            "command": "doctor --timing",
            "timings_ms": Value::Object(timings),
            "probes": Value::Object(probes),
            "sccache": sccache_ok,
            "shared_target_dir": shared_dir,
            "hints": hints,
        });
        if !ok {
            report["exit_code"] = json!(EXIT_TOOLCHAIN);
            report["error"] = json!("required Rust toolchain probe (rustc/cargo) missing");
        }
        print_json_with(&report, verbose);
    } else {
        println!("mp doctor --timing");
        for r in &results {
            let status = if r.available { "ok" } else { "missing" };
            let ver = r.version.as_deref().unwrap_or("-");
            println!("  {:<14} {:<7} {:>4} ms  {ver}", r.name, status, r.ms);
        }
        println!("  total          {total_ms} ms");
        for hint in &hints {
            println!("  hint: {hint}");
        }
    }

    Ok(if ok { 0 } else { EXIT_TOOLCHAIN })
}
