//! `mp map`: a scoped, deterministic project index for agents.
//!
//! Everything is derived from the resolved scene, its asset references and
//! the owning Cargo scope's `src/` trees — never a whole-tree walk. The
//! default JSON caps each list and reports exact omission counts so the
//! payload stays under 2 KB; `--verbose` lifts every cap.
use std::collections::BTreeMap;
use std::path::Path;

use serde_json::json;

use crate::CliError;
use crate::manifest::FeatureMapping;
mod extract;

use extract::{asset_refs, entity_entries, relative_path, rust_index, ui_json, walk_widget};

const DEFAULT_CAP: usize = 4;

pub(crate) fn run(path: &Path, json_output: bool, verbose: bool) -> Result<u8, CliError> {
    let settings = crate::manifest::Manifest::for_input(path)?;
    let scene_path = crate::project::resolve_scene(path)?;
    let scene_bytes = std::fs::read(&scene_path).map_err(|error| {
        CliError::asset(format!("could not read {}: {error}", scene_path.display()))
    })?;
    let scene_rev = crate::scene_command::scene_rev(&scene_bytes);
    let scene = crate::project::load_scene(&scene_path)?;
    let abs_scene = mp_platform::assets::absolute(&scene_path);
    let root = mp_platform::assets::project_root(&abs_scene);
    let scene_rel = relative_path(&root, &abs_scene);
    let scene_dir = scene_rel.rsplit_once('/').map_or("", |(dir, _)| dir);
    let features = settings
        .features
        .cargo_features()?
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let project_name = settings
        .project
        .name
        .clone()
        .or_else(|| settings.game.name.clone())
        .unwrap_or_else(|| scene.name.clone());

    let cap = if verbose { usize::MAX } else { DEFAULT_CAP };
    let entities = entity_entries(&scene);
    let mut ui_entries = Vec::new();
    if let Some(ui) = &scene.ui {
        walk_widget(&ui.root, "$".to_owned(), &mut ui_entries);
    }
    let mut ui_kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for entry in &ui_entries {
        *ui_kinds.entry(entry.kind.as_str()).or_default() += 1;
    }
    let (atlases, fonts, frames) = asset_refs(&scene, scene_dir);
    let rust = rust_index(path);
    let shown_entities = entities.len().min(cap);
    let shown_ui = ui_entries.len().min(cap);
    let shown_frames = frames.len().min(cap);
    let shown_files = rust.files.len().min(cap);

    let report = json!({
        "ok": true,
        "command": "map",
        "project": project_name,
        "scene": scene_rel,
        "scene_rev": scene_rev,
        "canvas": { "width": scene.canvas.width, "height": scene.canvas.height },
        "features": features,
        "has_android": root.join("android").is_dir(),
        "counts": {
            "entities": entities.len(),
            "ui_widgets": ui_entries.len(),
            "asset_frames": frames.len(),
            "rust_files": rust.files.len(),
            "rust_symbols": rust.symbols.len(),
        },
        "omitted": {
            "entities": entities.len() - shown_entities,
            "ui_widgets": ui_entries.len() - shown_ui,
            "asset_frames": frames.len() - shown_frames,
            "rust_files": rust.files.len() - shown_files,
        },
        "entities": entities.iter().take(cap).cloned().collect::<Vec<_>>(),
        "ui": {
            "widgets": ui_entries.len(),
            "kinds": ui_kinds,
            "entries": ui_entries.iter().take(cap).map(ui_json).collect::<Vec<_>>(),
        },
        "assets": {
            "atlases": atlases.iter().take(cap).cloned().collect::<Vec<_>>(),
            "fonts": fonts.iter().take(cap).cloned().collect::<Vec<_>>(),
            "frames": frames.iter().take(cap).cloned().collect::<Vec<_>>(),
            "omitted_atlases": atlases.len().saturating_sub(cap),
            "omitted_fonts": fonts.len().saturating_sub(cap),
        },
        "scene_extras": {
            "tweens": scene.tweens.len(),
            "transitions": scene.transitions.len(),
            "particle_emitters": scene.particle_emitters.len(),
            "flipbooks": scene.flipbooks.len(),
        },
        "rust": {
            "packages": rust.packages,
            "files": rust.files.iter().take(cap).cloned().collect::<Vec<_>>(),
            "symbol_kinds": rust.kinds,
            "symbols": if verbose { rust.symbols.clone() } else { Vec::new() },
        },
    });

    if json_output {
        crate::print_json_with(&report, verbose);
    } else {
        println!("project     {project_name}");
        println!("scene       {}", scene_rel);
        println!("canvas      {}x{}", scene.canvas.width, scene.canvas.height);
        println!("entities    {} ({} shown)", entities.len(), shown_entities);
        println!("ui widgets  {} ({} shown)", ui_entries.len(), shown_ui);
        println!(
            "assets      {} atlases, {} fonts, {} frames",
            atlases.len(),
            fonts.len(),
            frames.len()
        );
        println!(
            "rust        {} packages, {} files, {} symbols",
            report["rust"]["packages"].as_array().map_or(0, Vec::len),
            rust.files.len(),
            rust.symbols.len()
        );
    }
    Ok(0)
}
