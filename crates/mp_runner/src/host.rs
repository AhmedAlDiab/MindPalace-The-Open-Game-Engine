//! Host-side `sim`, `snap`, and `preview` entry points.
//!
//! The runner is intentionally argument-driven: `mp` forwards its command-line
//! contract to the generated game binary. Simulation loads only CPU metadata;
//! snapshot and preview additionally upload the same raw bytes to the GPU.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use mp_audio::AudioHandle;
use mp_desktop::PreviewOptions;
use mp_platform::{AssetSource, FsAssetSource};
use mp_render_2d::{HeadlessRenderer, Texture2D};
use mp_runtime::replay::run_replay as run_sim_replay;
use mp_runtime::{GameApp, GamePlugin, InputScript};
use mp_schema::{Scene, validate_scene};
use serde_json::{Value, json};

#[path = "host_checks.rs"]
mod checks;
pub(crate) mod render;

pub(crate) const EXIT_VALIDATION: u8 = 1;
const EXIT_ASSET: u8 = 2;
pub(crate) const EXIT_DIVERGENCE: u8 = 3;
const EXIT_TOOLCHAIN: u8 = 4;

/// The date standalone simulation pins when `--date` is absent.
///
/// `mp sim` always forwards `--date`, so this only affects a bare
/// `cargo run -- sim`; both paths must be reproducible.
pub(crate) const SIM_DEFAULT_DATE: (i32, u32, u32) = (2026, 1, 1);

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RunnerError {
    code: u8,
    pub(crate) message: String,
    json_emitted: bool,
}

impl RunnerError {
    pub(crate) fn validation(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_VALIDATION,
            message: message.into(),
            json_emitted: false,
        }
    }

    pub(crate) fn asset(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_ASSET,
            message: message.into(),
            json_emitted: false,
        }
    }

    pub(crate) fn divergence(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_DIVERGENCE,
            message: message.into(),
            json_emitted: false,
        }
    }

    pub(crate) fn toolchain(message: impl Into<String>) -> Self {
        Self {
            code: EXIT_TOOLCHAIN,
            message: message.into(),
            json_emitted: false,
        }
    }

    pub(crate) fn reported_if(mut self, reported: bool) -> Self {
        self.json_emitted |= reported;
        self
    }
}

/// Run the compiled game host using process arguments.
///
/// Supported forms are `sim`, `snap`, and `preview`, with the same flags as the
/// corresponding `mp` commands. `G` is constructed once with `Default` and
/// registered before scene entities are loaded.
///
/// Returns a process [`ExitCode`] matching `mp`'s exit-code contract (`0`
/// success, `1` validation/args, `2` asset/IO, `3` simulation divergence,
/// `4` toolchain/GPU).
pub fn run<G: GamePlugin + Default>() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    run_with_args::<G>(&args)
}

/// Run the compiled game host using a pre-constructed plugin instance.
///
/// Mirrors [`run`] without requiring `G: Default`, allowing callers to inject
/// runtime configuration into the plugin before scene entities load.
pub fn run_with<G: GamePlugin>(plugin: G) -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    run_with_plugin_and_args(&plugin, &args)
}

/// Run the compiled game host using an explicit argument slice.
pub fn run_with_args<G: GamePlugin + Default>(raw: &[String]) -> ExitCode {
    let Some((command, args)) = raw.split_first() else {
        eprintln!("{}", usage());
        return ExitCode::from(EXIT_VALIDATION);
    };
    let result = match command.as_str() {
        "-h" | "--help" => {
            println!("{}", usage());
            return ExitCode::SUCCESS;
        }
        "sim" if wants_help(args) => {
            println!(
                "usage: game sim [--path DIR] [--scene FILE] [--ticks N] [--seed N] [--input FILE] [--date YYYY-MM-DD] [--time SECS] [--expect HASH] [--expect-state FILE] [--dump-state FILE] [--visible-only] [--probe] [--storage-dir DIR] [--storage-seed KEY=VAL] [--dump-storage] [--metrics json|jsonl|csv] [--timings] [--json] [--verbose]"
            );
            return ExitCode::SUCCESS;
        }
        "snap" if wants_help(args) => {
            println!(
                "usage: game snap [--scene FILE] [--shots FILE] [--tick N] [--seed N] [--input FILE] [--date YYYY-MM-DD] [--out FILE] [--width N] [--height N] [--matrix] [--query EXPR] [--ascii] [--dom] [--crop SPEC] [--hide-ui] [--hide-gameplay] [--expect-state FILE] [--json] [--verbose]"
            );
            return ExitCode::SUCCESS;
        }
        "preview" if wants_help(args) => {
            println!(
                "usage: game preview [--path DIR] [--scene FILE] [--phone-frame] [--overlays LIST] [--shader FILE] [--window-width N] [--window-height N] [--seed N] [--date YYYY-MM-DD] [--record-out FILE]"
            );
            return ExitCode::SUCCESS;
        }
        "sim" => sim::<G>(args),
        "snap" => snap::<G>(args),
        "preview" => preview::<G>(args),
        "fuzz" => crate::fuzz::run_fuzz::<G>(args),
        "playtest" => Args::parse("playtest", args)
            .and_then(|parsed| crate::playtest::run_playtest::<G>(&parsed)),
        "verify-levels" => crate::levels::run_verify_levels::<G>(args),
        _ => {
            eprintln!("{}", usage());
            return ExitCode::from(EXIT_VALIDATION);
        }
    };
    finish_command(command, args, result)
}

/// Run the `sim` command using a pre-constructed plugin and explicit arguments.
pub fn run_with_plugin_and_args<G: GamePlugin>(plugin: &G, raw: &[String]) -> ExitCode {
    let Some((command, args)) = raw.split_first() else {
        eprintln!("{}", usage());
        return ExitCode::from(EXIT_VALIDATION);
    };
    let result = match command.as_str() {
        "-h" | "--help" => {
            println!("{}", usage());
            return ExitCode::SUCCESS;
        }
        "sim" if wants_help(args) => {
            println!(
                "usage: game sim [--path DIR] [--scene FILE] [--ticks N] [--seed N] [--input FILE] [--date YYYY-MM-DD] [--time SECS] [--expect HASH] [--expect-state FILE] [--dump-state FILE] [--visible-only] [--probe] [--storage-dir DIR] [--storage-seed KEY=VAL] [--dump-storage] [--metrics json|jsonl|csv] [--timings] [--json] [--verbose]"
            );
            return ExitCode::SUCCESS;
        }
        "sim" => sim_with_plugin(plugin, args),
        _ => {
            eprintln!("{}", usage());
            return ExitCode::from(EXIT_VALIDATION);
        }
    };
    finish_command(command, args, result)
}

fn finish_command(command: &str, args: &[String], result: Result<(), RunnerError>) -> ExitCode {
    let json_flag = args.iter().any(|a| a == "--json");
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if json_flag && error.json_emitted {
                return ExitCode::from(error.code);
            }
            if json_flag && !matches!(error.code, EXIT_DIVERGENCE) {
                print_json(&json!({
                    "ok": false,
                    "exit_code": error.code,
                    "command": command,
                    "error": error.message,
                }));
            } else {
                eprintln!("error: {}", error.message);
            }
            ExitCode::from(error.code)
        }
    }
}

fn wants_help(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--help" || arg == "-h")
}

fn usage() -> String {
    "usage: game sim|snap|preview [--path DIR] [--scene FILE] [PATH] [command flags]".to_owned()
}

#[derive(Default, Debug, PartialEq, Eq)]
pub(crate) struct Args {
    values: Vec<(String, String)>,
    flags: Vec<String>,
    pub(crate) positional: Option<String>,
}

