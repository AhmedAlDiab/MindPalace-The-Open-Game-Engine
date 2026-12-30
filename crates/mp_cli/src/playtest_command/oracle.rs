//! Pure outcome & stuck-entity detection helpers for `mp playtest`.

use mp_runtime::replay::Replay;
use mp_runtime::ui::UiTree;
use mp_runtime::{GameApp, PlaytestHint, SnapshotEntity};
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
    super::snapshot::restore_snapshot(app, &snap).map_err(crate::CliError::validation)
}

pub(super) struct TrackedState {
    pub id: u64,
    pub name: Option<String>,
    pub anchor: [f64; 2],
    pub position: [f64; 2],
    pub last_moved_tick: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ConsumedInput {
    pub tick: u64,
    pub phase: String,
}

pub(super) struct OracleReport {
    pub outcome: &'static str,
    pub stuck_kind: Option<&'static str>,
    pub reason: String,
    pub stagnation_reason: Option<String>,
    pub last_consumed_input: Option<ConsumedInput>,
    pub tracked: Option<TrackedState>,
    pub ui_probe: Option<UiTree>,
}

pub(super) fn step_oracle(
    app: &mut GameApp,
    script: Option<mp_runtime::InputScript>,
    ticks: u64,
    stuck_window: u64,
    stuck_threshold_px: f64,
    entity_sel: Option<&str>,
    non_spatial: bool,
) -> OracleReport {
    let base_tick = app.tick();
    let (canvas_w, canvas_h) = app.canvas_size();
    let mut tracked = init_tracked(
        app,
        &app.snapshot().entities,
        entity_sel,
        base_tick,
        canvas_w,
        canvas_h,
    );
    let held_intervals = script.as_ref().map(|s| s.held.clone()).unwrap_or_default();
    let has_held = !held_intervals.is_empty();
    let mut held_stuck_ticks = 0u64;
    let mut last_state_hash = app.snapshot().state_hash;
    let mut last_consumed_input: Option<ConsumedInput> = None;
    let mut replay = Replay::new(app, script);
    let mut ui_probe: Option<UiTree> = None;
    for _step_idx in 1..=ticks {
        replay.step(app);
        let cur_tick = app.tick();
        if let Some(ev) = app.touch_events().last() {
            let phase = match ev.phase {
                mp_runtime::TouchPhase::Down => "down",
                mp_runtime::TouchPhase::Move => "move",
                mp_runtime::TouchPhase::Up => "up",
                mp_runtime::TouchPhase::Cancel => "cancel",
            };
            last_consumed_input = Some(ConsumedInput {
                tick: cur_tick,
                phase: phase.to_owned(),
            });
        } else if has_held
            && held_intervals
                .iter()
                .any(|h| cur_tick >= h.start_tick && cur_tick <= h.end_tick)
        {
            last_consumed_input = Some(ConsumedInput {
                tick: cur_tick,
                phase: "held".to_owned(),
            });
        }
        match app.playtest_hint() {
            PlaytestHint::Won => {
                return OracleReport {
                    outcome: "won",
                    stuck_kind: None,
                    reason: "playtest_hint:won".to_owned(),
                    stagnation_reason: None,
                    last_consumed_input,
                    tracked,
                    ui_probe,
                };
            }
            PlaytestHint::Lost => {
                return OracleReport {
                    outcome: "lost",
                    stuck_kind: None,
                    reason: "playtest_hint:lost".to_owned(),
                    stagnation_reason: None,
                    last_consumed_input,
                    tracked,
                    ui_probe,
                };
            }
            PlaytestHint::AwaitingInput | PlaytestHint::Paused => {
                held_stuck_ticks = 0;
                if let Some(tr) = tracked.as_mut() {
                    let snap = app.snapshot();
                    if let Some(pos) = snap
                        .entities
                        .iter()
                        .find(|e| e.id == tr.id)
                        .and_then(transform_pos)
                    {
                        tr.anchor = pos;
                        tr.position = pos;
                        tr.last_moved_tick = cur_tick;
                    }
                }
                continue;
            }
            PlaytestHint::Playing => {}
        }
        if let Some((cls, why)) = check_storage_outcome(app) {
            return OracleReport {
                outcome: cls,
                stuck_kind: None,
                reason: why,
                stagnation_reason: None,
                last_consumed_input,
                tracked,
                ui_probe,
            };
        }
        if app.scene().ui.is_some() {
            app.present_headless_ui(&mut ui_probe);
            if let Some(tree) = ui_probe.as_ref()
                && let Some((cls, why)) = check_ui_outcome(tree)
            {
                return OracleReport {
                    outcome: cls,
                    stuck_kind: None,
                    reason: why,
                    stagnation_reason: None,
                    last_consumed_input,
                    tracked,
                    ui_probe,
                };
            }
        }
        if tracked.is_none() {
            let snap = app.snapshot();
            tracked = init_tracked(
                app,
                &snap.entities,
                entity_sel,
                cur_tick,
                canvas_w,
                canvas_h,
            );
            if tracked.is_none() {
                if let Some(sel) = entity_sel
                    && cur_tick.saturating_sub(base_tick) >= stuck_window
                {
                    let reason =
                        format!("tracked entity `{sel}` was not found within {stuck_window} ticks");
                    return OracleReport {
                        outcome: "stuck",
                        stuck_kind: Some("unreachable"),
                        stagnation_reason: Some(reason.clone()),
                        reason,
                        last_consumed_input,
                        tracked,
                        ui_probe,
                    };
                }
                continue;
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
                let reason = format!("tracked entity {label} is missing");
                return OracleReport {
                    outcome: "stuck",
                    stuck_kind: Some("unreachable"),
                    stagnation_reason: Some(reason.clone()),
                    reason,
                    last_consumed_input,
                    tracked,
                    ui_probe,
                };
            };
            tr.position = pos;
            if super::bounds::is_out_of_bounds(app, pos, canvas_w, canvas_h) {
                let label = tr
                    .name
                    .as_deref()
                    .map(str::to_owned)
                    .unwrap_or_else(|| tr.id.to_string());
                let reason = format!("entity {label} left canvas bounds");
                return OracleReport {
                    outcome: "stuck",
                    stuck_kind: Some("unreachable"),
                    stagnation_reason: Some(reason.clone()),
                    reason,
                    last_consumed_input,
                    tracked,
                    ui_probe,
                };
            }
            if !active {
                tr.anchor = pos;
                tr.last_moved_tick = cur_tick;
                held_stuck_ticks = 0;
                continue;
            }
            if non_spatial {
                let hash = app.snapshot().state_hash;
                if hash != last_state_hash {
                    last_state_hash = hash;
                    held_stuck_ticks = 0;
                } else {
                    held_stuck_ticks += 1;
                    if held_stuck_ticks >= stuck_window {
                        let reason = format!(
                            "non-spatial state_hash unchanged ({hash}) over {stuck_window} ticks"
                        );
                        return OracleReport {
                            outcome: "stuck",
                            stuck_kind: Some("no_progress"),
                            stagnation_reason: Some(reason.clone()),
                            reason,
                            last_consumed_input,
                            tracked,
                            ui_probe,
                        };
                    }
                }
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
                    let reason = format!(
                        "entity {label} moved {delta:.3} px < {stuck_threshold_px:.3} px over {stuck_window} ticks"
                    );
                    return OracleReport {
                        outcome: "stuck",
                        stuck_kind: Some(kind),
                        stagnation_reason: Some(reason.clone()),
                        reason,
                        last_consumed_input,
                        tracked,
                        ui_probe,
                    };
                }
            }
        }
    }
    let (outcome, reason) = match app.playtest_hint() {
        PlaytestHint::AwaitingInput => {
            ("awaiting_input", "playtest_hint:awaiting_input".to_owned())
        }
        PlaytestHint::Paused => ("paused", "playtest_hint:paused".to_owned()),
        _ => {
            let reason = if tracked.is_none() {
                match entity_sel {
                    Some(sel) => format!(
                        "completed max ticks (stuck tracking disabled: target entity `{sel}` not found)"
                    ),
                    None => {
                        "completed max ticks (stuck tracking disabled: no entity with Transform)"
                            .to_owned()
                    }
                }
            } else {
                "completed max ticks".to_owned()
            };
            ("running", reason)
        }
    };
    OracleReport {
        outcome,
        stuck_kind: None,
        reason,
        stagnation_reason: None,
        last_consumed_input,
        tracked,
        ui_probe,
    }
}

