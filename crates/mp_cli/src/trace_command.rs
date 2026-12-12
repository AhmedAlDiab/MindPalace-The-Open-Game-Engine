//! Compact entity timelines for deterministic simulation debugging.

use std::path::PathBuf;

use serde_json::json;

use crate::CliError;
use crate::diagnostic::{
    DEFAULT_DATE, RunOptions, history, parse_tick_range, print_json, select_entity,
};

pub struct Options {
    pub path: PathBuf,
    pub entity: String,
    pub ticks: String,
    pub seed: Option<u64>,
    pub input: Option<PathBuf>,
    pub date: Option<String>,
    pub json: bool,
    pub verbose: bool,
}

pub fn run(options: Options) -> Result<u8, CliError> {
    let scene_path = crate::project::resolve_scene(&options.path)?;
    let settings = crate::manifest::Manifest::for_input(&options.path)?;
    let seed = mp_tools::launch_defaults::effective_seed(options.seed, settings.sim.as_ref());
    let date = parse_date(options.date.as_deref())?;
    let (start, end) = parse_tick_range(&options.ticks)?;
    let snapshots = history(
        &RunOptions {
            scene_path: scene_path.clone(),
            seed,
            input: options.input,
            date,
        },
        end,
    )?;
    let entity_id = select_entity(&snapshots, &options.entity)?;
    let mut timeline = Vec::new();
    for tick in start..=end {
        let snapshot = &snapshots[tick as usize];
        let entity = snapshot
            .entities
            .iter()
            .find(|entity| entity.id == entity_id);
        timeline.push(json!({
            "tick": tick,
            "state_hash": snapshot.state_hash,
            "components": entity.map(|entity| &entity.components).cloned().unwrap_or_default(),
        }));
    }
    let value = json!({
        "ok": true,
        "scene": scene_path.display().to_string(),
        "entity_id": entity_id,
        "entity": options.entity,
        "ticks": timeline,
    });
    if options.json {
        print_json(value, options.verbose, Some("ticks"), 1900);
    } else {
        println!("entity {} ({})", entity_id, options.entity);
        for item in value["ticks"].as_array().expect("timeline array") {
            println!("tick {} {}", item["tick"], item["components"]);
        }
    }
    Ok(0)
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
