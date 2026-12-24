//! Runtime ownership, validation and active-only asset resolution.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use mp_core::StableId;
use mp_platform::AssetSource;
use mp_runtime::GameApp;
use mp_schema::{Collider2d, Scene, ScreenSpace, ShapeSdf, Transform, validate_scene};
use serde_json::{Value, json};

fn prefab_scene() -> Scene {
    validate_scene(
        "spawn.json",
        r#"{
            "name":"spawn", "canvas":{"width":200,"height":400},
            "root_entities":[{"id":7,"name":"authored"}],
            "prefabs":{
                "ball":{"components":{
                    "Transform":{"x":30,"y":40,"rot":0.5,"scale_x":2,"scale_y":-3},
                    "ShapeSdf":{"shape":"circle","size":[8,8]},
                    "Collider2d":{"shape":{"Circle":{"radius":4}}},
                    "ScreenSpace":{}
                }},
                "empty":{"components":{}},
                "camera":{"components":{"Camera2D":{}}},
                "child":{"components":{"Parent":{"entity":7}}},
                "sprite":{"components":{"SpriteRenderer":{"atlas":"a.json","frame":"idle"}}},
                "bad_frame":{"components":{"SpriteRenderer":{"atlas":"a.json","frame":"missing"}}},
                "bad_rect":{"components":{"SpriteRenderer":{"atlas":"a.json","frame":"outside"}}},
                "panel":{"components":{"NineSlice":{"atlas":"a.json","frame":"idle","border":[1,1,1,1]}}},
                "wide":{"components":{"NineSlice":{"atlas":"a.json","frame":"idle","border":[3,1,3,1]}}},
                "tall":{"components":{"NineSlice":{"atlas":"a.json","frame":"idle","border":[1,3,1,3]}}},
                "edge":{"components":{"NineSlice":{"atlas":"a.json","frame":"idle","border":[2,2,2.005,2.005]}}},
                "spaced":{"components":{"TextMsdf":{"font":"font.json","text":"h i\nh"}}},
                "label":{"components":{"TextMsdf":{"font":"font.json","text":"hi"}}}
            }
        }"#,
    )
    .expect("valid prefab scene")
}

#[test]
fn spawned_copies_are_independent_and_survive_scene_reload() {
    let scene = prefab_scene();
    let mut app = GameApp::from_scene(scene.clone(), 42).unwrap();
    let first = app.try_spawn_prefab("ball", -4.0, 5.0).unwrap();
    assert_eq!(first, StableId(8));
    assert!(app.world().has::<ScreenSpace>(first));
    assert!(app.world().has::<Collider2d>(first));
    app.world().get::<&mut ShapeSdf>(first).unwrap().fill[3] = 0.0;
    app.world().get::<&mut Transform>(first).unwrap().rot = 1.0;
    let second = app.try_spawn_prefab("ball", 6.0, 7.0).unwrap();
    assert_eq!(second, StableId(9));
    assert_eq!(app.scene(), &scene);
    assert_eq!(app.world().get::<&ShapeSdf>(second).unwrap().fill[3], 1.0);
    {
        let tr = app.world().get::<&Transform>(second).unwrap();
        assert_eq!((tr.x, tr.y, tr.rot), (6., 7., 0.5));
        assert_eq!((tr.scale_x, tr.scale_y), (2., -3.));
    }
    let mut replacement = scene;
    replacement.prefabs.clear();
    replacement.root_entities[0].id = Some(8);
    assert!(app.reload_scene(replacement.clone()).is_err());
    replacement.root_entities.clear();
    app.reload_scene(replacement).unwrap();
    assert!(app.entity(StableId(7)).is_none());
    assert_eq!(app.world().get::<&Transform>(first).unwrap().rot, 1.0);
    assert!(app.entity(second).is_some());
    assert!(app.try_spawn_prefab("ball", 0., 0.).is_none());
}

#[test]
fn invalid_templates_and_coordinates_leave_world_and_cursor_untouched() {
    let mut scene = prefab_scene();
    // Test runtime rejection independently by adding invalid prefabs after scene validation.
    for (name, components) in [
        ("flat", json!({"Transform": {"scale_y": 0}})),
        (
            "broken",
            json!({"ShapeSdf": {"shape": "circle", "size": [5, 8]}}),
        ),
        (
            "bad_hit",
            json!({"Collider2d": {"shape": {"Circle": {"radius": 0}}}}),
        ),
    ] {
        scene.prefabs.insert(
            name.into(),
            mp_schema::PrefabDef {
                components: serde_json::from_value(components).unwrap(),
            },
        );
    }
    let mut bad_layer = scene.prefabs["ball"].clone();
    bad_layer.components.shape_sdf.as_mut().unwrap().z_layer = f32::NAN;
    scene.prefabs.insert("bad_layer".into(), bad_layer);
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    let before = app.snapshot().state_hash;
    for name in [
        "",
        "unknown",
        "camera",
        "child",
        "flat",
        "broken",
        "bad_hit",
        "bad_layer",
        "sprite",
        "panel",
        "label",
    ] {
        assert_eq!(app.try_spawn_prefab(name, 0., 0.), None, "{name}");
    }
    assert!(app.try_spawn_prefab("ball", f32::NAN, 1.).is_none());
    assert!(app.try_spawn_prefab("ball", 1., f32::INFINITY).is_none());
    assert_eq!(app.snapshot().state_hash, before);
    let id = app.try_spawn_prefab("empty", 8., 9.).unwrap();
    assert_eq!(id, StableId(8));
    let tr = app.world().get::<&Transform>(id).unwrap();
    assert_eq!((tr.x, tr.y, tr.scale_x, tr.scale_y), (8., 9., 1., 1.));
}

