//! Single-process compound verification pipeline (`mp verify --spec` / `mp batch`).

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use mp_runtime::MAX_SIM_TICKS;
use mp_schema::{Scene, validate_scene};
use mp_tools::shots::resolve_project_path;
use mp_tools::snap_matrix::matrix_policy;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{CliError, EXIT_ASSET, EXIT_DIVERGENCE, EXIT_VALIDATION, print_json_verbose};

#[path = "batch_command/steps.rs"]
mod steps;

#[cfg(test)]
#[path = "batch_command/tests.rs"]
mod tests;

use steps::StepFail;

struct SceneRestoreGuard<'a> {
    scene_path: &'a Path,
    original_bytes: &'a [u8],
    armed: bool,
    restored: bool,
}

impl<'a> SceneRestoreGuard<'a> {
    fn new(scene_path: &'a Path, original_bytes: &'a [u8]) -> Self {
        Self {
            scene_path,
            original_bytes,
            armed: false,
            restored: false,
        }
    }

    fn arm(&mut self) {
        self.armed = true;
    }

    fn disarm(&mut self) {
        self.armed = false;
    }

    fn restore_now(&mut self) -> std::io::Result<()> {
        if self.armed && !self.restored {
            write_atomic(self.scene_path, self.original_bytes)?;
            self.restored = true;
        }
        Ok(())
    }
}

impl Drop for SceneRestoreGuard<'_> {
    fn drop(&mut self) {
        if self.armed && !self.restored {
            let _ = write_atomic(self.scene_path, self.original_bytes);
            self.restored = true;
        }
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("scene.json");
    let seq = NEXT.fetch_add(1, Ordering::Relaxed);
    let tmp_path = parent.join(format!(".{file_name}.tmp-{}-{seq}", std::process::id()));
    let write_res = (|| {
        let mut file = std::fs::File::create(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp_path, path)
    })();
    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    }
    write_res
}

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
    let mut restore_guard = SceneRestoreGuard::new(&scene_path, &original_bytes);
    let outcome = execute(
        &spec,
        &scene_path,
        snap_out.as_deref(),
        &original_bytes,
        dry_run,
        atomic,
        &mut restore_guard,
    );
    match outcome {
        Ok((state_hash, step_count, step_names, snap_skipped)) => {
            restore_guard.disarm();
            if json_output {
                if verbose {
                    let mut value = json!({
                        "ok": true,
                        "state_hash": state_hash,
                        "steps": step_count,
                        "step_names": step_names,
                        "dry_run": dry_run,
                    });
                    if snap_skipped {
                        value["skipped"] = json!(true);
                        value["reason"] = json!("dry-run skips GPU rendering");
                    }
                    print_json_verbose(&value);
                } else {
                    // Compact single-line pass envelope (~45-60 B).
                    let mut line = json!({
                        "ok": true,
                        "state_hash": state_hash,
                        "steps": step_count,
                    });
                    if snap_skipped {
                        line["skipped"] = json!(true);
                        line["reason"] = json!("dry-run skips GPU rendering");
                    }
                    println!("{}", serde_json::to_string(&line).expect("json serializes"));
                }
            } else if snap_skipped {
                println!(
                    "batch ok: {step_count} steps, state_hash={state_hash} (snap skipped: dry-run skips GPU rendering)"
                );
            } else {
                println!("batch ok: {step_count} steps, state_hash={state_hash}");
            }
            Ok(0)
        }
        Err(mut fail) => {
            let mut rollback_failed = false;
            if restore_guard.armed && !restore_guard.restored && !dry_run {
                rollback_failed = apply_rollback(&mut fail, &mut restore_guard);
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

fn apply_rollback(fail: &mut StepFail, guard: &mut SceneRestoreGuard<'_>) -> bool {
    if let Err(err) = guard.restore_now() {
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
    atomic: bool,
    restore_guard: &mut SceneRestoreGuard<'_>,
) -> Result<(String, usize, Vec<&'static str>, bool), StepFail> {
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
            if atomic {
                restore_guard.arm();
            }
            write_atomic(scene_path, &working_bytes).map_err(|e| {
                StepFail::new("patch", EXIT_ASSET, e.to_string(), "check write permission")
            })?;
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
    if dry_run && spec.snap.is_some() {
        let mut asset_report = mp_tools::validate_scene_assets(&scene, scene_path);
        if !asset_report.errors.is_empty() {
            crate::validate_hints::enrich(&mut asset_report);
            let first = &asset_report.errors[0];
            return Err(StepFail::new(
                "snap",
                EXIT_VALIDATION,
                first.message.clone(),
                first.hint.clone(),
            ));
        }
    }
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
        let policy =
            matrix_policy(&manifest.game.orientation, &manifest.ui, None).map_err(|message| {
                StepFail::new(
                    "matrix",
                    EXIT_VALIDATION,
                    message,
                    "fix [ui] target or min_touch_dp in mindpalace.toml",
                )
            })?;
        steps::eval_matrix(&mut app, policy)?;
        step_names.push("matrix");
    }

    let mut snap_skipped = false;
    if let (Some(snap), Some(out)) = (&spec.snap, snap_out) {
        if steps::render_snap(&app, out, snap, dry_run)? {
            step_names.push("snap");
        } else {
            snap_skipped = true;
        }
    }

    let count = step_names.len();
    Ok((state_hash, count, step_names, snap_skipped))
}
