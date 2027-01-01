//! Shared host replay routing for simulation and diagnostic timelines.
use crate::{GameApp, InputScript, TouchEvent, ui::UiTree};

/// Hard upper bound on simulated ticks for `mp sim`, `mp snap`, `mp_runner`,
/// and `mp_player` (~4.6 hours at 60 Hz) so unbounded flags cannot hang or
/// overflow tick counters.
pub const MAX_SIM_TICKS: u64 = 1_000_000;

/// Replay.
pub struct Replay {
    script: Option<InputScript>,
    tree: Option<UiTree>,
}

impl Replay {
    /// Create a new instance.
    pub fn new(app: &mut GameApp, script: Option<InputScript>) -> Self {
        if let Some(insets) = script.as_ref().and_then(|script| script.insets) {
            app.set_safe_area(insets);
        }
        let mut tree = None;
        if let Some(script) = &script {
            // The first input targets the initial presentation, not an empty hit map.
            app.present_headless_ui(&mut tree);
            // Apply any tick-0 held actions before the first step() increments tick to 1.
            if !script.held.is_empty() {
                for h in &script.held {
                    if h.start_tick == 0 {
                        app.set_held_action(&h.action, true);
                        if h.action == "cancel" {
                            app.push_back_press();
                        }
                    }
                }
            }
            // Dispatch any tick-0 events before the first step() increments tick to 1.
            let initial_tick = app.tick() == 0;
            let mut events = script
                .events
                .iter()
                .filter(|event| event.tick == 0 && (!event.hover || initial_tick))
                .peekable();
            if events.peek().is_some() {
                app.sync_ui(&mut tree);
                if let Some(t) = &mut tree {
                    let (w, h) = app.canvas_size();
                    t.update([w as f32, h as f32], app.safe_area());
                    t.update_world_pins(app);
                }
                for event in events {
                    if dispatch_non_touch_event(app, event) || dispatch_named_target(app, event) {
                        continue;
                    }
                    let (tx, ty) = resolve_target_coords(app, event);
                    let touch = TouchEvent {
                        pointer_id: event.pointer_id,
                        x: tx,
                        y: ty,
                        phase: event.phase,
                        timestamp_us: event.timestamp_us.unwrap_or(0),
                    };
                    if !tree
                        .as_mut()
                        .is_some_and(|t| t.apply_touch(touch, app.ui_events_mut()))
                    {
                        app.push_replay_event_ref(event);
                    }
                }
            }
        }
        Self { script, tree }
    }

