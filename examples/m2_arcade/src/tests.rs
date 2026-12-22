use mp_platform::SafeAreaInsets;
use mp_runtime::{GameApp, InputScript, TouchEvent, TouchPhase};
use mp_schema::{Scene, ShapeSdf, Transform};

use crate::StarSweeper;
use crate::components::{Asteroid, GameDirector, Player, Pulse};

mod pools;

fn app() -> GameApp {
    let scene: Scene = serde_json::from_str(include_str!("../scenes/game.scene.json")).unwrap();
    GameApp::from_scene_with_plugin(scene, 0x5eed_cafe, &StarSweeper).unwrap()
}

fn director(app: &GameApp) -> hecs::Ref<'_, GameDirector> {
    let entity = app
        .find_named("director")
        .and_then(|id| app.entity(id))
        .unwrap();
    app.world().world().get::<&GameDirector>(entity).unwrap()
}

#[test]
fn star_sweeper_600_ticks_at_seed_42_matches_the_locked_hash() {
    // `AGENTS.md`, `CONTRIBUTING.md` and the docs quote this number, so the
    // game itself must fail the build when it moves.
    let script: InputScript = serde_json::from_str(include_str!("../test-input.json")).unwrap();
    let scene: Scene = serde_json::from_str(include_str!("../scenes/game.scene.json")).unwrap();
    let mut app = GameApp::from_scene_with_plugin(scene, 42, &StarSweeper).unwrap();
    app.set_input_script(script);
    app.run_ticks(600);
    let snapshot = app.snapshot();
    assert_eq!(snapshot.tick, 600);
    assert_eq!(
        snapshot.state_hash, "ed1947465865795a",
        "Star Sweeper determinism drifted: update AGENTS.md, the docs and the \
         skill pack together if the new hash is intentional"
    );
}

#[test]
fn replay_is_bit_for_bit_deterministic() {
    let script: InputScript = serde_json::from_str(include_str!("../test-input.json")).unwrap();
    let mut first = app();
    let mut second = app();
    first.set_input_script(script.clone());
    second.set_input_script(script);
    for _ in 0..1_800 {
        first.step();
        second.step();
    }
    assert_eq!(
        first.canonical_state_string(),
        second.canonical_state_string()
    );
    assert_eq!(first.snapshot().state_hash, second.snapshot().state_hash);
}

#[test]
fn pulse_has_a_cooldown_and_awards_points_once() {
    let mut app = app();
    app.step();
    let target = place_asteroid_in_range(&mut app);
    app.push_touch_event(TouchEvent {
        pointer_id: 0,
        x: 540.0,
        y: 1100.0,
        phase: TouchPhase::Down,
        timestamp_us: 0,
    });
    app.push_touch_event(TouchEvent {
        pointer_id: 0,
        x: 540.0,
        y: 1100.0,
        phase: TouchPhase::Up,
        timestamp_us: 0,
    });
    app.step();
    assert_eq!(director(&app).score, 25);
    assert!(director(&app).pulse_cooldown > 200);
    assert!(
        !app.world().world().get::<&Asteroid>(target).unwrap().active,
        "the in-range asteroid must be cleared"
    );

    app.push_touch_event(TouchEvent {
        pointer_id: 0,
        x: 540.0,
        y: 1100.0,
        phase: TouchPhase::Down,
        timestamp_us: 0,
    });
    app.push_touch_event(TouchEvent {
        pointer_id: 0,
        x: 540.0,
        y: 1100.0,
        phase: TouchPhase::Up,
        timestamp_us: 0,
    });
    app.step();
    assert_eq!(director(&app).score, 25);
}

fn player_transform(app: &GameApp) -> (f32, f32) {
    let entity = app
        .find_named("player")
        .and_then(|id| app.entity(id))
        .unwrap();
    let transform = app.world().world().get::<&Transform>(entity).unwrap();
    (transform.x, transform.y)
}

fn player_pointers(app: &GameApp) -> (Option<u32>, Option<u32>) {
    let entity = app
        .find_named("player")
        .and_then(|id| app.entity(id))
        .unwrap();
    let player = app.world().world().get::<&Player>(entity).unwrap();
    (player.drag_pointer, player.tap_pointer)
}

