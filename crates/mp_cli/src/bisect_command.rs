//! Monotone prefix-divergence search for deterministic simulations.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::CliError;
use crate::diagnostic::{
    DEFAULT_DATE, RunOptions, diff_snapshots, history, print_json, read_snapshot,
};

pub struct Options {
    pub path: PathBuf,
    pub ticks: u64,
    pub seed: Option<u64>,
    pub input: Option<PathBuf>,
    pub baseline_seed: Option<u64>,
    pub baseline_input: Option<PathBuf>,
    pub expect_state: Option<PathBuf>,
    pub date: Option<String>,
    pub json: bool,
    pub verbose: bool,
}

pub fn run(options: Options) -> Result<u8, CliError> {
    let scene_path = crate::project::resolve_scene(&options.path)?;
    let settings = crate::manifest::Manifest::for_input(&options.path)?;
    let seed = mp_tools::launch_defaults::effective_seed(options.seed, settings.sim.as_ref());
    let baseline_seed = options.baseline_seed.unwrap_or(seed);
    let input = options.input.clone();
    let baseline_input = options.baseline_input.clone().or_else(|| input.clone());
    let date = parse_date(options.date.as_deref())?;
    let actual = history(
        &RunOptions {
            scene_path: scene_path.clone(),
            seed,
            input,
            date,
        },
        options.ticks,
    )?;
    let baseline = history(
        &RunOptions {
            scene_path: scene_path.clone(),
            seed: baseline_seed,
            input: baseline_input,
            date,
        },
        options.ticks,
    )?;

    let expected_state = options
        .expect_state
        .as_deref()
        .map(read_snapshot)
        .transpose()?;

    let mut first_tick = None;
    let mut first = None;
    let mut total = 0;
    if prefix_diverged(&baseline, &actual, options.ticks) {
        let mut low = 0;
        let mut high = options.ticks;
        while low < high {
            let middle = low + (high - low) / 2;
            if prefix_diverged(&baseline, &actual, middle) {
                high = middle;
            } else {
                low = middle + 1;
            }
        }
        let diff = diff_snapshots(&baseline[low as usize], &actual[low as usize]);
        first_tick = Some(low);
        total = diff.total;
        first = diff.first;
    }

    // A good final-state file is useful even when a faulty run reconverges or
    // no baseline seed/input was supplied. It does not replace prefix probes.
    if let Some(expected) = &expected_state {
        let diff = diff_snapshots(expected, actual.last().expect("tick zero exists"));
        if diff.total != 0 && first_tick.is_none() {
            first_tick = Some(options.ticks);
            total = diff.total;
            first = diff.first;
        }
    }

    let baseline_final = baseline.last().expect("tick zero exists");
    let actual_final = actual.last().expect("tick zero exists");
    let expected_hash = expected_state
        .as_ref()
        .map(|snapshot| snapshot.state_hash.as_str())
        .filter(|hash| !hash.is_empty())
        .unwrap_or(&baseline_final.state_hash);
    let value = json!({
        "ok": first_tick.is_none(),
        "scene": scene_path.display().to_string(),
        "first_tick": first_tick,
        "expected_hash": expected_hash,
        "actual_hash": actual_final.state_hash,
        "first_diff": first.as_ref().map(first_diff_json),
        "total_diffs_at_tick": total,
    });
    if options.json {
        print_json(value, options.verbose, None, 1024);
    } else if let Some(tick) = first_tick {
        println!("first divergence tick {tick}");
        println!("expected_hash {}", baseline_final.state_hash);
        println!("actual_hash   {}", actual_final.state_hash);
        println!("total_diffs_at_tick {total}");
    } else {
        println!("no divergence through tick {}", options.ticks);
        println!("state_hash {}", actual_final.state_hash);
    }
    Ok(if first_tick.is_some() { 3 } else { 0 })
}

fn prefix_diverged(
    baseline: &[mp_runtime::Snapshot],
    actual: &[mp_runtime::Snapshot],
    tick: u64,
) -> bool {
    baseline[..=tick as usize]
        .iter()
        .zip(&actual[..=tick as usize])
        .any(|(expected, actual)| expected.state_hash != actual.state_hash)
}

fn first_diff_json(diff: &crate::diagnostic::FirstDiff) -> Value {
    let mut value = json!({
        "entity_id": diff.entity_id,
        "component": diff.component,
        "field": diff.field,
        "expected": diff.expected,
        "actual": diff.actual,
    });
    if let Some(name) = &diff.name {
        value["name"] = Value::String(name.clone());
    }
    value
}

fn parse_date(raw: Option<&str>) -> Result<(i32, u32, u32), CliError> {
    raw.map(|text| {
        mp_runtime::calendar::parse_utc_date(text).ok_or_else(|| {
            CliError::validation(format!("invalid --date {text}: expected YYYY-MM-DD"))
        })
    })
    .transpose()
    .map(|date| date.unwrap_or(DEFAULT_DATE))
}
