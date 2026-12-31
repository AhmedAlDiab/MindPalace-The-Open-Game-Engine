//! `mp check`: ordered Rust, validation, simulation and rendering gates.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

pub(crate) mod budget;

use crate::CliError;
use crate::rust_tools::{CargoScope, CargoStage, cargo_scope, run_cargo};

#[derive(Debug)]
pub(crate) struct Options {
    pub path: PathBuf,
    pub ticks: u64,
    pub seed: Option<u64>,
    pub input: Option<PathBuf>,
    pub date: Option<String>,
    pub expect: Option<String>,
    pub expect_state: Option<PathBuf>,
    pub skip_snap: bool,
    pub skip_matrix: bool,
    pub skip_levels: bool,
    pub no_audio: bool,
    pub json: bool,
    pub verbose: bool,
}

struct StageResult {
    code: u8,
    value: Value,
}

pub(crate) fn ensure_input_path_exists(path: &Path) -> Result<(), CliError> {
    if path.exists() {
        return Ok(());
    }
    let cwd = std::env::current_dir()
        .ok()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| ".".to_owned());
    Err(CliError::asset(format!(
        "path '{}' not found under {cwd}; pass '.' if you are already inside the project directory",
        path.display()
    )))
}

pub(crate) fn run(options: Options) -> Result<u8, CliError> {
    if let Err(err) = ensure_input_path_exists(&options.path) {
        if options.json {
            crate::print_json_with(
                &json!({
                    "ok": false,
                    "exit_code": err.code,
                    "command": "check",
                    "error": err.message,
                }),
                options.verbose,
            );
            return Err(err.reported_if(true));
        }
        return Err(err);
    }
    let mut stages = Vec::new();
    let mut recorded_skips: Vec<&'static str> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let manifest_root = if options.path.is_file() {
        options.path.parent().unwrap_or(Path::new("."))
    } else {
        options.path.as_path()
    };
    if let Ok(manifest) = crate::manifest::Manifest::load(manifest_root)
        && manifest.features.scripting
    {
        let require = crate::script_check::env_requires_luau_analyzer();
        let (code, stage, analyze_stage) = crate::script_check::run_script_stage_with_options(
            manifest_root,
            options.verbose,
            require,
        );
        stages.push(stage);
        if let Some(luau_stage) = analyze_stage {
            if luau_stage.get("skipped").and_then(Value::as_bool) == Some(true) {
                recorded_skips.push("luau_analyze");
            }
            stages.push(luau_stage);
        }
        if code != 0 {
            return finish(
                &options,
                stages,
                &recorded_skips,
                &warnings,
                code,
                None,
                None,
            );
        }
    }
    if let Some(scope) = cargo_scope(&options.path) {
        let missing = crate::toolchain_preflight::check_rust_components();
        if !missing.is_empty() {
            let diagnostics: Vec<Value> = missing
                .iter()
                .map(|m| {
                    json!({
                        "level": "error",
                        "message": format!("missing rustup component `{}`", m.name),
                        "remediation": m.remediation,
                    })
                })
                .collect();
            stages.push(json!({
                "name": "preflight",
                "ok": false,
                "toolchain": true,
                "diagnostics": diagnostics,
            }));
            return finish(&options, stages, &recorded_skips, &warnings, 4, None, None);
        }
        if !scope.is_locked() {
            warnings.push(
                "Cargo.lock not found; ran cargo without --locked — run `cargo generate-lockfile` to lock dependencies"
                    .to_owned(),
            );
        }
        for (name, args) in rust_stages(&scope, options.no_audio) {
            let stage = run_cargo(&scope.root, &args);
            let failed = !stage.ok;
            stages.push(cargo_stage_json(name, &args, &stage, options.verbose));
            if failed {
                let code = if stage.toolchain { 4 } else { 1 };
                return finish(
                    &options,
                    stages,
                    &recorded_skips,
                    &warnings,
                    code,
                    None,
                    None,
                );
            }
        }
    } else {
        recorded_skips.push("cargo");
        stages.push(json!({"name":"cargo", "skipped":true, "reason":"no Cargo project"}));
    }

    let mut validate_args = vec!["validate".to_owned(), "--json".to_owned()];
    validate_args.push(path_arg(&options.path));
    let validate = run_cli_stage("validate", &validate_args)?;
    let validate_ok = validate.code == 0 && validate.value["ok"] == true;
    stages.push(stage_summary(
        "validate",
        &validate,
        validate_ok,
        options.verbose,
    ));
    if !validate_ok {
        return finish(
            &options,
            stages,
            &recorded_skips,
            &warnings,
            validate.code_or_validation(),
            None,
            None,
        );
    }

    let mut sim_args = vec![
        "sim".to_owned(),
        "--json".to_owned(),
        "--ticks".to_owned(),
        options.ticks.to_string(),
    ];
    push_option(
        &mut sim_args,
        "--seed",
        options.seed.map(|seed| seed.to_string()),
    );
    push_option(
        &mut sim_args,
        "--input",
        options.input.as_deref().map(path_arg),
    );
    push_option(&mut sim_args, "--date", options.date.clone());
    push_option(&mut sim_args, "--expect", options.expect.clone());
    push_option(
        &mut sim_args,
        "--expect-state",
        options.expect_state.as_deref().map(path_arg),
    );
    if options.no_audio {
        sim_args.push("--no-audio".to_owned());
    }
    sim_args.push("--timings".to_owned());
    sim_args.push(path_arg(&options.path));
    let sim = run_cli_stage("sim", &sim_args)?;
    let sim_ok = sim.code == 0 && sim.value["ok"] == true;
    stages.push(stage_summary("sim", &sim, sim_ok, options.verbose));
    if !sim_ok {
        return finish(
            &options,
            stages,
            &recorded_skips,
            &warnings,
            sim.code_or_validation(),
            None,
            None,
        );
    }

    let snap_seed = sim.value["seed"].as_u64().or(options.seed);
    let snap_date = sim.value["utc_date"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| options.date.clone());

    let mut ui_problems = None;
    if options.skip_snap {
        recorded_skips.push("snap");
        stages.push(json!({"name":"snap", "skipped":true, "reason":"--skip-snap requested"}));
    } else {
        let output_path = temporary_png(options.ticks);
        let mut snap_args = vec![
            "snap".to_owned(),
            "--json".to_owned(),
            "--scene".to_owned(),
            path_arg(&options.path),
            "--tick".to_owned(),
            options.ticks.to_string(),
            "--out".to_owned(),
            path_arg(&output_path),
        ];
        push_option(
            &mut snap_args,
            "--seed",
            snap_seed.map(|seed| seed.to_string()),
        );
        push_option(
            &mut snap_args,
            "--input",
            options.input.as_deref().map(path_arg),
        );
        push_option(&mut snap_args, "--date", snap_date.clone());
        if options.no_audio {
            snap_args.push("--no-audio".to_owned());
        }
        let snap = run_cli_stage("snap", &snap_args);
        let _ = std::fs::remove_file(&output_path);
        let snap = snap?;
        ui_problems = snap.value["ui"]["problem_count"].as_u64();
        let snap_ok = snap.code == 0 && snap.value["ok"] == true;
        stages.push(stage_summary("snap", &snap, snap_ok, options.verbose));
        if !snap_ok {
            return finish(
                &options,
                stages,
                &recorded_skips,
                &warnings,
                snap.code_or_validation(),
                ui_problems,
                None,
            );
        }

        if options.skip_matrix {
            recorded_skips.push("matrix");
            stages
                .push(json!({"name":"matrix", "skipped":true, "reason":"--skip-matrix requested"}));
        } else {
            let mut matrix_args = vec![
                "snap".to_owned(),
                "--json".to_owned(),
                "--scene".to_owned(),
                path_arg(&options.path),
                "--tick".to_owned(),
                options.ticks.to_string(),
                "--matrix".to_owned(),
            ];
            push_option(
                &mut matrix_args,
                "--seed",
                snap_seed.map(|seed| seed.to_string()),
            );
            push_option(
                &mut matrix_args,
                "--input",
                options.input.as_deref().map(path_arg),
            );
            push_option(&mut matrix_args, "--date", snap_date);
            if options.no_audio {
                matrix_args.push("--no-audio".to_owned());
            }
            let matrix = run_cli_stage("matrix", &matrix_args)?;
            let counts = matrix_report_counts(&matrix.value);
            let matrix_ok = matrix.code == 0
                && matrix.value.get("ok").and_then(Value::as_bool) == Some(true)
                && counts.is_some_and(|(_, violations)| violations == 0);
            let mut matrix_summary = json!({
                "name": "matrix",
                "ok": matrix_ok,
                "profile_count": counts.map(|(profiles, _)| profiles),
                "violation_count": counts.map(|(_, violations)| violations),
            });
            if counts.is_none() {
                let message = matrix
                    .value
                    .get("error")
                    .and_then(Value::as_str)
                    .filter(|text| !text.trim().is_empty())
                    .unwrap_or("matrix report missing unsigned profile_count/violation_count");
                matrix_summary["error"] = json!(message);
            }
            if options.verbose
                && counts.is_some()
                && let Some(profiles) = matrix.value.get("profiles")
            {
                matrix_summary["profiles"] = profiles.clone();
            }
            if matrix.code != 0 {
                matrix_summary["exit_code"] = json!(matrix.code);
            }
            stages.push(matrix_summary);
            if let Some((_, violations)) = counts {
                ui_problems = Some(ui_problems.unwrap_or(0).saturating_add(violations));
            }
            if !matrix_ok {
                return finish(
                    &options,
                    stages,
                    &recorded_skips,
                    &warnings,
                    matrix.code_or_validation(),
                    ui_problems,
                    None,
                );
            }
        }
    }

    let project_root = mp_platform::assets::project_root(&options.path);
    let scene_rel = options
        .path
        .strip_prefix(&project_root)
        .unwrap_or(&options.path)
        .to_string_lossy()
        .replace('\\', "/");
    let ceiling = match budget::load_scene_ceiling(&project_root, &scene_rel) {
        Ok(ceiling) => ceiling,
        Err(err) => {
            stages.push(json!({
                "name": "budget",
                "ok": false,
                "error": err.message,
            }));
            return finish(
                &options,
                stages,
                &recorded_skips,
                &warnings,
                crate::EXIT_VALIDATION,
                ui_problems,
                None,
            );
        }
    };
    let p50_ms = sim.value["step_p50_ms"].as_f64().unwrap_or(0.0);
    let p95_ms = sim.value["step_p95_ms"].as_f64().unwrap_or(0.0);
    let p99_ms = sim.value["step_p99_ms"].as_f64().unwrap_or(0.0);
    let measured = budget::MeasuredBudget {
        draw_calls: stages
            .iter()
            .find(|s| s["name"] == "snap")
            .and_then(|s| s["draw_calls"].as_u64()),
        batch_count: stages
            .iter()
            .find(|s| s["name"] == "snap")
            .and_then(|s| s["batch_count"].as_u64()),
        allocations: stages
            .iter()
            .find(|s| s["name"] == "sim")
            .and_then(|s| s["allocations"].as_u64()),
        p50_ms,
        p95_ms,
        p99_ms,
    };
    let violations = budget::evaluate_budget(&measured, ceiling.as_ref());
    let include_timings = options.verbose || ceiling.as_ref().is_some_and(|c| c.p95_ms.is_some());
    stages.push(budget::budget_stage_json(
        &measured,
        &violations,
        include_timings,
    ));
    if !violations.is_empty() {
        return finish(
            &options,
            stages,
            &recorded_skips,
            &warnings,
            crate::EXIT_DIVERGENCE,
            ui_problems,
            Some("BUDGET_EXCEEDED"),
        );
    }

    if options.skip_levels {
        recorded_skips.push("verify-levels");
        stages.push(json!({
            "name": "verify-levels",
            "skipped": true,
            "reason": "--skip-levels requested",
        }));
    } else if manifest_root.join("levels").is_dir() {
        let level_args = vec![
            "verify-levels".to_owned(),
            "--json".to_owned(),
            path_arg(manifest_root),
        ];
        let levels = run_cli_stage("verify-levels", &level_args)?;
        let skipped = levels.value.get("skipped").and_then(Value::as_bool) == Some(true);
        if skipped {
            recorded_skips.push("verify-levels");
            let reason = levels
                .value
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("no compiled level solver");
            stages.push(json!({
                "name": "verify-levels",
                "skipped": true,
                "reason": reason,
            }));
        } else {
            let levels_ok = levels.code == 0 && levels.value["ok"] == true;
            stages.push(stage_summary(
                "verify-levels",
                &levels,
                levels_ok,
                options.verbose,
            ));
            if !levels_ok {
                return finish(
                    &options,
                    stages,
                    &recorded_skips,
                    &warnings,
                    levels.code_or_validation(),
                    ui_problems,
                    None,
                );
            }
        }
    }

    finish(
        &options,
        stages,
        &recorded_skips,
        &warnings,
        0,
        ui_problems,
        None,
    )
}

