use super::*;
use crate::GameApp;
use mp_schema::{Canvas, SCENE_VERSION, Scene};

fn empty_app() -> GameApp {
    let scene = Scene {
        version: SCENE_VERSION,
        name: "phase".into(),
        demo_motion: false,
        canvas: Canvas {
            width: 320,
            height: 240,
            background: [0.0; 4],
        },
        root_entities: Vec::new(),
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
    };
    GameApp::from_scene(scene, 7).expect("app builds")
}

#[test]
fn phase_transitions_track_previous_ticks_and_noop_repeats() {
    let mut app = empty_app();
    let hash_before = app.snapshot().state_hash;
    assert_eq!(app.phase(), GamePhase::Start);
    assert!(!app.is_playing());
    assert!(!app.set_phase(GamePhase::Start));

    app.step();
    assert_eq!(app.ticks_in_phase(), 1);

    assert!(app.set_phase(GamePhase::Play));
    assert!(app.is_playing());
    assert_eq!(app.previous_phase(), GamePhase::Start);
    assert_eq!(app.ticks_in_phase(), 0);

    app.set_phase(GamePhase::Paused);
    app.step();
    app.step();
    assert_eq!(app.phase(), GamePhase::Paused);
    assert_eq!(app.previous_phase(), GamePhase::Play);
    assert_eq!(app.ticks_in_phase(), 2);

    // Phase state must not alter the canonical simulation hash.
    let mut app2 = empty_app();
    app2.step();
    app2.step();
    app2.step();
    assert_ne!(hash_before, app2.snapshot().state_hash);
    assert_eq!(app.snapshot().state_hash, app2.snapshot().state_hash);
}