/// Activate the first pooled asteroid 100 px above the ship, inside the bomb
/// radius, so a pulse has a deterministic target.
fn place_asteroid_in_range(app: &mut GameApp) -> hecs::Entity {
    let director_entity = app
        .find_named("director")
        .and_then(|id| app.entity(id))
        .unwrap();
    let (first, len) = {
        let director = app
            .world()
            .world()
            .get::<&GameDirector>(director_entity)
            .unwrap();
        (director.asteroid_pool[0], director.asteroid_pool_len)
    };
    assert!(len > 0, "initialize must preallocate the asteroid pool");
    let entity = app.entity(first).unwrap();
    let (px, py) = player_transform(app);
    let world = app.world_mut().world_mut();
    {
        let mut transform = world.get::<&mut Transform>(entity).unwrap();
        transform.x = px;
        transform.y = py - 100.0;
    }
    {
        let mut asteroid = world.get::<&mut Asteroid>(entity).unwrap();
        asteroid.active = true;
        asteroid.hp = 1;
    }
    entity
}

#[test]
fn cancel_and_lifecycle_release_clear_a_lost_up() {
    let mut app = app();
    app.step();
    // Pointer 7 grabs steering but its Up never arrives.
    app.push_touch_event(TouchEvent {
        pointer_id: 7,
        x: 540.0,
        y: 2000.0,
        phase: TouchPhase::Down,
        timestamp_us: 0,
    });
    app.step();
    assert_eq!(player_pointers(&app), (Some(7), Some(7)));

    // A Cancel for the same gesture releases both trackers without pulsing.
    app.push_touch_event(TouchEvent {
        pointer_id: 7,
        x: 540.0,
        y: 2000.0,
        phase: TouchPhase::Cancel,
        timestamp_us: 0,
    });
    app.step();
    assert_eq!(player_pointers(&app), (None, None));
    assert_eq!(director(&app).score, 0, "a cancel is not a tap");

    // A fresh touch steers instead of being read as a second finger.
    app.push_touch_event(TouchEvent {
        pointer_id: 8,
        x: 540.0,
        y: 2000.0,
        phase: TouchPhase::Down,
        timestamp_us: 0,
    });
    app.push_touch_event(TouchEvent {
        pointer_id: 8,
        x: 800.0,
        y: 1980.0,
        phase: TouchPhase::Move,
        timestamp_us: 0,
    });
    app.step();
    assert_eq!(director(&app).score, 0, "steering must not fire a bomb");
    assert!(
        player_transform(&app).0 > 600.0,
        "the ship must steer after a cancel"
    );

    // A lifecycle pause/focus loss clears the pointer with no Cancel at all.
    crate::systems::release_touch_pointers(&mut app);
    app.step();
    assert_eq!(player_pointers(&app), (None, None));
}

#[test]
fn tap_in_steering_zone_pulses_without_teleporting() {
    let mut app = app();
    app.step();
    place_asteroid_in_range(&mut app);
    let (before_x, _) = player_transform(&app);
    app.push_touch_event(TouchEvent {
        pointer_id: 0,
        x: 900.0,
        y: 2000.0,
        phase: TouchPhase::Down,
        timestamp_us: 0,
    });
    app.push_touch_event(TouchEvent {
        pointer_id: 0,
        x: 900.0,
        y: 2000.0,
        phase: TouchPhase::Up,
        timestamp_us: 0,
    });
    app.step();
    assert_eq!(director(&app).score, 25);
    let (after_x, _) = player_transform(&app);
    assert!(
        (after_x - before_x).abs() < 1.0,
        "a quick tap must not steer the ship: {before_x} -> {after_x}"
    );
}

#[test]
fn drag_does_not_pulse() {
    let mut app = app();
    app.step();
    app.push_touch_event(TouchEvent {
        pointer_id: 0,
        x: 540.0,
        y: 2000.0,
        phase: TouchPhase::Down,
        timestamp_us: 0,
    });
    app.push_touch_event(TouchEvent {
        pointer_id: 0,
        x: 800.0,
        y: 1980.0,
        phase: TouchPhase::Move,
        timestamp_us: 0,
    });
    app.step();
    assert_eq!(director(&app).score, 0);
    let (after_x, _) = player_transform(&app);
    assert!(
        after_x > 600.0,
        "drag should steer toward the move target, got {after_x}"
    );
}

#[test]
fn held_tap_does_not_pulse() {
    let mut app = app();
    app.step();
    app.push_touch_event(TouchEvent {
        pointer_id: 0,
        x: 540.0,
        y: 2000.0,
        phase: TouchPhase::Down,
        timestamp_us: 0,
    });
    app.run_ticks(16);
    app.push_touch_event(TouchEvent {
        pointer_id: 0,
        x: 540.0,
        y: 2000.0,
        phase: TouchPhase::Up,
        timestamp_us: 0,
    });
    app.step();
    assert_eq!(director(&app).score, 0);
}

