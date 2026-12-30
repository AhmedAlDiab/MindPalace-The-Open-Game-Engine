use super::*;
use crate::gamepad::GamepadButton;
use mp_schema::{Canvas, Scene};

fn empty_app() -> GameApp {
    let scene = Scene {
        version: 1,
        name: "action_map".into(),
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
fn bind_rebind_conflicts_and_input_buffering_work_across_devices() {
    let mut map = ActionMap::new();
    assert!(map.bind("jump", InputBinding::Key("Space")));
    assert!(map.bind(
        "jump",
        InputBinding::GamepadButton {
            pad: 0,
            button: GamepadButton::South,
        }
    ));
    assert!(map.bind("left", InputBinding::Key("KeyA")));
    assert!(map.bind("right", InputBinding::Key("KeyD")));
    assert!(map.bind("alt_jump", InputBinding::owned_key("Space")));

    let mut conflicts = [("", ""); 4];
    assert_eq!(map.conflicts_into(&mut conflicts), 1);
    assert_eq!(conflicts[0], ("jump", "alt_jump"));

    assert!(map.rebind("alt_jump", &[InputBinding::Key("KeyK")]));
    let mut conflicts2 = [("", ""); 4];
    assert_eq!(map.conflicts_into(&mut conflicts2), 0);

    let mut app = empty_app();
    app.on_key_down("Space");
    map.update(&app);
    assert!(map.is_pressed("jump"));
    assert!(map.is_just_pressed("jump"));
    assert!(map.buffered_just_pressed("jump", 3));

    app.on_key_up("Space");
    app.step();
    map.update(&app);
    assert!(!map.is_pressed("jump"));
    assert!(!map.is_just_pressed("jump"));
    assert!(map.buffered_just_pressed("jump", 3));

    for _ in 0..5 {
        app.step();
    }
    map.update(&app);
    assert!(!map.buffered_just_pressed("jump", 3));

    app.on_key_down("KeyD");
    map.update(&app);
    assert_eq!(map.axis("left", "right"), 1.0);
    app.on_key_down("KeyA");
    map.update(&app);
    assert_eq!(map.axis("left", "right"), 0.0);
}
