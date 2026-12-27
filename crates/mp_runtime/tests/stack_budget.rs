//! Ensures `UiTree` and `GameApp` construction stay within a 1 MB debug stack.

use mp_platform::SafeAreaInsets;
use mp_runtime::GameApp;
use mp_runtime::ui::UiTree;
use mp_schema::{Canvas, Scene, StackDef, UiDoc, WidgetDef};

#[test]
fn ui_tree_and_game_app_fit_on_1mb_debug_stack() {
    let handle = std::thread::Builder::new()
        .name("stack-1mb".into())
        .stack_size(1024 * 1024)
        .spawn(|| {
            let doc = UiDoc {
                root: WidgetDef::Stack(StackDef::default()),
                theme: None,
            };
            let mut tree = UiTree::from_doc(&doc);
            tree.update([1080.0, 2400.0], SafeAreaInsets::ZERO);

            let scene = Scene {
                version: 1,
                name: "stack_budget".into(),
                demo_motion: false,
                canvas: Canvas {
                    width: 1080,
                    height: 2400,
                    background: [0.0, 0.0, 0.0, 1.0],
                },
                root_entities: Vec::new(),
                ui: Some(doc),
                tweens: Vec::new(),
                transitions: Vec::new(),
                particle_emitters: Vec::new(),
                flipbooks: Vec::new(),
                prefabs: Default::default(),
                instances: Vec::new(),
            };
            let mut app = GameApp::from_scene(scene, 42).expect("GameApp constructs on 1 MB stack");
            app.step();
        })
        .expect("spawn 1 MB stack thread");
    handle.join().expect("1 MB stack thread completed cleanly");
}
