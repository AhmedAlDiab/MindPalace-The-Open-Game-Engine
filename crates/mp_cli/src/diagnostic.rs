//! Shared headless timeline, entity selection and compact JSON helpers.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use mp_platform::FsAssetSource;
use mp_runtime::{GameApp, InputEvent, InputScript, Snapshot, TouchEvent};
use serde_json::{Map, Value, json};

use crate::CliError;

pub use crate::diagnostic_json::print_json;

pub const DEFAULT_DATE: (i32, u32, u32) = (2026, 1, 1);
const MAX_DIAGNOSTIC_TICKS: u64 = 20_000;

#[cfg(test)]
#[path = "diagnostic_tests.rs"]
mod tests;

pub struct RunOptions {
    pub scene_path: PathBuf,
    pub seed: Option<u64>,
    pub input: Option<PathBuf>,
    pub date: Option<String>,
}

fn load_run(options: &RunOptions) -> Result<(GameApp, Option<InputScript>), CliError> {
    let script = options
        .input
        .as_deref()
        .map(read_input_script)
        .transpose()?;
    let settings = mp_tools::launch_defaults::LaunchDefaults::load(&options.scene_path)
        .map_err(CliError::validation)?;
    let seed = mp_tools::launch_defaults::effective_seed(
        options
            .seed
            .or_else(|| script.as_ref().and_then(|script| script.seed)),
        settings.sim.as_ref(),
    );
    let date = parse_date(
        options
            .date
            .as_deref()
            .or_else(|| script.as_ref().and_then(|script| script.date.as_deref()))
            .or_else(|| {
                settings
                    .sim
                    .as_ref()
                    .and_then(|sim| sim.default_date.as_deref())
            }),
    )?;
    let scene = crate::project::load_scene(&options.scene_path)?;
    let mut app = GameApp::from_scene_with_source(
        scene,
        seed,
        std::sync::Arc::new(FsAssetSource::new(mp_platform::assets::project_root(
            &options.scene_path,
        ))),
        options.scene_path.clone(),
    )
    .map_err(|error| CliError::validation(error.to_string()))?;
    app.set_utc_date_override(Some(date));
    Ok((app, script))
}

fn prepare_replay_ui(
    app: &GameApp,
    script: Option<&InputScript>,
) -> Option<mp_runtime::ui::UiTree> {
    script?;
    let mut tree = mp_runtime::ui::ui_tree_for(app)?;
    mp_runtime::ui::prepare_ui(&mut tree, app, app.canvas_size());
    Some(tree)
}

fn apply_replay_tick(
    app: &mut GameApp,
    script: Option<&InputScript>,
    tree: &mut Option<mp_runtime::ui::UiTree>,
    tick: u64,
) {
    if let Some(script) = script
        && let Some(tree) = tree.as_mut()
    {
        for event in script.events.iter().filter(|event| event.tick == tick) {
            let touch = touch_from_input(event);
            if !tree.apply_touch(touch, app.ui_events_mut()) {
                app.push_replay_event(event.clone());
            }
        }
    }
    app.step();
    if let Some(tree) = tree.as_mut() {
        tree.step(mp_core::FIXED_TIMESTEP_SECS as f32);
    }
}

pub fn history(options: &RunOptions, end: u64) -> Result<Vec<Snapshot>, CliError> {
    if end > MAX_DIAGNOSTIC_TICKS {
        return Err(CliError::validation(format!(
            "diagnostic tick limit is {MAX_DIAGNOSTIC_TICKS}; requested {end}"
        )));
    }
    let (mut app, script) = load_run(options)?;
    let mut ui_tree = prepare_replay_ui(&app, script.as_ref());
    if ui_tree.is_none()
        && let Some(script) = script.as_ref()
    {
        app.set_input_script(script.clone());
    }
    let mut snapshots = Vec::with_capacity(end.saturating_add(1).min(65_536) as usize);
    snapshots.push(app.snapshot());
    for tick in 1..=end {
        apply_replay_tick(&mut app, script.as_ref(), &mut ui_tree, tick);
        snapshots.push(app.snapshot());
    }
    Ok(snapshots)
}

/// Run a simulation replay through authored UI first, matching desktop input
/// routing. Without authored UI, the runtime's allocation-free replay path is
/// used directly.
pub fn run_replay(app: &mut GameApp, script: Option<InputScript>, ticks: u64) {
    let Some(script) = script else {
        app.run_ticks(ticks);
        return;
    };
    let Some(mut tree) = mp_runtime::ui::ui_tree_for(app) else {
        app.set_input_script(script);
        app.run_ticks(ticks);
        return;
    };
    mp_runtime::ui::prepare_ui(&mut tree, app, app.canvas_size());
    for tick in 1..=ticks {
        for event in script.events.iter().filter(|event| event.tick == tick) {
            let touch = touch_from_input(event);
            if !tree.apply_touch(touch, app.ui_events_mut()) {
                app.push_replay_event(event.clone());
            }
        }
        app.step();
        tree.step(mp_core::FIXED_TIMESTEP_SECS as f32);
    }
}