/// Required unsigned audit counts from a `snap --matrix --json` report.
///
/// Valid failing audit reports still carry both counters, so failures keep
/// their counts. Malformed or non-audit output returns `None` instead of
/// silently defaulting unavailable counters to zero.
fn matrix_report_counts(value: &Value) -> Option<(u64, u64)> {
    value.get("ok").and_then(Value::as_bool)?;
    let profile_count = value.get("profile_count").and_then(Value::as_u64)?;
    let violation_count = value.get("violation_count").and_then(Value::as_u64)?;
    Some((profile_count, violation_count))
}

fn rust_stages(scope: &CargoScope, no_audio: bool) -> Vec<(&'static str, Vec<String>)> {
    let mut fmt = vec!["fmt".to_owned()];
    if scope.is_package_scoped() {
        scope.add_package_args(&mut fmt);
    } else {
        fmt.push("--all".to_owned());
    }
    fmt.extend(["--".to_owned(), "--check".to_owned()]);

    let mut clippy = vec![
        "clippy".to_owned(),
        "--no-deps".to_owned(),
        "--all-targets".to_owned(),
        "--message-format=json".to_owned(),
    ];
    if no_audio {
        clippy.push("--no-default-features".to_owned());
    }
    scope.add_lock_args(&mut clippy);
    scope.add_package_args(&mut clippy);
    clippy.extend(["--".to_owned(), "-D".to_owned(), "warnings".to_owned()]);

    let mut test = vec!["test".to_owned(), "--message-format=json".to_owned()];
    if no_audio {
        test.push("--no-default-features".to_owned());
    }
    scope.add_lock_args(&mut test);
    scope.add_package_args(&mut test);
    test.extend(["--".to_owned(), "--quiet".to_owned()]);
    vec![("fmt", fmt), ("clippy", clippy), ("test", test)]
}

