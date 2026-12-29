//! Integration tests for scoped component mutators, `mp_world`/`ecs` aliases,
//! `CollisionWorld::rebuild_from_app`, and bounded `"Custom"` JSON components.

use mp_runtime::prelude::*;
use mp_schema::{MAX_CUSTOM_KEY_BYTES, MAX_CUSTOM_KEYS, validate_scene};
use serde_json::{Map, Value, json};

fn custom_scene_json() -> &'static str {
    r#"{
      "version": 1,
      "name": "custom_demo",
      "canvas": { "width": 1080, "height": 2400 },
      "ui": {
        "root": {
          "type": "stack",
          "direction": "column",
          "children": [
            { "name": "status", "type": "text", "text": "idle" }
          ]
        }
      },
      "root_entities": [
        {
          "id": 1,
          "name": "hero",
          "components": {
            "Transform": { "x": 100.0, "y": 200.0 },
            "Collider2d": { "shape": { "Circle": { "radius": 24.0 } }, "layer": 1, "mask": 1 },
            "Custom": {
              "z": 1,
              "a": "blue",
              "nested": { "hp": 100 }
            }
          }
        }
      ]
    }"#
}

#[test]
fn scoped_component_helpers_avoid_borrow_conflicts() {
    let scene = validate_scene("s.json", custom_scene_json()).expect("valid scene");
    let mut app = GameApp::from_scene(scene, 42).expect("build app");
    let hero = app.find_named("hero").expect("hero exists");

    let old_x = app
        .with_component::<Transform, _>(hero, |t| t.x)
        .expect("transform exists");
    assert_eq!(old_x, 100.0);

    let new_x = app
        .update_component::<Transform, _>(hero, |t| {
            t.x += 50.0;
            t.x
        })
        .expect("mut transform");
    assert_eq!(new_x, 150.0);

    // Immediately call `&mut self` methods with zero borrow conflict.
    let (_spawned_id, _) = app.spawn();
    app.ui_set_label("status", "moved");
    app.step();

    assert_eq!(app.mp_world().len(), 2);
    assert_eq!(app.ecs().len(), 2);
    let e = app.mp_world().entity(hero).expect("entity");
    assert_eq!(app.ecs().get::<&Transform>(e).unwrap().x, 150.0);
    assert_eq!(
        app.mp_world_mut()
            .get::<&Transform>(hero)
            .expect("via mp_world_mut")
            .x,
        150.0
    );
    assert_eq!(
        app.ecs_mut().get::<&Transform>(e).unwrap().x,
        150.0,
        "ecs_mut should point to the same hecs::World"
    );

    let mut collision = CollisionWorld::new();
    collision.rebuild_from_app(&app);
    assert_eq!(collision.len(), 1);
    assert_eq!(collision.entry(0).unwrap().id, hero);
}

#[test]
fn custom_data_hydrates_deterministically_and_cleans_up_on_reload_and_despawn() {
    let scene = validate_scene("s.json", custom_scene_json()).expect("valid scene");
    let mut app = GameApp::from_scene(scene, 42).expect("build app");
    let hero = app.find_named("hero").expect("hero");

    let custom = app.custom_data(hero).expect("custom data present");
    let keys: Vec<&str> = custom.keys().map(String::as_str).collect();
    assert_eq!(keys, vec!["a", "nested", "z"]);
    assert_eq!(custom["a"], json!("blue"));
    assert_eq!(custom["nested"]["hp"], json!(100));

    let snap = app.snapshot();
    let entity_snap = snap
        .entities
        .iter()
        .find(|e| e.id == hero.raw())
        .expect("hero snapshot");
    assert_eq!(entity_snap.components["Custom"]["a"], json!("blue"));

    let reloaded = validate_scene(
        "s.json",
        r#"{
          "version": 1, "name": "custom_demo",
          "canvas": { "width": 1080, "height": 2400 },
          "root_entities": [{ "id": 1, "name": "hero", "components": { "Transform": {} } }]
        }"#,
    )
    .expect("reloaded valid");
    app.reload_scene(reloaded).expect("reload ok");
    assert!(app.custom_data(hero).is_none());

    let with_custom = validate_scene("s.json", custom_scene_json()).expect("valid scene");
    app.reload_scene(with_custom).expect("reload with custom");
    assert!(app.custom_data(hero).is_some());
    assert!(app.despawn(hero));
    assert!(app.custom_data(hero).is_none());
}

#[test]
fn deny_unknown_fields_and_custom_bounds_are_enforced() {
    let typo_json = r#"{
      "version": 1, "name": "typo",
      "canvas": { "width": 100, "height": 100 },
      "root_entities": [{ "id": 1, "components": { "Transfrom": {} } }]
    }"#;
    let err = validate_scene("typo.json", typo_json).unwrap_err();
    assert!(err.errors.iter().any(|e| e.code == "UNKNOWN_FIELD"));

    let wrap_custom = |custom: Value| {
        json!({
            "version": 1,
            "name": "bounds",
            "canvas": { "width": 100, "height": 100 },
            "root_entities": [{ "id": 1, "components": { "Custom": custom } }]
        })
        .to_string()
    };

    // Exactly MAX_CUSTOM_KEYS passes; +1 fails.
    let mut exact = Map::new();
    for i in 0..MAX_CUSTOM_KEYS {
        exact.insert(format!("k{i}"), json!(i));
    }
    assert!(validate_scene("ok.json", &wrap_custom(Value::Object(exact.clone()))).is_ok());
    exact.insert("overflow".to_owned(), json!(1));
    assert!(validate_scene("bad.json", &wrap_custom(Value::Object(exact))).is_err());

    // Empty key and overlong key fail; exact MAX_CUSTOM_KEY_BYTES passes.
    let max_key = "a".repeat(MAX_CUSTOM_KEY_BYTES);
    let over_key = "a".repeat(MAX_CUSTOM_KEY_BYTES + 1);
    assert!(validate_scene("ok.json", &wrap_custom(json!({ max_key: true }))).is_ok());
    assert!(validate_scene("bad.json", &wrap_custom(json!({ "": true }))).is_err());
    assert!(validate_scene("bad.json", &wrap_custom(json!({ over_key: true }))).is_err());

    // Depth 8 passes; depth 9 fails.
    let mut d8 = json!(1);
    for _ in 0..7 {
        d8 = json!({ "n": d8 });
    }
    assert!(validate_scene("ok.json", &wrap_custom(json!({ "root": d8 }))).is_ok());
    let d9 = json!({ "root": { "n": d8 } });
    assert!(validate_scene("bad.json", &wrap_custom(d9)).is_err());
}
