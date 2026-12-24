use mp_platform::AssetSource;
use mp_runtime::prelude::*;
use std::{path::Path, sync::Arc};

struct Scenes;
impl AssetSource for Scenes {
    fn read_bytes(&self, path: &Path) -> Result<Vec<u8>, std::io::Error> {
        let name = path.file_stem().unwrap().to_string_lossy();
        Ok(format!(r#"{{"version":1,"name":"{name}","canvas":{{"width":200,"height":400}},"root_entities":[{{"id":1,"components":{{"Transform":{{}},"ShapeSdf":{{"shape":"circle","size":[10,10]}}}}}}]}}"#).into_bytes())
    }
}
struct Plugin;
impl GamePlugin for Plugin {
    fn register(&self, app: &mut GameApp) {
        app.register_component::<u32>("PluginCounter");
        app.add_fixed_system(FixedStage::Update, |app| {
            let entity = app.entity(StableId(1)).unwrap();
            app.world().world().get::<&mut Transform>(entity).unwrap().x += 1.;
        });
    }
}
fn app() -> GameApp {
    let source = Arc::new(Scenes);
    let scene =
        serde_json::from_slice(&source.read_bytes(Path::new("scenes/base.json")).unwrap()).unwrap();
    GameApp::from_scene_with_source_and_plugin(scene, 42, source, "scenes/base.json", &Plugin)
        .unwrap()
}

fn animate(app: &mut GameApp, trigger: bool) -> AnimHandle {
    let clip = app
        .flipbooks_mut()
        .register_clip(FlipbookClip {
            atlas: "test".into(),
            frames: vec!["a".into()],
            fps: 60.,
            looping: false,
            z_layer: 0.,
        })
        .unwrap();
    let mut machine = AnimStateMachine::new().state(0, AnimState::new(clip));
    if trigger {
        machine = machine.state(1, AnimState::new(clip)).transition(0, 42, 1);
    }
    app.start_animation(StableId(1), machine, 0).unwrap()
}

#[test]
fn completed_triggerable_state_holds_until_trigger() {
    let mut app = app();
    let h = animate(&mut app, true);
    app.run_ticks(20);
    assert_eq!(app.flipbooks_mut().active(), 1);
    app.anim_sms_mut().trigger(h, 42).unwrap();
    assert_eq!(app.anim_sms_mut().state(h), Ok(1));
}

#[test]
fn reaped_animation_handle_cannot_alias_reused_slot() {
    let mut app = app();
    let h = animate(&mut app, false);
    app.run_ticks(3);
    let live = animate(&mut app, false);
    assert!(!app.stop_animation(h));
    assert!(app.stop_animation(live));
}

#[test]
fn push_pop_restores_scene_motion_and_flipbook_slots() {
    let mut app = app();
    let base = animate(&mut app, true);
    app.push_scene("overlay.json");
    app.step();
    let overlay = animate(&mut app, true);
    assert!(!app.stop_animation(base));
    app.pop_scene();
    app.step();
    assert!(!app.stop_animation(overlay));
    assert_eq!(app.flipbooks_mut().active(), 1);
    assert!(app.stop_animation(base));
    assert_eq!(app.flipbooks_mut().active(), 0);
}

#[test]
fn scene_swap_discards_outgoing_motion() {
    let mut app = app();
    let h = animate(&mut app, true);
    app.push_scene("overlay.json");
    app.request_scene_swap("next.json");
    assert!(!app.push_scene("other.json"));
    app.run_ticks(60);
    assert_eq!(app.scene_depth(), 1);
    assert_eq!(app.anim_sms_mut().active(), 0);
    animate(&mut app, true);
    assert!(!app.stop_animation(h));
}

#[test]
fn scene_changed_clears_hitstop_ui_events_and_back() {
    let mut app = app();
    app.hitstop(5);
    app.ui_events_mut().push(WidgetEvent::Click { widget: 2 });
    app.push_back_press();
    app.push_scene("overlay.json");
    app.step();
    assert_eq!(app.scene_depth(), 2);
    assert!(app.ui_events().is_empty());
    assert!(!app.back_pressed());
}

#[test]
fn unconsumed_swapped_notification_cannot_apply_new_request() {
    let mut app = app();
    app.request_scene_swap("next.json");
    for _ in 0..60 {
        app.step();
        if app.scene_revision() == 1 {
            break;
        }
    }
    app.request_scene_swap("last.json");
    app.step();
    assert_eq!(app.scene().name, "next");
    assert_eq!(app.take_transition_event(), TransitionEvent::Swapped);
}

#[test]
fn successful_reload_cancels_pending_swap_and_unblocks_stack() {
    let mut app = app();
    app.request_scene_swap("stale.json");
    app.step();
    let mut replacement = app.scene().clone();
    replacement.transitions = serde_json::from_str(r#"[{"kind":"fade"}]"#).unwrap();
    app.reload_scene(replacement).unwrap();
    assert!(app.push_scene("overlay.json"));
    app.step();
    assert!(app.pop_scene());
    app.step();
    for _ in 0..60 {
        app.step();
        assert_ne!(app.take_transition_event(), TransitionEvent::Swapped);
    }
    assert_eq!(app.scene().name, "base");
    app.request_scene_swap("fresh.json");
    app.run_ticks(60);
    assert_eq!(app.scene().name, "fresh");
    assert_eq!(app.scene_revision(), 4);
}

#[test]
fn failed_reload_keeps_pending_swap_until_unscaled_completion() {
    let mut app = app();
    app.set_time_scale(0.0);
    app.request_scene_swap("next.json");
    app.step();
    let mut invalid = app.scene().clone();
    invalid.root_entities.push(invalid.root_entities[0].clone());
    assert!(app.reload_scene(invalid).is_err());
    app.reload_assets().unwrap();
    assert!(!app.push_scene("blocked.json"));
    let mut events = Vec::new();
    for _ in 0..60 {
        app.step();
        let event = app.take_transition_event();
        if event != TransitionEvent::None {
            events.push(event);
        }
    }
    assert_eq!(
        events,
        [TransitionEvent::Swapped, TransitionEvent::Finished]
    );
    assert_eq!(app.scene().name, "next");
    assert_eq!(app.scene_revision(), 1);
    assert!(app.push_scene("overlay.json"));
    app.step();
    assert_eq!(app.scene_depth(), 2);
}

#[test]
fn extra_transitions_warn_once_and_only_the_first_controls_timing() {
    let mut app = app();
    let mut scene = app.scene().clone();
    let mut report = mp_schema::ValidationReport::default();
    let warn = mp_runtime::fx::append_transition_warnings;
    warn("base.json", &scene, &mut report);
    scene.transitions = serde_json::from_str(r#"[{"out_seconds":0,"in_seconds":1}]"#).unwrap();
    warn("base.json", &scene, &mut report);
    assert!(report.warnings.is_empty());
    scene.transitions.extend([
        serde_json::from_str::<mp_schema::TransitionDef>(r#"{"out_seconds":2}"#).unwrap(),
        serde_json::from_str(r#"{"kind":"slide_up"}"#).unwrap(),
    ]);
    warn("base.json", &scene, &mut report);
    assert!(report.is_ok());
    assert_eq!(report.warnings.len(), 1);
    assert_eq!(report.warnings[0].file, "base.json");
    assert_eq!(report.warnings[0].code, "IGNORED_TRANSITIONS");
    assert_eq!(report.warnings[0].path, "$.transitions[1]");
    app.reload_scene(scene).unwrap();
    app.request_scene_swap("next.json");
    app.step();
    assert_eq!(app.take_transition_event(), TransitionEvent::Swapped);
    assert_eq!(app.scene().name, "next");
}

#[test]
fn failed_scene_load_preserves_current_motion() {
    let mut app = app();
    let h = animate(&mut app, true);
    app.request_scene_swap("../outside.json");
    app.run_ticks(60);
    assert!(app.take_scene_error().is_some());
    assert_eq!(app.scene().name, "base");
    assert!(app.stop_animation(h));
}

#[test]
fn swap_waits_for_transition_and_keeps_systems_audio_and_storage() {
    let mut app = app();
    app.set_audio(AudioHandle::null(Arc::new(ClipBank::new())));
    app.storage_mut().set("slot", b"saved").unwrap();
    app.request_scene_swap("scenes/next.json");
    app.step();
    assert_eq!(app.scene().name, "base");
    let mut swaps = 0;
    for _ in 0..60 {
        app.step();
        if app.take_transition_event() == TransitionEvent::Swapped {
            swaps += 1;
        }
    }
    assert_eq!(swaps, 1);
    assert_eq!(app.scene().name, "next");
    assert!(app.registry().contains("PluginCounter"));
    assert!(app.audio_mut().is_some());
    assert_eq!(app.storage().get("slot"), Some(b"saved".as_slice()));
    let entity = app.entity(StableId(1)).unwrap();
    assert!(app.world().world().get::<&Transform>(entity).unwrap().x > 0.);
}

#[test]
fn overlay_is_additive_and_pop_restores_paused_world() {
    let mut app = app();
    app.run_ticks(3);
    app.push_scene("scenes/overlay.json");
    app.step();
    assert_eq!(app.scene_depth(), 2);
    assert_eq!(app.quads().len(), 2);
    app.run_ticks(5);
    assert!(app.pop_scene());
    app.step();
    assert_eq!(app.scene_depth(), 1);
    assert_eq!(app.scene().name, "base");
    let entity = app.entity(StableId(1)).unwrap();
    assert_eq!(app.world().world().get::<&Transform>(entity).unwrap().x, 4.);
}

#[test]
fn timestamp_override_is_exact_and_updates_date() {
    let mut app = app();
    app.set_utc_timestamp_override(Some(-1));
    app.run_ticks(120);
    assert_eq!(app.utc_timestamp_secs(), -1);
    assert_eq!(app.utc_date(), (1969, 12, 31));
    app.set_utc_date_override(Some((2026, 1, 1)));
    assert_eq!(app.utc_timestamp_secs(), 1_767_225_600);
}

#[test]
fn reload_scene_and_reload_assets_bump_revisions() {
    let mut a = app();
    a.reload_scene(a.scene().clone()).unwrap();
    assert_eq!((a.scene_revision(), a.asset_revision()), (1, 1));
    a.reload_assets().unwrap();
    assert_eq!(a.asset_revision(), 2);
}
#[test]
fn first_font_skips_background_fonts_and_swap_clears_stack() {
    let mut a = app();
    assert!(a.push_scene("overlay.json"));
    a.step();
    assert_eq!(a.scene_depth(), 2);
    a.request_scene_swap("other.json");
    a.run_ticks(120);
    assert_eq!(a.scene_depth(), 1);
    assert!(a.first_font().is_none());
}
#[test]
fn zero_capacity_entity_pool_never_acquires() {
    assert_eq!(mp_runtime::EntityPool::<0>::new().acquire(), None);
}

#[test]
fn push_freeze_includes_fx_and_styled_hud_then_pop_restores_frame() {
    const ATLAS: &str = r#"{"image":"icons.rgba","width":16,"height":16,"frames":{"a":{"x":0,"y":0,"w":8,"h":8},"b":{"x":8,"y":0,"w":8,"h":8}}}"#;
    const OVERLAY: &str = r#"{"version":1,"name":"overlay","canvas":{"width":200,"height":400},"root_entities":[{"id":1,"components":{"Transform":{},"ShapeSdf":{"shape":"circle","size":[10,10]}}}]}"#;
    const FRAME: &str = r#"{
        "version":1,
        "name":"frame",
        "canvas":{"width":200,"height":400},
        "root_entities":[
            {"id":1,"components":{"Transform":{},"ShapeSdf":{"shape":"circle","size":[10,10]}}},
            {"id":2,"components":{"Transform":{"x":80,"y":90},"SpriteRenderer":{"atlas":"icons.json","frame":"a"}}}
        ],
        "particle_emitters":[{
            "entity":1,"lifetime":1.0,"speed":[10,20],"gravity":[0,0],
            "start_size":8,"end_size":0,"start_color":[1,1,1,1],"end_color":[1,1,1,0],
            "rate":0,"burst":2
        }],
        "flipbooks":[{
            "entity":2,"atlas":"icons.json","frames":["a","b"],
            "fps":12.0,"looping":true,"z_layer":1.0
        }],
        "ui":{"root":{"type":"button","name":"play","label":"Play","width":100,"height":48}}
    }"#;
    struct StackFrameScenes;
    impl AssetSource for StackFrameScenes {
        fn read_bytes(&self, path: &Path) -> Result<Vec<u8>, std::io::Error> {
            let stem = path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned());
            let text = if path.ends_with("icons.json") {
                ATLAS
            } else if stem.as_deref() == Some("overlay") {
                OVERLAY
            } else {
                FRAME
            };
            Ok(text.as_bytes().to_vec())
        }
    }
    let source: Arc<dyn AssetSource> = Arc::new(StackFrameScenes);
    let scene = serde_json::from_str(FRAME).unwrap();
    let mut app = GameApp::from_scene_with_source(scene, 9, source, "frame.json").unwrap();
    app.step();
    let base = app.quads();
    assert_eq!(base.len(), 5);
    assert!(base.iter().all(|quad| quad.flags[3] & 1 == 0));

    assert!(app.push_scene("overlay.json"));
    app.step();
    let pushed = app.quads();
    assert_eq!(pushed.len(), base.len() + 2);
    assert!(
        pushed
            .iter()
            .any(|quad| quad.flags[3] & 1 != 0 && quad.z_layer() >= 100.0)
    );
    assert_eq!(
        pushed
            .iter()
            .filter(|quad| quad.mode() == mp_render_2d::QUAD_MODE_SPRITE)
            .count(),
        2
    );

    assert!(app.pop_scene());
    app.step();
    assert_eq!(app.scene_depth(), 1);
    let restored = app.quads();
    assert_eq!(restored.len(), base.len());
    assert!(restored.iter().all(|quad| quad.flags[3] & 1 == 0));
}
