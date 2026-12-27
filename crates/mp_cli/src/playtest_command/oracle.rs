//! Pure outcome & stuck-entity detection helpers for `mp playtest`.

use mp_runtime::replay::Replay;
use mp_runtime::ui::UiTree;
use mp_runtime::{GameApp, SnapshotEntity};
use serde_json::{Value, json};

pub(super) const DEFAULT_THRESHOLD_PX: f64 = 1.0;

pub(super) fn apply_from(app: &mut GameApp, from: Option<&str>) -> Result<(), crate::CliError> {
    let Some(from_arg) = from else {
        return Ok(());
    };
    if let Ok(start_tick) = from_arg.parse::<u64>() {
        if start_tick > mp_runtime::MAX_SIM_TICKS {
            return Err(crate::CliError::validation(format!(
                "--from tick {start_tick} exceeds MAX_SIM_TICKS"
            )));
        }
        app.run_ticks(start_tick);
        return Ok(());
    }
    let text = std::fs::read_to_string(from_arg).map_err(|e| {
        crate::CliError::asset(format!("could not read --from snapshot {from_arg}: {e}"))
    })?;
    let snap: Value = serde_json::from_str(&text).map_err(|e| {
        crate::CliError::validation(format!("invalid --from snapshot {from_arg}: {e}"))
    })?;
    if let Some(entities) = snap.get("entities").and_then(Value::as_array) {
        for ent in entities {
            if let (Some(id), Some(tf)) = (
                ent.get("id").and_then(Value::as_u64),
                ent.get("components").and_then(|c| c.get("Transform")),
            ) && let Ok(mut comp) = app
                .world_mut()
                .get::<&mut mp_schema::Transform>(mp_core::StableId::new(id))
            {
                if let Some(x) = tf.get("x").and_then(Value::as_f64) {
                    comp.x = x as f32;
                }
                if let Some(y) = tf.get("y").and_then(Value::as_f64) {
                    comp.y = y as f32;
                }
                if let Some(r) = tf
                    .get("rot")
                    .or_else(|| tf.get("rotation"))
                    .and_then(Value::as_f64)
                {
                    comp.rot = r as f32;
                }
                if let Some(sx) = tf.get("scale_x").and_then(Value::as_f64) {
                    comp.scale_x = sx as f32;
                }
                if let Some(sy) = tf.get("scale_y").and_then(Value::as_f64) {
                    comp.scale_y = sy as f32;
                }
            }
        }
    }
    Ok(())
}

pub(super) struct TrackedState {
    pub id: u64,
    pub name: Option<String>,
    pub anchor: [f64; 2],
    pub position: [f64; 2],
    pub last_moved_tick: u64,
}

pub(super) fn step_oracle(
    app: &mut GameApp,
    script: Option<mp_runtime::InputScript>,
    ticks: u64,
    stuck_window: u64,
    stuck_threshold_px: f64,
    entity_sel: Option<&str>,
) -> (
    &'static str,
    Option<&'static str>,
    String,
    Option<TrackedState>,
    Option<UiTree>,
) {
    let base_tick = app.tick();
    let mut tracked = init_tracked(&app.snapshot().entities, entity_sel, base_tick);
    let held_intervals = script.as_ref().map(|s| s.held.clone()).unwrap_or_default();
    let has_held = !held_intervals.is_empty();
    let mut held_stuck_ticks = 0u64;
    let (canvas_w, canvas_h) = app.canvas_size();
    let mut replay = Replay::new(app, script);
    let mut ui_probe: Option<UiTree> = None;
    for _step_idx in 1..=ticks {
        replay.step(app);
        let cur_tick = app.tick();
        if let Some((cls, why)) = check_storage_outcome(app) {
            return (cls, None, why, tracked, ui_probe);
        }
        if app.scene().ui.is_some() {
            app.present_headless_ui(&mut ui_probe);
            if let Some(tree) = ui_probe.as_ref()
                && let Some((cls, why)) = check_ui_outcome(tree)
            {
                return (cls, None, why, tracked, ui_probe);
            }
        }
        if let Some(tr) = tracked.as_mut() {
            let active = !has_held
                || held_intervals
                    .iter()
                    .any(|h| cur_tick >= h.start_tick && cur_tick <= h.end_tick);
            let snap = app.snapshot();
            let Some(pos) = snap
                .entities
                .iter()
                .find(|e| e.id == tr.id)
                .and_then(transform_pos)
            else {
                let label = tr
                    .name
                    .as_deref()
                    .map(str::to_owned)
                    .unwrap_or_else(|| tr.id.to_string());
                return (
                    "stuck",
                    Some("unreachable"),
                    format!("tracked entity {label} is missing"),
                    tracked,
                    ui_probe,
                );
            };
            tr.position = pos;
            if pos[0] < 0.0 || pos[1] < 0.0 || pos[0] > canvas_w as f64 || pos[1] > canvas_h as f64
            {
                let label = tr
                    .name
                    .as_deref()
                    .map(str::to_owned)
                    .unwrap_or_else(|| tr.id.to_string());
                return (
                    "stuck",
                    Some("unreachable"),
                    format!("entity {label} left canvas bounds"),
                    tracked,
                    ui_probe,
                );
            }
            if !active {
                tr.anchor = pos;
                tr.last_moved_tick = cur_tick;
                held_stuck_ticks = 0;
                continue;
            }
            let delta = (pos[0] - tr.anchor[0]).hypot(pos[1] - tr.anchor[1]);
            if delta >= stuck_threshold_px {
                tr.anchor = pos;
                tr.last_moved_tick = cur_tick;
                held_stuck_ticks = 0;
            } else {
                held_stuck_ticks += 1;
                if held_stuck_ticks >= stuck_window {
                    let kind = if has_held && delta < 0.05 {
                        "blocked"
                    } else {
                        "no_progress"
                    };
                    let label = tr
                        .name
                        .as_deref()
                        .map(str::to_owned)
                        .unwrap_or_else(|| tr.id.to_string());
                    return (
                        "stuck",
                        Some(kind),
                        format!(
                            "entity {label} moved {delta:.3} px < {stuck_threshold_px:.3} px over {stuck_window} ticks"
                        ),
                        tracked,
                        ui_probe,
                    );
                }
            }
        }
    }
    (
        "running",
        None,
        "completed max ticks".to_owned(),
        tracked,
        ui_probe,
    )
}

