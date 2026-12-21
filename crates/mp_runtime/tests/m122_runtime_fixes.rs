//! Regression tests for M12.2 runtime fixes (#3 reload_scene ownership,
//! #4 same-frame scene stack requests, #6 GestureConfig validation).

use mp_platform::AssetSource;
use mp_runtime::prelude::*;
use mp_runtime::{BuildError, GestureRecognizer};
use std::{path::Path, sync::Arc};

struct MemScenes;
impl AssetSource for MemScenes {
    fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        let text = match path.to_string_lossy().replace('\\', "/").as_str() {
            "scenes/first.json" => {
                r#"{"version":1,"name":"first","canvas":{"width":100,"height":100},"root_entities":[{"id":1,"name":"first_root","components":{"Transform":{"x":5,"y":5}}}]}"#
            }
            "scenes/second.json" => {
                r#"{"version":1,"name":"second","canvas":{"width":100,"height":100},"root_entities":[{"id":1,"name":"second_root","components":{"Transform":{"x":9,"y":9}}}]}"#
            }
            _ => return Err(std::io::ErrorKind::NotFound.into()),
        };
        Ok(text.as_bytes().to_vec())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct RuntimeTag(u32);

#[test]
fn reload_scene_preserves_runtime_spawned_entities_and_despawns_removed_authored() {
    let initial = serde_json::from_str(
        r#"{"version":1,"name":"base","canvas":{"width":100,"height":100},"root_entities":[
            {"id":1,"name":"a","components":{"Transform":{"x":1,"y":1}}},
            {"id":2,"name":"b","components":{"Transform":{"x":2,"y":2}}}
        ]}"#,
    )
    .unwrap();
    let mut app =
        GameApp::from_scene_with_source(initial, 42, Arc::new(MemScenes), "scenes/main.json")
            .unwrap();

    // Spawn runtime-only entities (both auto-ID and explicit-ID).
    let (runtime_id, _) = app.spawn();
    app.world_mut().insert(runtime_id, RuntimeTag(77)).unwrap();
    let explicit_runtime = StableId(99);
    assert!(app.spawn_with_id(explicit_runtime).is_some());
    app.world_mut()
        .insert(explicit_runtime, RuntimeTag(88))
        .unwrap();

    // First reload: updates A(1), removes B(2), spawns new authored C(4).
    let reload_one = serde_json::from_str(
        r#"{"version":1,"name":"base","canvas":{"width":100,"height":100},"root_entities":[
            {"id":1,"name":"a_updated","components":{"Transform":{"x":10,"y":10}}},
            {"id":4,"name":"c","components":{"Transform":{"x":3,"y":3}}}
        ]}"#,
    )
    .unwrap();
    app.reload_scene(reload_one).unwrap();
    assert!(app.entity(StableId(1)).is_some());
    assert!(
        app.entity(StableId(2)).is_none(),
        "removed authored B(2) must despawn"
    );
    assert!(
        app.entity(StableId(4)).is_some(),
        "new authored C(4) must spawn"
    );
    assert_eq!(
        *app.world().get::<&RuntimeTag>(runtime_id).unwrap(),
        RuntimeTag(77)
    );
    assert_eq!(
        *app.world().get::<&RuntimeTag>(explicit_runtime).unwrap(),
        RuntimeTag(88)
    );

    // Second reload: removes C(4) (which was spawned during first reload) and keeps A(1).
    let reload_two = serde_json::from_str(
        r#"{"version":1,"name":"base","canvas":{"width":100,"height":100},"root_entities":[
            {"id":1,"name":"a_final","components":{"Transform":{"x":11,"y":11}}}
        ]}"#,
    )
    .unwrap();
    app.reload_scene(reload_two).unwrap();
    assert!(app.entity(StableId(1)).is_some());
    assert!(
        app.entity(StableId(4)).is_none(),
        "C(4) spawned during first reload must be tracked in scene_owned and despawned on second reload"
    );
    assert!(app.entity(runtime_id).is_some());
    assert!(app.entity(explicit_runtime).is_some());

    // Push + pop preserves per-scene `scene_owned` sets.
    assert!(app.push_scene("scenes/first.json"));
    app.step();
    assert!(app.pop_scene());
    app.step();
    assert!(app.entity(runtime_id).is_some());

    // Colliding with a live runtime-spawned ID fails atomically without overwriting it.
    let colliding = serde_json::from_str(
        r#"{"version":1,"name":"base","canvas":{"width":100,"height":100},"root_entities":[
            {"id":99,"name":"hijack","components":{"Transform":{"x":0,"y":0}}}
        ]}"#,
    )
    .unwrap();
    assert!(matches!(
        app.reload_scene(colliding),
        Err(BuildError::DuplicateId(99))
    ));
    assert_eq!(
        *app.world().get::<&RuntimeTag>(explicit_runtime).unwrap(),
        RuntimeTag(88)
    );
}

