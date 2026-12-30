//! `mp scene set` / `mp scene patch`: validated surgical scene edits.
//!
//! Mutations are applied to an in-memory JSON clone, then the candidate is
//! fully validated (`mp_schema::validate_scene` plus asset checks) even for
//! dry runs. Bytes on disk change only through an exclusive same-directory
//! staging file that is flushed, synced, stale-checked and renamed over the
//! destination; failures, dry runs and no-ops preserve the original bytes.
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::CliError;

mod codegen;
mod stats;
mod target;
mod undo;
mod write;

pub(crate) use codegen::{CodegenLang, run_codegen};
pub(crate) use stats::run_stats;
use target::{resolve_target, tokens_to_pointer};
pub(crate) use undo::{run_undo, scene_rev};
use write::write_atomically;

struct LoadedScene {
    path: PathBuf,
    bytes: Vec<u8>,
    document: Value,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_set(
    path: &Path,
    target: &str,
    raw_value: &str,
    expect_rev: Option<&str>,
    dry_run: bool,
    allow_invalid: bool,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    let scene_path = crate::project::resolve_scene(path)?;
    let _write_lock = if dry_run {
        None
    } else {
        Some(write::SceneWriteLock::acquire(&scene_path)?)
    };
    let loaded = load_resolved(scene_path)?;
    let actual_rev = check_expect_rev(&loaded, expect_rev, json_output, verbose)?;
    let value: Value = serde_json::from_str(raw_value)
        .map_err(|error| CliError::validation(format!("invalid JSON value: {error}")))?;
    let tokens = resolve_target(&loaded.document, target).map_err(CliError::validation)?;
    let mut candidate = loaded.document.clone();
    mp_tools::scene_patch::set_value(&mut candidate, &tokens, value)
        .map_err(CliError::validation)?;
    let pointer = tokens_to_pointer(&tokens);
    finish(
        path,
        &loaded,
        actual_rev,
        candidate,
        json!({"command": "scene set", "target": target, "pointer": pointer}),
        dry_run,
        allow_invalid,
        json_output,
        verbose,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_patch(
    path: &Path,
    raw_patch: &str,
    expect_rev: Option<&str>,
    dry_run: bool,
    allow_invalid: bool,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    let scene_path = crate::project::resolve_scene(path)?;
    let _write_lock = if dry_run {
        None
    } else {
        Some(write::SceneWriteLock::acquire(&scene_path)?)
    };
    let loaded = load_resolved(scene_path)?;
    let actual_rev = check_expect_rev(&loaded, expect_rev, json_output, verbose)?;
    let patch: Value = serde_json::from_str(raw_patch)
        .map_err(|error| CliError::validation(format!("invalid JSON patch: {error}")))?;
    let operations = patch
        .as_array()
        .map(Vec::len)
        .ok_or_else(|| CliError::validation("patch must be a JSON array of operations"))?;
    let mut candidate = loaded.document.clone();
    if let Err((err, working)) =
        mp_tools::scene_patch::apply_patch_diagnosed(&mut candidate, &patch)
    {
        return Err(emit_patch_failure(
            &working,
            &patch,
            &err,
            json_output,
            verbose,
        ));
    }
    finish(
        path,
        &loaded,
        actual_rev,
        candidate,
        json!({"command": "scene patch", "operations": operations}),
        dry_run,
        allow_invalid,
        json_output,
        verbose,
    )
}

fn emit_patch_failure(
    document: &Value,
    patch: &Value,
    error: &str,
    json_output: bool,
    verbose: bool,
) -> CliError {
    let op_index = error
        .strip_prefix("patch operation ")
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|num| num.parse::<usize>().ok());
    let path = op_index
        .and_then(|i| patch.as_array()?.get(i)?.get("path")?.as_str())
        .unwrap_or("");
    let is_path_error = error.contains("path does not exist")
        || error.contains("out of bounds")
        || error.contains("cannot descend")
        || error.contains("invalid JSON pointer")
        || error.contains("invalid array index");
    if !is_path_error || path.is_empty() {
        return CliError::validation(error.to_owned());
    }
    let diag = mp_tools::scene_patch::diagnose_pointer(document, path);
    let key_refs: Vec<&str> = diag.available_keys.iter().map(String::as_str).collect();
    let did_you_mean = crate::suggest::nearest_matches(&diag.failed_token, &key_refs, 3);
    let nearest = if diag.nearest_valid_pointer.is_empty() {
        "<root>"
    } else {
        &diag.nearest_valid_pointer
    };
    let available_hint = if let Some(len) = diag.array_len {
        format!("valid indices: 0..{len}")
    } else if !diag.available_keys.is_empty() {
        format!("available keys: {}", diag.available_keys.join(", "))
    } else {
        "nearest valid node is a scalar".to_owned()
    };
    let msg = format!("{error} (nearest valid pointer: `{nearest}`; {available_hint})");
    if json_output {
        crate::print_json_with(
            &json!({
                "ok": false,
                "exit_code": crate::EXIT_VALIDATION,
                "error_code": "INVALID_PATCH_POINTER",
                "error": msg,
                "operation_index": op_index,
                "failed_pointer": diag.failed_pointer,
                "nearest_valid_pointer": diag.nearest_valid_pointer,
                "failed_token": diag.failed_token,
                "available_keys": diag.available_keys,
                "array_len": diag.array_len,
                "did_you_mean": did_you_mean,
            }),
            verbose,
        );
    }
    CliError::validation(msg).reported_if(json_output)
}

fn check_expect_rev(
    loaded: &LoadedScene,
    expect_rev: Option<&str>,
    json_output: bool,
    verbose: bool,
) -> Result<String, CliError> {
    let actual_rev = scene_rev(&loaded.bytes);
    let Some(expected) = expect_rev.map(str::trim) else {
        return Ok(actual_rev);
    };
    if expected.eq_ignore_ascii_case(&actual_rev) {
        return Ok(actual_rev);
    }
    let diff = undo::load_undo_snapshot(&loaded.path)
        .filter(|rec| rec.prev_rev.eq_ignore_ascii_case(expected))
        .and_then(|rec| serde_json::from_str::<Value>(&rec.content).ok())
        .map(|prev_doc| {
            mp_runtime::state_diff::diff_values(&prev_doc, &loaded.document, 4)
                .to_json("expected", "actual")
        })
        .unwrap_or(Value::Null);
    let msg = format!("scene revision mismatch: expected {expected}, found {actual_rev}");
    if json_output {
        crate::print_json_with(
            &json!({
                "ok": false,
                "exit_code": crate::EXIT_CONFLICT,
                "error_code": "REV_MISMATCH",
                "error": msg,
                "file": loaded.path.display().to_string(),
                "expected_rev": expected,
                "actual_rev": actual_rev,
                "diff": diff,
                "hint": "re-read the scene with `mp map --json` or `mp validate --json` to get the current rev",
            }),
            verbose,
        );
    }
    Err(CliError::conflict(msg).reported_if(json_output))
}

fn load_resolved(scene_path: PathBuf) -> Result<LoadedScene, CliError> {
    let bytes = std::fs::read(&scene_path).map_err(|error| {
        CliError::asset(format!("could not read {}: {error}", scene_path.display()))
    })?;
    let text = String::from_utf8(bytes.clone()).map_err(|error| {
        CliError::validation(format!("{} is not UTF-8: {error}", scene_path.display()))
    })?;
    let document: Value = serde_json::from_str(&text)
        .map_err(|error| CliError::validation(format!("invalid JSON: {error}")))?;
    Ok(LoadedScene {
        path: scene_path,
        bytes,
        document,
    })
}

#[cfg(test)]
fn load(path: &Path) -> Result<LoadedScene, CliError> {
    load_resolved(crate::project::resolve_scene(path)?)
}

#[allow(clippy::too_many_arguments)] // internal result envelope mirrors the command flags
fn finish(
    _input: &Path,
    loaded: &LoadedScene,
    prev_rev: String,
    candidate: Value,
    mut meta: Value,
    dry_run: bool,
    allow_invalid: bool,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    let scene_path = &loaded.path;
    let changed = !mp_tools::scene_patch::values_equal(&loaded.document, &candidate);
    let source = std::str::from_utf8(&loaded.bytes).expect("load checked UTF-8");
    let candidate_text =
        mp_tools::scene_patch::splice_document(source, &candidate).map_err(CliError::validation)?;
    let validation_file = scene_path.display().to_string();
    let mut validation_errors = Vec::new();
    let typed = match mp_schema::validate_scene(&validation_file, &candidate_text) {
        Ok(typed) => Some(typed),
        Err(report) => {
            validation_errors.extend(report.errors);
            None
        }
    };
    if let Some(typed) = typed.as_ref() {
        let assets = mp_tools::validate_scene_assets(typed, scene_path);
        validation_errors.extend(assets.errors);
    }
    if !validation_errors.is_empty() && !allow_invalid {
        return Err(CliError::validation_with_report(
            "edited scene failed validation",
            mp_schema::ValidationReport {
                errors: validation_errors,
                warnings: Vec::new(),
            },
        ));
    }
    let status = if !changed {
        "unchanged"
    } else if dry_run {
        "dry-run"
    } else {
        "updated"
    };
    let mut next_rev = prev_rev.clone();
    if changed && !dry_run {
        write_atomically(scene_path, &loaded.bytes, candidate_text.as_bytes())?;
        if let Err(error) =
            undo::save_undo_snapshot(scene_path, &loaded.bytes, candidate_text.as_bytes())
        {
            // Roll back only our own revision; never overwrite a concurrent edit.
            write_atomically(scene_path, candidate_text.as_bytes(), &loaded.bytes).map_err(
                |rollback| {
                    CliError::asset(format!(
                        "{}; could not restore scene: {}",
                        error.message, rollback.message
                    ))
                },
            )?;
            return Err(error);
        }
        next_rev = scene_rev(candidate_text.as_bytes());
    }
    meta["ok"] = json!(true);
    meta["file"] = json!(scene_path.display().to_string());
    meta["prev_rev"] = json!(prev_rev);
    meta["rev"] = json!(next_rev);
    meta["dry_run"] = json!(dry_run);
    meta["changed"] = json!(changed && !dry_run);
    meta["would_change"] = json!(changed);
    meta["status"] = json!(status);
    meta["valid"] = json!(validation_errors.is_empty());
    let written_invalid = allow_invalid && !validation_errors.is_empty() && changed && !dry_run;
    meta["written_invalid"] = json!(written_invalid);
    if written_invalid {
        eprintln!(
            "warning: wrote invalid scene {} because --allow-invalid was supplied",
            scene_path.display()
        );
    }
    if !validation_errors.is_empty() {
        meta["validation_errors"] = json!(validation_errors);
    }
    if json_output {
        crate::print_json_with(&meta, verbose);
    } else {
        println!("scene {status} {}", scene_path.display());
    }
    Ok(0)
}

#[test]
fn stale_scene_write_keeps_previous_undo_and_current_bytes() {
    let dir = std::env::temp_dir().join(format!("mp-stale-edit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("scene.json");
    let original =
        br#"{"version":1,"name":"one","canvas":{"width":64,"height":64},"root_entities":[]}"#;
    std::fs::write(&path, original).unwrap();
    let loaded = load(&path).unwrap();
    let mut candidate = loaded.document.clone();
    candidate["name"] = json!("two");
    let edit = || {
        finish(
            &path,
            &loaded,
            scene_rev(original),
            candidate.clone(),
            json!({}),
            false,
            false,
            false,
            false,
        )
    };
    edit().unwrap();
    let current = std::fs::read(&path).unwrap();
    let (undo_path, _) = undo::undo_path_for(&path).unwrap();
    let previous = std::fs::read(&undo_path).unwrap();
    let mut stale = loaded.document.clone();
    stale["name"] = json!("three");
    let error = finish(
        &path,
        &loaded,
        scene_rev(original),
        stale,
        json!({}),
        false,
        false,
        false,
        false,
    )
    .unwrap_err();
    assert!(error.message.contains("changed on disk"));
    assert_eq!(std::fs::read(&path).unwrap(), current);
    assert_eq!(std::fs::read(&undo_path).unwrap(), previous);
    run_undo(&path, false, false, false, false).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), original);
    std::fs::create_dir(&undo_path).unwrap();
    assert!(edit().is_err());
    assert_eq!(std::fs::read(&path).unwrap(), original);
    std::fs::remove_dir_all(dir).unwrap();
}