pub(super) fn tracked_json(tracked: Option<&TrackedState>, tick: u64) -> Value {
    match tracked {
        Some(tr) => {
            let delta = (tr.position[0] - tr.anchor[0]).hypot(tr.position[1] - tr.anchor[1]);
            json!({
                "id": tr.id,
                "name": tr.name,
                "position": [round3(tr.position[0]), round3(tr.position[1])],
                "delta_px": round3(delta),
                "stuck_ticks": tick.saturating_sub(tr.last_moved_tick),
            })
        }
        None => Value::Null,
    }
}

fn check_storage_outcome(app: &GameApp) -> Option<(&'static str, String)> {
    for key in ["mp_outcome", "game_outcome", "outcome", "state"] {
        let Some(raw) = app.storage().get(key) else {
            continue;
        };
        let Ok(text) = std::str::from_utf8(raw) else {
            continue;
        };
        let lower = text.trim().to_ascii_lowercase();
        let outcome = match lower.as_str() {
            "won" | "win" | "victory" | "cleared" => Some("won"),
            "lost" | "lose" | "defeat" | "game_over" | "gameover" => Some("lost"),
            _ => None,
        };
        if let Some(cls) = outcome {
            return Some((cls, format!("storage:{key}={lower}")));
        }
    }
    None
}

fn check_ui_outcome(tree: &UiTree) -> Option<(&'static str, String)> {
    for slot in tree.widgets().texts() {
        if tree.node_hidden(slot.node) || tree.inside_closed_modal(slot.node) {
            continue;
        }
        let lower = slot.text.as_str().trim().to_ascii_lowercase();
        let outcome = if lower.contains("you win")
            || lower.contains("victory")
            || lower.contains("stage clear")
        {
            Some("won")
        } else if lower.contains("game over")
            || lower.contains("you lose")
            || lower.contains("defeat")
        {
            Some("lost")
        } else {
            None
        };
        if let Some(cls) = outcome {
            let label = tree
                .widgets()
                .name_for_node(slot.node)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("node#{}", slot.node));
            return Some((cls, format!("ui_text:{label}")));
        }
    }
    None
}

fn init_tracked(
    entities: &[SnapshotEntity],
    selector: Option<&str>,
    base_tick: u64,
) -> Option<TrackedState> {
    let chosen = if let Some(sel) = selector {
        let by_id = sel.strip_prefix('#').unwrap_or(sel).parse::<u64>().ok();
        entities.iter().find(|e| {
            by_id == Some(e.id)
                || e.name
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case(sel))
        })
    } else {
        entities
            .iter()
            .find(|e| {
                e.name
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case("player"))
                    && e.components.contains_key("Transform")
            })
            .or_else(|| {
                entities.iter().find(|e| {
                    e.components.contains_key("Transform") && !e.components.contains_key("Camera2D")
                })
            })
    }?;
    let pos = transform_pos(chosen)?;
    Some(TrackedState {
        id: chosen.id,
        name: chosen.name.clone(),
        anchor: pos,
        position: pos,
        last_moved_tick: base_tick,
    })
}

fn transform_pos(entity: &SnapshotEntity) -> Option<[f64; 2]> {
    let tf = entity.components.get("Transform")?;
    Some([tf.get("x")?.as_f64()?, tf.get("y")?.as_f64()?])
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
