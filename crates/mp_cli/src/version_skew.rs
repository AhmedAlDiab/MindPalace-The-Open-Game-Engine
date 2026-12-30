//! Detect version skew between the running `mp` CLI and project `mindpalace-*` crates.

use std::collections::BTreeSet;
use std::path::Path;

/// Compare `env!("CARGO_PKG_VERSION")` against `mindpalace-*` versions declared in
/// `Cargo.toml` / `Cargo.lock` under `root` (and standard `core/` / `host/` subcrates).
pub(crate) fn check_project_version_skew(root: &Path) -> Vec<String> {
    let cli_version = env!("CARGO_PKG_VERSION");
    let mut mismatched = BTreeSet::new();
    for rel in [
        "Cargo.toml",
        "core/Cargo.toml",
        "host/Cargo.toml",
        "Cargo.lock",
    ] {
        let path = root.join(rel);
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let found = if rel.ends_with(".lock") {
            extract_lock_versions(&text)
        } else {
            extract_toml_versions(&text)
        };
        for ver in found {
            if ver != cli_version {
                mismatched.insert(ver);
            }
        }
    }
    mismatched
        .into_iter()
        .map(|ver| {
            format!(
                "CLI is v{cli_version} while project uses mindpalace-* v{ver}; upgrade/match mp CLI"
            )
        })
        .collect()
}

fn extract_toml_versions(text: &str) -> Vec<String> {
    let Ok(doc) = toml::from_str::<toml::Value>(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for key in ["dependencies", "dev-dependencies", "build-dependencies"] {
        if let Some(table) = doc.get(key).and_then(toml::Value::as_table) {
            collect_dep_versions(table, &mut out);
        }
    }
    if let Some(targets) = doc.get("target").and_then(toml::Value::as_table) {
        for target_cfg in targets.values() {
            for key in ["dependencies", "dev-dependencies", "build-dependencies"] {
                if let Some(table) = target_cfg.get(key).and_then(toml::Value::as_table) {
                    collect_dep_versions(table, &mut out);
                }
            }
        }
    }
    out
}

fn collect_dep_versions(table: &toml::map::Map<String, toml::Value>, out: &mut Vec<String>) {
    for (name, spec) in table {
        let pkg_name = spec
            .get("package")
            .and_then(toml::Value::as_str)
            .unwrap_or(name);
        if !pkg_name.starts_with("mindpalace-") {
            continue;
        }
        let ver = spec
            .as_str()
            .or_else(|| spec.get("version").and_then(toml::Value::as_str));
        if let Some(ver) = ver {
            let clean = ver.trim().trim_start_matches(['=', '^', '~']);
            if !clean.is_empty() && clean.bytes().next().is_some_and(|b| b.is_ascii_digit()) {
                out.push(clean.to_owned());
            }
        }
    }
}

fn extract_lock_versions(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_pkg = false;
    let mut name: Option<&str> = None;
    let mut version: Option<&str> = None;
    let flush = |name: &mut Option<&str>, version: &mut Option<&str>, out: &mut Vec<String>| {
        if let (Some(n), Some(v)) = (name.take(), version.take())
            && n.starts_with("mindpalace-")
            && !v.is_empty()
        {
            out.push(v.to_owned());
        }
    };
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed == "[[package]]" {
            flush(&mut name, &mut version, &mut out);
            in_pkg = true;
            continue;
        }
        if !in_pkg {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("name = \"") {
            name = rest.strip_suffix('"');
        } else if let Some(rest) = trimmed.strip_prefix("version = \"") {
            version = rest.strip_suffix('"');
        }
    }
    flush(&mut name, &mut version, &mut out);
    out
}

#[cfg(test)]
#[path = "version_skew_tests.rs"]
mod tests;