const FONT_JSON: &str = r#"{
    "image":"font.rgba", "width":16, "height":12, "size":12, "px_range":4, "line_height":14,
    "glyphs":{
        "h":{"x":0,"y":0,"w":8,"h":12,"advance":8},
        "i":{"x":8,"y":0,"w":4,"h":12,"advance":4}
    }
}"#;

#[derive(Default)]
struct Metadata {
    reads: AtomicUsize,
    atlas: Option<String>,
    font: Option<String>,
}

impl AssetSource for Metadata {
    fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        let json = if path.ends_with("a.json") {
            self.atlas.as_deref().unwrap_or(
                r#"{"image":"a.rgba","width":4,"height":4,"frames":{
                    "idle":{"x":0,"y":0,"w":4,"h":4},
                    "outside":{"x":4294967295,"y":0,"w":2,"h":1}
                }}"#,
            )
        } else if path.ends_with("font.json") {
            self.font.as_deref().unwrap_or(FONT_JSON)
        } else {
            return Err(std::io::ErrorKind::NotFound.into());
        };
        Ok(json.as_bytes().to_vec())
    }
}

#[test]
fn spawn_uses_only_active_metadata_without_io() {
    let source = Arc::new(Metadata::default());
    let mut app =
        GameApp::from_scene_with_source(prefab_scene(), 42, source.clone(), "scenes/main.json")
            .unwrap();
    assert!(app.try_spawn_prefab("sprite", 0., 0.).is_none());
    assert_eq!(source.reads.load(Ordering::Relaxed), 0);
    app.load_atlas("a.json").unwrap();
    app.load_font("font.json").unwrap();
    let reads = source.reads.load(Ordering::Relaxed);
    assert!(app.try_spawn_prefab("bad_frame", 0., 0.).is_none());
    assert!(app.try_spawn_prefab("bad_rect", 0., 0.).is_none());
    assert_eq!(app.try_spawn_prefab("sprite", 0., 0.), Some(StableId(8)));
    assert_eq!(app.try_spawn_prefab("panel", 0., 0.), Some(StableId(9)));
    assert_eq!(app.try_spawn_prefab("label", 0., 0.), Some(StableId(10)));
    assert_eq!(app.quads().len(), 4); // Sprite, panel, and two drawable glyphs.
    assert_eq!(app.try_spawn_prefab("spaced", 0., 0.), Some(StableId(11)));
    assert_eq!(source.reads.load(Ordering::Relaxed), reads);
    app.reload_assets().unwrap();
    assert!(app.try_spawn_prefab("sprite", 0., 0.).is_none());
    assert!(app.try_spawn_prefab("label", 0., 0.).is_none());
}

#[test]
fn oversized_atlas_rejects_in_bounds_frames_without_consuming_ids() {
    for (width, height) in [(16_385, 4), (4, 16_385)] {
        let atlas = json!({
            "image": "a.rgba", "width": width, "height": height,
            "frames": {"idle": {"x": 0, "y": 0, "w": 4, "h": 4}}
        });
        let source = Arc::new(Metadata {
            atlas: Some(atlas.to_string()),
            ..Metadata::default()
        });
        let mut app =
            GameApp::from_scene_with_source(prefab_scene(), 42, source, "scenes/main.json")
                .unwrap();
        app.load_atlas("a.json").unwrap();
        let before = app.snapshot().state_hash;
        assert!(app.try_spawn_prefab("sprite", 0., 0.).is_none());
        assert!(app.try_spawn_prefab("panel", 0., 0.).is_none());
        assert_eq!(app.snapshot().state_hash, before);
        assert_eq!(app.spawn().0, StableId(8));
    }
}

#[test]
fn invalid_font_metadata_and_missing_glyphs_do_not_consume_ids() {
    for (field, value) in [
        ("/width", json!(0)),
        ("/height", json!(16385)),
        ("/size", json!(0)),
        ("/size", json!(4097)),
        ("/px_range", json!(0.49)),
        ("/px_range", json!(65)),
        ("/line_height", json!(0)),
        ("/glyphs", json!({})),
        ("/glyphs/i/w", json!(0)),
        ("/glyphs/i/x", json!(u32::MAX)),
        ("/glyphs/h/y", json!(1)),
    ] {
        let mut font: Value = serde_json::from_str(FONT_JSON).unwrap();
        *font.pointer_mut(field).unwrap() = value;
        let source = Arc::new(Metadata {
            font: Some(font.to_string()),
            ..Metadata::default()
        });
        let mut app =
            GameApp::from_scene_with_source(prefab_scene(), 42, source, "scenes/main.json")
                .unwrap();
        app.load_font("font.json").unwrap();
        let before = app.snapshot().state_hash;
        assert_eq!(app.try_spawn_prefab("label", 0., 0.), None, "{field}");
        assert_eq!(app.snapshot().state_hash, before);
        assert_eq!(app.spawn().0, StableId(8));
    }
}

#[test]
fn nine_slice_border_sums_use_frame_tolerance_before_allocation() {
    let source = Arc::new(Metadata::default());
    let mut app =
        GameApp::from_scene_with_source(prefab_scene(), 42, source, "scenes/main.json").unwrap();
    app.load_atlas("a.json").unwrap();
    let before = app.snapshot().state_hash;
    assert!(app.try_spawn_prefab("wide", 0., 0.).is_none());
    assert!(app.try_spawn_prefab("tall", 0., 0.).is_none());
    assert_eq!(app.snapshot().state_hash, before);
    assert_eq!(app.try_spawn_prefab("edge", 0., 0.), Some(StableId(8)));
}