/// Retain only the final snapshot when re-running a bisect prefix.
pub fn snapshot_at(options: &RunOptions, tick: u64) -> Result<Snapshot, CliError> {
    if tick > MAX_DIAGNOSTIC_TICKS {
        return Err(CliError::validation(format!(
            "diagnostic tick limit is {MAX_DIAGNOSTIC_TICKS}; requested {tick}"
        )));
    }
    let (mut app, script) = load_run(options)?;
    run_replay(&mut app, script, tick);
    Ok(app.snapshot())
}

/// Run a prefix while retaining only the per-tick hashes. Diagnostic bisect
/// uses this instead of keeping every world snapshot alive during scanning.
pub fn history_hashes(options: &RunOptions, end: u64) -> Result<Vec<String>, CliError> {
    if end > MAX_DIAGNOSTIC_TICKS {
        return Err(CliError::validation(format!(
            "diagnostic tick limit is {MAX_DIAGNOSTIC_TICKS}; requested {end}"
        )));
    }
    let (mut app, script) = load_run(options)?;
    let mut ui_tree = prepare_replay_ui(&app, script.as_ref());
    if ui_tree.is_none()
        && let Some(script) = script.as_ref()
    {
        app.set_input_script(script.clone());
    }
    let mut hashes = Vec::with_capacity(end.saturating_add(1) as usize);
    hashes.push(app.snapshot().state_hash);
    for tick in 1..=end {
        apply_replay_tick(&mut app, script.as_ref(), &mut ui_tree, tick);
        hashes.push(app.snapshot().state_hash);
    }
    Ok(hashes)
}

fn touch_from_input(event: &InputEvent) -> TouchEvent {
    TouchEvent {
        pointer_id: event.pointer_id,
        x: event.x,
        y: event.y,
        phase: event.phase,
        timestamp_us: event
            .timestamp_us
            .unwrap_or(event.tick.saturating_mul(1_000_000) / 60),
    }
}

pub fn read_input_script(path: &Path) -> Result<InputScript, CliError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        CliError::asset(format!(
            "could not read input script {}: {error}",
            path.display()
        ))
    })?;
    serde_json::from_str(&text).map_err(|error| {
        CliError::asset(format!("invalid input script {}: {error}", path.display()))
    })
}

pub fn parse_date(raw: Option<&str>) -> Result<(i32, u32, u32), CliError> {
    raw.map(|text| {
        mp_runtime::calendar::parse_utc_date(text).ok_or_else(|| {
            CliError::validation(format!("invalid --date {text}: expected YYYY-MM-DD"))
        })
    })
    .transpose()
    .map(|date| date.unwrap_or(DEFAULT_DATE))
}

pub fn read_snapshot(path: &Path) -> Result<Snapshot, CliError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        CliError::asset(format!(
            "could not read expected state {}: {error}",
            path.display()
        ))
    })?;
    let mut value: Value = serde_json::from_str(&text).map_err(|error| {
        CliError::asset(format!(
            "invalid expected state {}: {error}",
            path.display()
        ))
    })?;
    if let Value::Object(object) = &mut value {
        // `mp sim --dump-state` writes the canonical state form, which omits
        // the hash; snapshot JSON includes it. Both are valid expectations.
        object
            .entry("state_hash")
            .or_insert_with(|| Value::String(String::new()));
    }
    serde_json::from_value(value).map_err(|error| {
        CliError::asset(format!(
            "invalid expected state {}: {error}",
            path.display()
        ))
    })
}

pub fn select_entity(snapshots: &[Snapshot], query: &str) -> Result<u64, CliError> {
    let numeric = query.strip_prefix('#').unwrap_or(query);
    if let Ok(id) = numeric.parse::<u64>() {
        if snapshots
            .iter()
            .any(|snapshot| snapshot.entities.iter().any(|entity| entity.id == id))
        {
            return Ok(id);
        }
        return Err(CliError::validation(format!(
            "entity {query} was not found"
        )));
    }
    let matches: BTreeSet<_> = snapshots
        .iter()
        .flat_map(|snapshot| snapshot.entities.iter())
        .filter(|entity| entity.name.as_deref() == Some(query))
        .map(|entity| entity.id)
        .collect();
    match matches.len() {
        1 => Ok(*matches.first().expect("one matching entity")),
        0 => Err(CliError::validation(format!(
            "entity {query} was not found"
        ))),
        _ => Err(CliError::validation(format!(
            "entity name {query} is not unique"
        ))),
    }
}

