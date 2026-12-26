//! Unit tests for Wave A host queues (`EG-02`), gated haptics / `BackPress` (`EG-05`),
//! and `games_requests` capacity + lifecycle forwarding (`EG-07`).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use mp_platform::{
    BillingService, EngineShim, GameServices, HapticKind, HapticService, LifecycleEvent,
    PlatformServices, StorageService, UiCommand, UiDispatcher,
};
use mp_player_host::services::drain_platform;
use mp_runtime::{GameApp, GamePlugin, GamesRequest, StorageRequest};
use mp_schema::{Canvas, Scene};

#[derive(Default)]
struct RecordingState {
    commands: Mutex<Vec<String>>,
    haptics: Mutex<Vec<HapticKind>>,
    storage_ops: Mutex<Vec<String>>,
}

struct RecordingServices(Arc<RecordingState>);

impl HapticService for RecordingServices {
    fn play(&self, kind: HapticKind) {
        self.0.haptics.lock().unwrap().push(kind);
    }
}

impl StorageService for RecordingServices {
    fn internal_data_dir(&self) -> Option<PathBuf> {
        None
    }
    fn read(&self, _key: &str) {}
    fn save(&self, key: &str, _value: &[u8]) {
        self.0
            .storage_ops
            .lock()
            .unwrap()
            .push(format!("save:{key}"));
    }
    fn delete(&self, _key: &str) {}
    fn list(&self) {}
    fn flush(&self) {
        self.0.storage_ops.lock().unwrap().push("flush".to_owned());
    }
}

impl UiDispatcher for RecordingServices {
    fn dispatch(&self, command: UiCommand) {
        let label = match command {
            UiCommand::OpenUrl { url } => format!("open_url:{url}"),
            UiCommand::ExitToHome => "exit_to_home".to_owned(),
            other => format!("{other:?}"),
        };
        self.0.commands.lock().unwrap().push(label);
    }
}

impl PlatformServices for RecordingServices {
    fn name(&self) -> &'static str {
        "recording"
    }
    fn can_present(&self) -> bool {
        true
    }
    fn set_keep_screen_on(&self, _on: bool) {}
    fn haptics(&self) -> &dyn HapticService {
        self
    }
    fn storage(&self) -> &dyn StorageService {
        self
    }
    fn billing(&self) -> Option<&dyn BillingService> {
        None
    }
    fn game_services(&self) -> Option<&dyn GameServices> {
        None
    }
}

fn empty_scene() -> Scene {
    Scene {
        version: mp_schema::SCENE_VERSION,
        name: "wave_a".to_owned(),
        demo_motion: false,
        canvas: Canvas {
            width: 360,
            height: 640,
            background: [0.0, 0.0, 0.0, 1.0],
        },
        root_entities: Vec::new(),
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
    }
}

#[test]
fn open_url_and_exit_to_home_dispatch_via_drain_platform() {
    let state = Arc::new(RecordingState::default());
    let shim = EngineShim::new(RecordingServices(state.clone()));
    let mut app = GameApp::from_scene(empty_scene(), 1).unwrap();

    assert!(app.request_open_url("https://example.com"));
    app.request_exit_to_home();
    drain_platform(&mut app, &shim);

    let cmds = state.commands.lock().unwrap().clone();
    assert_eq!(cmds, vec!["open_url:https://example.com", "exit_to_home"]);
}

#[test]
fn trigger_haptic_and_request_haptic_respect_haptics_enabled() {
    let state = Arc::new(RecordingState::default());
    let shim = EngineShim::new(RecordingServices(state.clone()));
    let mut app = GameApp::from_scene(empty_scene(), 1).unwrap();

    assert!(app.haptics_enabled());
    assert!(app.trigger_haptic(HapticKind::Light));
    app.set_haptics_enabled(false);
    assert!(!app.trigger_haptic(HapticKind::Heavy));
    assert!(!app.request_haptic(HapticKind::Medium));
    drain_platform(&mut app, &shim);

    let haptics = state.haptics.lock().unwrap().clone();
    assert_eq!(haptics, vec![HapticKind::Light]);
}

#[test]
fn games_requests_capacity_is_64_and_counts_overflow() {
    let mut app = GameApp::from_scene(empty_scene(), 1).unwrap();
    for _ in 0..64 {
        assert!(app.request_games(GamesRequest::ShowAchievements));
    }
    assert!(!app.request_games(GamesRequest::ShowAchievements));
    assert_eq!(app.dropped_games_request_count(), 1);
    assert_eq!(app.drain_games_requests().count(), 64);
}

#[test]
fn back_press_and_lifecycle_hooks_work_without_ui() {
    let events = Arc::new(Mutex::new(Vec::new()));
    struct Hook {
        events: Arc<Mutex<Vec<String>>>,
    }
    impl GamePlugin for Hook {
        fn register(&self, _app: &mut GameApp) {}
        fn on_back_press(&self, app: &mut GameApp) -> bool {
            self.events.lock().unwrap().push("back".to_owned());
            app.consume_back_press()
        }
        fn on_lifecycle(&self, app: &mut GameApp, event: LifecycleEvent) {
            self.events.lock().unwrap().push(format!("{event:?}"));
            let _ = app.request_storage(StorageRequest::Save {
                key: "slot".to_owned(),
                value: vec![1, 2, 3],
            });
        }
    }
    let hook = Hook {
        events: events.clone(),
    };
    let mut app = GameApp::from_scene(empty_scene(), 1).unwrap();
    app.push_back_press();
    assert!(hook.on_back_press(&mut app));
    assert!(!app.back_pressed());

    let state = Arc::new(RecordingState::default());
    let shim = EngineShim::new(RecordingServices(state.clone()));
    for ev in [
        LifecycleEvent::Pause,
        LifecycleEvent::Stop,
        LifecycleEvent::Destroy,
    ] {
        hook.on_lifecycle(&mut app, ev);
        drain_platform(&mut app, &shim);
        shim.flush_storage();
    }
    let ops = state.storage_ops.lock().unwrap().clone();
    assert_eq!(
        ops,
        vec![
            "save:slot",
            "flush",
            "save:slot",
            "flush",
            "save:slot",
            "flush",
        ]
    );
}
