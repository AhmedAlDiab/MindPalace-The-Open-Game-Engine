use std::panic::{AssertUnwindSafe, catch_unwind};

use mp_core::DeterministicRng;
use mp_runtime::ui::{UiTree, prepare_ui, styled_ui_for};
use mp_runtime::{GameApp, InputEvent, TouchEvent, TouchPhase};
use mp_tools::fuzz::{FuzzFault, FuzzFaultKind};

#[derive(Clone, Debug)]
pub(super) struct MonkeyStep {
    pub tick: u64,
    pub back: bool,
    pub events: Vec<InputEvent>,
}

fn ev(tick: u64, x: f32, y: f32, phase: TouchPhase) -> InputEvent {
    InputEvent {
        tick,
        target: None,
        x,
        y,
        phase,
        pointer_id: 0,
        timestamp_us: None,
    }
}

pub(super) fn collect_hit_rects(app: &GameApp, canvas: (u32, u32)) -> Vec<[f32; 4]> {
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

pub(super) fn generate_steps(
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
            let r = rects[(rng.next_u64() as usize) % rects.len()];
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

pub(super) fn run_with_detectors(
    app: &mut GameApp,
    steps: &[MonkeyStep],
    ticks: u64,
    max_modal_stall: u64,
) -> Option<FuzzFault> {
    let mut tree: Option<UiTree> = None;
    app.present_headless_ui(&mut tree);
    let mut modal_stall = 0u64;
    for t in 1..=ticks {
        for s in steps.iter().filter(|s| s.tick == t) {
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
        if catch_unwind(AssertUnwindSafe(|| app.step())).is_err() {
            return Some(FuzzFault {
                kind: FuzzFaultKind::Panic,
                tick: t,
                message: "simulation panicked".into(),
            });
        }
        if let Some(fault) = check_non_finite(app, t) {
            return Some(fault);
        }
        app.present_headless_ui(&mut tree);
        if let Some(tr) = tree.as_ref() {
            modal_stall = if tr.has_open_modal() {
                modal_stall + 1
            } else {
                0
            };
            if modal_stall >= max_modal_stall {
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

fn check_non_finite(app: &GameApp, tick: u64) -> Option<FuzzFault> {
    let cam = app.camera_view();
    if !cam.x.is_finite()
        || !cam.y.is_finite()
        || !cam.zoom.is_finite()
        || !cam.rotation_rad.is_finite()
    {
        return Some(FuzzFault {
            kind: FuzzFaultKind::NanCamera,
            tick,
            message: "non-finite camera view".into(),
        });
    }
    for def in &app.scene().root_entities {
        if let Some(name) = def.name.as_deref()
            && let Some(e) = app.find_named(name)
            && let Some(tr) = app.world_transform(e)
            && (!tr.x.is_finite()
                || !tr.y.is_finite()
                || !tr.rot.is_finite()
                || !tr.scale_x.is_finite()
                || !tr.scale_y.is_finite())
        {
            return Some(FuzzFault {
                kind: FuzzFaultKind::NanTransform,
                tick,
                message: format!("non-finite Transform on entity `{name}`"),
            });
        }
    }
    None
}
