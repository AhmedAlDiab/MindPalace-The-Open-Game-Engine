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
