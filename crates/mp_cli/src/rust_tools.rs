//! Scoped Cargo execution and compact test/diagnostic extraction.
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use crate::cargo_manifest::CargoManifest;

#[derive(Debug, Default, Clone)]
pub(crate) struct TestCounts {
    pub passed: u64,
    pub failed: u64,
    pub ignored: u64,
}

#[derive(Debug)]
pub(crate) struct CargoStage {
    pub ok: bool,
    pub toolchain: bool,
    pub counts: TestCounts,
    pub diagnostics: Vec<Value>,
}

/// Nearest Cargo boundary and (when appropriate) the owning project's packages.
#[derive(Debug)]
pub(crate) struct CargoScope {
    pub root: PathBuf,
    packages: Option<Vec<String>>,
    indexed_packages: Vec<String>,
    package_dirs: Vec<PathBuf>,
    locked: bool,
}

impl CargoScope {
    /// Add explicit package selectors for standalone game workspaces. A virtual
    /// workspace intentionally has no selector and retains Cargo's normal set.
    pub fn add_package_args(&self, args: &mut Vec<String>) {
        if let Some(packages) = &self.packages {
            for package in packages {
                args.push("--package".to_owned());
                args.push(package.clone());
            }
        }
    }

    pub fn is_package_scoped(&self) -> bool {
        self.packages.is_some()
    }

    /// Owned package directories (`root`, plus concrete and glob-expanded workspace members).
    pub fn package_dirs(&self) -> Vec<PathBuf> {
        self.package_dirs.clone()
    }