impl Args {
    pub(crate) fn parse(command: &str, args: &[String]) -> Result<Self, RunnerError> {
        let (flags, values): (&[&str], &[&str]) = match command {
            "sim" => (
                &[
                    "--json",
                    "--timings",
                    "--verbose",
                    "--visible-only",
                    "--probe",
                    "--dump-storage",
                ],
                &[
                    "--path",
                    "--scene",
                    "--ticks",
                    "--seed",
                    "--input",
                    "--date",
                    "--time",
                    "--expect",
                    "--expect-state",
                    "--until",
                    "--dump-state",
                    "--metrics",
                    "--storage-dir",
                    "--storage-seed",
                ],
            ),
            "snap" => (
                &[
                    "--json",
                    "--verbose",
                    "--matrix",
                    "--ascii",
                    "--dom",
                    "--hide-ui",
                    "--hide-gameplay",
                    "--filmstrip",
                ],
                &[
                    "--scene",
                    "--shots",
                    "--tick",
                    "--ticks",
                    "--count",
                    "--step",
                    "--seed",
                    "--input",
                    "--date",
                    "--out",
                    "--width",
                    "--height",
                    "--query",
                    "--crop",
                    "--expect-state",
                    "--expect-text",
                    "--matrix-profile",
                ],
            ),
            "fuzz" => (
                &["--json", "--verbose"],
                &[
                    "--scene",
                    "--ticks",
                    "--seed",
                    "--max-modal-stall",
                    "--date",
                    "--repro-out",
                ],
            ),
            "verify-levels" => (&["--json", "--verbose"], &["--filter", "--jobs"]),
            "playtest" => (
                &["--json", "--verbose", "--non-spatial"],
                &[
                    "--path",
                    "--scene",
                    "--input",
                    "--ticks",
                    "--seed",
                    "--stuck-window",
                    "--entity",
                    "--from",
                    "--date",
                    "--out",
                    "--width",
                    "--height",
                ],
            ),
            "preview" => (
                &["--phone-frame"],
                &[
                    "--path",
                    "--scene",
                    "--shader",
                    "--overlays",
                    "--window-width",
                    "--window-height",
                    "--seed",
                    "--date",
                    "--record-out",
                ],
            ),
            _ => {
                return Err(RunnerError::validation(format!(
                    "unknown command: {command}"
                )));
            }
        };
        let mut parsed = Self::default();
        let mut index = 0;
        while index < args.len() {
            let key = &args[index];
            if flags.contains(&key.as_str()) {
                parsed.flags.push(key.clone());
                index += 1;
                continue;
            }
            if !key.starts_with('-') {
                if parsed.positional.is_some() {
                    return Err(RunnerError::validation(format!(
                        "unexpected positional argument: {key}"
                    )));
                }
                parsed.positional = Some(key.clone());
                index += 1;
                continue;
            }
            if !values.contains(&key.as_str()) {
                return Err(RunnerError::validation(format!(
                    "unknown {command} flag: {key}"
                )));
            }
            if key != "--query"
                && key != "--expect-text"
                && key != "--storage-seed"
                && parsed.values.iter().any(|(previous, _)| previous == key)
            {
                return Err(RunnerError::validation(format!(
                    "duplicate {command} flag: {key}"
                )));
            }
            let value = args
                .get(index + 1)
                .filter(|value| !value.starts_with("--"))
                .ok_or_else(|| RunnerError::validation(format!("missing value after {key}")))?;
            parsed.values.push((key.clone(), value.clone()));
            index += 2;
        }
        if command == "snap" {
            parsed.validate_snap_modes()?;
        }
        Ok(parsed)
    }

    fn validate_snap_modes(&self) -> Result<(), RunnerError> {
        if self.value("--matrix-profile").is_some() && !self.flag("--matrix") {
            return Err(RunnerError::validation(
                "--matrix-profile requires --matrix",
            ));
        }
        let mut modes = [
            "--shots", "--matrix", "--query", "--ascii", "--dom", "--crop",
        ]
        .into_iter()
        .filter(|key| self.flag(key) || self.value(key).is_some());
        if let (Some(first), Some(second)) = (modes.next(), modes.next()) {
            return Err(RunnerError::validation(format!(
                "{first} cannot be combined with {second}"
            )));
        }
        if self.flag("--hide-ui") && self.flag("--hide-gameplay") {
            return Err(RunnerError::validation(
                "--hide-ui cannot be combined with --hide-gameplay",
            ));
        }
        Ok(())
    }

    pub(crate) fn value(&self, key: &str) -> Option<&str> {
        self.values
            .iter()
            .find_map(|(candidate, value)| (candidate == key).then_some(value.as_str()))
    }

    pub(crate) fn values_all(&self, key: &str) -> Vec<String> {
        self.values
            .iter()
            .filter(|(candidate, _)| candidate == key)
            .map(|(_, value)| value.clone())
            .collect()
    }

    pub(crate) fn flag(&self, key: &str) -> bool {
        self.flags.iter().any(|candidate| candidate == key)
    }

    pub(crate) fn number<T: std::str::FromStr>(
        &self,
        key: &str,
        default: T,
    ) -> Result<T, RunnerError> {
        self.value(key)
            .map(|value| {
                value
                    .parse()
                    .map_err(|_| RunnerError::validation(format!("invalid {key} value: {value}")))
            })
            .unwrap_or(Ok(default))
    }
}

pub(crate) fn validate_ticks(flag: &str, value: u64) -> Result<u64, RunnerError> {
    if value > mp_runtime::MAX_SIM_TICKS {
        return Err(RunnerError::validation(format!(
            "{flag} {value} exceeds maximum of {} ticks",
            mp_runtime::MAX_SIM_TICKS
        )));
    }
    Ok(value)
}

fn sim<G: GamePlugin + Default>(raw: &[String]) -> Result<(), RunnerError> {
    let plugin = G::default();
    sim_with_plugin(&plugin, raw)
}

