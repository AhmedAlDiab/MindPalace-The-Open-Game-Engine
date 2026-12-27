use super::*;

#[test]
fn cursor_preserves_sparse_and_same_tick_steps() {
    let steps = [(0, false), (2, true), (2, false), (9, true)].map(|(tick, back)| MonkeyStep {
        tick,
        back,
        events: Vec::new(),
    });
    let mut remaining = steps.as_slice();
    assert!(steps_at_tick(&mut remaining, 1).is_empty());
    assert_eq!(remaining.len(), 3);
    let pair = steps_at_tick(&mut remaining, 2);
    assert_eq!(pair.len(), 2);
    assert!(pair[0].back);
    assert!(!pair[1].back);
    for tick in 3..9 {
        assert!(steps_at_tick(&mut remaining, tick).is_empty());
    }
    let last = steps_at_tick(&mut remaining, 9);
    assert_eq!(last.len(), 1);
    assert_eq!(last[0].tick, 9);
    assert!(remaining.is_empty());
    assert!(steps_at_tick(&mut remaining, 10).is_empty());
}

struct PanicPlugin;
impl GamePlugin for PanicPlugin {
    fn register(&self, app: &mut GameApp) {
        app.add_fixed_system(mp_runtime::FixedStage::Update, |app| {
            if app.tick() == 2 {
                panic!("boom");
            }
        });
    }
}

#[test]
fn detector_catches_panic_plugin() {
    let scene = mp_schema::Scene {
        version: 1,
        name: "panic".into(),
        demo_motion: false,
        canvas: mp_schema::Canvas {
            width: 400,
            height: 600,
            background: [0.05, 0.05, 0.08, 1.0],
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
    let mut app = GameApp::from_scene_with_plugin(scene, 1, &PanicPlugin).unwrap();
    let fault = run_with_detectors(&mut app, &[], 10, 300).expect("must catch panic");
    assert_eq!(fault.kind, FuzzFaultKind::Panic);
    assert_eq!(fault.tick, 2);
    assert_eq!(fault.message, "boom");
}

#[test]
fn detector_checks_unnamed_runtime_entities() {
    let scene = serde_json::from_str(
        r#"{"version":1,"name":"fuzz","canvas":{"width":64,"height":64},"root_entities":[]}"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene, 1).unwrap();
    let (id, entity) = app.spawn();
    app.world_mut()
        .world_mut()
        .insert_one(
            entity,
            mp_schema::Transform {
                x: f32::NAN,
                ..Default::default()
            },
        )
        .unwrap();
    let fault = run_with_detectors(&mut app, &[], 1, 300).unwrap();
    assert_eq!(fault.kind, FuzzFaultKind::NanTransform);
    assert!(fault.message.contains(&format!("StableId {}", id.raw())));
}

#[test]
fn summary_formatting_matches_cli_text_output() {
    assert_eq!(
        format_fuzz_summary(None, 0, 50, 7),
        "fuzz ok: 50 ticks, seed 7"
    );
    let fault = FuzzFault {
        kind: FuzzFaultKind::Panic,
        tick: 12,
        message: "boom".into(),
    };
    assert_eq!(
        format_fuzz_summary(Some(&fault), 3, 12, 7),
        "fuzz FAULT [Panic] at tick 12 (3 repro event(s)): boom"
    );
}

#[derive(Default)]
struct BackPanicPlugin;

impl GamePlugin for BackPanicPlugin {
    fn register(&self, app: &mut GameApp) {
        app.add_fixed_system(mp_runtime::FixedStage::Update, |app| {
            if app.back_pressed() {
                panic!("back boom");
            }
        });
    }
}

#[test]
fn fuzz_writes_back_ticks_and_repro_script_reproduces_back_panic() {
    let dir = std::env::temp_dir().join(format!("mp-runner-fuzz-back-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let scene_path = dir.join("scene.json");
    let repro_path = dir.join("repro.json");
    std::fs::write(
        &scene_path,
        r#"{"version":1,"name":"back","canvas":{"width":64,"height":64},"root_entities":[]}"#,
    )
    .unwrap();
    let err = run_fuzz::<BackPanicPlugin>(&[
        "--scene".into(),
        scene_path.display().to_string(),
        "--ticks".into(),
        "80".into(),
        "--seed".into(),
        "42".into(),
        "--repro-out".into(),
        repro_path.display().to_string(),
    ])
    .unwrap_err();
    assert!(format!("{err:?}").contains("fuzz detected"), "{err:?}");
    let script: InputScript =
        serde_json::from_str(&std::fs::read_to_string(&repro_path).unwrap()).unwrap();
    assert!(
        script.held.iter().any(|h| h.action == "cancel"),
        "expected cancel held input in repro"
    );
    let mut app = load_app::<BackPanicPlugin>(&scene_path, 42).unwrap();
    let panicked = catch_unwind(AssertUnwindSafe(|| {
        mp_runtime::replay::run_replay(&mut app, Some(script), 80);
    }))
    .is_err();
    assert!(panicked, "replaying repro.json must reproduce back boom");
    let _ = std::fs::remove_dir_all(&dir);
}