    pub fn package_names(&self) -> Vec<String> {
        self.indexed_packages.clone()
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// Preserve `--locked` for established projects. A fresh scaffold has no
    /// lockfile yet, so Cargo must be allowed to create the first one.
    pub fn add_lock_args(&self, args: &mut Vec<String>) {
        if self.locked {
            args.push("--locked".to_owned());
        }
    }
}

pub(crate) fn owning_lockfile(root: &Path) -> Option<PathBuf> {
    // A package member does not own its nearest Cargo.toml's lockfile: the
    // owning workspace does. Conversely, an unrelated ancestor workspace
    // must not make a nested standalone package appear locked.
    if root.join("Cargo.lock").is_file() {
        return Some(root.join("Cargo.lock"));
    }
    let mut ancestor = root.parent();
    while let Some(directory) = ancestor {
        let manifest_path = directory.join("Cargo.toml");
        let Ok(text) = std::fs::read_to_string(&manifest_path) else {
            ancestor = directory.parent();
            continue;
        };
        let Ok(value) = text.parse::<toml::Value>() else {
            ancestor = directory.parent();
            continue;
        };
        let is_member = value
            .get("workspace")
            .and_then(|workspace| workspace.get("members"))
            .and_then(toml::Value::as_array)
            .is_some_and(|members| {
                let relative = root.strip_prefix(directory).unwrap_or(root);
                members.iter().any(|member| {
                    let Some(member) = member.as_str() else {
                        return false;
                    };
                    if member.contains('*') || member.contains('?') {
                        return relative
                            .to_string_lossy()
                            .starts_with(member.split(['*', '?']).next().unwrap_or_default());
                    }
                    directory.join(member).canonicalize().ok().as_deref()
                        == root.canonicalize().ok().as_deref()
                })
            });
        if is_member {
            let lockfile = directory.join("Cargo.lock");
            return lockfile.is_file().then_some(lockfile);
        }
        ancestor = directory.parent();
    }
    None
}

fn has_workspace_lockfile(root: &Path) -> bool {
    owning_lockfile(root).is_some()
}

pub(crate) fn cargo_scope(input: &Path) -> Option<CargoScope> {
    let start = if input.is_file() {
        input.parent()?.to_path_buf()
    } else {
        input.to_path_buf()
    };
    let mut current = if start.is_absolute() {
        start
    } else {
        std::env::current_dir().ok()?.join(start)
    };
    loop {
        let manifest_path = current.join("Cargo.toml");
        if manifest_path.is_file() {
            // A malformed manifest is still the nearest Cargo boundary; Cargo
            // itself will produce the useful diagnostic for this stage.
            let manifest = CargoManifest::read(&manifest_path).ok();
            let workspace_members: Vec<String> = manifest
                .as_ref()
                .and_then(|manifest| manifest.workspace.as_ref())
                .map(|workspace| workspace.members.clone())
                .unwrap_or_default();
            let member_dirs = expand_workspace_members(&current, &workspace_members);
            let mut indexed_packages = Vec::new();
            let mut package_dirs = Vec::new();
            if let Some(package) = manifest.as_ref().and_then(|item| item.package.as_ref()) {
                indexed_packages.push(package.name.clone());
                package_dirs.push(current.clone());
            }
            for dir in member_dirs {
                if let Ok(member_manifest) = CargoManifest::read(&dir.join("Cargo.toml"))
                    && let Some(package) = member_manifest.package
                {
                    indexed_packages.push(package.name);
                    package_dirs.push(dir);
                }
            }
            indexed_packages.sort();
            indexed_packages.dedup();
            package_dirs.sort();
            package_dirs.dedup();
            let is_satellite_project = current.join("mindpalace.toml").is_file();
            let packages = if manifest.as_ref().and_then(|m| m.package.as_ref()).is_some()
                || (is_satellite_project && !indexed_packages.is_empty())
            {
                Some(indexed_packages.clone())
            } else {
                None
            };
            let locked = has_workspace_lockfile(&current);
            return Some(CargoScope {
                root: current,
                packages,
                indexed_packages,
                package_dirs,
                locked,
            });
        }
        // A data-only project is its own boundary: never borrow an ancestor
        // Cargo workspace merely because a generated game sits inside one.
        if current.join("mindpalace.toml").is_file() {
            return None;
        }
        if !current.pop() {
            return None;
        }
    }
}

pub(crate) fn expand_workspace_members(root: &Path, members: &[String]) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    for member in members {
        let normalized = member.replace('\\', "/");
        if normalized.split('/').any(|seg| seg == "..") {
            continue;
        }
        if normalized.contains('*') || normalized.contains('?') {
            let (base_rel, pattern) = match normalized.rsplit_once('/') {
                Some((prefix, pat)) if !prefix.contains('*') && !prefix.contains('?') => {
                    (prefix, pat)
                }
                None => ("", normalized.as_str()),
                _ => continue,
            };
            let scan_dir = if base_rel.is_empty() {
                root.to_path_buf()
            } else {
                root.join(base_rel)
            };
            let Ok(entries) = std::fs::read_dir(&scan_dir) else {
                continue;
            };
            let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            children.sort();
            for child in children {
                let Ok(meta) = std::fs::symlink_metadata(&child) else {
                    continue;
                };
                if meta.file_type().is_symlink() || !meta.is_dir() {
                    continue;
                }
                let Some(name) = child.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if wildcard_match(pattern, name) && child.join("Cargo.toml").is_file() {
                    dirs.push(child);
                }
            }
        } else {
            let dir = root.join(member);
            if let Ok(meta) = std::fs::symlink_metadata(&dir)
                && !meta.file_type().is_symlink()
                && meta.is_dir()
                && dir.join("Cargo.toml").is_file()
            {
                dirs.push(dir);
            }
        }
    }
    dirs.sort();
    dirs.dedup();
    dirs
}

pub(crate) fn wildcard_match(pattern: &str, text: &str) -> bool {
    let (p, t) = (pattern.as_bytes(), text.as_bytes());
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut match_ti) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == b'?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star = Some(pi);
            match_ti = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            match_ti += 1;
            ti = match_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