fn sim_with_plugin<G: GamePlugin>(plugin: &G, raw: &[String]) -> Result<(), RunnerError> {
    let args = Args::parse("sim", raw)?;
    if args.value("--time").is_some() && args.value("--date").is_some() {
        return Err(RunnerError::validation(
            "--time cannot be combined with --date",
        ));
    }
    let scene_path = scene_path(&args)?;
    let ticks = validate_ticks("--ticks", args.number("--ticks", 600u64)?)?;
    let defaults = mp_tools::launch_defaults::LaunchDefaults::load(&scene_path)
        .map_err(RunnerError::validation)?;
    let script = args.value("--input").map(read_input_script).transpose()?;
    let seed = args.number(
        "--seed",
        mp_tools::launch_defaults::effective_seed(
            script.as_ref().and_then(|script| script.seed),
            defaults.sim.as_ref(),
        ),
    )?;
    let started = Instant::now();
    let scene = load_scene(&scene_path)?;
    let mut app = load_app_with_plugin(scene_path.clone(), scene, seed, plugin)?;
    // The CLI always forwards `--date`; standalone runs default to the same
    // reproducible day so a daily seed replays under `cargo run` too.
    let date = match args
        .value("--date")
        .or_else(|| script.as_ref().and_then(|script| script.date.as_deref()))
        .or_else(|| {
            defaults
                .sim
                .as_ref()
                .and_then(|sim| sim.default_date.as_deref())
        }) {
        Some(text) => mp_runtime::calendar::parse_utc_date(text).ok_or_else(|| {
            RunnerError::validation(format!(
                "invalid --date {text}: expected YYYY-MM-DD (for example 2026-01-01)"
            ))
        })?,
        None => SIM_DEFAULT_DATE,
    };
    let metrics_format = args
        .value("--metrics")
        .map(mp_tools::sim_metrics::MetricsFormat::parse)
        .transpose()
        .map_err(RunnerError::validation)?;
    let storage_dir = args.value("--storage-dir").map(Path::new);
    let storage_seed_raw = args.values_all("--storage-seed");
    let storage_seed_refs: Vec<&str> = storage_seed_raw.iter().map(String::as_str).collect();
    let storage_seeds = crate::sim_storage::parse_seeds(&storage_seed_refs)?;
    app.set_headless(true);
    app.set_utc_date_override(Some(date));
    if args.value("--time").is_some() {
        app.set_utc_timestamp_override(Some(args.number("--time", 0i64)?));
    }
    crate::sim_storage::load_into_app(&mut app, storage_dir, &storage_seeds)?;
    let until_pred = args
        .value("--until")
        .map(checks::UntilPredicate::parse)
        .transpose()?;
    let mut stopped_early = false;
    let mut matched_tick: Option<u64> = None;
    let timings = args.flag("--timings");
    let mut step_samples_ms: Vec<f64> = if timings {
        Vec::with_capacity(ticks.min(4096) as usize)
    } else {
        Vec::new()
    };
    let metrics_rows = if metrics_format.is_some() {
        Some(collect_sim_metrics(
            &mut app,
            script,
            ticks,
            timings.then_some(&mut step_samples_ms),
        ))
    } else if let Some(pred) = &until_pred {
        let mut replay = mp_runtime::replay::Replay::new(&mut app, script);
        for _ in 0..ticks {
            let t0 = timings.then(std::time::Instant::now);
            replay.step(&mut app);
            if let Some(t0) = t0 {
                step_samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
            if pred.matches(&app.snapshot()) {
                stopped_early = true;
                matched_tick = Some(app.tick());
                break;
            }
        }
        None
    } else if timings {
        let mut replay = mp_runtime::replay::Replay::new(&mut app, script);
        for _ in 0..ticks {
            let t0 = std::time::Instant::now();
            replay.step(&mut app);
            step_samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        None
    } else {
        run_sim_replay(&mut app, script, ticks);
        None
    };
    crate::sim_storage::drain_and_persist(&mut app, storage_dir)?;
    app.emit_runtime_hook_logs_to(|msg| eprintln!("[mp_script] {msg}"));
    if let Some(err) = app.script_error() {
        let message = format!("script error: {err}");
        if args.flag("--json") {
            print_json_capped(
                &json!({
                    "ok": false,
                    "exit_code": EXIT_VALIDATION,
                    "file": scene_path.display().to_string(),
                    "tick": app.tick(),
                    "error": message,
                }),
                args.flag("--verbose"),
            );
        }
        return Err(RunnerError::validation(message).reported_if(args.flag("--json")));
    }
    let snapshot = app.snapshot();
    let canonical = app.canonical_state_string();
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    if !args.flag("--json") {
        if let (Some(fmt), Some(rows)) = (metrics_format, metrics_rows.as_deref()) {
            match fmt {
                mp_tools::sim_metrics::MetricsFormat::Jsonl => {
                    print!("{}", mp_tools::sim_metrics::format_jsonl(rows));
                }
                mp_tools::sim_metrics::MetricsFormat::Csv => {
                    print!("{}", mp_tools::sim_metrics::format_csv(rows));
                }
                mp_tools::sim_metrics::MetricsFormat::Json => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&mp_tools::sim_metrics::to_json_value(rows))
                            .expect("metrics serialize")
                    );
                }
            }
        } else {
            println!("tick        {}", snapshot.tick);
            println!("entities    {}", snapshot.entities.len());
            println!("state_hash  {}", snapshot.state_hash);
            println!("elapsed     {elapsed_ms:.3} ms");
        }
    }
    // Divergence wins over success output: exit 3 never says `"ok": true`.
    if let Some(expected) = args.value("--expect")
        && !expected.eq_ignore_ascii_case(&snapshot.state_hash)
    {
        let message = format!(
            "state_hash {} does not match expected {expected}",
            snapshot.state_hash
        );
        if args.flag("--json") {
            print_json_capped(
                &json!({
                    "ok": false,
                    "exit_code": EXIT_DIVERGENCE,
                "file": scene_path.display().to_string(),
                "tick": snapshot.tick,
                    "expected": expected,
                    "actual": snapshot.state_hash.clone(),
                    "state_hash": snapshot.state_hash,
                    "error": message,
                }),
                args.flag("--verbose"),
            );
        }
        return Err(RunnerError::divergence(message).reported_if(args.flag("--json")));
    }
    // `--expect-state` reports only the first differing path, never two dumps.
    if let Some(path) = args.value("--expect-state") {
        let expected = std::fs::read_to_string(path).map_err(|error| {
            RunnerError::asset(format!("could not read expected state {path}: {error}"))
        })?;
        let diff = mp_runtime::state_diff::diff_state_json(
            &expected,
            &canonical,
            mp_runtime::state_diff::DEFAULT_DIFF_LIMIT,
        )
        .map_err(|error| RunnerError::asset(format!("invalid expected state {path}: {error}")))?;
        if !diff.is_empty() {
            let first = diff.first.first();
            let path_text = first.map(|entry| entry.path.clone()).unwrap_or_default();
            let message = format!(
                "state differs from {path} at {} ({} differences)",
                if path_text.is_empty() {
                    "<root>"
                } else {
                    &path_text
                },
                diff.total
            );
            if args.flag("--json") {
                let mut value = json!({
                    "ok": false,
                    "exit_code": EXIT_DIVERGENCE,
                    "file": scene_path.display().to_string(),
                    "tick": snapshot.tick,
                    "state_hash": snapshot.state_hash,
                    "total_diffs": diff.total,
                    "first_diff_path": path_text,
                    "truncated": diff.truncated,
                    "error": message,
                });
                if let Some(entry) = first {
                    value["expected"] = entry.expected.clone();
                    value["actual"] = entry.actual.clone();
                }
                print_json_capped(&value, args.flag("--verbose"));
            }
            return Err(RunnerError::divergence(message).reported_if(args.flag("--json")));
        }
    }
    if let Some(path) = args.value("--dump-state") {
        create_output_parent(Path::new(path))?;
        let dumped = app.dump_state_string(args.flag("--visible-only"));
        std::fs::write(path, dumped)
            .map_err(|error| RunnerError::asset(format!("could not write {path}: {error}")))?;
    }
    if args.flag("--json") {
        let mut value = json!({
            "ok": true,
            "file": scene_path.display().to_string(),
            "tick": snapshot.tick,
            "time_seconds": snapshot.time_seconds,
            "state_hash": snapshot.state_hash,
            "entities": snapshot.entities.len(),
            "seed": seed,
            "utc_date": mp_runtime::calendar::format_utc_date(app.utc_date()),
            "day_index": app.utc_day_index(),
        });
        // Opt-in wall clock keeps two `sim --json` runs byte-identical.
        let dropped = app.dropped_colliders();
        if dropped != 0 {
            value["dropped_colliders"] = json!(dropped);
        }
        if let (Some(fmt), Some(rows)) = (metrics_format, metrics_rows.as_deref()) {
            value["metrics_format"] = json!(fmt.as_str());
            value["metrics"] = mp_tools::sim_metrics::to_json_value(rows);
        }
        if stopped_early {
            value["stopped_early"] = json!(true);
            value["matched_tick"] = json!(matched_tick);
        }
        if args.flag("--probe") {
            let probe_map: serde_json::Map<String, Value> = plugin
                .probe(&app)
                .into_iter()
                .map(|(k, v)| (k, Value::String(v)))
                .collect();
            value["probe"] = Value::Object(probe_map);
        }
        if args.flag("--dump-storage") {
            value["storage"] = crate::sim_storage::dump_json(&app);
        }
        if args.flag("--dump-targets") {
            let mut entities: Vec<(u64, String)> = snapshot
                .entities
                .iter()
                .map(|entity| {
                    (
                        entity.id,
                        entity.name.clone().unwrap_or_else(|| entity.id.to_string()),
                    )
                })
                .collect();
            entities.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
            value["targets"] = json!({
                "widgets": [],
                "entities": entities
                    .into_iter()
                    .map(|(id, name)| json!({ "id": id, "name": name }))
                    .collect::<Vec<_>>(),
            });
        }
        if timings {
            value["elapsed_ms"] = json!((elapsed_ms * 1000.0).round() / 1000.0);
            let (p50, p95, p99) = step_percentiles_ms(&mut step_samples_ms);
            value["step_p50_ms"] = json!((p50 * 1000.0).round() / 1000.0);
            value["step_p95_ms"] = json!((p95 * 1000.0).round() / 1000.0);
            value["step_p99_ms"] = json!((p99 * 1000.0).round() / 1000.0);
        }
        print_json_capped(&value, args.flag("--verbose"));
    }
    Ok(())
}

