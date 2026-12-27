//! `mp save migrate --dry-run`: inspect save slots and report migration chains.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{CliError, EXIT_VALIDATION, print_json_with};

#[derive(Debug, Deserialize)]
struct DeclarativeMigration {
    from: u32,
    to: u32,
    #[serde(default)]
    ops: Vec<MigrationOp>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum MigrationOp {
    Rename {
        from: String,
        to: String,
    },
    SetDefault {
        field: String,
        #[allow(dead_code)]
        value: Value,
    },
    Remove {
        field: String,
    },
}

impl MigrationOp {
    fn touched_fields(&self) -> Vec<String> {
        match self {
            Self::Rename { from, to } => vec![from.clone(), to.clone()],
            Self::SetDefault { field, .. } | Self::Remove { field } => vec![field.clone()],
        }
    }
}

pub(crate) fn run_migrate(
    path: &Path,
    dry_run: bool,
    target_opt: Option<u32>,
    migrations_path: Option<&Path>,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    if !dry_run {
        return Err(CliError::validation(
            "`mp save migrate` currently requires `--dry-run` (in-place writes are host-owned via FileStorage::migrate_slot_with_backup)",
        ));
    }
    let files = collect_save_files(path)?;
    if files.is_empty() {
        return Err(CliError::asset(format!(
            "no save files found under {}",
            path.display()
        )));
    }
    let steps = load_migrations(path, migrations_path)?;
    validate_migrations(&steps)?;
    let known_versions = collect_known_versions(&steps);

    let mut parsed_slots = Vec::with_capacity(files.len());
    let mut max_seen = 0u32;
    for file in &files {
        let text = std::fs::read_to_string(file)
            .map_err(|e| CliError::asset(format!("could not read {}: {e}", file.display())))?;
        let val: Value = serde_json::from_str(&text).map_err(|e| {
            CliError::validation(format!("invalid JSON in {}: {e}", file.display()))
        })?;
        let version = val
            .get("version")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
            .ok_or_else(|| {
                CliError::validation(format!("save {} missing integer `version`", file.display()))
            })?;
        if val.get("data").is_none() {
            return Err(CliError::validation(format!(
                "save {} missing `data` field",
                file.display()
            )));
        }
        max_seen = max_seen.max(version);
        parsed_slots.push((file, version));
    }
    let target = target_opt
        .or_else(|| known_versions.iter().copied().max())
        .unwrap_or(max_seen);

    let mut slots_json = Vec::with_capacity(parsed_slots.len());
    let mut had_error = false;
    for (file, from_version) in parsed_slots {
        let display = file
            .strip_prefix(path)
            .ok()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(file.as_path())
            .to_string_lossy()
            .replace('\\', "/");
        if from_version == target {
            slots_json.push(json!({
                "file": display,
                "from_version": from_version,
                "target_version": target,
                "status": "up_to_date",
                "chain": [],
                "error": Value::Null,
            }));
            continue;
        }
        if steps.is_empty() {
            had_error = true;
            let kind = if from_version > target {
                "NewerThanBuild"
            } else {
                "MissingStep"
            };
            let msg = format!(
                "{kind}: save version {from_version} cannot reach target {target} (known versions: {known_versions:?})"
            );
            slots_json.push(json!({
                "file": display,
                "from_version": from_version,
                "target_version": target,
                "status": "error",
                "chain": [],
                "error": msg,
            }));
            continue;
        }
        match resolve_declarative_chain(from_version, target, &steps, &known_versions) {
            Ok(chain) => {
                slots_json.push(json!({
                    "file": display,
                    "from_version": from_version,
                    "target_version": target,
                    "status": "migratable",
                    "chain": chain,
                    "error": Value::Null,
                }));
            }
            Err(msg) => {
                had_error = true;
                slots_json.push(json!({
                    "file": display,
                    "from_version": from_version,
                    "target_version": target,
                    "status": "error",
                    "chain": [],
                    "error": msg,
                }));
            }
        }
    }

    let mut report = json!({
        "ok": !had_error,
        "command": "save migrate",
        "dry_run": true,
        "target": target,
        "known_versions": known_versions,
        "slot_count": slots_json.len(),
        "slots": slots_json,
    });
    if had_error {
        report["exit_code"] = json!(EXIT_VALIDATION);
        report["error"] = json!("one or more save slots cannot migrate to target version");
    }
    if json_output {
        print_json_with(&report, verbose);
    } else {
        println!(
            "save migrate --dry-run: {} slot(s), target v{target} ({})",
            report["slot_count"].as_u64().unwrap_or(0),
            if had_error { "errors found" } else { "ok" }
        );
    }
    Ok(if had_error { EXIT_VALIDATION } else { 0 })
}

fn collect_save_files(path: &Path) -> Result<Vec<PathBuf>, CliError> {
    if path.is_file() {
        return Ok(vec![path.to_path_buf()]);
    }
    if !path.is_dir() {
        return Err(CliError::asset(format!(
            "{} does not exist",
            path.display()
        )));
    }
    let mut out = Vec::new();
    for entry in std::fs::read_dir(path)
        .map_err(|e| CliError::asset(format!("could not read {}: {e}", path.display())))?
    {
        let entry = entry.map_err(|e| CliError::asset(e.to_string()))?;
        let p = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if p.is_file() && !name.starts_with('.') && name != "save_migrations.json" {
            out.push(p);
        }
    }
    out.sort();
    Ok(out)
}

fn load_migrations(
    path: &Path,
    explicit: Option<&Path>,
) -> Result<Vec<DeclarativeMigration>, CliError> {
    let candidate = if let Some(p) = explicit {
        Some(p.to_path_buf())
    } else {
        let dir = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(Path::new("."))
        };
        let auto = dir.join("save_migrations.json");
        auto.is_file().then_some(auto)
    };
    let Some(file) = candidate else {
        return Ok(Vec::new());
    };
    let text = std::fs::read_to_string(&file)
        .map_err(|e| CliError::asset(format!("could not read {}: {e}", file.display())))?;
    serde_json::from_str(&text).map_err(|e| {
        CliError::validation(format!("invalid migrations JSON {}: {e}", file.display()))
    })
}

