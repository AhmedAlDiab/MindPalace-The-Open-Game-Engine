use super::*;
use crate::particles::EmitterSpec;

fn test_scene() -> mp_schema::Scene {
    serde_json::from_str(
        r#"{
            "version": 1,
            "name": "entity_ops",
            "canvas": { "width": 320, "height": 240 },
            "root_entities": [
                {
                    "id": 1,
                    "name": "hero",
                    "components": {
                        "Transform": { "x": 10, "y": 20 }
                    }
                }
            ],
            "prefabs": {
                "dot": {
                    "components": {
                        "Transform": { "x": 0, "y": 0 },
                        "ShapeSdf": { "shape": "circle", "size": [10, 10] }
                    }
                }
            },
            "ui": {
                "root": {
                    "type": "stack",
                    "children": [
                        { "type": "button", "name": "start_btn", "label": "Play" }
                    ]
                }
            }
        }"#,
    )
    .unwrap()
}

#[test]
fn spawn_named_registers_entity_for_find_named() {
    let mut app = GameApp::from_scene(test_scene(), 1).unwrap();
    let id = app.spawn_named("sidekick");
    assert_eq!(app.find_named("sidekick"), Some(id));
    assert_eq!(app.find_named("missing"), None);
}

#[test]
fn entity_ops_expose_particles_visibility_components_widgets_prefabs_and_headless() {
    let mut app = GameApp::from_scene(test_scene(), 7).unwrap();
    let hero = app.find_named("hero").unwrap();

    // particles / particles_mut
    let before = app.particles().alive();
    app.particles_mut()
        .emit(&EmitterSpec::default(), [0.0, 0.0], 4);
    assert!(app.particles().alive() >= before);

    // set_visible on missing Visible + is_visible + missing entity
    assert!(app.is_visible(hero));
    assert!(app.set_visible(hero, false));
    assert!(!app.is_visible(hero));
    assert!(app.set_visible(hero, true));
    assert!(app.is_visible(hero));
    assert!(!app.set_visible(StableId(999_999), false));
    assert!(app.is_visible(StableId(999_999)));

    // set_component / set_text
    assert!(app.set_component(
        hero,
        mp_schema::Transform {
            x: 42.0,
            y: 24.0,
            ..Default::default()
        }
    ));
    assert_eq!(
        app.with_component::<mp_schema::Transform, _>(hero, |t| (t.x, t.y)),
        Some((42.0, 24.0))
    );
    assert!(!app.set_component(StableId(999_999), mp_schema::Visible(true)));
    assert!(!app.set_text(hero, "nope"));
    assert!(app.set_component(
        hero,
        mp_schema::TextMsdf {
            font: "fonts/test.msdf.json".to_owned(),
            text: "old".to_owned(),
            size: 16.0,
            color: [1.0; 4],
            z_layer: 0.0,
            max_width: None,
            align: mp_schema::TextAlign::Left,
            dynamic: false,
        },
    ));
    assert!(app.set_text(hero, "new"));
    assert_eq!(
        app.with_component::<mp_schema::TextMsdf, _>(hero, |t| t.text.clone()),
        Some("new".to_owned())
    );

    // ui_widget_id complements ui_widget_name
    let btn_id = app.ui_widget_id("start_btn").expect("start_btn slot");
    assert_eq!(app.ui_widget_name(btn_id), Some("start_btn"));
    assert_eq!(app.ui_widget_id("missing_btn"), None);

    // spawn_prefab valid + errors
    let spawned = app.spawn_prefab("dot", 12.0, 34.0).expect("valid prefab");
    assert_eq!(
        app.with_component::<mp_schema::Transform, _>(spawned, |t| (t.x, t.y)),
        Some((12.0, 34.0))
    );
    assert!(
        app.spawn_prefab("nope", 0.0, 0.0)
            .unwrap_err()
            .contains("unknown prefab")
    );
    assert!(app.spawn_prefab("dot", f32::NAN, 0.0).is_err());

    // is_headless / set_headless is hash-neutral
    assert!(!app.is_headless());
    let h0 = app.snapshot().state_hash;
    app.set_headless(true);
    assert!(app.is_headless());
    let h1 = app.snapshot().state_hash;
    assert_eq!(h0, h1);
}

#[test]
fn snapshot_round_trips_large_array_component_and_visible_only_dump_filters_hidden() {
    #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
    struct GridBlob {
        #[serde(with = "mp_core::serde_array")]
        cells: [u8; 224],
    }

    let mut app = GameApp::from_scene(test_scene(), 7).unwrap();
    app.register_component::<GridBlob>("GridBlob");
    let hero = app.find_named("hero").unwrap();
    let mut cells = [0u8; 224];
    cells[0] = 42;
    cells[223] = 99;
    assert!(app.set_component(hero, GridBlob { cells }));
    let snap = app.snapshot();
    let ent = snap.entities.iter().find(|e| e.id == hero.raw()).unwrap();
    let blob_val = ent
        .components
        .get("GridBlob")
        .expect("GridBlob in snapshot");
    let round_tripped: GridBlob = serde_json::from_value(blob_val.clone()).unwrap();
    assert_eq!(round_tripped.cells[0], 42);
    assert_eq!(round_tripped.cells[223], 99);

    assert!(app.set_visible(hero, false));
    let dump_all: serde_json::Value = serde_json::from_str(&app.dump_state_string(false)).unwrap();
    let all_entities = dump_all["entities"].as_array().unwrap();
    assert!(
        all_entities
            .iter()
            .any(|e| e["id"] == hero.raw() && e["components"]["Visible"] == false)
    );
    let dump_vis: serde_json::Value = serde_json::from_str(&app.dump_state_string(true)).unwrap();
    let vis_entities = dump_vis["entities"].as_array().unwrap();
    assert!(!vis_entities.iter().any(|e| e["id"] == hero.raw()));
}

#[test]
fn copy_touches_into_and_entity_group_visibility() {
    let mut app = GameApp::from_scene(test_scene(), 7).unwrap();
    let hero = app.find_named("hero").unwrap();
    let mut out = [TouchEvent {
        pointer_id: 0,
        x: 0.0,
        y: 0.0,
        phase: crate::TouchPhase::Cancel,
        timestamp_us: 0,
    }; 4];
    assert_eq!(app.copy_touches_into(&mut out), 0);

    let g = EntityGroup(3);
    assert!(app.set_entity_group(hero, g));
    let mut ids = [StableId(0); 4];
    assert_eq!(app.entities_in_group_into(g, &mut ids), 1);
    assert_eq!(ids[0], hero);
    assert_eq!(app.entities_in_group_into(EntityGroup(9), &mut ids), 0);

    assert_eq!(app.set_group_visible(g, false), 1);
    assert!(!app.is_visible(hero));
    assert_eq!(app.set_group_visible(g, true), 1);
    assert!(app.is_visible(hero));
}
