//! Regression tests for `R1` (`Collider2d` & `Material2d` snapshot hashing)
//! and `SP5` (distinct per-field non-finite values & `$serialize_error` fallback).

use mp_core::StableId;
use mp_runtime::GameApp;
use mp_schema::{Collider2d, ColliderShape2d, Material2d, Scene};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;

fn scene_with_collider_and_material() -> Scene {
    serde_json::from_str(
        r#"{
  "version": 1,
  "name": "snap_components",
  "canvas": { "width": 200, "height": 200 },
  "root_entities": [
    {
      "id": 7,
      "name": "actor",
      "components": {
        "Transform": { "x": 10.0, "y": 20.0 },
        "Collider2d": { "shape": { "Circle": { "radius": 12.0 } }, "layer": 1, "mask": 255, "is_trigger": false },
        "Material2d": { "shader": "shaders/tint.wgsl", "params": [1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] }
      }
    }
  ]
}"#,
    )
    .expect("valid scene")
}

#[test]
fn collider_and_material_are_hashed_and_track_mutations() {
    let mut app = GameApp::from_scene(scene_with_collider_and_material(), 42).expect("build app");
    let snap0 = app.snapshot();
    let comps0 = &snap0.entities[0].components;
    assert!(
        comps0.contains_key("Collider2d"),
        "Collider2d must be in snapshot"
    );
    assert!(
        comps0.contains_key("Material2d"),
        "Material2d must be in snapshot"
    );

    // Mutate Collider2d.
    let entity = app.entity(StableId(7)).expect("entity 7");
    app.world_mut()
        .world_mut()
        .insert_one(
            entity,
            Collider2d {
                shape: ColliderShape2d::Circle { radius: 12.0 },
                layer: 2,
                mask: 255,
                is_trigger: true,
                offset: [0.0, 0.0],
            },
        )
        .unwrap();
    let snap1 = app.snapshot();
    assert_ne!(
        snap0.state_hash, snap1.state_hash,
        "Collider2d mutation must alter state_hash"
    );

    // Mutate Material2d via set_material_params.
    let mut params = [0.0f32; 16];
    params[0] = 0.25;
    assert!(app.set_material_params(StableId(7), params));
    let snap2 = app.snapshot();
    assert_ne!(
        snap1.state_hash, snap2.state_hash,
        "Material2d mutation must alter state_hash"
    );
    assert_eq!(
        snap2.entities[0].components["Material2d"]["params"][0],
        0.25
    );
}

#[test]
fn distinct_non_finite_floats_and_serialize_errors_stay_distinct() {
    #[derive(Clone, Copy, Debug, Serialize, Deserialize)]
    struct TwoFloats {
        a: f32,
        b: f32,
    }

    let make = |a: f32, b: f32| {
        let mut app = GameApp::from_scene(scene_with_collider_and_material(), 1).unwrap();
        app.register_component::<TwoFloats>("TwoFloats");
        let e = app.entity(StableId(7)).unwrap();
        app.world_mut()
            .world_mut()
            .insert_one(e, TwoFloats { a, b })
            .unwrap();
        app.snapshot()
    };

    let s_pos_inf = make(f32::INFINITY, 0.0);
    let s_neg_inf = make(f32::NEG_INFINITY, 0.0);
    let s_nan_a = make(f32::NAN, 0.0);
    let s_nan_b = make(0.0, f32::NAN);

    assert_eq!(
        s_pos_inf.entities[0].components["TwoFloats"]["a"],
        Value::String("Infinity".into())
    );
    assert_eq!(
        s_neg_inf.entities[0].components["TwoFloats"]["a"],
        Value::String("-Infinity".into())
    );
    assert_eq!(
        s_nan_a.entities[0].components["TwoFloats"]["a"],
        Value::String("NaN".into())
    );
    assert_eq!(
        s_nan_b.entities[0].components["TwoFloats"]["b"],
        Value::String("NaN".into())
    );

    let hashes = [
        s_pos_inf.state_hash.as_str(),
        s_neg_inf.state_hash.as_str(),
        s_nan_a.state_hash.as_str(),
        s_nan_b.state_hash.as_str(),
    ];
    for i in 0..hashes.len() {
        for j in (i + 1)..hashes.len() {
            assert_ne!(hashes[i], hashes[j], "hashes[{i}] == hashes[{j}]");
        }
    }

    #[derive(Deserialize)]
    struct AlwaysFail;
    impl Serialize for AlwaysFail {
        fn serialize<S: Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
            Err(serde::ser::Error::custom("boom"))
        }
    }
    let mut app = GameApp::from_scene(scene_with_collider_and_material(), 1).unwrap();
    app.register_component::<AlwaysFail>("AlwaysFail");
    let e = app.entity(StableId(7)).unwrap();
    app.world_mut()
        .world_mut()
        .insert_one(e, AlwaysFail)
        .unwrap();
    let snap = app.snapshot();
    let err_obj = &snap.entities[0].components["AlwaysFail"]["$serialize_error"];
    assert_eq!(err_obj["error"], "boom");
    assert!(err_obj["type"].as_str().unwrap().contains("AlwaysFail"));

    // Verify Material2d type alias is exercised cleanly.
    let _ = std::mem::size_of::<Material2d>();
}