pub fn parse_tick_range(text: &str) -> Result<(u64, u64), CliError> {
    if let Some((start, end)) = text.split_once("..") {
        let start = start.parse().map_err(|_| invalid_ticks(text))?;
        let end = end.parse().map_err(|_| invalid_ticks(text))?;
        if start > end {
            return Err(invalid_ticks(text));
        }
        Ok((start, end))
    } else {
        let end = text.parse().map_err(|_| invalid_ticks(text))?;
        Ok((0, end))
    }
}

fn invalid_ticks(text: &str) -> CliError {
    CliError::validation(format!("invalid --ticks {text}; expected N or START..END"))
}

#[derive(Clone, Debug)]
pub struct SnapshotDiff {
    pub total: usize,
    pub first: Option<FirstDiff>,
}

#[derive(Clone, Debug)]
pub struct FirstDiff {
    pub entity_id: u64,
    pub name: Option<String>,
    pub component: String,
    pub field: String,
    pub expected: Value,
    pub actual: Value,
}

pub fn diff_snapshots(expected: &Snapshot, actual: &Snapshot) -> SnapshotDiff {
    let mut ids = BTreeSet::new();
    ids.extend(expected.entities.iter().map(|entity| entity.id));
    ids.extend(actual.entities.iter().map(|entity| entity.id));
    let mut total = 0;
    let mut first = None;
    for id in ids {
        let left = expected.entities.iter().find(|entity| entity.id == id);
        let right = actual.entities.iter().find(|entity| entity.id == id);
        let name = right
            .and_then(|entity| entity.name.clone())
            .or_else(|| left.and_then(|entity| entity.name.clone()));
        if left.is_none() != right.is_none() {
            total += 1;
            if first.is_none() {
                first = Some(FirstDiff {
                    entity_id: id,
                    name: name.clone(),
                    component: "<entity>".to_owned(),
                    field: "present".to_owned(),
                    expected: json!(left.is_some()),
                    actual: json!(right.is_some()),
                });
            }
        }
        if let (Some(left), Some(right)) = (left, right)
            && left.name != right.name
        {
            total += 1;
            if first.is_none() {
                first = Some(FirstDiff {
                    entity_id: id,
                    name: name.clone(),
                    component: "<entity>".to_owned(),
                    field: "name".to_owned(),
                    expected: json!(left.name),
                    actual: json!(right.name),
                });
            }
        }
        let mut components = BTreeSet::new();
        if let Some(entity) = left {
            components.extend(entity.components.keys().cloned());
        }
        if let Some(entity) = right {
            components.extend(entity.components.keys().cloned());
        }
        for component in components {
            let expected_value = left
                .and_then(|entity| entity.components.get(&component))
                .unwrap_or(&Value::Null);
            let actual_value = right
                .and_then(|entity| entity.components.get(&component))
                .unwrap_or(&Value::Null);
            let mut paths = Vec::new();
            diff_values("", expected_value, actual_value, &mut paths);
            total += paths.len();
            if first.is_none()
                && let Some((field, expected, actual)) = paths.into_iter().next()
            {
                first = Some(FirstDiff {
                    entity_id: id,
                    name: name.clone(),
                    component: component.clone(),
                    field,
                    expected,
                    actual,
                });
            }
        }
    }
    SnapshotDiff { total, first }
}

fn diff_values(
    path: &str,
    expected: &Value,
    actual: &Value,
    out: &mut Vec<(String, Value, Value)>,
) {
    if expected == actual {
        return;
    }
    match (expected, actual) {
        (Value::Object(left), Value::Object(right)) => {
            let mut keys = BTreeSet::new();
            keys.extend(left.keys());
            keys.extend(right.keys());
            for key in keys {
                diff_values(
                    &format!("{path}/{key}"),
                    left.get(key).unwrap_or(&Value::Null),
                    right.get(key).unwrap_or(&Value::Null),
                    out,
                );
            }
        }
        (Value::Array(left), Value::Array(right)) => {
            for index in 0..left.len().max(right.len()) {
                diff_values(
                    &format!("{path}/{index}"),
                    left.get(index).unwrap_or(&Value::Null),
                    right.get(index).unwrap_or(&Value::Null),
                    out,
                );
            }
        }
        _ => out.push((
            path.trim_start_matches('/').to_owned(),
            brief(expected),
            brief(actual),
        )),
    }
}

fn brief(value: &Value) -> Value {
    match value {
        Value::String(text) if text.chars().count() > 96 => {
            Value::String(format!("{}…", text.chars().take(96).collect::<String>()))
        }
        Value::Array(items) if items.len() > 8 => json!([items[0], "…"]),
        Value::Object(map) if map.len() > 8 => {
            let mut short = Map::new();
            if let Some((key, item)) = map.iter().next() {
                short.insert(key.clone(), item.clone());
            }
            short.insert("…".to_owned(), Value::String("more".to_owned()));
            Value::Object(short)
        }
        _ => value.clone(),
    }
}
