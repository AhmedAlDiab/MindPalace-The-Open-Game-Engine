//! Single-process compound verification pipeline (`mp verify --spec` / `mp batch`).

use std::path::Path;

use mp_runtime::MAX_SIM_TICKS;
use mp_schema::{Scene, validate_scene};
use mp_tools::shots::resolve_project_path;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{CliError, EXIT_ASSET, EXIT_DIVERGENCE, EXIT_VALIDATION, print_json_verbose};

#[path = "batch_command/steps.rs"]
mod steps;

use steps::StepFail;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchSpec {
    pub scene: String,
    #[serde(default)]
    pub patch: Option<Vec<Value>>,
    #[serde(default)]
    pub atomic: Option<bool>,
    #[serde(default)]
    pub validate: Option<bool>,
    #[serde(default)]
    pub sim: Option<SimStepSpec>,
    #[serde(default)]
    pub queries: Option<Vec<String>>,
    #[serde(default)]
    pub matrix: Option<bool>,
    #[serde(default)]
    pub snap: Option<SnapStepSpec>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SimStepSpec {
    pub ticks: u64,
    #[serde(default)]
    pub seed: Option<u64>,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub expect: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapStepSpec {
    pub out: String,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
}

pub fn run(
    spec_path: &Path,
    dry_run: bool,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    let raw = std::fs::read_to_string(spec_path)
        .map_err(|e| CliError::asset(format!("could not read {}: {e}", spec_path.display())))?;
    let spec: BatchSpec = serde_json::from_str(&raw)
        .map_err(|e| CliError::validation(format!("invalid batch spec: {e}")))?;
    let base_dir = spec_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let scene_path = resolve_project_path(base_dir, &spec.scene, "scene")
        .map_err(|e| CliError::validation(format!("invalid spec scene path: {e}")))?;
    let snap_out = spec
        .snap
        .as_ref()
        .map(|s| resolve_project_path(base_dir, &s.out, "snap.out"))
        .transpose()
        .map_err(|e| CliError::validation(format!("invalid spec snap.out path: {e}")))?;

    let original_bytes = std::fs::read(&scene_path)
        .map_err(|e| CliError::asset(format!("could not read {}: {e}", scene_path.display())))?;
    let atomic = spec.atomic.unwrap_or(true);
    let mut wrote_patch = false;
    let outcome = execute(
        &spec,
        &scene_path,
        snap_out.as_deref(),
        &original_bytes,
        dry_run,
        &mut wrote_patch,
    );
    match outcome {
        Ok((state_hash, step_count, step_names)) => {
            if json_output {
                if verbose {
                    let value = json!({
                        "ok": true,
                        "state_hash": state_hash,
                        "steps": step_count,
                        "step_names": step_names,
                        "dry_run": dry_run,
                    });
                    print_json_verbose(&value);
                } else {
                    // Compact single-line pass envelope (~45-60 B).
                    let line = json!({
                        "ok": true,
                        "state_hash": state_hash,
                        "steps": step_count,
                    });
                    println!("{}", serde_json::to_string(&line).expect("json serializes"));
                }
            } else {
                println!("batch ok: {step_count} steps, state_hash={state_hash}");
            }
            Ok(0)
        }
        Err(mut fail) => {
            let mut rollback_failed = false;
            if wrote_patch && atomic && !dry_run {
                rollback_failed =
                    apply_rollback(&mut fail, &scene_path, &original_bytes, |p, b| {
                        std::fs::write(p, b)
                    });
            }
            if json_output {
                let mut value = json!({
                    "ok": false,
                    "failed_step": fail.step,
                    "exit_code": fail.exit_code,
                    "error": fail.error,
                    "hint": fail.hint,
                });
                if rollback_failed {
                    value["rollback_failed"] = json!(true);
                }
                if verbose {
                    print_json_verbose(&value);
                } else {
                    println!(
                        "{}",
                        serde_json::to_string(&value).expect("json serializes")
                    );
                }
            } else {
                eprintln!(
                    "error [{}]: {} (hint: {})",
                    fail.step, fail.error, fail.hint
                );
            }
            Ok(fail.exit_code)
        }
    }
}

fn apply_rollback(
    fail: &mut StepFail,
    scene_path: &Path,
    original_bytes: &[u8],
    writer: impl FnOnce(&Path, &[u8]) -> std::io::Result<()>,
) -> bool {
    if let Err(err) = writer(scene_path, original_bytes) {
        fail.error = format!("{}; rollback failed: {err}", fail.error);
        fail.exit_code = EXIT_ASSET;
        return true;
    }
    false
}

fn execute(
    spec: &BatchSpec,
    scene_path: &Path,
    snap_out: Option<&Path>,
    original_bytes: &[u8],
    dry_run: bool,
    wrote_patch: &mut bool,
) -> Result<(String, usize, Vec<&'static str>), StepFail> {
    let mut step_names = Vec::new();
    let mut working_bytes = original_bytes.to_vec();

    if let Some(ops) = &spec.patch {
        let text = std::str::from_utf8(&working_bytes).map_err(|e| {
            StepFail::new(
                "patch",
                EXIT_VALIDATION,
                e.to_string(),
                "scene must be UTF-8",
            )
        })?;
        let mut doc: Value = serde_json::from_str(text).map_err(|e| {
            StepFail::new("patch", EXIT_VALIDATION, e.to_string(), "fix scene JSON")
        })?;
        mp_tools::apply_patch(&mut doc, &Value::Array(ops.clone())).map_err(|e| {
            StepFail::new(
                "patch",
                EXIT_VALIDATION,
                e.to_string(),
                "check RFC-6902 op/path/value",
            )
        })?;
        let patched = serde_json::to_string_pretty(&doc).map_err(|e| {
            StepFail::new("patch", EXIT_VALIDATION, e.to_string(), "fix patch output")
        })?;
        working_bytes = patched.into_bytes();
        if !dry_run {
            std::fs::write(scene_path, &working_bytes).map_err(|e| {
                StepFail::new("patch", EXIT_ASSET, e.to_string(), "check write permission")
            })?;
            *wrote_patch = true;
        }
        step_names.push("patch");
    }

    let scene_text = std::str::from_utf8(&working_bytes).map_err(|e| {
        StepFail::new(
            "validate",
            EXIT_VALIDATION,
            e.to_string(),
            "scene must be UTF-8",
        )
    })?;
    let scene: Scene = if spec.validate.unwrap_or(true) {
        let s = match validate_scene(&scene_path.display().to_string(), scene_text) {
            Ok(scene) => scene,
            Err(mut report) => {
                crate::validate_hints::enrich(&mut report);
                let Some(first) = report.errors.first() else {
                    return Err(StepFail::new(
                        "validate",
                        EXIT_VALIDATION,
                        "scene validation failed without an error detail",
                        "fix scene schema",
                    ));
                };
                return Err(StepFail::new(
                    "validate",
                    EXIT_VALIDATION,
                    first.message.clone(),
                    first.hint.clone(),
                ));
            }
        };
        step_names.push("validate");
        s
    } else {
        serde_json::from_str(scene_text).map_err(|e| {
            StepFail::new("validate", EXIT_VALIDATION, e.to_string(), "fix scene JSON")
        })?
    };

    let sim_spec = spec.sim.as_ref();
    if let Some(sim) = sim_spec
        && sim.ticks > MAX_SIM_TICKS
    {
        return Err(StepFail::new(
            "sim",
            EXIT_VALIDATION,
            format!("ticks {} exceeds maximum of {MAX_SIM_TICKS}", sim.ticks),
            format!("reduce sim.ticks to <= {MAX_SIM_TICKS}"),
        ));
    }
    let manifest = crate::manifest::Manifest::for_input(scene_path).map_err(|e| {
        StepFail::new(
            "validate",
            EXIT_VALIDATION,
            e.message,
            "fix mindpalace.toml",
        )
    })?;
    let seed = mp_tools::launch_defaults::effective_seed(
        sim_spec.and_then(|s| s.seed),
        manifest.sim.as_ref(),
    );
    let default_date = manifest
        .sim
        .as_ref()
        .and_then(|s| s.default_date.as_deref());
    let mut app = steps::build_app(
        scene,
        scene_path,
        seed,
        sim_spec.and_then(|s| s.date.as_deref()),
        default_date,
    )?;
    if let Some(sim) = sim_spec {
        app.run_ticks(sim.ticks);
        step_names.push("sim");
    }
    let state_hash = app.snapshot().state_hash;
    if let Some(expected) = sim_spec.and_then(|s| s.expect.as_deref())
        && state_hash != expected
    {
        return Err(StepFail::new(
            "sim",
            EXIT_DIVERGENCE,
            format!("expected state_hash {expected}, got {state_hash}"),
            "inspect with `mp bisect` or update expected hash",
        ));
    }

    if let Some(queries) = &spec.queries {
        let canvas = app.canvas_size();
        let boxes = crate::snap_query::collect_spatial_boxes(&app, canvas);
        let results = mp_tools::snap_query::parse_and_eval_queries(
            queries,
            &boxes,
            [canvas.0 as f32, canvas.1 as f32],
        )
        .map_err(|e| StepFail::new("queries", EXIT_VALIDATION, e, "fix query expression syntax"))?;
        if let Some(first_fail) = results.iter().find(|r| !r.passed) {
            return Err(StepFail::new(
                "queries",
                EXIT_VALIDATION,
                format!("query failed: {} ({})", first_fail.query, first_fail.detail),
                "adjust UI layout or query assertion",
            ));
        }
        step_names.push("queries");
    }

    if spec.matrix.unwrap_or(false) {
        steps::eval_matrix(&mut app)?;
        step_names.push("matrix");
    }

    if let (Some(snap), Some(out)) = (&spec.snap, snap_out) {
        steps::render_snap(&app, out, snap, dry_run)?;
        step_names.push("snap");
    }

    let count = step_names.len();
    Ok((state_hash, count, step_names))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollback_failure_is_reported_and_upgrades_exit_code() {
        let mut fail = StepFail::new("queries", EXIT_VALIDATION, "query failed", "fix");
        let failed = apply_rollback(&mut fail, Path::new("scene.json"), b"{}", |_, _| {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "read-only fs",
            ))
        });
        assert!(failed);
        assert_eq!(fail.exit_code, EXIT_ASSET);
        assert!(fail.error.contains("query failed"));
        assert!(fail.error.contains("rollback failed: read-only fs"));
    }
}