fn cargo_stage_json(name: &str, args: &[String], stage: &CargoStage, verbose: bool) -> Value {
    let diagnostics: Vec<Value> = if verbose {
        stage.diagnostics.clone()
    } else {
        stage.diagnostics.iter().take(2).cloned().collect()
    };
    let mut obj = json!({
        "name":name,
        "ok":stage.ok,
        "toolchain":stage.toolchain,
        "diagnostics":diagnostics,
    });
    if !stage.ok {
        obj["command"] = json!(format!("cargo {}", args.join(" ")));
    }
    obj
}

fn run_cli_stage(name: &str, args: &[String]) -> Result<StageResult, CliError> {
    let executable = std::env::current_exe()
        .map_err(|error| CliError::toolchain(format!("could not locate mp for {name}: {error}")))?;
    let run_dir = crate::headless_env::HeadlessRunDir::create()?;
    let mut cmd = Command::new(&executable);
    cmd.args(args);
    run_dir.apply_env(&mut cmd);
    let output = cmd
        .output()
        .map_err(|error| CliError::toolchain(format!("could not run {name}: {error}")))?;
    let code = match output.status.code() {
        Some(code @ 0..=5) => code as u8,
        _ => 4,
    };
    let value = serde_json::from_slice::<Value>(&output.stdout).unwrap_or_else(|error| {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message = stderr
            .lines()
            .find(|line| !line.trim().is_empty())
            .map(|line| line.trim().to_owned())
            .unwrap_or_else(|| error.to_string());
        json!({"ok":false, "error":message})
    });
    Ok(StageResult { code, value })
}

