//! Compiled-runner deterministic monkey fuzzer (`game fuzz`).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use mp_core::DeterministicRng;
use mp_runtime::ui::{UiTree, prepare_ui, styled_ui_for};
use mp_runtime::{GameApp, GamePlugin, InputEvent, InputScript, TouchEvent, TouchPhase};
use mp_tools::fuzz::{FuzzFault, FuzzFaultKind, MAX_SHRINK_PROBES, ddmin_shrink};
use serde_json::json;

use crate::host::{Args, RunnerError, load_app, print_json_capped, validate_ticks};

#[derive(Clone, Debug)]
struct MonkeyStep {
    tick: u64,
    back: bool,
    events: Vec<InputEvent>,
}

fn ev(tick: u64, x: f32, y: f32, phase: TouchPhase) -> InputEvent {
    InputEvent {
        hover: false,
        tick,
        target: None,
        target_name: None,
        x,
        y,
        phase,
        pointer_id: 0,
        timestamp_us: None,
        key: None,
        pad: None,
        button: None,
        pressed: None,
        axis: None,
        value: None,
    }
}

pub(crate) fn run_fuzz<G: GamePlugin + Default>(raw: &[String]) -> Result<(), RunnerError> {
    let args = Args::parse("fuzz", raw)?;
    let scene_path = args
        .value("--scene")
        .map(Path::new)
        .or_else(|| args.positional.as_deref().map(Path::new))
        .ok_or_else(|| RunnerError::validation("fuzz requires --scene FILE"))?;
    let ticks = validate_ticks("--ticks", args.number("--ticks", 10_000u64)?)?;
    let seed = args.number("--seed", 42u64)?;
    let max_modal_stall = args.number("--max-modal-stall", 300u64)?;
    let date_text = args.value("--date").unwrap_or("2026-01-01");
    let date = mp_runtime::calendar::parse_utc_date(date_text)
        .ok_or_else(|| RunnerError::validation(format!("invalid --date value: {date_text}")))?;
    let mut app = load_app::<G>(scene_path, seed)?;
    app.set_utc_date_override(Some(date));
    let canvas = app.canvas_size();
    let hit_rects = collect_hit_rects(&app, canvas);
    let steps = generate_steps(seed, ticks, canvas, &hit_rects);
    let fault = run_with_detectors(&mut app, &steps, ticks, max_modal_stall);
    let ticks_run = fault.as_ref().map(|f| f.tick).unwrap_or(ticks);
    let shrunk_events = if let Some(ref f) = fault {
        let prefix: Vec<MonkeyStep> = steps.iter().filter(|s| s.tick <= f.tick).cloned().collect();
        let target_kind = f.kind;
        let shrunk = ddmin_shrink(&prefix, MAX_SHRINK_PROBES, |cand| {
            let Ok(mut probe_app) = load_app::<G>(scene_path, seed) else {
                return false;
            };
            probe_app.set_utc_date_override(Some(date));
            run_with_detectors(&mut probe_app, cand, f.tick, max_modal_stall)
                .is_some_and(|pf| pf.kind == target_kind)
        });
        let held: Vec<mp_runtime::HeldInput> = shrunk
            .iter()
            .filter(|s| s.back)
            .map(|s| mp_runtime::HeldInput {
                start_tick: s.tick,
                end_tick: s.tick,
                action: "cancel".to_owned(),
                x: None,
                y: None,
            })
            .collect();
        let flat: Vec<InputEvent> = shrunk.into_iter().flat_map(|s| s.events).collect();
        if let Some(out) = args.value("--repro-out") {
            let script = InputScript {
                events: flat.clone(),
                held,
                seed: Some(seed),
                date: Some(date_text.to_owned()),
                insets: None,
                ..InputScript::default()
            };
            let text = script
                .to_json_pretty()
                .map_err(|e| RunnerError::validation(e.to_string()))?;
            let out_path = Path::new(out);
            if let Some(parent) = out_path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)
                    .map_err(|e| RunnerError::asset(format!("could not create dir: {e}")))?;
            }
            std::fs::write(out_path, text)
                .map_err(|e| RunnerError::asset(format!("could not write {out}: {e}")))?;
        }
        flat
    } else {
        Vec::new()
    };

    let ok = fault.is_none();
    if args.flag("--json") {
        let mut value = json!({
            "ok": ok,
            "scene": scene_path.display().to_string(),
            "seed": seed,
            "ticks_run": ticks_run,
            "fault": fault,
            "repro_events": shrunk_events,
        });
        if let (false, Some(out)) = (ok, args.value("--repro-out")) {
            value["repro_out"] = json!(out);
        }
        print_json_capped(&value, args.flag("--verbose"));
    } else {
        println!(
            "{}",
            format_fuzz_summary(fault.as_ref(), shrunk_events.len(), ticks_run, seed)
        );
    }
    if ok {
        Ok(())
    } else {
        Err(RunnerError::validation("fuzz detected a simulation fault"))
    }
}

fn collect_hit_rects(app: &GameApp, canvas: (u32, u32)) -> Vec<[f32; 4]> {
    let mut out = Vec::new();
    if let Some((mut tree, _, _)) = styled_ui_for(app) {
        prepare_ui(&mut tree, app, canvas);
        for w in 0..tree.widgets().len() as u16 {
            if let Some(slot) = tree.widgets().slot(w)
                && let Some(r) = tree.effective_rect(slot.node)
            {
                out.push([r.x, r.y, r.width, r.height]);
            }
        }
    }
    out
}

