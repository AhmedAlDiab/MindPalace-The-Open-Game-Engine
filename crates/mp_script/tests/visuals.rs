//! Exercise the public Luau callbacks against real app metadata and motion.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use mp_core::{Easing, StableId};
use mp_runtime::GameApp;
use mp_runtime::prelude::{TweenProperty, TweenSpec, TweenTimeline};
use mp_runtime::tween::MAX_TWEENS;
use mp_schema::{Scene, ShapeSdf, SpriteRenderer, Transform};
use mp_script::{ScriptConfig, ScriptVm, with_app_scope};

#[derive(Default)]
struct Atlas(AtomicUsize);

impl mp_platform::AssetSource for Atlas {
    fn read_bytes(&self, _: &std::path::Path) -> std::io::Result<Vec<u8>> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(br#"{"image":"a.rgba","width":8,"height":4,"frames":{
            "a":{"x":0,"y":0,"w":4,"h":4},
            "longer-frame-name":{"x":4,"y":0,"w":4,"h":4},
            "7":{"x":0,"y":0,"w":1,"h":1},
            " ":{"x":0,"y":0,"w":1,"h":1},
            "empty":{"x":0,"y":0,"w":0,"h":1},
            "outside":{"x":6,"y":0,"w":4,"h":4},
            "overflow":{"x":0,"y":4294967295,"w":4,"h":4}
        }}"#
        .to_vec())
    }
}

fn scene() -> Scene {
    serde_json::from_str(
        r#"{"name":"visuals","canvas":{"width":128,"height":128},"root_entities":[
            {"id":0,"components":{"Transform":{"x":2,"y":4}}},
            {"id":1,"components":{"ShapeSdf":{"shape":"circle","size":[8,8],"border_width":1}}},
            {"id":2,"components":{}}
        ]}"#,
    )
    .unwrap()
}

fn sprite_app(source: Arc<Atlas>) -> GameApp {
    let mut app = GameApp::from_scene_with_source(scene(), 42, source, "main.json").unwrap();
    let entity = app.entity(StableId(0)).unwrap();
    let sprite = SpriteRenderer {
        atlas: "a.json".into(),
        frame: "a".into(),
        color: [1.; 4],
        z_layer: 2.,
    };
    app.world_mut()
        .world_mut()
        .insert_one(entity, sprite)
        .unwrap();
    app
}

fn eval(app: &mut GameApp, source: &str) {
    let vm = ScriptVm::new(ScriptConfig::default()).unwrap();
    with_app_scope(app, || vm.eval_chunk("visuals.luau", source)).unwrap();
}

#[test]
fn frame_and_tint_use_only_live_visuals_and_active_metadata() {
    let source = Arc::new(Atlas::default());
    let mut app = sprite_app(source.clone());
    eval(&mut app, "assert(mp.set_frame(0, 'a') == false)");
    assert_eq!(source.0.load(Ordering::Relaxed), 0);
    app.load_atlas("a.json").unwrap();
    let reads = source.0.load(Ordering::Relaxed);
    eval(
        &mut app,
        r#"
        assert(mp.set_frame(0, 'longer-frame-name'))
        assert(mp.set_tint(0, 0, 0.25, 0.5, 1))
        assert(mp.set_tint(1, 1, 0.75, 0.5, 0))
        assert(mp.set_frame(1, 'a') == false and mp.set_tint(2, 1, 1, 1, 1) == false)
        for _, name in ipairs({'missing', '', ' ', 'empty', 'outside', 'overflow', string.char(255), 7}) do
            assert(mp.set_frame(0, name) == false)
        end
        assert(mp.set_frame(0, 'a' .. string.char(0) .. 'suffix') == false)
        "#,
    );
    let entity = app.entity(StableId(0)).unwrap();
    {
        let world = app.world().world();
        let sprite = world.get::<&SpriteRenderer>(entity).unwrap();
        assert_eq!(sprite.frame, "longer-frame-name");
        assert_eq!(sprite.atlas, "a.json");
        assert_eq!(sprite.color, [0., 0.25, 0.5, 1.]);
        let shape = world
            .get::<&ShapeSdf>(app.entity(StableId(1)).unwrap())
            .unwrap();
        assert_eq!(shape.fill, [1., 0.75, 0.5, 0.]);
        assert_eq!(shape.border, shape.fill);
        assert_eq!(shape.border_width, 1.);
    }
    assert_eq!(source.0.load(Ordering::Relaxed), reads);
    app.reload_assets().unwrap();
    eval(&mut app, "assert(mp.set_frame(0, 'a') == false)");
    let sprite = app.world().world().get::<&SpriteRenderer>(entity).unwrap();
    assert_eq!(sprite.frame, "longer-frame-name");
    assert_eq!(source.0.load(Ordering::Relaxed), reads);
}

