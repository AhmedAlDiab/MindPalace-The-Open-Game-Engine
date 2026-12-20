//! Compile guarantee for the `rust-api.md` skill-pack snippet.
//!
//! Every `mp new` project ships `.agents/skills/mindpalace/references/
//! rust-api.md`, and agents copy its `MyGame` skeleton verbatim. This test
//! compiles that skeleton with nothing but `use mp_runtime::prelude::*;`, so a
//! prelude regression can never silently break agent-written games again.
//!
//! The only deviation from the reference text is the WAV source: the doc uses
//! `include_bytes!("hit.wav")`, while this test synthesizes the same bytes so
//! the engine crate carries no binary fixture.

use mp_runtime::prelude::*;
use mp_schema::{Canvas, Scene};
use serde::{Deserialize, Serialize};

#[test]
fn six_format_ads_and_viewport_helpers_compile_from_prelude() {
    let mut app = empty_app();
    assert!(app.request_ad(AdRequest::RequestConsent));
    assert!(app.request_ad(AdRequest::Load {
        kind: AdKind::Rewarded,
        placement: "unit".into()
    }));
    assert!(app.request_ad(AdRequest::Show {
        kind: AdKind::Rewarded,
        placement: "unit".into()
    }));
    assert_eq!(app.drain_ad_requests().count(), 3);
    assert_eq!(app.ad_state(AdKind::Rewarded), AdState::Idle);
    assert!(app.take_ad_event().is_none());
    assert!(app.take_consent_event().is_none());
    assert!(app.consent_state().is_none());
    app.push_host_resumed();
    assert!(app.take_host_resumed());
    app.set_surface_size(Some([1080, 2400]));
    assert_eq!(app.surface_size(), Some([1080, 2400]));
    assert_eq!(app.dropped_colliders(), 0);
    assert_eq!(
        physical_to_canvas_scale([1080, 1920], [360., 640.]),
        1. / 3.
    );
    assert_eq!(canvas_to_physical_scale([1080, 1920], [360., 640.]), 3.);
    assert_eq!(
        canvas_rect_to_physical([10., 20., 100., 50.], [1080, 2400], [360., 640.]),
        [30, 300, 300, 150]
    );
    let event = PlatformEvent::AdEvent(
        br#"{"event":"rewarded","kind":"rewarded_interstitial","reward_type":"coins","amount":3}"#
            .to_vec(),
    );
    let AdEventReply {
        kind,
        event,
        amount,
        ..
    } = decode_ad_event(&event).unwrap();
    assert_eq!(
        (kind, event, amount),
        (AdKind::RewardedInterstitial, AdEventKind::Rewarded, 3)
    );
    let _: fn(&dyn AdService, &str) = |ads, placement| {
        ads.load_app_open(placement);
        ads.show_app_open(placement);
        ads.load_rewarded_interstitial(placement);
        ads.show_rewarded_interstitial(placement);
        ads.load_native(placement);
        ads.show_native(placement, [0, 0, 320, 240], true);
        ads.hide_native();
    };
}

#[derive(Default, Serialize, Deserialize)]
struct MyState {
    score: u32,
}

#[derive(Default)]
pub struct MyGame;

impl GamePlugin for MyGame {
    fn register(&self, app: &mut GameApp) {
        app.register_component::<MyState>("MyState");
        app.add_fixed_system(FixedStage::Update, my_system);
    }
    fn audio_bank(&self) -> Option<Arc<ClipBank>> {
        let mut bank = ClipBank::new();
        bank.add_wav(&hit_wav()).ok()?;
        Some(bank.into_shared())
    }
}

fn my_system(app: &mut GameApp) {
    for ev in app.touch_events() {
        let _ = ev; // TouchEvent { pointer_id, x, y, phase, timestamp_us }
    }
    let _ = app.rng_mut().next_f32(); // DeterministicRng
}