pub(crate) fn run_cargo(root: &Path, args: &[String]) -> CargoStage {
    let program = "cargo";
    let mut cmd = Command::new(program);
    cmd.current_dir(root).args(args);
    crate::toolchain_preflight::apply_cargo_cache_env(&mut cmd, root);
    let output = cmd.output();
    let Ok(output) = output else {
        return CargoStage {
            ok: false,
            toolchain: true,
            counts: TestCounts::default(),
            diagnostics: vec![json!({
                "level":"error", "message":format!("could not launch {program}")
            })],
        };
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    cargo_stage(output.status.success(), &stdout, &stderr)
}

fn cargo_stage(success: bool, stdout: &str, stderr: &str) -> CargoStage {
    let mut diagnostics = Vec::new();
    for line in stdout.lines().chain(stderr.lines()) {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if value["reason"] != "compiler-message" {
            continue;
        }
        let message = &value["message"];
        let span = message["spans"]
            .as_array()
            .and_then(|spans| spans.iter().find(|span| span["is_primary"] == true));
        let mut diagnostic = json!({
            "level": message["level"],
            "message": message["message"],
        });
        if let Some(code) = message["code"]["code"].as_str() {
            diagnostic["code"] = json!(code);
        }
        if let Some(span) = span {
            for key in ["file_name", "line_start", "column_start"] {
                if let Some(value) = span.get(key) {
                    diagnostic[key] = value.clone();
                }
            }
        }
        if !diagnostics.contains(&diagnostic) {
            diagnostics.push(diagnostic);
        }
    }
    let compiler_errors = diagnostics.iter().any(|d| d["level"] == "error");
    if !success && diagnostics.is_empty() {
        let non_progress: Vec<&str> = stderr
            .lines()
            .chain(stdout.lines())
            .map(str::trim)
            .filter(|line| !line.is_empty() && !is_cargo_progress_line(line))
            .collect();
        let prioritized: Vec<&str> = non_progress
            .iter()
            .copied()
            .filter(|line| {
                line.starts_with("error:")
                    || line.starts_with("error[E")
                    || line.contains("pkg-config")
                    || line.contains("failed to run custom build command")
            })
            .collect();
        let selected = if prioritized.is_empty() {
            non_progress
        } else {
            prioritized
        };
        for line in selected.into_iter().take(8) {
            diagnostics.push(json!({
                "level": "error", "message": line
            }));
        }
    }
    let counts = parse_counts(stdout, stderr);
    let tests_ran = counts.passed + counts.failed + counts.ignored > 0
        || stdout.lines().chain(stderr.lines()).any(|line| {
            let trimmed = line.trim_start();
            trimmed.starts_with("running ") || trimmed.starts_with("test result:")
        });
    let toolchain =
        !success && !compiler_errors && !tests_ran && toolchain_failure(pre_test_stderr(stderr));
    CargoStage {
        ok: success,
        toolchain,
        counts,
        diagnostics,
    }
}

pub(crate) fn is_cargo_progress_line(line: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "Downloading ",
        "Downloaded ",
        "Compiling ",
        "Checking ",
        "Finished ",
        "Updating ",
        "Locking ",
        "Fresh ",
    ];
    PREFIXES.iter().any(|prefix| line.starts_with(prefix))
}

fn pre_test_stderr(stderr: &str) -> &str {
    let mut offset = 0;
    for chunk in stderr.split_inclusive('\n') {
        let trimmed = chunk.trim_start();
        if trimmed.starts_with("Running unittests")
            || trimmed.starts_with("Running tests")
            || trimmed.starts_with("Running benches")
            || trimmed.starts_with("Doc-tests ")
        {
            return &stderr[..offset];
        }
        offset += chunk.len();
    }
    stderr
}

fn toolchain_failure(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    [
        "could not execute process",
        "failed to run `rustc`",
        "rustc not found",
        "no such file or directory (os error 2)",
        "toolchain '",
        "linker `",
        "linker '",
        "cannot find linker",
        "is not installed",
        "target may not be installed",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
}

fn parse_counts(stdout: &str, stderr: &str) -> TestCounts {
    let mut counts = TestCounts::default();
    for line in stdout.lines().chain(stderr.lines()) {
        if !line.trim_start().starts_with("test result:") {
            continue;
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        for (index, word) in words.iter().enumerate() {
            let target = match word.trim_end_matches(';') {
                "passed" => &mut counts.passed,
                "failed" => &mut counts.failed,
                "ignored" => &mut counts.ignored,
                _ => continue,
            };
            if let Some(value) = index
                .checked_sub(1)
                .and_then(|i| words[i].parse::<u64>().ok())
            {
                *target += value;
            }
        }
    }
    counts
}

#[cfg(test)]
#[path = "rust_tools/tests.rs"]
mod tests;