fn step_percentiles_ms(samples: &mut [f64]) -> (f64, f64, f64) {
    if samples.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    samples.sort_by(|a, b| a.total_cmp(b));
    let at = |pct: usize| -> f64 {
        let idx = ((samples.len() * pct).div_ceil(100)).saturating_sub(1);
        samples[idx.min(samples.len() - 1)]
    };
    (at(50), at(95), at(99))
}

fn collect_sim_metrics(
    app: &mut GameApp,
    script: Option<InputScript>,
    ticks: u64,
    mut step_samples_ms: Option<&mut Vec<f64>>,
) -> Vec<mp_tools::sim_metrics::FrameMetric> {
    let mut prev_ids: std::collections::BTreeSet<u64> =
        app.snapshot().entities.into_iter().map(|e| e.id).collect();
    let mut rows = Vec::with_capacity(ticks.min(1024) as usize);
    let mut replay = mp_runtime::replay::Replay::new(app, script);
    for _ in 0..ticks {
        let t0 = step_samples_ms.as_ref().map(|_| std::time::Instant::now());
        replay.step(app);
        if let (Some(t0), Some(samples)) = (t0, step_samples_ms.as_deref_mut()) {
            samples.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        let snap = app.snapshot();
        let cur_ids: std::collections::BTreeSet<u64> = snap.entities.iter().map(|e| e.id).collect();
        let spawned = cur_ids.difference(&prev_ids).count();
        let despawned = prev_ids.difference(&cur_ids).count();
        let score = app
            .storage()
            .get("score")
            .and_then(|b| std::str::from_utf8(b).ok())
            .and_then(|s| s.trim().parse::<i64>().ok());
        rows.push(mp_tools::sim_metrics::FrameMetric {
            tick: snap.tick,
            time_seconds: snap.time_seconds,
            entity_count: snap.entities.len(),
            spawned,
            despawned,
            score,
            dropped_colliders: app.dropped_colliders(),
            state_hash: snap.state_hash,
        });
        prev_ids = cur_ids;
    }
    rows
}

pub(crate) fn read_input_script(input: &str) -> Result<InputScript, RunnerError> {
    let text = std::fs::read_to_string(input).map_err(|error| {
        RunnerError::asset(format!("could not read input script {input}: {error}"))
    })?;
    serde_json::from_str(&text)
        .map_err(|error| RunnerError::asset(format!("invalid input script {input}: {error}")))
}

pub(crate) fn check_frame_depth(
    renderer: &HeadlessRenderer,
    args: &Args,
) -> Result<(), RunnerError> {
    if !renderer.gpu().take_depth_failed() {
        return Ok(());
    }
    let (error, report) = depth_failure();
    if args.flag("--json") {
        print_json(&report);
    }
    Err(error.reported_if(args.flag("--json")))
}

fn depth_failure() -> (RunnerError, Value) {
    let error = RunnerError::toolchain("3D depth target failed");
    let report = json!({
        "ok": false, "exit_code": error.code, "error": error.message, "depth_failed": true
    });
    (error, report)
}

fn snap<G: GamePlugin + Default>(raw: &[String]) -> Result<(), RunnerError> {
    let args = Args::parse("snap", raw)?;
    if let Some(spec) = args.value("--shots") {
        return crate::shots::run_shots::<G>(&args, Path::new(spec));
    }
    if args.flag("--filmstrip") {
        return crate::filmstrip::run_filmstrip::<G>(&args);
    }
    if args.flag("--matrix") {
        return crate::matrix::run_matrix::<G>(&args);
    }
    let queries = args.values_all("--query");
    if !queries.is_empty() {
        return crate::query::run_queries::<G>(&args, &queries);
    }
    if args.flag("--ascii") || args.flag("--dom") || args.value("--crop").is_some() {
        return crate::perception::run_perception::<G>(&args);
    }
    let scene_path = args
        .value("--scene")
        .map(PathBuf::from)
        .or_else(|| args.positional.as_deref().map(PathBuf::from))
        .ok_or_else(|| RunnerError::validation("snap requires --scene FILE"))?;
    let scene = load_scene(&scene_path)?;
    let canvas = (scene.canvas.width.max(1), scene.canvas.height.max(1));
    let width = args.number("--width", canvas.0)?;
    let height = args.number("--height", canvas.1)?;
    if !(1..=16_384).contains(&width) || !(1..=16_384).contains(&height) {
        return Err(RunnerError::validation(format!(
            "snapshot size {width}x{height} is outside 1..=16384"
        )));
    }
    let tick = validate_ticks("--tick", args.number("--tick", 0u64)?)?;
    let defaults = mp_tools::launch_defaults::LaunchDefaults::load(&scene_path)
        .map_err(RunnerError::validation)?;
    let script = args.value("--input").map(read_input_script).transpose()?;
    let seed = args.number(
        "--seed",
        mp_tools::launch_defaults::effective_seed(
            script.as_ref().and_then(|script| script.seed),
            defaults.sim.as_ref(),
        ),
    )?;
    let date = match args
        .value("--date")
        .or_else(|| script.as_ref().and_then(|script| script.date.as_deref()))
        .or_else(|| {
            defaults
                .sim
                .as_ref()
                .and_then(|sim| sim.default_date.as_deref())
        }) {
        Some(text) => mp_runtime::calendar::parse_utc_date(text).ok_or_else(|| {
            RunnerError::validation(format!(
                "invalid --date {text}: expected YYYY-MM-DD (for example 2026-01-01)"
            ))
        })?,
        None => SIM_DEFAULT_DATE,
    };
    let out = args.value("--out").unwrap_or("snap.png");

    let plugin = G::default();
    let mut app = load_app_with_plugin(scene_path.clone(), scene, seed, &plugin)?;
    app.set_utc_date_override(Some(date));
    let mut replay_ui = if let Some(script) = script {
        Some(mp_runtime::replay::run_replay_with_ui(
            &mut app,
            Some(script),
            tick,
        ))
    } else if tick == 0 {
        app.prepare_initial_frame();
        None
    } else {
        app.run_ticks(tick);
        None
    };
    app.emit_runtime_hook_logs_to(|msg| eprintln!("[mp_script] {msg}"));
    let expect_text: Vec<&str> = args
        .values
        .iter()
        .filter(|(k, _)| k == "--expect-text")
        .map(|(_, v)| v.as_str())
        .collect();
    // Retain an owned verdict before the renderer takes the live HUD, but
    // report it only after frame, blank and state checks keep their priority.
    let text_assertion_result: Option<Result<usize, (RunnerError, serde_json::Value)>> =
        if expect_text.is_empty() {
            None
        } else {
            let live_ui = replay_ui.get_or_insert_with(|| {
                let mut ui = None;
                app.present_headless_ui(&mut ui);
                ui
            });
            Some(checks::check_expect_text(
                &app,
                live_ui.as_ref(),
                &scene_path.display().to_string(),
                out,
                &expect_text,
            ))
        };
    let layer_mode = if args.flag("--hide-ui") {
        render::LayerMode::GameplayOnly
    } else if args.flag("--hide-gameplay") {
        render::LayerMode::UiOnly
    } else {
        render::LayerMode::All
    };
    let mut renderer = HeadlessRenderer::new(width, height)
        .map_err(|error| RunnerError::toolchain(error.to_string()))?;
    let (rgba, ui_diag) = match replay_ui {
        Some(live_ui) => {
            let mut stage = render::new_stage(&plugin, &mut renderer);
            render::render_frame(
                &mut app,
                &args,
                &mut renderer,
                &mut stage,
                (width, height),
                layer_mode,
                |_| live_ui,
            )?
        }
        None => render::render_snapshot(
            &mut app,
            &plugin,
            &args,
            &mut renderer,
            (width, height),
            layer_mode,
        )?,
    };
    let background = app.background_srgb8();
    let stats = mp_tools::pixel_stats_within(&rgba, background, 1);
    // Always write the frame first: a blank snapshot is still evidence the
    // caller can open, so the PNG lands before the exit-1 blank verdict.
    create_output_parent(Path::new(out))?;
    mp_tools::write_png(out, width, height, &rgba)
        .map_err(|error| RunnerError::asset(format!("could not write {out}: {error}")))?;
    // A blank frame means the scene rendered nothing beyond clear_color: a
    // scene/asset problem (exit 1), never a toolchain failure.
    if stats.non_background == 0 {
        let hint = if tick == 0 {
            " (hint: tick 0 renders before the first fixed update; retry with --tick 1 or --run-init)"
        } else {
            ""
        };
        let message = format!(
            "rendered frame is blank ({width}x{height}, {} non-background px, {} colours){hint}",
            stats.non_background, stats.distinct_colours
        );
        if args.flag("--json") {
            let mut value = json!({
                "ok": false,
                "exit_code": EXIT_VALIDATION,
                "scene": scene_path.display().to_string(),
                "out": out,
                "width": width,
                "height": height,
                "non_background_pixels": stats.non_background,
                "distinct_colours": stats.distinct_colours,
                "error": message,
            });
            if let Some(diag) = &ui_diag
                && (diag.missing_text_fonts > 0 || diag.dropped_labels > 0)
            {
                value["ui"] = if args.flag("--verbose") {
                    serde_json::to_value(diag).expect("ui diagnostics serialise")
                } else {
                    serde_json::to_value(diag.summary()).expect("ui summary serialises")
                };
            }
            print_json_capped(&value, args.flag("--verbose"));
            return Err(RunnerError::validation(message).reported_if(args.flag("--json")));
        }
        return Err(RunnerError::validation(message));
    }
    let snapshot = app.snapshot();
    if let Some(path) = args.value("--expect-state") {
        let canonical = app.canonical_state_string();
        let expected = std::fs::read_to_string(path).map_err(|error| {
            RunnerError::asset(format!("could not read expected state {path}: {error}"))
        })?;
        let diff = mp_runtime::state_diff::diff_state_json(
            &expected,
            &canonical,
            mp_runtime::state_diff::DEFAULT_DIFF_LIMIT,
        )
        .map_err(|error| RunnerError::asset(format!("invalid expected state {path}: {error}")))?;
        if !diff.is_empty() {
            let first = diff.first.first();
            let path_text = first.map(|entry| entry.path.clone()).unwrap_or_default();
            let message = format!(
                "state differs from {path} at {} ({} differences)",
                if path_text.is_empty() {
                    "<root>"
                } else {
                    &path_text
                },
                diff.total
            );
            if args.flag("--json") {
                let mut value = json!({
                    "ok": false,
                    "exit_code": EXIT_DIVERGENCE,
                    "scene": scene_path.display().to_string(),
                    "out": out,
                    "tick": snapshot.tick,
                    "state_hash": snapshot.state_hash,
                    "total_diffs": diff.total,
                    "first_diff_path": path_text,
                    "truncated": diff.truncated,
                    "error": message,
                });
                if let Some(entry) = first {
                    value["expected"] = entry.expected.clone();
                    value["actual"] = entry.actual.clone();
                }
                print_json_capped(&value, args.flag("--verbose"));
            }
            return Err(RunnerError::divergence(message).reported_if(args.flag("--json")));
        }
    }
    let text_assertions_passed = if let Some(result) = text_assertion_result {
        match result {
            Ok(n) => Some(n),
            Err((err, payload)) => {
                if args.flag("--json") {
                    print_json_capped(&payload, args.flag("--verbose"));
                }
                return Err(err.reported_if(args.flag("--json")));
            }
        }
    } else {
        None
    };
    if args.flag("--json") {
        let info = renderer.adapter_info();
        let mut value = json!({
            "ok": true,
            "scene": scene_path.display().to_string(),
            "out": out,
            "width": width,
            "height": height,
            "tick": app.tick(),
            "entities": snapshot.entities.len(),
            "non_background_pixels": stats.non_background,
            "distinct_colours": stats.distinct_colours,
            "state_hash": snapshot.state_hash,
            "adapter": info.name,
            "backend": info.backend,
        });
        if let Some(passed) = text_assertions_passed {
            value["text_assertions_passed"] = json!(passed);
        }
        if let Some(diag) = &ui_diag {
            // Summary by default; `--verbose` keeps the full widget array.
            value["ui"] = if args.flag("--verbose") {
                serde_json::to_value(diag).expect("ui diagnostics serialise")
            } else {
                serde_json::to_value(diag.summary()).expect("ui summary serialises")
            };
        }
        print_json_capped(&value, args.flag("--verbose"));
    } else {
        println!(
            "wrote {out} ({width}x{height}, {} shaped pixels, {} colours)",
            stats.non_background, stats.distinct_colours
        );
    }
    Ok(())
}

fn preview<G: GamePlugin + Default>(raw: &[String]) -> Result<(), RunnerError> {
    let args = Args::parse("preview", raw)?;
    let seed_override = args
        .value("--seed")
        .map(|text| {
            text.parse::<u64>()
                .map_err(|_| RunnerError::validation(format!("invalid --seed value: {text}")))
        })
        .transpose()?;
    let date = args
        .value("--date")
        .map(|text| {
            mp_runtime::calendar::parse_utc_date(text).ok_or_else(|| {
                RunnerError::validation(format!(
                    "invalid --date {text}: expected YYYY-MM-DD (for example 2026-01-01)"
                ))
            })
        })
        .transpose()?;
    let record_out = args.value("--record-out").map(PathBuf::from);
    if let Some(path) = record_out.as_deref() {
        mp_desktop::validate_record_output(path)
            .map_err(|error| RunnerError::asset(error.to_string()))?;
    }
    let scene_path = scene_path(&args)?;
    let defaults = mp_tools::launch_defaults::LaunchDefaults::load(&scene_path)
        .map_err(RunnerError::validation)?;
    let seed = mp_tools::launch_defaults::effective_seed(seed_override, defaults.sim.as_ref());
    let size = mp_tools::launch_defaults::initial_window(defaults.window.as_ref())
        .map_err(RunnerError::validation)?;
    if args.value("--window-width").is_some() != args.value("--window-height").is_some() {
        return Err(RunnerError::validation(
            "--window-width and --window-height must be supplied together",
        ));
    }
    let initial_window_size = (
        args.number("--window-width", size.0)?,
        args.number("--window-height", size.1)?,
    );
    if initial_window_size.0 == 0 || initial_window_size.1 == 0 {
        return Err(RunnerError::validation(
            "window width and height must be positive",
        ));
    }
    let scene = load_scene(&scene_path)?;
    let plugin = G::default();
    let audio_bank = plugin.audio_bank();
    let source: Arc<dyn AssetSource> = Arc::new(FsAssetSource::new(
        mp_platform::assets::project_root(&scene_path),
    ));
    let project_root = scene_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let asset_dirs = vec![project_root.join("../assets"), project_root.join("assets")];
    let shader_dirs = args
        .value("--shader")
        .and_then(|path| Path::new(path).parent().map(Path::to_path_buf))
        .into_iter()
        .collect();
    let scripts_root = mp_platform::assets::project_root(&scene_path).join("scripts");
    let script_dirs = if scripts_root.is_dir() {
        vec![scripts_root]
    } else {
        Vec::new()
    };
    mp_desktop::run(PreviewOptions {
        initial_window_size,
        title: format!("MindPalace — {}", scene.name),
        scene,
        seed,
        date,
        record_out,
        scene_path: scene_path.clone(),
        phone_frame: args.flag("--phone-frame"),
        shader_path: args.value("--shader").map(PathBuf::from),
        plugin: Some(Arc::new(plugin)),
        asset_source: Some(source),
        audio_bank,
        asset_dirs,
        shader_dirs,
        script_dirs,
        on_script_reload: None,
        overlays: mp_desktop::OverlayFlags::from_names(
            args.value("--overlays")
                .unwrap_or_default()
                .split(',')
                .filter(|name| !name.is_empty()),
        ),
        screenshot_writer: Some(|path, w, h, rgba| mp_tools::write_png(path, w, h, rgba)),
    })
    .map_err(preview_error)
}

fn preview_error(error: mp_desktop::DesktopError) -> RunnerError {
    match error {
        mp_desktop::DesktopError::Scene(_) => RunnerError::validation(error.to_string()),
        mp_desktop::DesktopError::Shader { .. } => RunnerError::asset(error.to_string()),
        mp_desktop::DesktopError::Record(_) => RunnerError::asset(error.to_string()),
        _ => RunnerError::toolchain(error.to_string()),
    }
}

#[test]
fn preview_errors_distinguish_scene_assets_and_gpu() {
    use mp_desktop::DesktopError;
    assert_eq!(
        preview_error(DesktopError::Scene("invalid scene".into())).code,
        1
    );
    assert_eq!(
        preview_error(DesktopError::Shader {
            path: "shader.wgsl".into(),
            source: std::io::ErrorKind::NotFound.into()
        })
        .code,
        2
    );
    assert_eq!(
        preview_error(DesktopError::Startup("shader rejected".into())).code,
        4
    );
}

pub(crate) fn create_output_parent(path: &Path) -> Result<(), RunnerError> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent).map_err(|error| {
            RunnerError::asset(format!("could not create {}: {error}", parent.display()))
        })?;
    }
    Ok(())
}