fn generate_steps(
    seed: u64,
    ticks: u64,
    canvas: (u32, u32),
    rects: &[[f32; 4]],
) -> Vec<MonkeyStep> {
    let mut rng = DeterministicRng::new(seed);
    let mut steps = Vec::new();
    let (cw, ch) = (canvas.0.max(1) as f32, canvas.1.max(1) as f32);
    let mut tick = 1u64;
    while tick <= ticks {
        let roll = rng.next_u64() % 4;
        let (x, y) = if !rects.is_empty() && rng.next_u64().is_multiple_of(2) {
            let r = rects[(rng.next_u64() % rects.len() as u64) as usize];
            (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5)
        } else {
            (
                (rng.next_u64() % canvas.0.max(1) as u64) as f32,
                (rng.next_u64() % canvas.1.max(1) as u64) as f32,
            )
        };
        let events = match roll {
            0 => vec![
                ev(tick, x, y, TouchPhase::Down),
                ev(tick.saturating_add(1), x, y, TouchPhase::Up),
            ],
            1 => {
                let (x2, y2) = ((x + 40.0).min(cw - 1.0), (y + 20.0).min(ch - 1.0));
                vec![
                    ev(tick, x, y, TouchPhase::Down),
                    ev(tick.saturating_add(1), x2, y2, TouchPhase::Move),
                    ev(tick.saturating_add(2), x2, y2, TouchPhase::Up),
                ]
            }
            _ => Vec::new(),
        };
        steps.push(MonkeyStep {
            tick,
            back: roll == 2,
            events,
        });
        tick = tick.saturating_add(7);
    }
    steps
}

fn steps_at_tick<'a>(remaining: &mut &'a [MonkeyStep], tick: u64) -> &'a [MonkeyStep] {
    // Generation and ddmin preserve nondecreasing ticks, so matches are contiguous.
    while remaining.first().is_some_and(|s| s.tick < tick) {
        *remaining = &remaining[1..];
    }
    let count = remaining.iter().take_while(|s| s.tick == tick).count();
    let (matching, tail) = remaining.split_at(count);
    *remaining = tail;
    matching
}

fn run_with_detectors(
    app: &mut GameApp,
    steps: &[MonkeyStep],
    ticks: u64,
    max_modal_stall: u64,
) -> Option<FuzzFault> {
    let mut tree: Option<UiTree> = None;
    app.present_headless_ui(&mut tree);
    let mut modal_stall = 0u64;
    let mut remaining = steps;
    for t in 1..=ticks {
        for s in steps_at_tick(&mut remaining, t) {
            if s.back {
                app.push_back_press();
            }
            for e in &s.events {
                let touch = TouchEvent {
                    pointer_id: e.pointer_id,
                    x: e.x,
                    y: e.y,
                    phase: e.phase,
                    timestamp_us: t.saturating_mul(1_000_000) / 60,
                };
                if !tree
                    .as_mut()
                    .is_some_and(|tr| tr.apply_touch(touch, app.ui_events_mut()))
                {
                    app.push_replay_event(e.clone());
                }
            }
        }
        if let Err(payload) = catch_unwind(AssertUnwindSafe(|| app.step())) {
            return Some(FuzzFault {
                kind: FuzzFaultKind::Panic,
                tick: t,
                message: payload
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| payload.downcast_ref::<&str>().copied())
                    .unwrap_or("simulation panicked")
                    .to_owned(),
            });
        }
        let cam = app.camera_view();
        if !cam.x.is_finite()
            || !cam.y.is_finite()
            || !cam.zoom.is_finite()
            || !cam.rotation_rad.is_finite()
        {
            return Some(FuzzFault {
                kind: FuzzFaultKind::NanCamera,
                tick: t,
                message: "non-finite camera view".into(),
            });
        }
        for id in app.world().ids() {
            if let Some(tr) = app.world_transform(id)
                && (!tr.x.is_finite()
                    || !tr.y.is_finite()
                    || !tr.rot.is_finite()
                    || !tr.scale_x.is_finite()
                    || !tr.scale_y.is_finite())
            {
                return Some(FuzzFault {
                    kind: FuzzFaultKind::NanTransform,
                    tick: t,
                    message: app
                        .scene()
                        .root_entities
                        .iter()
                        .filter_map(|def| def.name.as_deref())
                        .find(|name| app.find_named(name) == Some(id))
                        .map_or_else(
                            || format!("non-finite Transform on entity StableId {}", id.raw()),
                            |name| format!("non-finite Transform on `{name}`"),
                        ),
                });
            }
        }
        app.present_headless_ui(&mut tree);
        if let Some(tr) = tree.as_ref() {
            modal_stall = if tr.has_open_modal() {
                modal_stall + 1
            } else {
                0
            };
            if max_modal_stall > 0 && modal_stall >= max_modal_stall {
                return Some(FuzzFault {
                    kind: FuzzFaultKind::StuckModal,
                    tick: t,
                    message: format!("modal stayed open for {modal_stall} consecutive ticks"),
                });
            }
        } else {
            modal_stall = 0;
        }
    }
    None
}

#[cfg(test)]
#[path = "fuzz/tests.rs"]
mod tests;

fn format_fuzz_summary(
    fault: Option<&FuzzFault>,
    repro_len: usize,
    ticks_run: u64,
    seed: u64,
) -> String {
    match fault {
        Some(f) => format!(
            "fuzz FAULT [{:?}] at tick {} ({repro_len} repro event(s)): {}",
            f.kind, f.tick, f.message
        ),
        None => format!("fuzz ok: {ticks_run} ticks, seed {seed}"),
    }
}