impl StageResult {
    fn code_or_validation(&self) -> u8 {
        if self.code == 0 { 1 } else { self.code }
    }
}

fn stage_summary(name: &str, stage: &StageResult, ok: bool, verbose: bool) -> Value {
    let value = &stage.value;
    let mut result = json!({"name":name, "ok":ok});
    let keys: &[&str] = match name {
        "validate" => &["entities", "file"],
        "sim" => &[
            "tick",
            "state_hash",
            "seed",
            "allocations",
            "first_diff_path",
            "error",
        ],
        "snap" => &[
            "tick",
            "state_hash",
            "non_background_pixels",
            "distinct_colours",
            "draw_calls",
            "batch_count",
            "error",
        ],
        _ => &[],
    };
    for key in keys {
        if let Some(value) = value.get(*key).filter(|value| !value.is_null()) {
            result[*key] = value.clone();
        }
    }
    if name == "validate" && !ok {
        result["errors"] = json!(value["errors"].as_array().map_or(0, Vec::len));
    }
    if name == "snap" {
        result["ui_problems"] = value["ui"]["problem_count"].clone();
        if verbose && let Some(ui) = value.get("ui") {
            result["ui"] = ui.clone();
        }
    }
    if stage.code != 0 {
        result["exit_code"] = json!(stage.code);
    }
    result
}

