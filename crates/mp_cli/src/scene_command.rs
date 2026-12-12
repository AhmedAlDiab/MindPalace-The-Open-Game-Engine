//! `mp scene set` / `mp scene patch`: validated surgical scene edits.
//!
//! Mutations are applied to an in-memory JSON clone, then the candidate is
//! fully validated (`mp_schema::validate_scene` plus asset checks) even for
//! dry runs. Bytes on disk change only through an exclusive same-directory
//! staging file that is flushed, synced, stale-checked and renamed over the
//! destination; failures, dry runs and no-ops preserve the original bytes.
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::CliError;

mod write;

use write::write_atomically;

struct LoadedScene {
    path: PathBuf,
    bytes: Vec<u8>,
    document: Value,
    typed: mp_schema::Scene,
}

pub(crate) fn run_set(
    path: &Path,
    target: &str,
    raw_value: &str,
    dry_run: bool,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    let loaded = load(path)?;
    let value: Value = serde_json::from_str(raw_value)
        .map_err(|error| CliError::validation(format!("invalid JSON value: {error}")))?;
    let tokens = resolve_target(&loaded, target).map_err(CliError::validation)?;
    let mut candidate = loaded.document.clone();
    mp_tools::scene_patch::set_value(&mut candidate, &tokens, value)
        .map_err(CliError::validation)?;
    let pointer = tokens_to_pointer(&tokens);
    finish(
        path,
        &loaded,
        candidate,
        json!({"command": "scene set", "target": target, "pointer": pointer}),
        dry_run,
        json_output,
        verbose,
    )
}

pub(crate) fn run_patch(
    path: &Path,
    raw_patch: &str,
    dry_run: bool,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    let loaded = load(path)?;
    let patch: Value = serde_json::from_str(raw_patch)
        .map_err(|error| CliError::validation(format!("invalid JSON patch: {error}")))?;
    let operations = patch
        .as_array()
        .map(Vec::len)
        .ok_or_else(|| CliError::validation("patch must be a JSON array of operations"))?;
    let mut candidate = loaded.document.clone();
    mp_tools::scene_patch::apply_patch(&mut candidate, &patch).map_err(CliError::validation)?;
    finish(
        path,
        &loaded,
        candidate,
        json!({"command": "scene patch", "operations": operations}),
        dry_run,
        json_output,
        verbose,
    )
}

fn load(path: &Path) -> Result<LoadedScene, CliError> {
    let scene_path = crate::project::resolve_scene(path)?;
    let bytes = std::fs::read(&scene_path).map_err(|error| {
        CliError::asset(format!("could not read {}: {error}", scene_path.display()))
    })?;
    let text = String::from_utf8(bytes.clone()).map_err(|error| {
        CliError::validation(format!("{} is not UTF-8: {error}", scene_path.display()))
    })?;
    let typed = mp_schema::validate_scene(&scene_path.display().to_string(), &text)
        .map_err(|report| CliError::validation_with_report("scene failed validation", report))?;
    let document: Value = serde_json::from_str(&text)
        .map_err(|error| CliError::validation(format!("invalid JSON: {error}")))?;
    Ok(LoadedScene {
        path: scene_path,
        bytes,
        document,
        typed,
    })
}

