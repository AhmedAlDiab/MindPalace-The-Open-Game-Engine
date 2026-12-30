//! Regression tests for plugin boot ordering (`SKY-01`, `SKY-02`) and O(1)
//! `GameApp::ui_widget_name` (`HH-05`).

use std::path::Path;
use std::sync::{Arc, Mutex};

use mp_platform::AssetSource;
use mp_runtime::prelude::*;
use mp_schema::{Canvas, Components, EntityDef, Scene, Transform};

struct MemoryFontSource;

impl AssetSource for MemoryFontSource {
    fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        let name = path.to_string_lossy();
        if name.ends_with("ui.msdf.json") {
            Ok(br#"{"version":1,"image":"ui.msdf.rgba","width":16,"height":16,"size":32.0,"px_range":4.0,"line_height":32.0,"glyphs":{"A":{"x":0,"y":0,"w":8,"h":16,"advance":10.0,"offset_x":0.0,"offset_y":-16.0}}}"#.to_vec())
        } else {
            Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                name.into_owned(),
            ))
        }
    }
}

fn minimal_scene() -> Scene {
    Scene {
        version: 1,
        name: "boot_order".into(),
        demo_motion: false,
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
        canvas: Canvas {
            width: 320,
            height: 240,
            background: [0.0, 0.0, 0.0, 1.0],
        },
        root_entities: vec![EntityDef {
            id: Some(1),
            name: Some("player".into()),
            components: Components {
                transform: Some(Transform::default()),
                ..Components::default()
            },
        }],
    }
}

#[test]
fn register_preloaded_font_and_spawned_entity_survive_scene_load() {
    struct BootPlugin {
        spawned: Arc<Mutex<Option<StableId>>>,
    }

    impl GamePlugin for BootPlugin {
        fn register(&self, app: &mut GameApp) {
            app.load_font("fonts/ui.msdf.json")
                .expect("preload font in register");
            let (id, entity) = app.spawn();
            app.insert_component(entity, Transform::default()).unwrap();
            *self.spawned.lock().unwrap() = Some(id);
        }
    }

    let spawned = Arc::new(Mutex::new(None));
    let plugin = BootPlugin {
        spawned: Arc::clone(&spawned),
    };
    let app = GameApp::from_scene_with_source_and_plugin(
        minimal_scene(),
        42,
        Arc::new(MemoryFontSource),
        "scenes/main.scene.json",
        &plugin,
    )
    .expect("scene boot must not collide on entity id 1");

    assert!(
        app.first_font().is_some(),
        "font preloaded during register() must remain available"
    );
    let spawned_id = spawned.lock().unwrap().expect("register spawned entity");
    assert_ne!(spawned_id, StableId(1));
    assert!(app.entity(StableId(1)).is_some());
    assert!(app.entity(spawned_id).is_some());
}

#[test]
fn ui_widget_name_resolves_click_event_inside_fixed_system() {
    static CLICKED_NAME: Mutex<Option<String>> = Mutex::new(None);

    fn on_update(app: &mut GameApp) {
        for event in app.ui_events() {
            if let WidgetEvent::Click { widget } = *event
                && let Some(name) = app.ui_widget_name(widget)
            {
                *CLICKED_NAME.lock().unwrap() = Some(name.to_owned());
            }
        }
    }

    let mut scene = minimal_scene();
    scene.ui = Some(
        serde_json::from_str(
            r#"{
                "root": {
                    "type": "stack",
                    "direction": "column",
                    "children": [
                        { "type": "text", "name": "lbl_title", "text": "TITLE", "size": 24 },
                        { "type": "button", "name": "btn_start", "label": "PLAY" }
                    ]
                }
            }"#,
        )
        .unwrap(),
    );

    let mut app = GameApp::from_scene(scene, 7).unwrap();
    app.add_fixed_system(FixedStage::Update, on_update);
    assert_eq!(app.ui_widget_name(0), Some("btn_start"));
    assert_eq!(app.ui_widget_name(1), None);

    *CLICKED_NAME.lock().unwrap() = None;
    app.ui_events_mut().push(WidgetEvent::Click { widget: 0 });
    app.step();
    assert_eq!(CLICKED_NAME.lock().unwrap().as_deref(), Some("btn_start"));
}

#[test]
fn stable_id_default_deserializes_with_serde_skip() {
    #[derive(serde::Deserialize, Debug, PartialEq, Eq)]
    struct Record {
        label: String,
        #[serde(skip, default)]
        id: mp_ecs::StableId,
    }
    let parsed: Record = serde_json::from_str(r#"{"label":"ok"}"#).unwrap();
    assert_eq!(parsed.id, mp_ecs::StableId(0));
    assert_eq!(parsed.label, "ok");
}