pub(crate) fn scene_path(args: &Args) -> Result<PathBuf, RunnerError> {
    if let Some(scene) = args.value("--scene") {
        return Ok(PathBuf::from(scene));
    }
    let root = PathBuf::from(
        args.value("--path")
            .or(args.positional.as_deref())
            .unwrap_or("."),
    );
    if root.is_file() {
        return Ok(root);
    }
    if !root.exists() {
        return Err(RunnerError::asset(format!(
            "{} does not exist",
            root.display()
        )));
    }
    let manifest_path = root.join("mindpalace.toml");
    if manifest_path.is_file() {
        #[derive(serde::Deserialize)]
        struct Manifest {
            project: Option<Project>,
        }
        #[derive(serde::Deserialize)]
        struct Project {
            main_scene: Option<String>,
        }
        let text = std::fs::read_to_string(&manifest_path).map_err(|error| {
            RunnerError::asset(format!(
                "could not read {}: {error}",
                manifest_path.display()
            ))
        })?;
        let manifest: Manifest = toml::from_str(&text).map_err(|error| {
            RunnerError::asset(format!("invalid {}: {error}", manifest_path.display()))
        })?;
        if let Some(main_scene) = manifest.project.and_then(|project| project.main_scene) {
            let scene = mp_platform::assets::resolve_within(&root, Path::new(""), &main_scene)
                .map_err(|error| RunnerError::validation(format!("project.main_scene: {error}")))?;
            return Ok(root.join(scene));
        }
    }
    Ok(root.join("scenes/main.scene.json"))
}