#[test]
fn pulse_stays_inside_canvas() {
    let mut app = app();
    app.step();
    let player = app
        .find_named("player")
        .and_then(|id| app.entity(id))
        .unwrap();
    {
        let mut transform = app
            .world_mut()
            .world_mut()
            .get::<&mut Transform>(player)
            .unwrap();
        transform.x = 0.0;
        transform.y = 2220.0;
    }
    {
        let mut state = app
            .world_mut()
            .world_mut()
            .get::<&mut Player>(player)
            .unwrap();
        state.target_x = 0.0;
        state.target_y = 2220.0;
    }
    app.push_touch_event(TouchEvent {
        pointer_id: 0,
        x: 540.0,
        y: 600.0,
        phase: TouchPhase::Down,
        timestamp_us: 0,
    });
    app.push_touch_event(TouchEvent {
        pointer_id: 0,
        x: 540.0,
        y: 600.0,
        phase: TouchPhase::Up,
        timestamp_us: 0,
    });
    app.step();

    let (pulse_x, pulse_y, initial_scale) = app
        .world()
        .world()
        .query::<(&Pulse, &Transform)>()
        .iter()
        .filter(|(pulse, _)| pulse.active)
        .map(|(_, transform)| (transform.x, transform.y, transform.scale_x))
        .next()
        .expect("pulse active");
    let (canvas_w, canvas_h) = app.canvas_size();
    assert!((320.0..=canvas_w as f32 - 320.0).contains(&pulse_x));
    assert!((320.0..=canvas_h as f32 - 320.0).contains(&pulse_y));
    assert!((initial_scale - 0.25).abs() < 1e-4);

    app.run_ticks(6);
    let (mid_scale, mid_alpha) = app
        .world()
        .world()
        .query::<(&Pulse, &Transform, &ShapeSdf)>()
        .iter()
        .filter(|(pulse, _, _)| pulse.active)
        .map(|(_, transform, shape)| (transform.scale_x, shape.border[3]))
        .next()
        .expect("pulse still active mid-lifetime");
    assert!(mid_scale > initial_scale, "pulse should expand over time");
    assert!(mid_alpha < 0.95, "pulse border should fade over time");

    app.run_ticks(15);
    assert_eq!(
        app.world()
            .world()
            .query::<&Pulse>()
            .iter()
            .filter(|pulse| pulse.active)
            .count(),
        0,
        "pulse should deactivate after 18 ticks"
    );
}

#[test]
fn safe_area_insets_do_not_alter_simulation_hash() {
    let script: InputScript = serde_json::from_str(include_str!("../test-input.json")).unwrap();
    let mut zero = app();
    zero.set_input_script(script.clone());

    let mut notched = app();
    notched.set_safe_area(SafeAreaInsets::new(24, 96, 24, 140));
    notched.set_input_script(script);

    zero.run_ticks(600);
    notched.run_ticks(600);
    assert_eq!(zero.snapshot().state_hash, notched.snapshot().state_hash);
}

#[test]
fn game_over_tap_restarts_run_and_rng() {
    let mut app = app();
    app.step();
    let entity = app
        .find_named("director")
        .and_then(|id| app.entity(id))
        .unwrap();
    {
        let mut state = app
            .world()
            .world()
            .get::<&mut GameDirector>(entity)
            .unwrap();
        state.game_over = true;
        state.hp = 0;
        state.score = 900;
    }
    app.push_touch_event(TouchEvent {
        pointer_id: 0,
        x: 500.0,
        y: 1200.0,
        phase: TouchPhase::Down,
        timestamp_us: 0,
    });
    app.step();
    let state = director(&app);
    assert!(!state.game_over);
    assert_eq!(state.hp, 5);
    assert_eq!(state.score, 0);
    assert_eq!(app.rng().state(), state.initial_rng_state);
}

#[test]
fn clips_are_stereo_48khz_and_finite() {
    use crate::audio::{Clip, generate};

    for clip in [
        Clip::Shot,
        Clip::Impact,
        Clip::Explosion,
        Clip::Pulse,
        Clip::GameOver,
    ] {
        let pcm = generate(clip);
        assert_eq!(pcm.len(), clip.frames() * 2);
        assert!(pcm.iter().all(|sample| sample.is_finite()));
        assert!(pcm.iter().all(|sample| (-1.0..=1.0).contains(sample)));
        assert_eq!(pcm, generate(clip));
    }
}
