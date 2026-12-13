use mp_runtime::{prelude::*, ui::UiDiagnostics};

#[test]
fn app_builds_and_steps_on_a_windows_sized_host_stack() {
    std::thread::Builder::new()
        .stack_size(1024 * 1024)
        .spawn(|| {
            let scene = serde_json::from_str(
                r#"{"name":"stack","canvas":{"width":100,"height":100},"root_entities":[]}"#,
            )
            .unwrap();
            let mut app = GameApp::from_scene(scene, 42).unwrap();
            app.step();
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn overflow_is_observable_and_zero_fields_are_omitted() {
    let scene = serde_json::from_str(
        r#"{"name":"overflow","canvas":{"width":100,"height":100},"root_entities":[]}"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    for _ in 0..257 {
        app.tweens_mut().tween(
            StableId(1),
            TweenProperty::Alpha,
            [0.; 4],
            [1.; 4],
            1.,
            Easing::Linear,
        );
    }
    for _ in 0..33 {
        let _ = app.timelines_mut().start(TweenTimeline::new(1).delay(1.));
    }
    assert_eq!((app.dropped_tweens(), app.dropped_timelines()), (1, 1));
    let diag = UiDiagnostics {
        dropped_tweens: app.dropped_tweens(),
        dropped_timelines: app.dropped_timelines(),
        ..Default::default()
    };
    let summary = serde_json::to_value(diag.summary()).unwrap();
    assert_eq!(summary["dropped_tweens"], 1);
    assert_eq!(summary["dropped_timelines"], 1);
    let empty = serde_json::to_value(UiDiagnostics::default().summary()).unwrap();
    assert!(empty.get("dropped_tweens").is_none());
    assert!(empty.get("dropped_timelines").is_none());
}