fn collect_known_versions(steps: &[DeclarativeMigration]) -> Vec<u32> {
    let mut set = BTreeSet::new();
    for s in steps {
        set.insert(s.from);
        set.insert(s.to);
    }
    set.into_iter().collect()
}

fn validate_migrations(steps: &[DeclarativeMigration]) -> Result<(), CliError> {
    if steps.len() > mp_runtime::save::MAX_MIGRATION_HOPS {
        return Err(CliError::validation(format!(
            "TooManyHops: migration table has {} steps (max {})",
            steps.len(),
            mp_runtime::save::MAX_MIGRATION_HOPS
        )));
    }
    let mut seen_from = BTreeSet::new();
    for s in steps {
        if s.to <= s.from {
            return Err(CliError::validation(format!(
                "InvalidStep: migration {} -> {} must strictly advance version",
                s.from, s.to
            )));
        }
        if !seen_from.insert(s.from) {
            return Err(CliError::validation(format!(
                "DuplicateFrom: duplicate migration step starting at version {}",
                s.from
            )));
        }
    }
    Ok(())
}

fn resolve_declarative_chain(
    found: u32,
    target: u32,
    steps: &[DeclarativeMigration],
    known: &[u32],
) -> Result<Vec<Value>, String> {
    if found > target {
        return Err(format!(
            "NewerThanBuild: save version {found} is newer than build target {target} (known versions: {known:?})"
        ));
    }
    let mut chain = Vec::new();
    let mut current = found;
    let mut hop = 0usize;
    while current < target {
        if hop >= mp_runtime::save::MAX_MIGRATION_HOPS {
            return Err("TooManyHops: migration chain exceeded MAX_MIGRATION_HOPS".to_owned());
        }
        let Some(step) = steps.iter().find(|s| s.from == current) else {
            let kind = if hop == 0 && !known.contains(&current) {
                "UnknownVersion"
            } else {
                "MissingStep"
            };
            return Err(format!(
                "{kind}: cannot migrate version {current} toward target {target} (known versions: {known:?})"
            ));
        };
        if step.to <= step.from || step.to > target {
            return Err(format!(
                "MissingStep: invalid step {} -> {} toward target {target} (known versions: {known:?})",
                step.from, step.to
            ));
        }
        let mut fields = BTreeSet::new();
        for op in &step.ops {
            for f in op.touched_fields() {
                fields.insert(f);
            }
        }
        let touched: Vec<String> = fields.into_iter().collect();
        chain.push(json!({ "from": step.from, "to": step.to, "touched_fields": touched }));
        current = step.to;
        hop += 1;
    }
    Ok(chain)
}
