//! Reporting helpers for `mp build web` JSON and text output.

use std::path::PathBuf;

use serde_json::json;

use super::{PortalTarget, budget, cargo, publish};

/// Completed `mp build web` result formatted for stdout.
pub(crate) struct BuildReport {
    pub(crate) target: PathBuf,
    pub(crate) profile: cargo::WebBuildProfile,
    pub(crate) release: bool,
    pub(crate) scripting: bool,
    pub(crate) single_file: bool,
    pub(crate) no_shell: bool,
    pub(crate) single_file_bytes: Option<u64>,
    pub(crate) playable: bool,
    pub(crate) playable_max_bytes: Option<u64>,
    pub(crate) portal: PortalTarget,
    pub(crate) metrics: publish::BundleMetrics,
    pub(crate) budget: budget::WebBudget,
    pub(crate) wasm_memory: Option<super::wasm_mem::WasmMemoryLimits>,
    pub(crate) cargo_wasm_bytes: u64,
    pub(crate) assets: Vec<String>,
    pub(crate) excluded_assets: usize,
    pub(crate) warnings: Vec<serde_json::Value>,
    pub(crate) asset_bytes: u64,
    pub(crate) version: String,
}

impl BuildReport {
    /// Emit either compact JSON or human-readable summary lines.
    pub(crate) fn print(&self, json_output: bool, verbose: bool) {
        if json_output {
            let mut payload = json!({
                "ok": true,
                "exit_code": 0,
                "command": "build web",
                "mode": "web",
                "profile": self.profile.as_str(),
                "release": self.release,
                "scripting": self.scripting,
                "single_file": self.single_file,
                "portal": self.portal.as_str(),
                "external_sdk_scripts": self.portal.external_sdk_scripts(),
                "out_dir": self.target.display().to_string(),
                "wasm_bytes": self.metrics.wasm_bytes,
                "cargo_wasm_bytes": self.cargo_wasm_bytes,
                "assets": self.assets,
                "excluded_assets": self.excluded_assets,
                "warnings": self.warnings,
                "bundle_bytes": self.metrics.bundle_bytes,
                "bundle_file_count": self.metrics.bundle_file_count,
                "wasm_bindgen_version": self.version,
                "wasi_imports": 0,
            });
            if self.no_shell {
                payload["shell"] = json!(false);
            }
            if let Some(sf_bytes) = self.single_file_bytes {
                payload["single_file_bytes"] = json!(sf_bytes);
            }
            self.budget.write_json(&mut payload);
            if let Some(mem) = self.wasm_memory {
                payload["wasm_initial_memory_bytes"] = json!(mem.initial_bytes);
                if let Some(max) = mem.max_bytes {
                    payload["wasm_max_memory_bytes"] = json!(max);
                }
            }
            if self.playable
                && let (Some(max_bytes), Some(sf_bytes)) =
                    (self.playable_max_bytes, self.single_file_bytes)
            {
                payload["playable"] = json!(true);
                payload["playable_max_bytes"] = json!(max_bytes);
                payload["playable_headroom_bytes"] = json!(max_bytes.saturating_sub(sf_bytes));
            }
            crate::print_json_with(&payload, verbose);
        } else {
            println!("out              {}", self.target.display());
            println!("profile          {}", self.profile.as_str());
            println!(
                "wasm             {} B (cargo {} B, gzip {} B; limits {}/{} B)",
                self.metrics.wasm_bytes,
                self.cargo_wasm_bytes,
                self.budget.gzip_bytes,
                self.budget.raw_limit,
                self.budget.gzip_limit,
            );
            println!(
                "assets           {} ({} B)",
                self.assets.len(),
                self.asset_bytes
            );
            println!(
                "bundle           {} files ({} B)",
                self.metrics.bundle_file_count, self.metrics.bundle_bytes
            );
            if self.playable
                && let (Some(max_bytes), Some(sf_bytes)) =
                    (self.playable_max_bytes, self.single_file_bytes)
            {
                println!(
                    "playable         {} B / {} B ({} B headroom)",
                    sf_bytes,
                    max_bytes,
                    max_bytes.saturating_sub(sf_bytes)
                );
            }
            println!("wasm-bindgen     {}", self.version);
            for warning in &self.warnings {
                if let Some(msg) = warning.get("message").and_then(serde_json::Value::as_str) {
                    println!("warning          {msg}");
                }
            }
        }
    }
}
