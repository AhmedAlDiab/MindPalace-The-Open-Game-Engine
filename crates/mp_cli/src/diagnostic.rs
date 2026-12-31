//! Shared headless timeline, entity selection and compact JSON helpers.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use mp_platform::FsAssetSource;
use mp_runtime::{GameApp, InputScript, Snapshot, SnapshotEntity, replay::Replay};
use serde_json::{Map, Value, json};

use crate::CliError;

pub use crate::diagnostic_json::print_json;
pub use mp_runtime::replay::run_replay;

pub const DEFAULT_DATE: (i32, u32, u32) = (2026, 1, 1);
pub(crate) const MAX_DIAGNOSTIC_TICKS: u64 = 20_000;

#[cfg(test)]
#[path = "diagnostic_tests.rs"]
mod tests;

pub struct RunOptions {
    pub scene_path: PathBuf,
    pub seed: Option<u64>,
    pub input: Option<PathBuf>,
    pub date: Option<String>,
}

/// Load the scene, launch defaults, replay script, and UTC date override for a run.
pub(crate) fn load_run(options: &RunOptions) -> Result<(GameApp, Option<InputScript>), CliError> {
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

pub fn history(options: &RunOptions, end: u64) -> Result<Vec<Snapshot>, CliError> {
    if end > MAX_DIAGNOSTIC_TICKS {
        return Err(CliError::validation(format!(
            "diagnostic tick limit is {MAX_DIAGNOSTIC_TICKS}; requested {end}"
        )));
    }
    let (mut app, script) = load_run(options)?;
    let mut replay = Replay::new(&mut app, script);
    let mut snapshots = Vec::with_capacity(end.saturating_add(1).min(65_536) as usize);
    snapshots.push(app.snapshot());
    for _ in 1..=end {
        replay.step(&mut app);
        snapshots.push(app.snapshot());
    }
    Ok(snapshots)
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
    let mut replay = Replay::new(&mut app, script);
    let mut hashes = Vec::with_capacity(end.saturating_add(1) as usize);
    hashes.push(app.snapshot().state_hash);
    for _ in 1..=end {
        replay.step(&mut app);
        hashes.push(app.snapshot().state_hash);
    }
    Ok(hashes)
}

pub fn read_input_script(path: &Path) -> Result<InputScript, CliError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        CliError::asset(format!(
            "could not read input script {}: {error}",
            path.display()
        ))
    })?;
    serde_json::from_str(&text).map_err(|error| {
        CliError::validation(format!("invalid input script {}: {error}", path.display()))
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

#[derive(Clone, Debug, serde::Serialize)]
pub struct FirstDiff {
    pub entity_id: u64,
    pub name: Option<String>,
    pub component: String,
    pub field: String,
    pub expected: Value,
    pub actual: Value,
}

/// Ordered snapshots need only a linear scan and constant extra space. Indexing
/// an unordered input costs O(n log n) time and O(n) space. First duplicate wins.
fn ordered_entities(
    entities: &[SnapshotEntity],
) -> Box<dyn Iterator<Item = (u64, &SnapshotEntity)> + '_> {
    if entities.windows(2).all(|pair| pair[0].id <= pair[1].id) {
        // A duplicate must skip only that record, not end the merge stream.
        return Box::new(
            entities
                .chunk_by(|a, b| a.id == b.id)
                .map(|group| (group[0].id, &group[0])),
        );
    }
    let mut index: BTreeMap<u64, &SnapshotEntity> = BTreeMap::new();
    for entity in entities {
        index.entry(entity.id).or_insert(entity);
    }
    Box::new(index.into_iter())
}

/// Merge two ordered, unique key streams in O(n + m), including either tail.
fn merge_ordered<K: Ord + Copy, V>(
    left: impl Iterator<Item = (K, V)>,
    right: impl Iterator<Item = (K, V)>,
) -> impl Iterator<Item = (K, Option<V>, Option<V>)> {
    let mut left = left.peekable();
    let mut right = right.peekable();
    std::iter::from_fn(move || {
        let key = match (left.peek(), right.peek()) {
            (Some((a, _)), Some((b, _))) => std::cmp::min(*a, *b),
            (Some((key, _)), None) | (None, Some((key, _))) => *key,
            (None, None) => return None,
        };
        let a = left.next_if(|(k, _)| *k == key).map(|(_, v)| v);
        let b = right.next_if(|(k, _)| *k == key).map(|(_, v)| v);
        Some((key, a, b))
    })
}

pub fn diff_snapshots(expected: &Snapshot, actual: &Snapshot) -> SnapshotDiff {
    let expected = ordered_entities(&expected.entities);
    let actual = ordered_entities(&actual.entities);
    let mut total = 0;
    let mut first = None;
    for (id, left, right) in merge_ordered(expected, actual) {
        let name = right
            .and_then(|entity| entity.name.as_ref())
            .or_else(|| left.and_then(|entity| entity.name.as_ref()));
        let (Some(left), Some(right)) = (left, right) else {
            total += 1;
            if first.is_none() {
                first = Some(FirstDiff {
                    entity_id: id,
                    name: name.cloned(),
                    component: "<entity>".to_owned(),
                    field: "present".to_owned(),
                    expected: json!(left.is_some()),
                    actual: json!(right.is_some()),
                });
            }
            continue;
        };
        if left.name != right.name {
            total += 1;
            if first.is_none() {
                first = Some(FirstDiff {
                    entity_id: id,
                    name: name.cloned(),
                    component: "<entity>".to_owned(),
                    field: "name".to_owned(),
                    expected: json!(left.name),
                    actual: json!(right.name),
                });
            }
        }
        for (component, a, b) in merge_ordered(left.components.iter(), right.components.iter()) {
            let expected_value = a.unwrap_or(&Value::Null);
            let actual_value = b.unwrap_or(&Value::Null);
            let mut paths = Vec::new();
            diff_values("", expected_value, actual_value, &mut paths);
            total += paths.len();
            if first.is_none()
                && let Some((field, expected, actual)) = paths.into_iter().next()
            {
                first = Some(FirstDiff {
                    entity_id: id,
                    name: name.cloned(),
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
