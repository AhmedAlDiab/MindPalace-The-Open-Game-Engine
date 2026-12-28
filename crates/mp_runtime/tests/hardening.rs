use mp_runtime::gestures::GestureRecognizer;
use mp_runtime::{prelude::*, ui::UiDiagnostics};

fn touch(phase: TouchPhase, x: f32) -> TouchEvent {
    TouchEvent {
        pointer_id: 1,
        x,
        y: 0.,
        phase,
        timestamp_us: 0,
    }
}

#[test]
fn clear_and_duplicate_down_end_active_drag_once() {
    for clear in [true, false] {
        let mut recognizer = GestureRecognizer::new(GestureConfig::default());
        recognizer.process(0, &[touch(TouchPhase::Down, 0.)]);
        recognizer.process(1, &[touch(TouchPhase::Move, 100.)]);
        if clear {
            recognizer.clear();
        } else {
            recognizer.process(2, &[touch(TouchPhase::Down, 10.)]);
        }
        let endings: Vec<_> = recognizer
            .events()
            .iter()
            .filter(|e| matches!(e.kind, GestureKind::DragEnd { cancelled: true }))
            .collect();
        assert_eq!(endings.len(), 1);
        assert_eq!(endings[0].end, [100., 0.]);
        recognizer.process(3, &[touch(TouchPhase::Cancel, 10.)]);
        assert!(recognizer.events().is_empty());
    }
}

#[test]
fn collider_overflow_is_visible_without_affecting_state_hash() {
    let scene = serde_json::from_str(
        r#"{"name":"collision","canvas":{"width":100,"height":100},"root_entities":[]}"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    for _ in 0..1025 {
        let (id, _) = app.world_mut().spawn();
        app.world_mut().insert(id, Transform::default()).unwrap();
        app.world_mut()
            .insert(id, Collider2d::new(ColliderShape2d::Circle { radius: 1. }))
            .unwrap();
    }
    let before = app.snapshot().state_hash;
    assert_eq!(app.dropped_colliders(), 1);
    assert_eq!(app.snapshot().state_hash, before);
    let diag = UiDiagnostics {
        dropped_colliders: app.dropped_colliders(),
        ..Default::default()
    };
    let value = serde_json::to_value(diag.summary()).unwrap();
    assert_eq!(value["dropped_colliders"], 1);
    assert!(serde_json::to_vec(&value).unwrap().len() <= 2048);
    assert!(
        serde_json::to_value(UiDiagnostics::default())
            .unwrap()
            .get("dropped_colliders")
            .is_none()
    );
}

#[test]
fn empty_held_is_inactive_and_tick_zero_held_applies_before_step() {
    use mp_runtime::{HeldInput, InputScript, replay::Replay};

    let empty = InputScript {
        held: Vec::new(),
        ..InputScript::default()
    };
    assert!(!empty.is_held_active(0));
    assert!(!empty.is_held_active(1));

    let scene = serde_json::from_str(
        r#"{"name":"tick0","canvas":{"width":100,"height":100},"root_entities":[]}"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene, 7).unwrap();
    let script = InputScript {
        held: vec![HeldInput {
            action: "cancel".to_owned(),
            start_tick: 0,
            end_tick: 0,
            x: None,
            y: None,
        }],
        ..InputScript::default()
    };
    assert!(script.is_held_active(0));
    assert!(!script.is_held_active(1));
    let _replay = Replay::new(&mut app, Some(script));
    assert_eq!(app.tick(), 0);
    assert!(app.is_action_held("cancel"));
    assert!(app.back_pressed());
}
