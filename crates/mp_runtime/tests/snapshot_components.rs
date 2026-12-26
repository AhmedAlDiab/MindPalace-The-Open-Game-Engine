//! Regression tests for `R1` (`Collider2d` & `Material2d` snapshot hashing)
//! and `SP5` (distinct per-field non-finite values & `$serialize_error` fallback).

use mp_core::StableId;
use mp_runtime::{FixedStage, GameApp};
use mp_schema::{Collider2d, ColliderShape2d, Material2d, Scene, Transform};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::json;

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

    // Mutate ONLY Collider2d.layer.
    let entity = app.entity(StableId(7)).expect("entity 7");
    let base_collider = Collider2d {
        shape: ColliderShape2d::Circle { radius: 12.0 },
        layer: 1,
        mask: 255,
        is_trigger: false,
        offset: [0.0, 0.0],
    };
    let mut layer_only = base_collider;
    layer_only.layer = 2;
    app.world_mut()
        .world_mut()
        .insert_one(entity, layer_only)
        .unwrap();
    let snap_layer = app.snapshot();
    assert_ne!(
        snap0.state_hash, snap_layer.state_hash,
        "Collider2d.layer-only mutation must alter state_hash"
    );

    // Mutate ONLY Collider2d.mask.
    let mut mask_only = layer_only;
    mask_only.mask = 127;
    app.world_mut()
        .world_mut()
        .insert_one(entity, mask_only)
        .unwrap();
    let snap_mask = app.snapshot();
    assert_ne!(
        snap_layer.state_hash, snap_mask.state_hash,
        "Collider2d.mask-only mutation must alter state_hash"
    );

    // Mutate Material2d via set_material_params.
    let mut params = [0.0f32; 16];
    params[0] = 0.25;
    assert!(app.set_material_params(StableId(7), params));
    let snap_mat = app.snapshot();
    assert_ne!(
        snap_mask.state_hash, snap_mat.state_hash,
        "Material2d.params mutation must alter state_hash"
    );
    assert_eq!(
        snap_mat.entities[0].components["Material2d"]["params"][0],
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
        json!({ "$non_finite": "inf" })
    );
    assert_eq!(
        s_neg_inf.entities[0].components["TwoFloats"]["a"],
        json!({ "$non_finite": "-inf" })
    );
    assert_eq!(
        s_nan_a.entities[0].components["TwoFloats"]["a"],
        json!({ "$non_finite": "nan" })
    );
    assert_eq!(
        s_nan_b.entities[0].components["TwoFloats"]["b"],
        json!({ "$non_finite": "nan" })
    );

    // Literal string "NaN" must not collide with float NaN.
    #[derive(Clone, Debug, Serialize, Deserialize)]
    struct LiteralField {
        a: String,
        b: f32,
    }
    let mut lit_app = GameApp::from_scene(scene_with_collider_and_material(), 1).unwrap();
    lit_app.register_component::<LiteralField>("TwoFloats");
    let e = lit_app.entity(StableId(7)).unwrap();
    lit_app
        .world_mut()
        .world_mut()
        .insert_one(
            e,
            LiteralField {
                a: "NaN".into(),
                b: 0.0,
            },
        )
        .unwrap();
    assert_ne!(s_nan_a.state_hash, lit_app.snapshot().state_hash);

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

#[test]
fn locked_600_tick_collider_material_scene_hash_is_compiler_and_profile_invariant() {
    fn step_scene(app: &mut GameApp) {
        let tick = app.tick();
        let Some(entity) = app.entity(StableId(7)) else {
            return;
        };
        if let Ok(mut tr) = app.world_mut().world_mut().get::<&mut Transform>(entity) {
            let angle = (tick as f32) * 0.05;
            let (s, c) = mp_core::sin_cos_rad(angle);
            tr.x += c * 0.5;
            tr.y += s * 0.25;
        }
        if tick.is_multiple_of(100)
            && let Ok(mut col) = app.world_mut().world_mut().get::<&mut Collider2d>(entity)
        {
            col.layer = if col.layer == 1 { 2 } else { 1 };
            col.mask ^= 0x04;
        }
        if tick.is_multiple_of(50) {
            let mut params = [0.0f32; 16];
            params[0] = (tick % 600) as f32 / 600.0;
            params[3] = 1.0;
            let _ = app.set_material_params(StableId(7), params);
        }
    }

    let mut app = GameApp::from_scene(scene_with_collider_and_material(), 42).expect("build app");
    app.add_fixed_system(FixedStage::Update, step_scene);
    app.run_ticks(600);
    let actual = app.snapshot().state_hash;
    assert_eq!(
        actual, "9e9b590658d43904",
        "locked 600-tick Collider2d+Material2d scene state_hash diverged"
    );
}