#[test]
fn malformed_arguments_leave_visuals_and_running_tween_untouched() {
    let mut app = sprite_app(Arc::default());
    app.load_atlas("a.json").unwrap();
    let high = app.spawn_with_id(StableId(1 << 53)).unwrap();
    app.world_mut()
        .world_mut()
        .insert_one(high, Transform::default())
        .unwrap();
    eval(&mut app, "assert(mp.tween_pos(0, 12, -9, 0.05))");
    app.step();
    let before = app.snapshot().state_hash;
    eval(
        &mut app,
        r#"
        assert(mp.set_frame() == false and mp.set_tint(0, 1, 1, 1) == false)
        assert(mp.tween_pos(0, 1, 2) == false and mp.stop_tween() == false)
        for _, id in ipairs({'0', false, {}, -1, 0.25, 0/0, 1/0, 9007199254740992, 99}) do
            assert(mp.set_frame(id, '7') == false and mp.set_tint(id, 0, 0, 0, 0) == false)
            assert(mp.tween_pos(id, 1, 2, 1) == false and mp.stop_tween(id) == false)
        end
        for _, n in ipairs({-1e-100, -1, 1.0000000001, 2, '1', {}, false, 0/0, 1/0, 1e100}) do
            assert(mp.set_tint(0, n, 0, 0, 0) == false and mp.set_tint(1, 0, n, 0, 0) == false)
            assert(mp.set_tint(0, 0, 0, n, 0) == false and mp.set_tint(1, 0, 0, 0, n) == false)
        end
        for _, n in ipairs({'1', {}, false, 0/0, 1/0, -1e100}) do
            assert(mp.tween_pos(0, n, 0, 1) == false and mp.tween_pos(0, 0, n, 1) == false)
            assert(mp.tween_pos(0, 0, 0, n) == false)
        end
        assert(not mp.tween_pos(0, 0, 0, -1e-100) and not mp.tween_pos(0, 0, 0, 1e30))
        assert(not mp.tween_pos(2, 1, 2, 1) and not mp.stop_tween(2))
        "#,
    );
    assert_eq!(app.snapshot().state_hash, before);
    assert_eq!(app.dropped_tweens(), 0);
    assert_eq!(app.tweens_mut().active(), 1);
    app.run_ticks(3);
    eval(
        &mut app,
        "local x,y=mp.pos(0); assert(x==12 and y==-9 and not mp.stop_tween(0))",
    );
}

#[test]
fn retarget_pause_stop_and_zero_duration_are_deterministic() {
    let run = || {
        let mut app = GameApp::from_scene(scene(), 42).unwrap();
        eval(&mut app, "assert(mp.tween_pos(0, 62, -56, 1))");
        app.step();
        eval(
            &mut app,
            "local x,y=mp.pos(0); assert(x==3 and y==3 and mp.tween_pos(0, 123, 63, 1))",
        );
        app.step();
        eval(
            &mut app,
            "local x,y=mp.pos(0); assert(x==5 and y==4 and mp.stop_tween(0))",
        );
        app.step();
        eval(
            &mut app,
            "assert(mp.pos(0)==5 and not mp.stop_tween(0) and mp.tween_pos(0, 8, 9, 0))",
        );
        app.set_time_scale(0.);
        app.step();
        eval(&mut app, "assert(mp.pos(0)==5)");
        app.set_time_scale(1.);
        app.step();
        eval(
            &mut app,
            "local x,y=mp.pos(0); assert(x==8 and y==9 and not mp.stop_tween(0))",
        );
        assert_eq!(app.tweens_mut().active(), 0);
        app.snapshot().state_hash
    };
    assert_eq!(run(), run());
}

#[test]
fn despawn_reuse_and_reload_discard_pending_motion() {
    let mut app = sprite_app(Arc::default());
    app.load_atlas("a.json").unwrap();
    eval(
        &mut app,
        r#"
        assert(mp.tween_pos(0, 10, 20, 1) and mp.tween_pos(1, 7, 3, 1))
        assert(mp.despawn(0) and not mp.stop_tween(0) and not mp.tween_pos(0, 1, 1, 1))
        assert(not mp.set_frame(0, '7') and not mp.set_tint(0, 1, 0, 1, 1))
        "#,
    );
    assert_eq!(app.tweens_mut().active(), 1);
    let entity = app.spawn_with_id(StableId(0)).unwrap();
    app.world_mut()
        .world_mut()
        .insert_one(entity, Transform::default())
        .unwrap();
    app.step();
    eval(
        &mut app,
        "assert(mp.pos(0)==0 and not mp.stop_tween(0) and mp.pos(1)>0)",
    );
    eval(&mut app, "assert(mp.tween_pos(0, 20, 20, 1))");
    let mut next = scene();
    next.root_entities.remove(0);
    app.reload_scene(next).unwrap();
    assert_eq!(app.tweens_mut().active(), 0);
    app.step();
    eval(
        &mut app,
        "assert(mp.pos(0)==0 and mp.pos(1)==0 and not mp.stop_tween(1))",
    );
}

#[test]
fn saturation_and_stop_leave_native_fx_and_timeline_intact() {
    let mut scene = scene();
    scene.tweens.push(
        serde_json::from_str(r#"{"entity":0,"property":"rotation","to":[2,0,0,0],"seconds":0}"#)
            .unwrap(),
    );
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    let id = StableId(0);
    let scale = TweenSpec::new(
        id,
        TweenProperty::Scale,
        [1.; 4],
        [3.; 4],
        0.,
        Easing::Linear,
    )
    .unwrap();
    app.timelines_mut()
        .start(TweenTimeline::new(9).then(scale))
        .unwrap();
    eval(&mut app, "assert(mp.tween_pos(0, 1, 2, 1))");
    for _ in 1..MAX_TWEENS {
        app.tweens_mut()
            .tween(
                id,
                TweenProperty::Position,
                [0.; 4],
                [7.; 4],
                0.,
                Easing::Linear,
            )
            .unwrap();
    }
    eval(
        &mut app,
        "assert(not mp.tween_pos(1, 1, 2, 1) and mp.tween_pos(0, 4, 5, 1))",
    );
    assert_eq!(app.tweens_mut().active(), MAX_TWEENS);
    assert_eq!(app.dropped_tweens(), 1);
    eval(
        &mut app,
        "assert(mp.stop_tween(0) and not mp.stop_tween(0))",
    );
    assert_eq!(app.tweens_mut().active(), MAX_TWEENS - 1);
    app.step();
    assert_eq!(app.completed_timeline_tags(), &[9]);
    eval(
        &mut app,
        "assert(mp.pos(0)==7 and mp.rot(0)==2 and mp.scale(0)==3)",
    );
}