pub(super) fn consumed_input_json(input: Option<&ConsumedInput>) -> Value {
    match input {
        Some(ev) => json!({ "tick": ev.tick, "phase": ev.phase }),
        None => Value::Null,
    }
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

fn is_good_default_target(
    app: &GameApp,
    entity: &SnapshotEntity,
    canvas_w: u32,
    canvas_h: u32,
) -> bool {
    if !entity.components.contains_key("Transform") || entity.components.contains_key("Camera2D") {
        return false;
    }
    if !app.is_visible(mp_core::StableId(entity.id)) {
        return false;
    }
    if entity.components.contains_key("TextMsdf")
        && !entity.components.contains_key("SpriteRenderer")
        && !entity.components.contains_key("ShapeSdf")
        && !entity.components.contains_key("Collider2d")
    {
        return false;
    }
    let Some([x, y]) = transform_pos(entity) else {
        return false;
    };
    x >= 0.0 && x <= f64::from(canvas_w) && y >= 0.0 && y <= f64::from(canvas_h)
}

fn init_tracked(
    app: &GameApp,
    entities: &[SnapshotEntity],
    selector: Option<&str>,
    base_tick: u64,
    canvas_w: u32,
    canvas_h: u32,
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
                entities
                    .iter()
                    .find(|e| is_good_default_target(app, e, canvas_w, canvas_h))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn static_player_app() -> GameApp {
        let scene: mp_schema::Scene = serde_json::from_str(
            r#"{"version":1,"name":"pt","canvas":{"width":320,"height":240},"root_entities":[{"id":1,"name":"player","components":{"Transform":{"x":50,"y":50}}}]}"#,
        )
        .unwrap();
        GameApp::from_scene(scene, 1).unwrap()
    }

    #[test]
    fn playtest_hint_reports_lost_and_awaiting_input_cleanly() {
        let mut lost_app = static_player_app();
        lost_app.set_playtest_hint(PlaytestHint::Lost);
        let report = step_oracle(&mut lost_app, None, 10, 3, 1.0, None, false);
        assert_eq!(report.outcome, "lost");
        assert_eq!(report.stuck_kind, None);
        assert_eq!(report.stagnation_reason, None);
        assert_eq!(
            report.tracked.as_ref().and_then(|t| t.name.as_deref()),
            Some("player")
        );

        let mut wait_app = static_player_app();
        wait_app.set_playtest_hint(PlaytestHint::AwaitingInput);
        let script = Some(mp_runtime::InputScript {
            events: vec![mp_runtime::InputEvent {
                tick: 2,
                target: None,
                target_name: None,
                x: 10.0,
                y: 20.0,
                phase: mp_runtime::TouchPhase::Down,
                pointer_id: 0,
                timestamp_us: None,
                key: None,
                pad: None,
                button: None,
                pressed: None,
                axis: None,
                value: None,
            }],
            ..Default::default()
        });
        let report = step_oracle(&mut wait_app, script, 10, 2, 1.0, None, false);
        assert_eq!(report.outcome, "awaiting_input");
        assert_eq!(report.stuck_kind, None);
        assert_eq!(
            report.last_consumed_input,
            Some(ConsumedInput {
                tick: 2,
                phase: "down".to_owned(),
            })
        );
    }

    #[test]
    fn default_tracking_skips_offscreen_font_preload_and_hidden_entities() {
        let scene: mp_schema::Scene = serde_json::from_str(
            r#"{
                "version": 1,
                "name": "preload",
                "canvas": { "width": 320, "height": 240 },
                "root_entities": [
                    {
                        "id": 1,
                        "name": "font_preload",
                        "components": {
                            "Transform": { "x": -1000, "y": -1000 },
                            "TextMsdf": { "font": "fonts/main.msdf.json", "text": "preload" }
                        }
                    },
                    {
                        "id": 2,
                        "name": "hidden_box",
                        "components": {
                            "Transform": { "x": 80, "y": 80 },
                            "ShapeSdf": { "shape": "circle", "size": [16, 16] },
                            "Visible": false
                        }
                    },
                    {
                        "id": 3,
                        "name": "ball",
                        "components": {
                            "Transform": { "x": 120, "y": 100 },
                            "ShapeSdf": { "shape": "circle", "size": [16, 16] }
                        }
                    }
                ]
            }"#,
        )
        .unwrap();
        let mut app = GameApp::from_scene(scene, 1).unwrap();
        let report = step_oracle(&mut app, None, 2, 10, 1.0, None, false);
        assert_eq!(
            report.tracked.as_ref().and_then(|t| t.name.as_deref()),
            Some("ball")
        );
    }
}
