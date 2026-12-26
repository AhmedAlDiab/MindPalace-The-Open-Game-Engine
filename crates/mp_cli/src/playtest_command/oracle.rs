//! Pure outcome & stuck-entity detection helpers for `mp playtest`.

use mp_runtime::replay::Replay;
use mp_runtime::ui::UiTree;
use mp_runtime::{GameApp, SnapshotEntity};
use serde_json::{Value, json};

const MOVE_THRESHOLD_PX: f64 = 1.0;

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
    entity_sel: Option<&str>,
) -> (&'static str, String, Option<TrackedState>, Option<UiTree>) {
    let mut tracked = init_tracked(&app.snapshot().entities, entity_sel);
    let mut replay = Replay::new(app, script);
    let mut ui_probe: Option<UiTree> = None;
    for tick in 1..=ticks {
        replay.step(app);
        if let Some((cls, why)) = check_storage_outcome(app) {
            return (cls, why, tracked, ui_probe);
        }
        if app.scene().ui.is_some() {
            app.present_headless_ui(&mut ui_probe);
            if let Some(tree) = ui_probe.as_ref()
                && let Some((cls, why)) = check_ui_outcome(tree)
            {
                return (cls, why, tracked, ui_probe);
            }
        }
        if let Some(tr) = tracked.as_mut()
            && let Some(pos) = app
                .snapshot()
                .entities
                .iter()
                .find(|e| e.id == tr.id)
                .and_then(transform_pos)
        {
            tr.position = pos;
            if (pos[0] - tr.anchor[0]).hypot(pos[1] - tr.anchor[1]) >= MOVE_THRESHOLD_PX {
                tr.anchor = pos;
                tr.last_moved_tick = tick;
            } else if tick.saturating_sub(tr.last_moved_tick) >= stuck_window {
                let label = tr
                    .name
                    .as_deref()
                    .map(str::to_owned)
                    .unwrap_or_else(|| tr.id.to_string());
                return (
                    "stuck",
                    format!(
                        "entity {label} moved < {MOVE_THRESHOLD_PX:.1} px over {stuck_window} ticks"
                    ),
                    tracked,
                    ui_probe,
                );
            }
        }
    }
    (
        "running",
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

fn init_tracked(entities: &[SnapshotEntity], selector: Option<&str>) -> Option<TrackedState> {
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
        last_moved_tick: 0,
    })
}

fn transform_pos(entity: &SnapshotEntity) -> Option<[f64; 2]> {
    let tf = entity.components.get("Transform")?;
    Some([tf.get("x")?.as_f64()?, tf.get("y")?.as_f64()?])
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
