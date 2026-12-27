//! Regression test ensuring debug runner structs fit comfortably inside a
//! 512 KiB thread stack (below Windows' 1 MiB MSVC default debug stack).

use mp_runtime::{GameApp, UiTree, WidgetSet};
use mp_schema::{Canvas, Scene};

fn minimal_scene() -> Scene {
    Scene {
        version: mp_schema::SCENE_VERSION,
        name: "stack_test".to_owned(),
        demo_motion: false,
        canvas: Canvas {
            width: 320,
            height: 240,
            background: [0.0, 0.0, 0.0, 1.0],
        },
        root_entities: Vec::new(),
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
    }
}

#[test]
fn runtime_structs_fit_on_512kib_debug_stack() {
    let app_size = std::mem::size_of::<GameApp>();
    let ui_size = std::mem::size_of::<UiTree>();
    let widget_size = std::mem::size_of::<WidgetSet>();
    eprintln!("sizes: GameApp={app_size} B, UiTree={ui_size} B, WidgetSet={widget_size} B");
    assert!(
        app_size < 64 * 1024,
        "GameApp inline size too large for debug stack: {app_size} B"
    );
    assert!(
        ui_size < 64 * 1024,
        "UiTree inline size too large for debug stack: {ui_size} B"
    );
    assert!(
        widget_size < 16 * 1024,
        "WidgetSet inline size too large for debug stack: {widget_size} B"
    );

    let handle = std::thread::Builder::new()
        .name("mp-stack-512k".into())
        .stack_size(512 * 1024)
        .spawn(|| {
            let mut app = GameApp::from_scene(minimal_scene(), 42).expect("build app");
            let mut ui = UiTree::empty();
            app.sync_ui(&mut Some(UiTree::empty()));
            ui.step(1.0 / 60.0);
            for _ in 0..10 {
                app.step();
            }
        })
        .expect("spawn 512 KiB stack thread");
    handle.join().expect("512 KiB stack thread panicked");
}
