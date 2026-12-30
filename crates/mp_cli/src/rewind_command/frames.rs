//! Frame diffing, JSON ceiling fitting, and snapshot rendering helpers for `mp rewind`.

use std::path::{Path, PathBuf};

use mp_render_2d::{HeadlessRenderer, fit_viewport};
use mp_runtime::{GameApp, Snapshot};
use serde_json::{Value, json};

use crate::diagnostic::diff_snapshots;
use crate::{CliError, upload_headless_assets};

use super::MAX_REWIND_JSON_BYTES;

pub(super) fn resolve_watch_id(snapshots: &[(u64, Snapshot)], watch: &str) -> Option<u64> {
    let trimmed = watch.strip_prefix('#').unwrap_or(watch);
    if let Ok(id) = trimmed.parse::<u64>() {
        return Some(id);
    }
    snapshots.iter().find_map(|(_, snap)| {
        snap.entities
            .iter()
            .find(|e| e.name.as_deref() == Some(watch))
            .map(|e| e.id)
    })
}

pub(super) fn build_frames(
    snapshots: &[(u64, Snapshot)],
    watch: Option<&str>,
    watch_id: Option<u64>,
) -> (Vec<Value>, Option<u64>) {
    let mut frames = Vec::with_capacity(snapshots.len());
    let mut first_change_tick: Option<u64> = None;
    let mut prev: Option<Snapshot> = None;
    for (tick, snap) in snapshots {
        let filtered = if watch.is_some() {
            Snapshot {
                state_hash: snap.state_hash.clone(),
                entities: watch_id
                    .map(|id| {
                        snap.entities
                            .iter()
                            .filter(|e| e.id == id)
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default(),
                ..snap.clone()
            }
        } else {
            snap.clone()
        };
        let (total, diff) = if let Some(ref p) = prev {
            let d = diff_snapshots(p, &filtered);
            let items: Vec<Value> = d
                .first
                .into_iter()
                .map(|first| serde_json::to_value(first).unwrap_or(Value::Null))
                .collect();
            (d.total, items)
        } else {
            (0, Vec::new())
        };
        let changed = total > 0;
        if changed && first_change_tick.is_none() {
            first_change_tick = Some(*tick);
        }
        frames.push(json!({
            "tick": *tick, "state_hash": snap.state_hash, "changed": changed, "diff": diff,
        }));
        prev = Some(filtered);
    }
    (frames, first_change_tick)
}

pub(super) fn fit_rewind_json(payload: &mut Value) {
    if serde_json::to_string_pretty(payload).is_ok_and(|s| s.len() <= MAX_REWIND_JSON_BYTES) {
        return;
    }
    if let Some(frames) = payload.get_mut("frames").and_then(Value::as_array_mut) {
        for f in frames.iter_mut() {
            if let Some(d) = f.get_mut("diff").and_then(Value::as_array_mut) {
                d.truncate(4);
            }
        }
        payload["truncated"] = json!(true);
    }
    if serde_json::to_string_pretty(payload).is_ok_and(|s| s.len() > MAX_REWIND_JSON_BYTES)
        && let Some(frames) = payload.get_mut("frames").and_then(Value::as_array_mut)
    {
        for f in frames.iter_mut() {
            if let Some(d) = f.get_mut("diff").and_then(Value::as_array_mut) {
                d.clear();
            }
        }
    }
}

pub(super) fn validate_snap_out(scene_path: &Path, raw: &Path) -> Result<PathBuf, CliError> {
    if raw
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(CliError::asset(format!(
            "--snap-out must not traverse parent directories: {}",
            raw.display()
        )));
    }
    let root = mp_platform::assets::project_root(scene_path);
    let candidate = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        root.join(raw)
    };
    if let Some(parent) = candidate.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| CliError::asset(format!("could not create {}: {e}", parent.display())))?;
    }
    Ok(candidate)
}

pub(super) fn render_snap(app: &mut GameApp, out: &Path) -> Result<(), CliError> {
    let canvas = &app.scene().canvas;
    let (width, height) = (canvas.width.max(1), canvas.height.max(1));
    let mut renderer = HeadlessRenderer::new(width, height)
        .map_err(|e| CliError::toolchain(format!("headless renderer init failed: {e}")))?;
    let _textures = upload_headless_assets(app, &mut renderer)?;
    let viewport = Some(fit_viewport(width, height, width as f32 / height as f32));
    renderer.render(
        app.clear_color(),
        &app.quads(),
        (width, height),
        app.camera_view(),
        viewport,
    );
    let rgba = renderer
        .read_rgba()
        .map_err(|e| CliError::toolchain(format!("headless readback failed: {e}")))?;
    mp_tools::write_png(out, width, height, &rgba)
        .map_err(|e| CliError::asset(format!("could not write {}: {e}", out.display())))
}