fn finish(
    _input: &Path,
    loaded: &LoadedScene,
    candidate: Value,
    mut meta: Value,
    dry_run: bool,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    let scene_path = &loaded.path;
    let changed = !mp_tools::scene_patch::values_equal(&loaded.document, &candidate);
    let candidate_text = format!(
        "{}\n",
        serde_json::to_string_pretty(&candidate).expect("scene serialises")
    );
    let typed = mp_schema::validate_scene(&scene_path.display().to_string(), &candidate_text)
        .map_err(|report| {
            CliError::validation_with_report("edited scene failed validation", report)
        })?;
    let assets = mp_tools::validate_scene_assets(&typed, scene_path);
    if !assets.errors.is_empty() {
        return Err(CliError::validation_with_report(
            "edited scene failed asset validation",
            assets,
        ));
    }
    let status = if !changed {
        "unchanged"
    } else if dry_run {
        "dry-run"
    } else {
        "updated"
    };
    if changed && !dry_run {
        write_atomically(scene_path, &loaded.bytes, candidate_text.as_bytes())?;
    }
    meta["ok"] = json!(true);
    meta["file"] = json!(scene_path.display().to_string());
    meta["dry_run"] = json!(dry_run);
    meta["changed"] = json!(changed && !dry_run);
    meta["would_change"] = json!(changed);
    meta["status"] = json!(status);
    if json_output {
        crate::print_json_with(&meta, verbose);
    } else {
        println!("scene {status} {}", scene_path.display());
    }
    Ok(0)
}

/// Resolve a set target to JSON tokens. Forms: `@scene[.field...]` (with
/// `@scene background` aliasing `canvas.background`), bare scene fields such
/// as `canvas.width`, `<name|id|#id>[.field...]`, a JSON pointer, or a
/// space-separated spelling of the dotted forms.
fn resolve_target(loaded: &LoadedScene, target: &str) -> Result<Vec<String>, String> {
    let target = target.trim();
    if target.starts_with('/') {
        return mp_tools::scene_patch::parse_pointer(target);
    }
    let normalized: String = target
        .chars()
        .map(|ch| if ch.is_whitespace() { '.' } else { ch })
        .collect();
    let segments: Vec<String> = normalized
        .split(['.', '/'])
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect();
    if segments.is_empty() {
        return Err("empty scene set target".to_owned());
    }
    if segments[0] == "@scene" {
        let rest = &segments[1..];
        if rest == ["background"] {
            return Ok(vec!["canvas".to_owned(), "background".to_owned()]);
        }
        return Ok(rest.to_vec());
    }
    if let Some(index) = resolve_entity(&loaded.typed, &segments[0])? {
        let mut tokens = vec!["root_entities".to_owned(), index.to_string()];
        if !segments[1..].is_empty() && segments[1] != "components" {
            tokens.push("components".to_owned());
        }
        tokens.extend(segments[1..].iter().cloned());
        return Ok(tokens);
    }
    const SCENE_FIELDS: [&str; 10] = [
        "canvas",
        "name",
        "version",
        "demo_motion",
        "ui",
        "tweens",
        "transitions",
        "particle_emitters",
        "flipbooks",
        "root_entities",
    ];
    if SCENE_FIELDS.contains(&segments[0].as_str()) {
        return Ok(segments);
    }
    Err(format!(
        "no entity named or with id `{}` (and `{}` is not a scene field)",
        segments[0], segments[0]
    ))
}

fn resolve_entity(scene: &mp_schema::Scene, selector: &str) -> Result<Option<usize>, String> {
    let ids = mp_schema::assign_ids(&scene.root_entities);
    if let Some(id_text) = selector.strip_prefix('#') {
        let id: u64 = id_text
            .parse()
            .map_err(|_| format!("invalid entity id `#{id_text}`"))?;
        return Ok(ids.iter().position(|candidate| *candidate == id));
    }
    let named: Vec<usize> = scene
        .root_entities
        .iter()
        .enumerate()
        .filter(|(_, entity)| entity.name.as_deref() == Some(selector))
        .map(|(index, _)| index)
        .collect();
    if named.len() > 1 {
        return Err(format!(
            "entity name `{selector}` is ambiguous ({} matches)",
            named.len()
        ));
    }
    if let Some(index) = named.first() {
        return Ok(Some(*index));
    }
    if let Ok(id) = selector.parse::<u64>() {
        return Ok(ids.iter().position(|candidate| *candidate == id));
    }
    Ok(None)
}

fn tokens_to_pointer(tokens: &[String]) -> String {
    let mut pointer = String::new();
    for token in tokens {
        pointer.push('/');
        pointer.push_str(&token.replace('~', "~0").replace('/', "~1"));
    }
    pointer
}
