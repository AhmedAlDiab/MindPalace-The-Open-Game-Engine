use mp_platform::AssetSource;
use mp_player_host::{HostSettings, build_app_with_plugin};
use mp_runtime::prelude::*;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

struct Source;
impl AssetSource for Source {
    fn read_bytes(&self, _: &std::path::Path) -> Result<Vec<u8>, std::io::Error> {
        Ok(br#"{"version":1,"name":"host","canvas":{"width":200,"height":200},"root_entities":[{"id":1,"components":{"Transform":{"x":1,"y":2}}}]}"#.to_vec())
    }
}
struct Plugin(AtomicUsize);
impl GamePlugin for Plugin {
    fn register(&self, app: &mut GameApp) {
        assert!(app.world().is_empty(), "register before scene load");
        app.add_fixed_system(FixedStage::Update, |app| {
            let id = app.entity(StableId(1)).unwrap();
            app.world().world().get::<&mut Transform>(id).unwrap().x += 1.;
        });
    }
    fn audio_bank(&self) -> Option<Arc<ClipBank>> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Some(Arc::new(ClipBank::new()))
    }
}

#[test]
fn plugin_mutates_world_and_installs_audio_once() {
    let plugin = Plugin(AtomicUsize::new(0));
    let mut app = build_app_with_plugin(
        &HostSettings::default(),
        Arc::new(Source),
        "scenes/main.scene.json",
        &plugin,
    )
    .unwrap();
    mp_player_host::audio::install_audio(&mut app, &plugin, |bank| Ok(AudioHandle::null(bank)))
        .unwrap();
    app.step();
    let id = app.entity(StableId(1)).unwrap();
    assert_eq!(app.world().world().get::<&Transform>(id).unwrap().x, 2.);
    assert!(app.audio_mut().is_some());
    assert_eq!(plugin.0.load(Ordering::Relaxed), 1);
}

#[test]
fn bounded_queues_and_back_are_host_visible() {
    let mut app = GameApp::from_scene(mp_player_host::fallback_scene(), 42).unwrap();
    for _ in 0..mp_runtime::host_requests::MAX_HAPTIC_REQUESTS {
        assert!(app.request_haptic(HapticKind::Light));
    }
    assert!(!app.request_haptic(HapticKind::Heavy));
    assert_eq!(app.dropped_haptic_count(), 1);
    assert_eq!(
        app.take_haptics().count(),
        mp_runtime::host_requests::MAX_HAPTIC_REQUESTS
    );
    for _ in 0..mp_runtime::host_requests::MAX_STORAGE_REQUESTS {
        assert!(app.request_storage(StorageRequest::Flush));
    }
    assert!(!app.request_storage(StorageRequest::List));
    assert_eq!(app.dropped_storage_count(), 1);
    assert_eq!(
        app.take_storage_requests().count(),
        mp_runtime::host_requests::MAX_STORAGE_REQUESTS
    );
    app.push_back_press();
    app.add_fixed_system(FixedStage::Update, |app| assert!(app.back_pressed()));
    app.step();
    assert!(!app.back_pressed());
}

#[test]
fn storage_replies_populate_the_game_memory_view() {
    let mut app = GameApp::from_scene(mp_player_host::fallback_scene(), 42).unwrap();
    app.apply_storage_reply(mp_platform::StorageReply::Value {
        key: "slot".into(),
        value: b"save".to_vec(),
    });
    assert_eq!(app.storage().get("slot"), Some(b"save".as_slice()));
    app.apply_storage_reply(mp_platform::StorageReply::Deleted { key: "slot".into() });
    assert!(app.storage().get("slot").is_none());
}

#[test]
fn storage_save_and_read_replies_are_ordered_and_consumed_once() {
    let mut app = GameApp::from_scene(mp_player_host::fallback_scene(), 42).unwrap();
    app.request_storage(StorageRequest::Save {
        key: "slot".into(),
        value: b"save".to_vec(),
    });
    app.request_storage(StorageRequest::Read { key: "slot".into() });
    mp_runtime::replay::run_replay(&mut app, None, 1);
    assert_eq!(
        app.take_storage_reply(),
        Some(mp_platform::StorageReply::Written { key: "slot".into() })
    );
    assert_eq!(
        app.take_storage_reply(),
        Some(mp_platform::StorageReply::Value {
            key: "slot".into(),
            value: b"save".to_vec()
        })
    );
    assert_eq!(app.take_storage_reply(), None);
    mp_runtime::replay::run_replay(&mut app, None, 2);
    assert_eq!(app.take_storage_reply(), None);
    assert_eq!(app.dropped_storage_reply_count(), 0);
}

#[test]
fn storage_reply_ring_rejects_overflow_and_reuses_consumed_slots() {
    let mut app = GameApp::from_scene(mp_player_host::fallback_scene(), 42).unwrap();
    for _ in 0..mp_runtime::host_requests::MAX_STORAGE_REPLIES + 1 {
        app.apply_storage_reply(mp_platform::StorageReply::Flushed);
    }
    assert_eq!(app.dropped_storage_reply_count(), 1);
    assert_eq!(
        app.take_storage_reply(),
        Some(mp_platform::StorageReply::Flushed)
    );
    app.apply_storage_reply(mp_platform::StorageReply::Flushed);
    for _ in 0..mp_runtime::host_requests::MAX_STORAGE_REPLIES {
        assert_eq!(
            app.take_storage_reply(),
            Some(mp_platform::StorageReply::Flushed)
        );
    }
    assert_eq!(app.take_storage_reply(), None);
    assert_eq!(app.dropped_storage_reply_count(), 1);
}

#[test]
fn fallback_scene_clears_custom_plugin() {
    struct BrokenSource;
    impl AssetSource for BrokenSource {
        fn read_bytes(&self, _: &std::path::Path) -> Result<Vec<u8>, std::io::Error> {
            Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "missing scene",
            ))
        }
    }
    struct CountingPlugin(AtomicUsize);
    impl GamePlugin for CountingPlugin {
        fn register(&self, _: &mut GameApp) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    let plugin = CountingPlugin(AtomicUsize::new(0));
    let (app, used_fallback) = mp_player_host::load_app_or_fallback(
        &HostSettings::default(),
        Arc::new(BrokenSource),
        &plugin,
    );
    assert!(used_fallback);
    assert_eq!(app.world().len(), 1);
    assert_eq!(
        plugin.0.load(Ordering::Relaxed),
        0,
        "custom plugin must not run on fallback scene"
    );
}