    /// Step.
    pub fn step(&mut self, app: &mut GameApp) {
        let tick = app.tick() + 1;
        if let Some(script) = &self.script {
            if !script.held.is_empty() {
                app.clear_held_actions();
                for h in &script.held {
                    if tick >= h.start_tick && tick <= h.end_tick {
                        app.set_held_action(&h.action, true);
                        if h.action == "cancel" && tick == h.start_tick {
                            app.push_back_press();
                        }
                    }
                }
            }
            let mut events = script
                .events
                .iter()
                .filter(|event| event.tick == tick)
                .peekable();
            if events.peek().is_some() {
                app.sync_ui(&mut self.tree);
                if let Some(tree) = &mut self.tree {
                    let (w, h) = app.canvas_size();
                    tree.update([w as f32, h as f32], app.safe_area());
                    tree.update_world_pins(app);
                }
            }
            for event in events {
                if dispatch_non_touch_event(app, event) || dispatch_named_target(app, event) {
                    continue;
                }
                let (tx, ty) = resolve_target_coords(app, event);
                let touch = TouchEvent {
                    pointer_id: event.pointer_id,
                    x: tx,
                    y: ty,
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
        if self.script.is_some() {
            app.present_headless_ui(&mut self.tree);
        }
    }
}

/// Dispatch cursor-only replay samples without touching gameplay or UI input state.
pub(crate) fn dispatch_hover(app: &mut GameApp, event: &crate::InputEvent) -> bool {
    if !event.hover {
        return false;
    }
    app.on_cursor_move(event.x, event.y);
    true
}

fn dispatch_non_touch_event(app: &mut GameApp, event: &crate::InputEvent) -> bool {
    if dispatch_hover(app, event) {
        return true;
    }
    if let Some(button) = event.button {
        let pad = event.pad.unwrap_or(0);
        let pressed = event
            .pressed
            .unwrap_or(event.phase == crate::TouchPhase::Down);
        app.on_gamepad_connected(pad, true);
        app.on_gamepad_button(pad, button, pressed);
        return true;
    }
    if let Some(axis) = event.axis {
        let pad = event.pad.unwrap_or(0);
        app.on_gamepad_connected(pad, true);
        app.on_gamepad_axis(pad, axis, event.value.unwrap_or(0.0));
        return true;
    }
    if let Some(key) = event.key.as_deref() {
        match event.phase {
            crate::TouchPhase::Down => app.on_key_down(key),
            crate::TouchPhase::Up => app.on_key_up(key),
            _ => {}
        }
        return true;
    }
    false
}

fn dispatch_named_target(app: &mut GameApp, event: &crate::InputEvent) -> bool {
    let Some(name) = event.target_name.as_deref() else {
        return false;
    };
    if app.ui_widget_id(name).is_some() {
        if event.phase == crate::TouchPhase::Down {
            app.click_ui_widget(name);
        }
        return true;
    }
    false
}

fn resolve_target_coords(app: &GameApp, event: &crate::InputEvent) -> (f32, f32) {
    if let Some(name) = event.target_name.as_deref()
        && let Some(id) = app.find_named(name)
        && let Some(tr) = app.world_transform(id)
    {
        return (tr.x, tr.y);
    }
    (event.x, event.y)
}

/// Run replay.
pub fn run_replay(app: &mut GameApp, script: Option<InputScript>, ticks: u64) {
    run(app, script, ticks);
}

/// Preserve the final interactive tree for a shot. Rebuilding from the scene
/// would discard consumed writes and the results of routed touches.
pub fn run_replay_with_ui(
    app: &mut GameApp,
    script: Option<InputScript>,
    ticks: u64,
) -> Option<UiTree> {
    let mut replay = run(app, script, ticks);
    if replay.script.is_none() {
        app.present_headless_ui(&mut replay.tree);
    }
    replay.tree
}

fn run(app: &mut GameApp, script: Option<InputScript>, ticks: u64) -> Replay {
    let mut replay = Replay::new(app, script);
    for _ in 0..ticks {
        replay.step(app);
    }
    replay
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_input_script_round_trips_and_drives_runtime_keys() {
        let json = r#"{"events":[{"tick":1,"phase":"key_down","key":"KeyW"},{"tick":3,"phase":"key_up","key":"KeyW"}]}"#;
        let script: InputScript = serde_json::from_str(json).expect("parse keyboard script");
        let reencoded = script.to_json_pretty().expect("serialize keyboard script");
        let reparsed: InputScript =
            serde_json::from_str(&reencoded).expect("reparse keyboard script");
        assert_eq!(script, reparsed);

        let scene: mp_schema::Scene = serde_json::from_str(
            r#"{"version":1,"name":"kbd","canvas":{"width":64,"height":64},"root_entities":[]}"#,
        )
        .unwrap();
        let mut app = GameApp::from_scene(scene, 1).unwrap();
        let mut replay = Replay::new(&mut app, Some(script));

        replay.step(&mut app); // tick 1: key_down
        assert!(app.is_key_down("KeyW"));

        replay.step(&mut app); // tick 2: held
        assert!(app.is_key_down("KeyW"));

        replay.step(&mut app); // tick 3: key_up
        assert!(!app.is_key_down("KeyW"));
    }

    #[test]
    fn gamepad_input_script_round_trips_and_drives_runtime_gamepad() {
        let json = r#"{"events":[
            {"tick":1,"phase":"gamepad_button","pad":0,"button":"south","pressed":true},
            {"tick":2,"phase":"gamepad_axis","pad":0,"axis":"left_x","value":0.75},
            {"tick":3,"phase":"gamepad_button","pad":0,"button":"south","pressed":false}
        ]}"#;
        let script: InputScript = serde_json::from_str(json).expect("parse gamepad script");
        let reencoded = script.to_json_pretty().expect("serialize gamepad script");
        let reparsed: InputScript =
            serde_json::from_str(&reencoded).expect("reparse gamepad script");
        assert_eq!(script, reparsed);

        let scene: mp_schema::Scene = serde_json::from_str(
            r#"{"version":1,"name":"pad","canvas":{"width":64,"height":64},"root_entities":[]}"#,
        )
        .unwrap();
        let mut app = GameApp::from_scene(scene, 1).unwrap();
        let mut replay = Replay::new(&mut app, Some(script));

        replay.step(&mut app); // tick 1: button down
        assert!(app.is_gamepad_connected(0));
        assert!(app.is_gamepad_button_down(0, crate::gamepad::GamepadButton::South));

        replay.step(&mut app); // tick 2: axis
        assert!(app.gamepad_axis(0, crate::gamepad::GamepadAxis::LeftX) > 0.5);

        replay.step(&mut app); // tick 3: button up
        assert!(!app.is_gamepad_button_down(0, crate::gamepad::GamepadButton::South));
    }
}

#[cfg(test)]
#[path = "replay_tests.rs"]
mod replay_tests;