/// The `rust-api.md` collision snippet, compiled from the prelude alone.
fn collision_snippet(app: &mut GameApp) {
    let collider = Collider2d::new(ColliderShape2d::Circle { radius: 16.0 });
    let (_id, player) = app.spawn();
    let _ = app.world_mut().world_mut().insert_one(player, collider);

    let mut world = CollisionWorld::new();
    world.rebuild(app.world());
    let mut hits: Vec<StableId> = Vec::new();
    world.query_aabb(
        &Aabb2d::from_center_half([0.0, 0.0], [32.0, 32.0]),
        u32::MAX,
        &mut hits,
    );
    world.query_circle(&Circle2d::new([0.0, 0.0], 64.0), u32::MAX, &mut hits);
    world.query_point([0.0, 0.0], u32::MAX, &mut hits);
    let ray = Ray2d::new([0.0, 0.0], [1.0, 0.0], 512.0);
    if let Some(EntityRayHit { entity, hit }) = world.raycast(&ray, u32::MAX) {
        let _ = (entity, hit.t, hit.point, hit.normal);
    }
    let mut pairs: Vec<OverlapPair> = Vec::new();
    world.overlap_pairs(&mut pairs);
    for OverlapPair {
        a,
        b,
        mtv,
        is_trigger,
    } in pairs
    {
        let _ = (a, b, mtv, is_trigger);
    }
    let _: Option<RayHit2d> = None;
    let _ = raycast_aabb(&ray, &Aabb2d::from_center_half([0.0, 0.0], [8.0, 8.0]));
    let _ = raycast_circle(&ray, &Circle2d::new([4.0, 0.0], 2.0));
    assert_eq!(world.dropped(), 0);
}

