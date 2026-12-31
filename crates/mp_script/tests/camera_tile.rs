//! Camera presentation verbs and live tilemap edits.

use mp_core::StableId;
use mp_runtime::GameApp;
use mp_schema::validate_scene;
use mp_script::{ScriptConfig, ScriptVm, with_app_scope};

fn app() -> GameApp {
    let scene = validate_scene(
        "camera-tile.json",
        r#"{
            "name":"camera-tile", "canvas":{"width":64,"height":64},
            "root_entities":[
                {"id":1,"name":"target","components":{"Transform":{"x":5,"y":6}}},
                {"id":2,"name":"map","components":{
                    "Transform":{}, "Tilemap":{"tile_size":[1,1],"z_layer":1,
                    "legend":{"W":{"color":[1,0,0,1],"solid":true,"tag":9},
                    "X":{"color":[0,1,0,1],"solid":true,"tag":7},
                    "~":{"color":[0,0,1,1],"solid":false,"tag":5}},
                    "rows":["WX"," "]}
                }},
                {"id":3,"name":"tilemap-with-implicit-transform","components":{
                    "Tilemap":{"tile_size":[1,1],"legend":{},"rows":[" "]}
                }},
                {"id":4,"components":{"Camera2D":{"x":5,"y":6,"zoom":1}}},
                {"id":5,"name":"no-transform","components":{}}
            ]
        }"#,
    )
    .expect("scene");
    GameApp::from_scene(scene, 42).expect("app")
}

fn eval(app: &mut GameApp, source: &str) {
    let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");
    with_app_scope(app, || vm.eval_chunk("camera-tile.luau", source)).expect("script");
}

#[test]
fn camera_verbs_are_strict_atomic_and_keep_presentation_out_of_snapshots() {
    let mut app = app();
    assert!(app.camera_rig_mut().set_zoom_limits(0.5, 2.0));

    eval(
        &mut app,
        r#"
        assert(mp.camera_follow(1), "entity with Transform should be followable")
        assert(mp.camera_follow(99) == false)
        assert(mp.camera_follow(5) == false, "componentless entity has no world transform")
        assert(mp.camera_follow("1") == false)
        assert(mp.camera_follow(1.5) == false)
        assert(mp.camera_set_zoom(0.25) == false)
        assert(mp.camera_set_zoom(0.49999999) == false)
        assert(mp.camera_set_zoom(2.5) == false)
        assert(mp.camera_set_zoom(2.00000001) == false)
        assert(mp.camera_set_zoom(0 / 0) == false)
        assert(mp.camera_set_zoom(1 / 0) == false)
        assert(mp.camera_set_zoom("1") == false)
        assert(mp.camera_set_position(0 / 0, 4) == false)
        assert(mp.camera_set_position(3, "4") == false)
        assert(mp.camera_set_position(1e100, 4) == false)
        assert(mp.camera_shake(-1) == false)
        assert(mp.camera_shake(1.01) == false)
        assert(mp.camera_shake(0 / 0) == false)
        "#,
    );
    assert_eq!(app.camera_rig().zoom_limits(), [0.5, 2.0]);
    assert_eq!(app.camera_view().zoom, 1.0);
    assert_eq!(app.camera_rig().trauma(), 0.0);

    app.world()
        .get::<&mut mp_schema::Transform>(StableId(1))
        .expect("target")
        .x = 30.0;
    app.step();
    assert_eq!(app.camera_rig().unshaken_view([64., 64.]).x, 30.0);
    let hash_after_tick = app.snapshot().state_hash;

    eval(
        &mut app,
        r#"
        assert(mp.camera_set_zoom(2) == true)
        assert(mp.camera_set_position(3, 4) == true)
        assert(mp.camera_shake(0.5) == true)
        "#,
    );
    assert_eq!(app.snapshot().state_hash, hash_after_tick);
    let view = app.camera_rig().unshaken_view([64., 64.]);
    assert_eq!([view.x, view.y, view.zoom], [3.0, 4.0, 2.0]);
    assert!((app.camera_rig().trauma() - 0.5).abs() < f32::EPSILON);
    app.world()
        .get::<&mut mp_schema::Transform>(StableId(1))
        .expect("target")
        .x = 50.0;
    app.step();
    let view = app.camera_rig().unshaken_view([64., 64.]);
    assert_eq!([view.x, view.y, view.zoom], [3.0, 4.0, 2.0]);
    assert!((app.camera_rig().trauma() - 0.5).abs() < 0.05);
}