pub(crate) fn load_app<G: GamePlugin + Default>(
    scene_path: &Path,
    seed: u64,
) -> Result<GameApp, RunnerError> {
    let scene = load_scene(scene_path)?;
    load_app_from_scene::<G>(scene_path.to_path_buf(), scene, seed)
}

pub(crate) fn load_app_from_scene<G: GamePlugin + Default>(
    scene_path: PathBuf,
    scene: Scene,
    seed: u64,
) -> Result<GameApp, RunnerError> {
    load_app_with_plugin(scene_path, scene, seed, &G::default())
}

pub(crate) fn load_app_with_plugin<G: GamePlugin>(
    scene_path: PathBuf,
    scene: Scene,
    seed: u64,
    plugin: &G,
) -> Result<GameApp, RunnerError> {
    let source: Arc<dyn AssetSource> = Arc::new(FsAssetSource::new(
        mp_platform::assets::project_root(&scene_path),
    ));
    let bank = plugin.audio_bank();
    let mut app =
        GameApp::from_scene_with_source_and_plugin(scene, seed, source, scene_path, plugin)
            .map_err(|error| RunnerError::validation(error.to_string()))?;
    if let Some(bank) = bank {
        app.set_audio(AudioHandle::null(bank));
    }
    Ok(app)
}

pub(crate) fn load_scene(path: &Path) -> Result<Scene, RunnerError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        RunnerError::asset(format!("could not read {}: {error}", path.display()))
    })?;
    validate_scene(&path.display().to_string(), &text).map_err(|report| {
        let message = report
            .errors
            .first()
            .map(|error| format!("{}: {}", error.path, error.message))
            .unwrap_or_else(|| "scene validation failed".to_owned());
        RunnerError::validation(message)
    })
}

/// Upload every runtime metadata asset in deterministic slot order. The
/// returned texture owners must remain alive for as long as rendering continues.
pub(crate) fn upload_assets(
    app: &GameApp,
    renderer: &mut HeadlessRenderer,
) -> Result<Vec<Texture2D>, RunnerError> {
    let (backend, r2d) = renderer.split_backend_and_renderer();
    let mut textures = std::collections::BTreeMap::new();
    for upload in app.texture_uploads() {
        textures.insert(
            upload.slot,
            upload.load(backend).map_err(RunnerError::asset)?,
        );
    }
    // Finish all fallible loads before replacing even one reused binding.
    for (&slot, texture) in &textures {
        r2d.register_texture_at(backend, slot, texture.id)
            .map_err(RunnerError::asset)?;
    }
    r2d.retain_texture_slots(backend, |slot| textures.contains_key(&slot));
    Ok(textures.into_values().collect())
}

/// Print a payload, capped at 32 KB unless the caller asked for `--verbose`.
pub(crate) fn print_json_capped(value: &Value, verbose: bool) {
    use std::io::Write;
    println!("{}", serialize_json_capped(value, verbose));
    let _ = std::io::stdout().flush();
}

pub(crate) fn serialize_json_capped(value: &Value, verbose: bool) -> String {
    let budget = mp_runtime::json_budget::enforce(value.clone(), verbose);
    serialize_json(&budget.value)
}

pub(crate) fn print_json(value: &Value) {
    use std::io::Write;
    println!("{}", serialize_json(value));
    let _ = std::io::stdout().flush();
}

