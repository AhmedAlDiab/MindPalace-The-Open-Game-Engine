use super::*;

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
}