fn path_arg(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn push_option(args: &mut Vec<String>, name: &str, value: Option<String>) {
    if let Some(value) = value {
        args.extend([name.to_owned(), value]);
    }
}

fn temporary_png(tick: u64) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    std::env::temp_dir().join(format!(
        "mp-check-{}-{tick}-{nonce}-{}.png",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

fn finish(
    options: &Options,
    stages: Vec<Value>,
    recorded_skips: &[&str],
    warnings: &[String],
    code: u8,
    ui_problems: Option<u64>,
    error_code: Option<&str>,
) -> Result<u8, CliError> {
    let mut report = json!({
        "ok":code == 0,
        "command":"check",
        "stages":stages,
        "ui_problems":ui_problems,
    });
    if !warnings.is_empty() {
        report["warnings"] = json!(warnings);
    }
    if code == 0 {
        crate::stage_guard::assert_skipped_stages_declared(&report, recorded_skips)?;
    }
    if code != 0 {
        report["exit_code"] = json!(code);
        report["error"] = json!("check failed");
        if let Some(error_code) = error_code {
            report["error_code"] = json!(error_code);
        }
    }
    if options.json {
        crate::print_json_with(&report, options.verbose);
    } else {
        println!("{}", summary_line(code, recorded_skips));
        if code != 0 {
            for stage in &stages {
                if stage["ok"] == false
                    && let Some(cmd) = stage.get("command").and_then(Value::as_str)
                {
                    eprintln!("mp check: failed command: {cmd}");
                }
            }
        }
    }
    if code == 0 {
        Ok(0)
    } else {
        Err(CliError {
            code,
            message: "check failed".into(),
            report: None,
            json_emitted: options.json,
        })
    }
}

fn summary_line(code: u8, recorded_skips: &[&str]) -> String {
    if code != 0 {
        return "mp check: failed".to_owned();
    }
    if recorded_skips.is_empty() {
        "mp check: ok".to_owned()
    } else {
        format!(
            "mp check: ok ({} skipped: {})",
            recorded_skips.len(),
            recorded_skips.join(", ")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rust_tools::TestCounts;

    #[test]
    fn summary_line_lists_skipped_stages() {
        assert_eq!(summary_line(0, &[]), "mp check: ok");
        assert_eq!(
            summary_line(0, &["luau_analyze"]),
            "mp check: ok (1 skipped: luau_analyze)"
        );
        assert_eq!(summary_line(1, &["luau_analyze"]), "mp check: failed");
    }

    #[test]
    fn failed_cargo_stage_includes_exact_invocation_command() {
        let args = vec![
            "clippy".to_owned(),
            "--all-targets".to_owned(),
            "--locked".to_owned(),
            "--".to_owned(),
            "-D".to_owned(),
            "warnings".to_owned(),
        ];
        let stage = CargoStage {
            ok: false,
            toolchain: false,
            counts: TestCounts::default(),
            diagnostics: Vec::new(),
        };
        let value = cargo_stage_json("clippy", &args, &stage, false);
        assert_eq!(
            value["command"],
            "cargo clippy --all-targets --locked -- -D warnings"
        );
    }
}
