//! Shared host replay routing for simulation and diagnostic timelines.
use crate::{GameApp, InputScript, TouchEvent, ui::UiTree};

/// Hard upper bound on simulated ticks for `mp sim`, `mp snap`, `mp_runner`,
/// and `mp_player` (~4.6 hours at 60 Hz) so unbounded flags cannot hang or
/// overflow tick counters.
pub const MAX_SIM_TICKS: u64 = 1_000_000;

pub struct Replay {
    script: Option<InputScript>,
    tree: Option<UiTree>,
    revision: u64,
}

impl Replay {
    pub fn new(app: &mut GameApp, script: Option<InputScript>) -> Self {
        if let Some(insets) = script.as_ref().and_then(|script| script.insets) {
            app.set_safe_area(insets);
        }
        let tree = script.as_ref().and_then(|_| crate::ui::ui_tree_for(app));
        Self {
            script,
            tree,
            revision: app.scene_revision(),
        }
    }

    pub fn step(&mut self, app: &mut GameApp) {
        if self.script.is_some() && self.revision != app.scene_revision() {
            self.tree = crate::ui::ui_tree_for(app);
            self.revision = app.scene_revision();
        }
        if let Some(tree) = self.tree.as_mut() {
            crate::ui::prepare_ui(tree, app, app.canvas_size());
        }
        let tick = app.tick() + 1;
        if let Some(script) = &self.script {
            for event in script.events.iter().filter(|event| event.tick == tick) {
                let touch = TouchEvent {
                    pointer_id: event.pointer_id,
                    x: event.x,
                    y: event.y,
                    phase: event.phase,
                    timestamp_us: event
                        .timestamp_us
                        .unwrap_or(tick.saturating_mul(1_000_000) / 60),
                };
                if !self
                    .tree
                    .as_mut()
                    .is_some_and(|tree| tree.apply_touch(touch, app.ui_events_mut()))
                {
                    app.push_replay_event_ref(event);
                }
            }
        }
        app.step();
        crate::host_requests::drain_memory_storage(app);
        if let Some(tree) = self.tree.as_mut() {
            tree.step(mp_core::FIXED_TIMESTEP_SECS as f32);
        }
    }
}

pub fn run_replay(app: &mut GameApp, script: Option<InputScript>, ticks: u64) {
    let mut replay = Replay::new(app, script);
    for _ in 0..ticks {
        replay.step(app);
    }
}