#[test]
fn same_frame_second_stack_request_is_rejected_without_overwriting_first() {
    let base = serde_json::from_str(
        r#"{"version":1,"name":"base","canvas":{"width":100,"height":100},"root_entities":[]}"#,
    )
    .unwrap();
    let mut app =
        GameApp::from_scene_with_source(base, 42, Arc::new(MemScenes), "scenes/main.json").unwrap();

    // Double push_scene in the same frame: second returns false and does not overwrite first.
    assert!(app.push_scene("scenes/first.json"));
    assert!(!app.push_scene("scenes/second.json"));
    assert!(!app.pop_scene());
    app.step();
    assert_eq!(app.scene().name, "first");
    assert_eq!(app.scene_depth(), 2);

    // Same-frame pop_scene + push_scene: second returns false and pop still wins.
    assert!(app.pop_scene());
    assert!(!app.push_scene("scenes/second.json"));
    app.step();
    assert_eq!(app.scene().name, "base");
    assert_eq!(app.scene_depth(), 1);
}

#[test]
fn invalid_gesture_config_is_rejected_and_active_gestures_keep_firing() {
    let bad_new = GestureConfig {
        tap_max_distance: f32::NAN,
        ..Default::default()
    };
    let rec = GestureRecognizer::new(bad_new);
    assert_eq!(rec.config(), GestureConfig::default());

    let scene = serde_json::from_str(
        r#"{"version":1,"name":"gestures","canvas":{"width":200,"height":200},"root_entities":[]}"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene, 1).unwrap();

    let custom = GestureConfig {
        tap_max_ticks: 20,
        tap_max_distance: 18.0,
        drag_start_distance: 10.0,
        swipe_min_distance: 40.0,
        swipe_max_ticks: 30,
        long_press_ticks: 25,
        multi_touch: false,
    };
    assert!(app.set_gesture_config(custom));
    assert_eq!(app.gesture_config(), custom);

    let invalid_cases = [
        GestureConfig {
            tap_max_distance: f32::NAN,
            ..custom
        },
        GestureConfig {
            tap_max_distance: -1.0,
            ..custom
        },
        GestureConfig {
            drag_start_distance: -0.5,
            ..custom
        },
        GestureConfig {
            swipe_min_distance: f32::INFINITY,
            ..custom
        },
        GestureConfig {
            swipe_min_distance: f32::MAX,
            ..custom
        },
        GestureConfig {
            drag_start_distance: f32::NEG_INFINITY,
            ..custom
        },
    ];
    for bad in invalid_cases {
        assert!(!bad.is_valid());
        assert!(!app.set_gesture_config(bad));
        assert_eq!(app.gesture_config(), custom);
    }

    // Active gestures still fire normally under the preserved valid config.
    app.push_touch_event(TouchEvent {
        pointer_id: 1,
        phase: TouchPhase::Down,
        x: 50.0,
        y: 50.0,
        timestamp_us: 0,
    });
    app.step();
    app.push_touch_event(TouchEvent {
        pointer_id: 1,
        phase: TouchPhase::Up,
        x: 52.0,
        y: 51.0,
        timestamp_us: 50_000,
    });
    app.step();
    assert!(
        app.gesture_events()
            .iter()
            .any(|ev| matches!(ev.kind, GestureKind::Tap))
    );
}