/// One 48 kHz PCM16 mono frame: the smallest WAV `ClipBank::add_wav` accepts.
fn hit_wav() -> Vec<u8> {
    let samples: [i16; 2] = [-12_000, 12_000];
    let data_bytes = samples.len() * 2;
    let mut wav = Vec::with_capacity(44 + data_bytes);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&((36 + data_bytes) as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&48_000u32.to_le_bytes()); // sample rate
    wav.extend_from_slice(&96_000u32.to_le_bytes()); // byte rate
    wav.extend_from_slice(&2u16.to_le_bytes()); // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data_bytes as u32).to_le_bytes());
    for sample in samples {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}

#[test]
fn rust_api_skeleton_builds_a_clip_bank_from_the_prelude() {
    let bank = MyGame.audio_bank().expect("synthesized WAV decodes");
    assert_eq!(bank.len(), 1, "the skeleton adds exactly one clip");
}

#[test]
fn state_component_round_trips_through_the_registry_types() {
    let state = MyState { score: 7 };
    let json = serde_json::to_string(&state).unwrap();
    let back: MyState = serde_json::from_str(&json).unwrap();
    assert_eq!(back.score, 7);
}

fn empty_app() -> GameApp {
    let scene = Scene {
        version: 1,
        name: "prelude-collision".to_owned(),
        demo_motion: false,
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
        canvas: Canvas {
            width: 1080,
            height: 2400,
            background: [0.0, 0.0, 0.0, 1.0],
        },
        root_entities: Vec::new(),
    };
    GameApp::from_scene(scene, 42).expect("empty scene loads")
}

#[test]
fn the_collision_snippet_compiles_and_runs_from_the_prelude() {
    collision_snippet(&mut empty_app());
}

#[test]
fn the_storage_snippet_writes_reads_and_removes_from_memory() {
    let mut app = empty_app();
    app.storage_mut().set("slot1", b"data").unwrap();
    assert_eq!(app.storage().read("slot1").unwrap(), b"data");
    app.storage_mut().save_versioned("cfg", 1, &42u32).unwrap();
    assert_eq!(app.storage().load_versioned::<u32>("cfg", 1).unwrap(), 42);
    app.storage_mut().remove("slot1").unwrap();
    assert_eq!(app.storage().read("slot1"), Err(StorageError::NotFound));
    assert!(app.request_storage(StorageRequest::Save {
        key: "slot1".into(),
        value: b"persisted".to_vec(),
    }));
    mp_runtime::host_requests::drain_memory_storage(&mut app);
    assert!(
        matches!(app.take_storage_reply(), Some(mp_platform::StorageReply::Written { key }) if key == "slot1")
    );
    assert_eq!(app.take_storage_reply(), None);
    assert_eq!(app.dropped_storage_reply_count(), 0);
}

#[test]
fn camera_time_parent_and_pool_snippets_compile_from_prelude() {
    let mut app = empty_app();
    let (parent, _) = app.spawn();
    let (child, _) = app.spawn();
    app.world_mut()
        .insert(parent, Transform::default())
        .unwrap();
    app.world_mut()
        .insert(
            child,
            Transform {
                x: 2.,
                ..Transform::default()
            },
        )
        .unwrap();
    app.world_mut()
        .insert(
            child,
            Parent {
                entity: parent.raw(),
            },
        )
        .unwrap();
    app.camera_rig_mut()
        .set_follow(Some(CameraFollow::Entity(child)));
    app.camera_rig_mut().set_bounds(Some(CameraBounds {
        min_x: 0.,
        max_x: 4000.,
        min_y: 0.,
        max_y: 4000.,
    }));
    app.camera_rig_mut()
        .set_shake_config(CameraShakeConfig::default());
    app.camera_rig_mut().set_zoom(2.);
    app.camera_rig_mut().add_trauma(0.4);
    app.hitstop(3);
    app.set_time_scale(0.5);
    app.add_unscaled_system(|app| {
        let _ = app.unscaled_dt();
    });
    app.step();
    assert_eq!(app.world_dt(), 0.);
    assert_eq!(app.world_transform(child).unwrap().x, 2.);
    let (w, h) = app.canvas_size();
    let _ = app
        .camera_rig()
        .screen_to_world([1., 2.], [w as f32, h as f32]);
    let mut pool = EntityPool::<32>::new();
    assert!(pool.register(child));
    assert_eq!(pool.acquire(), Some(child));
    assert_eq!(pool.iter_active().next(), Some(child));
    assert!(pool.release(child));
    pool.clear();
}

#[test]
fn gesture_types_compile_from_prelude() {
    let _ = GestureConfig::default();
    let _ = GestureKind::Tap;
    let _ = GestureKind::LongPress {
        pos: [0., 0.],
        held_ticks: 30,
    };
    let _ = TransitionEvent::Swapped;
    let _ = GestureKind::Swipe {
        dir4: SwipeDir4::Right,
        dir8: SwipeDir8::UpRight,
    };
    let _ = GestureEvent {
        pointer_id: 0,
        kind: GestureKind::Tap,
        start: [0., 0.],
        end: [0., 0.],
    };
}

#[test]
fn motion_pack_snippets_compile_and_run_from_prelude() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = empty_app();
    let (id, _) = app.spawn();
    app.world_mut().insert(id, Transform::default()).unwrap();
    let mut spring = Spring1d::new(0., SpringConfig::bouncy())?;
    assert!(spring.set_target(1.));
    assert!(spring.step(1. / 60.) > 0.);
    let mut spring2 = Spring2d::new([0.; 2], SpringConfig::critically_damped())?;
    assert!(spring2.set_target([1.; 2]));
    spring2.step(1. / 60.);
    let spec = TweenSpec::new(
        id,
        TweenProperty::Position,
        [0.; 4],
        [100., 50., 0., 0.],
        1.,
        Easing::EaseOutQuad,
    )?;
    let handle = app
        .timelines_mut()
        .start(TweenTimeline::new(7).then(spec).with(spec).delay(0.2))?;
    assert!(app.timelines_mut().cancel(handle));
    let mut pool = TweenPool::new();
    pool.tween(
        id,
        TweenProperty::Position,
        [0.; 4],
        [1.; 4],
        1.,
        Easing::Linear,
    );
    pool.update(1. / 60.);
    let mut writes = [mp_runtime::tween::TweenWrite {
        id,
        property: TweenProperty::Position,
        value: [0.; 4],
    }; 256];
    pool.apply_into(app.world_mut(), &mut writes);
    let clip_id = app.flipbooks_mut().register_clip(FlipbookClip {
        atlas: "motion.atlas.json".into(),
        frames: vec!["a".into()],
        fps: 60.,
        looping: true,
        z_layer: 0.,
    })?;
    let sm = AnimStateMachine::new().state(0, AnimState::new(clip_id).marker(0, 9));
    let handle = app.start_animation(id, sm, 0)?;
    app.anim_sms_mut().set_state(handle, 0)?;
    app.step();
    assert_eq!(app.anim_events()[0].tag, Some(9));
    assert!(app.stop_animation(handle));
    assert!(
        app.camera_rig_mut()
            .fit_bounds([0.; 2], [100.; 2], [4.; 2], [1080., 2400.])
    );
    Ok(())
}