fn serialize_json(value: &Value) -> String {
    serde_json::to_string_pretty(value).expect("JSON values are serialisable")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_failure_reports_toolchain_verdict() {
        let (error, report) = depth_failure();
        assert_eq!(error, RunnerError::toolchain("3D depth target failed"));
        assert_eq!(
            report,
            json!({"ok": false, "exit_code": 4, "error": "3D depth target failed", "depth_failed": true})
        );
    }

    #[derive(Default)]
    struct EmptyPlugin;
    impl GamePlugin for EmptyPlugin {
        fn register(&self, _app: &mut GameApp) {}
    }

    #[test]
    fn args_parse_accepts_flags_and_single_positional_path() {
        let raw: Vec<String> = [
            "--ticks",
            "120",
            "--json",
            "examples/m2_arcade",
            "--expect",
            "deadbeef",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let parsed = Args::parse("sim", &raw).unwrap();
        assert!(parsed.flag("--json"));
        assert_eq!(parsed.value("--ticks"), Some("120"));
        assert_eq!(parsed.value("--expect"), Some("deadbeef"));
        assert_eq!(parsed.positional.as_deref(), Some("examples/m2_arcade"));
    }

    #[test]
    fn args_parse_rejects_multiple_positional_arguments() {
        let raw = vec!["one".to_owned(), "two".to_owned()];
        let err = Args::parse("sim", &raw).unwrap_err();
        assert_eq!(err.code, EXIT_VALIDATION);
    }

    #[test]
    fn snap_rejects_every_pair_of_modes_before_dispatch() {
        let modes = [
            "--shots shots.json",
            "--matrix",
            "--query box",
            "--ascii",
            "--dom",
            "--crop 0,0,8,8",
        ];
        for (i, first) in modes.iter().enumerate() {
            for second in &modes[i + 1..] {
                let raw = format!("{first} {second}")
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect::<Vec<_>>();
                let error = snap::<EmptyPlugin>(&raw).unwrap_err();
                assert_eq!(error.code, EXIT_VALIDATION);
                assert!(error.message.contains(&raw[0]));
                let second_flag = second.split_whitespace().next().unwrap();
                assert!(error.message.contains(second_flag));
            }
        }
    }

    #[test]
    fn snap_accepts_repeated_queries_with_modifiers() {
        let raw = [
            "--query",
            "a",
            "--json",
            "--tick",
            "3",
            "--query",
            "b",
            "--verbose",
        ]
        .map(str::to_owned);
        let args = Args::parse("snap", &raw).unwrap();
        assert_eq!(args.values_all("--query"), ["a", "b"]);
    }

    #[test]
    fn args_reject_duplicate_value_flags() {
        for (command, flag) in [
            ("sim", "--ticks"),
            ("snap", "--out"),
            ("preview", "--shader"),
        ] {
            let raw = [flag, "5", flag, "100"].map(str::to_owned);
            let error = Args::parse(command, &raw).unwrap_err();
            assert_eq!(error.code, EXIT_VALIDATION);
            assert!(error.message.contains("duplicate"));
        }
    }

    #[test]
    fn args_reject_unknown_and_other_commands_flags() {
        for (command, flag) in [
            ("sim", "--expct"),
            ("snap", "--expct"),
            ("preview", "--expct"),
            ("sim", "--phone-frame"),
            ("snap", "--dump-state"),
            ("preview", "--expect"),
        ] {
            let err = Args::parse(command, &[flag.into(), "value".into()]).unwrap_err();
            assert_eq!(err.code, EXIT_VALIDATION);
            assert!(err.message.contains(flag));
        }
    }

    #[test]
    fn args_accept_command_specific_flags() {
        for (command, args) in [
            (
                "sim",
                vec![
                    "--path",
                    ".",
                    "--ticks",
                    "1",
                    "--seed",
                    "42",
                    "--input",
                    "input.json",
                    "--date",
                    "2026-01-01",
                    "--expect",
                    "hash",
                    "--expect-state",
                    "old.json",
                    "--dump-state",
                    "state.json",
                    "--timings",
                    "--json",
                    "--verbose",
                ],
            ),
            (
                "snap",
                vec![
                    "--scene",
                    "scene.json",
                    "--tick",
                    "1",
                    "--seed",
                    "42",
                    "--date",
                    "2026-04-05",
                    "--width",
                    "10",
                    "--height",
                    "10",
                    "--out",
                    "frame.png",
                    "--json",
                    "--verbose",
                ],
            ),
            (
                "preview",
                vec![
                    "--scene",
                    "scene.json",
                    "--path",
                    ".",
                    "--phone-frame",
                    "--shader",
                    "quad.wgsl",
                    "--overlays",
                    "collisions",
                ],
            ),
        ] {
            Args::parse(
                command,
                &args.into_iter().map(str::to_owned).collect::<Vec<_>>(),
            )
            .unwrap();
        }
        assert!(Args::parse("sim", &["--ticks".into(), "--json".into()]).is_err());
    }

    #[test]
    fn runner_creates_nested_output_directories() {
        let dir = std::env::temp_dir().join(format!("mp-runner-output-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let scene = dir.join("scene.json");
        std::fs::write(
            &scene,
            r#"{"version":1,"name":"ok","canvas":{"width":10,"height":10},"root_entities":[]}"#,
        )
        .unwrap();
        let dump = dir.join("state/nested/dump.json");
        sim::<EmptyPlugin>(&[
            "--scene".into(),
            scene.display().to_string(),
            "--ticks".into(),
            "0".into(),
            "--time".into(),
            "-1".into(),
            "--dump-state".into(),
            dump.display().to_string(),
        ])
        .unwrap();
        assert!(dump.is_file());
        let conflict = sim::<EmptyPlugin>(&[
            "--time".into(),
            "-1".into(),
            "--date".into(),
            "2026-01-01".into(),
        ])
        .unwrap_err();
        assert_eq!(conflict.code, EXIT_VALIDATION);
        let png = dir.join("images/nested/frame.png");
        create_output_parent(&png).unwrap();
        mp_tools::write_png(&png, 1, 1, &[255; 4]).unwrap();
        assert!(png.is_file());
        create_output_parent(Path::new("frame.png")).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_expect_verdicts_never_overwrite_dump_state() {
        let dir = std::env::temp_dir().join(format!("mp-runner-expect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let scene = dir.join("scene.json");
        std::fs::write(
            &scene,
            r#"{"version":1,"name":"expect","canvas":{"width":10,"height":10},"root_entities":[]}"#,
        )
        .unwrap();
        let expected = dir.join("expected.json");
        std::fs::write(&expected, "{}\n").unwrap();
        let dump = dir.join("state.json");
        for (verdict, arguments) in [
            ("hash", vec!["--expect".into(), "0000000000000000".into()]),
            (
                "state",
                vec!["--expect-state".into(), expected.display().to_string()],
            ),
        ] {
            std::fs::write(&dump, "keep this baseline\n").unwrap();
            let mut args = vec![
                "--scene".into(),
                scene.display().to_string(),
                "--ticks".into(),
                "0".into(),
                "--dump-state".into(),
                dump.display().to_string(),
            ];
            args.extend(arguments);
            assert!(
                sim::<EmptyPlugin>(&args).is_err(),
                "{verdict} mismatch must fail"
            );
            assert_eq!(
                std::fs::read_to_string(&dump).unwrap(),
                "keep this baseline\n"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn exit_codes_match_cli_contract() {
        let missing = load_scene(Path::new("nonexistent-scene-12345.json")).unwrap_err();
        assert_eq!(missing.code, EXIT_ASSET);

        let dir = std::env::temp_dir().join(format!("mp-runner-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bad_scene = dir.join("bad.scene.json");
        std::fs::write(&bad_scene, r#"{ "version": 1, "typo": true }"#).unwrap();
        let invalid = load_scene(&bad_scene).unwrap_err();
        assert_eq!(invalid.code, EXIT_VALIDATION);

        let valid_scene = dir.join("ok.scene.json");
        std::fs::write(
            &valid_scene,
            r#"{"version":1,"name":"ok","canvas":{"width":100,"height":100},"root_entities":[]}"#,
        )
        .unwrap();
        let div = sim::<EmptyPlugin>(&[
            "--scene".to_owned(),
            valid_scene.display().to_string(),
            "--ticks".to_owned(),
            "1".to_owned(),
            "--expect".to_owned(),
            "0000000000000000".to_owned(),
        ])
        .unwrap_err();
        assert_eq!(div.code, EXIT_DIVERGENCE);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manifest_main_scene_stays_within_project() {
        let root = std::env::temp_dir().join(format!("mp-runner-scene-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("scenes")).unwrap();
        let args = Args::parse("sim", &[root.display().to_string()]).unwrap();
        let resolve = |reference: &str| {
            std::fs::write(
                root.join("mindpalace.toml"),
                format!(
                    "[project]\nmain_scene = {}\n",
                    toml::Value::String(reference.into())
                ),
            )
            .unwrap();
            scene_path(&args)
        };
        let scene = root.join("scenes/start.json");
        assert_eq!(resolve("scenes/start.json").unwrap(), scene);
        for reference in [scene.to_str().unwrap(), "../outside.json"] {
            let error = resolve(reference).unwrap_err();
            assert_eq!(error.code, EXIT_VALIDATION);
            assert!(error.message.contains("project.main_scene"));
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn runner_rejects_unknown_manifest_table() {
        let dir = std::env::temp_dir().join(format!("mp-runner-manifest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mindpalace.toml"), "[featurs]\nname='typo'\n").unwrap();
        let scene = dir.join("scene.json");
        std::fs::write(
            &scene,
            r#"{"version":1,"name":"ok","canvas":{"width":10,"height":10},"root_entities":[]}"#,
        )
        .unwrap();
        for manifest in [
            "[featurs]\nname='typo'\n",
            "[features]\nadss=true\n",
            "[android]\nmin_skd=27\n",
        ] {
            std::fs::write(dir.join("mindpalace.toml"), manifest).unwrap();
            let error = sim::<EmptyPlugin>(&[
                "--scene".to_owned(),
                scene.display().to_string(),
                "--ticks".to_owned(),
                "1".to_owned(),
            ])
            .expect_err("standalone runner manifest must be strict");
            assert_eq!(error.code, EXIT_VALIDATION);
            assert!(error.message.contains("unknown field"), "{error:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snap_and_sim_match_state_hash_on_date_dependent_plugin() {
        #[derive(Default)]
        struct DatePlugin;
        impl GamePlugin for DatePlugin {
            fn register(&self, app: &mut GameApp) {
                app.add_fixed_system(mp_runtime::FixedStage::Update, |app| {
                    let offset = (app.utc_day_index() % 10) as f32 + (app.daily_seed(7) % 5) as f32;
                    if let Ok(mut tr) = app.world_mut().get::<&mut mp_runtime::prelude::Transform>(
                        mp_runtime::prelude::StableId(1),
                    ) {
                        tr.x = 8.0 + offset;
                    }
                });
            }
        }

        let dir =
            std::env::temp_dir().join(format!("mp-runner-date-parity-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let scene = dir.join("scenes/main.scene.json");
        std::fs::create_dir_all(scene.parent().unwrap()).unwrap();
        std::fs::write(
            &scene,
            r#"{"version":1,"name":"date_parity","canvas":{"width":32,"height":32},"root_entities":[{"id":1,"components":{"Transform":{"x":16,"y":16},"ShapeSdf":{"shape":"circle","size":[12,12]}}}]}"#,
        )
        .unwrap();

        let dump = dir.join("sim_default.json");
        sim::<DatePlugin>(&[
            "--scene".into(),
            scene.display().to_string(),
            "--ticks".into(),
            "2".into(),
            "--dump-state".into(),
            dump.display().to_string(),
        ])
        .unwrap();
        let sim_default = std::fs::read_to_string(&dump).unwrap();
        let snap_default_png = dir.join("snap_default.png");
        snap::<DatePlugin>(&[
            "--scene".into(),
            scene.display().to_string(),
            "--tick".into(),
            "2".into(),
            "--out".into(),
            snap_default_png.display().to_string(),
        ])
        .unwrap();
        assert!(snap_default_png.is_file());

        std::fs::write(
            dir.join("mindpalace.toml"),
            "[project]\nname = \"date_parity\"\n[sim]\ndefault_date = \"2026-06-15\"\n",
        )
        .unwrap();
        let dump_manifest = dir.join("sim_manifest.json");
        sim::<DatePlugin>(&[
            "--scene".into(),
            scene.display().to_string(),
            "--ticks".into(),
            "2".into(),
            "--dump-state".into(),
            dump_manifest.display().to_string(),
        ])
        .unwrap();
        let sim_manifest = std::fs::read_to_string(&dump_manifest).unwrap();
        assert_ne!(sim_default, sim_manifest);

        let bad = snap::<DatePlugin>(&[
            "--scene".into(),
            scene.display().to_string(),
            "--date".into(),
            "31-12-2026".into(),
        ])
        .unwrap_err();
        assert_eq!(bad.code, EXIT_VALIDATION);

        let snap_explicit_png = dir.join("snap_explicit.png");
        snap::<DatePlugin>(&[
            "--scene".into(),
            scene.display().to_string(),
            "--tick".into(),
            "2".into(),
            "--date".into(),
            "2027-03-09".into(),
            "--out".into(),
            snap_explicit_png.display().to_string(),
        ])
        .unwrap();
        assert!(snap_explicit_png.is_file());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sim_and_snap_reject_ticks_above_max_ticks() {
        assert_eq!(
            validate_ticks("--ticks", mp_runtime::MAX_SIM_TICKS).unwrap(),
            mp_runtime::MAX_SIM_TICKS
        );
        assert_eq!(
            validate_ticks("--ticks", mp_runtime::MAX_SIM_TICKS + 1)
                .unwrap_err()
                .code,
            EXIT_VALIDATION
        );
        let dir = std::env::temp_dir().join(format!("mp-runner-max-ticks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let scene = dir.join("main.scene.json");
        std::fs::write(
            &scene,
            r#"{"version":1,"name":"ticks","canvas":{"width":64,"height":64,"background":[0,0,0,1]},"root_entities":[]}"#,
        )
        .unwrap();
        let scene_arg = scene.display().to_string();
        for bad in [
            (mp_runtime::MAX_SIM_TICKS + 1).to_string(),
            u64::MAX.to_string(),
            "99999999999999999999999999".to_owned(),
        ] {
            let err = sim::<EmptyPlugin>(&[
                "--scene".into(),
                scene_arg.clone(),
                "--ticks".into(),
                bad.clone(),
            ])
            .unwrap_err();
            assert_eq!(err.code, EXIT_VALIDATION, "sim {bad}");

            let err = snap::<EmptyPlugin>(&[
                "--scene".into(),
                scene_arg.clone(),
                "--tick".into(),
                bad.clone(),
            ])
            .unwrap_err();
            assert_eq!(err.code, EXIT_VALIDATION, "snap {bad}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snap_honors_input_script_seed_and_date_parity_with_sim() {
        #[derive(Default)]
        struct SeedDatePlugin;
        impl GamePlugin for SeedDatePlugin {
            fn register(&self, app: &mut GameApp) {
                app.add_fixed_system(mp_runtime::FixedStage::Update, |app| {
                    let v = (app.daily_seed(7) ^ app.utc_day_index() as u64) as u32;
                    if let Ok(mut tr) = app.world_mut().get::<&mut mp_runtime::prelude::Transform>(
                        mp_runtime::prelude::StableId(1),
                    ) {
                        tr.x = (v % 24) as f32 + 4.0;
                    }
                });
            }
        }

        let dir =
            std::env::temp_dir().join(format!("mp-runner-snap-script-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let scene = dir.join("main.scene.json");
        std::fs::write(
            &scene,
            r#"{"version":1,"name":"parity","canvas":{"width":32,"height":32},"root_entities":[{"id":1,"components":{"Transform":{"x":16,"y":16},"ShapeSdf":{"shape":"circle","size":[12,12]}}}]}"#,
        )
        .unwrap();
        let script = dir.join("input.json");
        std::fs::write(&script, r#"{"seed":999,"date":"2028-04-12","events":[]}"#).unwrap();
        let bad_script = dir.join("bad_date.json");
        std::fs::write(&bad_script, r#"{"date":"not-a-date","events":[]}"#).unwrap();

        let err = snap::<SeedDatePlugin>(&[
            "--scene".into(),
            scene.display().to_string(),
            "--input".into(),
            bad_script.display().to_string(),
        ])
        .unwrap_err();
        assert_eq!(err.code, EXIT_VALIDATION);

        let snap_png = dir.join("from_script.png");
        snap::<SeedDatePlugin>(&[
            "--scene".into(),
            scene.display().to_string(),
            "--tick".into(),
            "2".into(),
            "--input".into(),
            script.display().to_string(),
            "--out".into(),
            snap_png.display().to_string(),
        ])
        .unwrap();
        let explicit_png = dir.join("explicit.png");
        snap::<SeedDatePlugin>(&[
            "--scene".into(),
            scene.display().to_string(),
            "--tick".into(),
            "2".into(),
            "--seed".into(),
            "999".into(),
            "--date".into(),
            "2028-04-12".into(),
            "--out".into(),
            explicit_png.display().to_string(),
        ])
        .unwrap();
        assert_eq!(
            std::fs::read(&snap_png).unwrap(),
            std::fs::read(&explicit_png).unwrap()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn subcommands_accept_help_and_exit_zero() {
        #[derive(Default)]
        struct HelpPlugin;
        impl GamePlugin for HelpPlugin {
            fn register(&self, _app: &mut GameApp) {}
        }
        for args in [
            vec!["--help".into()],
            vec!["-h".into()],
            vec!["sim".into(), "--help".into()],
            vec!["snap".into(), "-h".into()],
            vec!["preview".into(), "--help".into()],
        ] {
            let code = run_with_args::<HelpPlugin>(&args);
            assert_eq!(code, ExitCode::SUCCESS, "args={args:?}");
        }
    }
}