#[test]
fn tile_verbs_use_ragged_byte_bounds_and_update_live_runtime_state() {
    let mut app = app();
    let before_hash = app.snapshot().state_hash;
    let before_quads = app.quads().len();
    assert!(app.tilemap_is_solid(StableId(2), [1.5, 0.5]));

    eval(
        &mut app,
        r#"
        assert(mp.tile_get(2, 0, 0) == 87)
        assert(mp.tile_get(2, 1, 0) == 88)
        assert(mp.tile_get(2, 0, 1) == 32)
        assert(mp.tile_get(2, 1, 1) == nil)
        assert(mp.tile_get(2, 2, 0) == nil)
        assert(mp.tile_get(2, 0, 2) == nil)
        assert(mp.tile_get(2, -1, 0) == nil)
        assert(mp.tile_get(2, 0.5, 0) == nil)
        assert(mp.tile_get(2, "0", 0) == nil)
        assert(mp.tile_get(2, 9007199254740992, 0) == nil)
        assert(mp.tile_get(99, 0, 0) == nil)
        assert(mp.tile_get(3, 0, 0) == 32)
        assert(mp.tile_set(2, 1, 0, 63) == false)
        assert(mp.tile_set(2, 1, 1, 87) == false)
        assert(mp.tile_set(2, 2, 0, 87) == false)
        assert(mp.tile_set(1, 0, 0, 87) == false)
        assert(mp.tile_set(99, 0, 0, 87) == false)
        assert(mp.tile_set(2, 0, 0, 31) == false)
        assert(mp.tile_set(2, 0, 0, 87.5) == false)
        assert(mp.tile_set(2, 0, 0, "87") == false)
        assert(mp.tile_set(2, 0, 0, 127) == false)
        assert(mp.tile_set(2, 0, 0, 128) == false)
        assert(mp.tile_set(2, 0, 0, 0 / 0) == false)
        assert(mp.tile_set(2, 0, 0, 1 / 0) == false)
        assert(mp.tile_set(2, 0, 0, 9007199254740992) == false)
        "#,
    );
    assert_eq!(app.snapshot().state_hash, before_hash);

    eval(
        &mut app,
        r#"
        assert(mp.tile_set(2, 1, 0, 126) == true)
        assert(mp.tile_get(2, 1, 0) == 126)
        assert(mp.tile_set(2, 1, 0, 32) == true)
        assert(mp.tile_get(2, 1, 0) == 32)
        "#,
    );
    assert!(!app.tilemap_is_solid(StableId(2), [1.5, 0.5]));
    assert_eq!(app.quads().len() + 1, before_quads);
    assert_ne!(app.snapshot().state_hash, before_hash);

    eval(
        &mut app,
        "assert(mp.tile_set(2, 1, 0, 88) and mp.tile_get(2, 1, 0) == 88)",
    );
    assert!(app.tilemap_is_solid(StableId(2), [1.5, 0.5]));
    assert_eq!(app.snapshot().state_hash, before_hash);

    let snapshot = app.snapshot();
    let map = snapshot
        .entities
        .iter()
        .find(|entity| entity.id == 2)
        .unwrap();
    assert_eq!(map.components["Tilemap"]["rows"][0].as_str(), Some("WX"));

    app.world()
        .get::<&mut mp_schema::Tilemap>(StableId(2))
        .expect("map")
        .rows[0] = "éX".to_owned();
    eval(
        &mut app,
        r#"
        assert(mp.tile_get(2, 0, 0) == nil and mp.tile_get(2, 1, 0) == nil)
        assert(not mp.tile_set(2, 0, 0, 87) and not mp.tile_set(2, 1, 0, 87))
        assert(mp.tile_get(2, 2, 0) == 88)
        "#,
    );
}

#[test]
fn legend_add_enables_previously_unknown_tile_character() {
    let mut app = app();
    eval(
        &mut app,
        r#"
        assert(mp.tile_get(2, 0, 0) == 87)
        assert(mp.tile_set(2, 0, 0, 63) == false)
        assert(mp.tile_get(2, 0, 0) == 87)
        assert(mp.legend_add(2, 63, nil, false))
        assert(mp.tile_set(2, 0, 0, 63))
        assert(mp.tile_get(2, 0, 0) == 63)
        "#,
    );
}

#[test]
fn collapsed_zoom_limits_reject_rounding_nonfinite_and_overflow() {
    let mut app = app();
    assert!(app.camera_rig_mut().set_zoom_limits(1.0, 1.0));
    eval(
        &mut app,
        r#"
        assert(mp.camera_set_zoom(1))
        assert(not mp.camera_set_zoom(0.9999999999))
        assert(not mp.camera_set_zoom(1.0000000001))
        assert(not mp.camera_set_zoom(0 / 0))
        assert(not mp.camera_set_zoom(1 / 0))
        assert(not mp.camera_set_zoom(-1 / 0))
        assert(not mp.camera_set_zoom(1e300))
        assert(not mp.camera_set_zoom("1"))
        "#,
    );
    assert_eq!(app.camera_rig().unshaken_view([64., 64.]).zoom, 1.0);
    assert_eq!(app.camera_rig().zoom_limits(), [1.0, 1.0]);
}

#[test]
fn transform_writes_are_atomic_and_keep_fields_coherent() {
    let mut app = app();
    eval(
        &mut app,
        r#"
        assert(mp.set_pos(1, 2.5, -3.25))
        local x, y = mp.pos(1)
        assert(x == 2.5 and y == -3.25)
        assert(not mp.set_pos(1, 0 / 0, 9))
        assert(not mp.set_pos(1, 9, 1 / 0))
        x, y = mp.pos(1)
        assert(x == 2.5 and y == -3.25)
        assert(not mp.set_scale(1, 2, 1 / 0))
        local sx, sy = mp.scale(1)
        assert(sx == 1 and sy == 1)
        assert(mp.set_scale(1, 2.5, 0.5))
        assert(not mp.set_rot(1, 0 / 0))
        assert(mp.rot(1) == 0)
        assert(mp.set_rot(1, 0.75) and mp.rot(1) == 0.75)
        assert(mp.pos(5) == nil and mp.scale(5) == nil and mp.rot(5) == nil)
        assert(not mp.set_pos(5, 1, 2) and not mp.set_scale(5, 1, 1) and not mp.set_rot(5, 1))
        "#,
    );
    let entity = app.entity(StableId(1)).expect("target");
    let tr = app
        .world()
        .world()
        .get::<&mp_schema::Transform>(entity)
        .expect("tr");
    assert_eq!(
        (tr.x, tr.y, tr.scale_x, tr.scale_y, tr.rot),
        (2.5, -3.25, 2.5, 0.5, 0.75)
    );
}
