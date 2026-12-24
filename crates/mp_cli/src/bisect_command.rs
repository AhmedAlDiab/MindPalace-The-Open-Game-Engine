//! Monotone prefix-divergence search for deterministic simulations.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::CliError;
use crate::diagnostic::{
    RunOptions, diff_snapshots, history_hashes, print_json, read_snapshot, snapshot_at,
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
    if options.input.is_some()
        && options.baseline_seed.is_none()
        && options.baseline_input.is_none()
        && options.expect_state.is_none()
    {
        return Err(CliError::validation(
            "bisect --input would compare the replay with itself; supply --baseline-seed, --baseline-input or --expect-state",
        ));
    }
    let scene_path = crate::project::resolve_scene(&options.path)?;
    let seed = options.seed;
    let baseline_seed = options.baseline_seed.or(seed);
    let input = options.input.clone();
    let baseline_input = options.baseline_input.clone().or_else(|| input.clone());
    let actual_hashes = history_hashes(
        &RunOptions {
            scene_path: scene_path.clone(),
            seed,
            input,
            date: options.date.clone(),
        },
        options.ticks,
    )?;
    let baseline_hashes = history_hashes(
        &RunOptions {
            scene_path: scene_path.clone(),
            seed: baseline_seed,
            input: baseline_input.clone(),
            date: options.date.clone(),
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
    if prefix_diverged(&baseline_hashes, &actual_hashes, options.ticks) {
        let mut low = 0;
        let mut high = options.ticks;
        while low < high {
            let middle = low + (high - low) / 2;
            if prefix_diverged(&baseline_hashes, &actual_hashes, middle) {
                high = middle;
            } else {
                low = middle + 1;
            }
        }
        let baseline = snapshot_at(
            &RunOptions {
                scene_path: scene_path.clone(),
                seed: baseline_seed,
                input: baseline_input.clone(),
                date: options.date.clone(),
            },
            low,
        )?;
        let actual = snapshot_at(
            &RunOptions {
                scene_path: scene_path.clone(),
                seed,
                input: options.input.clone(),
                date: options.date.clone(),
            },
            low,
        )?;
        let diff = diff_snapshots(&baseline, &actual);
        first_tick = Some(low);
        total = diff.total;
        first = diff.first;
    }

    // A good final-state file is useful even when a faulty run reconverges or
    // no baseline seed/input was supplied. It does not replace prefix probes.
    if let Some(expected) = &expected_state {
        let actual = snapshot_at(
            &RunOptions {
                scene_path: scene_path.clone(),
                seed,
                input: options.input.clone(),
                date: options.date.clone(),
            },
            options.ticks,
        )?;
        let diff = diff_snapshots(expected, &actual);
        if diff.total != 0 && first_tick.is_none() {
            first_tick = Some(options.ticks);
            total = diff.total;
            first = diff.first;
        }
    }

    let baseline_final = baseline_hashes.last().expect("tick zero exists");
    let actual_final = actual_hashes.last().expect("tick zero exists");
    let expected_hash = expected_state
        .as_ref()
        .map(|snapshot| snapshot.state_hash.as_str())
        .filter(|hash| !hash.is_empty());
    let mut value = json!({
        "ok": first_tick.is_none(),
        "scene": scene_path.display().to_string(),
        "first_tick": first_tick,
        "expected_hash": expected_hash,
        "actual_hash": actual_final,
        "first_diff": first.as_ref().map(first_diff_json),
        "total_diffs_at_tick": total,
    });
    if first_tick.is_some() {
        crate::failure_fields(
            &mut value,
            crate::EXIT_DIVERGENCE,
            "simulation divergence detected",
        );
    }
    if first_tick.is_some() && total == 0 {
        value["note"] = json!(
            "The state hash diverged, but the snapshot diff found no entity or component changes at the first differing tick."
        );
    }
    if options.json {
        print_json(value, options.verbose, None, 1024);
    } else if let Some(tick) = first_tick {
        println!("first divergence tick {tick}");
        if let Some(hash) = expected_hash {
            println!("expected_hash {hash}");
        } else {
            println!("baseline_hash {baseline_final}");
        }
        println!("actual_hash   {actual_final}");
        println!("total_diffs_at_tick {total}");
    } else {
        println!("no divergence through tick {}", options.ticks);
        println!("state_hash {actual_final}");
    }
    Ok(if first_tick.is_some() {
        crate::EXIT_DIVERGENCE
    } else {
        0
    })
}

fn prefix_diverged(baseline: &[String], actual: &[String], tick: u64) -> bool {
    baseline[..=tick as usize]
        .iter()
        .zip(&actual[..=tick as usize])
        .any(|(expected, actual)| expected != actual)
}

#[test]
fn input_alone_rejects_self_comparison_before_loading_files() {
    let error = run(Options {
        path: PathBuf::new(),
        ticks: 1,
        seed: Some(42),
        input: Some("replay.json".into()),
        baseline_seed: None,
        baseline_input: None,
        expect_state: None,
        date: None,
        json: true,
        verbose: false,
    })
    .unwrap_err();
    assert_eq!(error.code, crate::EXIT_VALIDATION);
    assert!(error.message.contains("--baseline-input"));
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
