//! The `GameActivity` event pump.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use android_activity::input::{InputEvent, MotionAction};
use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent, WindowManagerFlags};
#[cfg(feature = "play-billing")]
use mp_platform::BillingProductType;
use mp_platform::lifecycle::ContentRect;
use mp_platform::{
    HapticKind, HapticPrimitive, HapticService, LifecycleEvent, MessageId, PlatformEvent,
    PlatformServices, SafeAreaInsets, StorageService, StorageState, UiCommand, UiDispatcher,
    validate_key,
};
use mp_runtime::{TouchEvent, TouchPhase};
use ndk::native_window::NativeWindow;
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};

use mp_render::{FrameStatus, RenderManager};

use crate::game::simulation_active;
use crate::{Game, services};

/// `ANativeWindow` + the zero-sized Android display handle.
///
/// `ndk::NativeWindow` implements `HasWindowHandle` but not
/// `HasDisplayHandle`, because Android has no display object to hand out. The
/// GLES and Vulkan Android backends only read the window handle, but `wgpu`'s
/// safe surface path insists on both and otherwise fails with
/// `MissingDisplayHandle`.
struct SurfaceWindow(NativeWindow);

impl SurfaceWindow {
    fn new(window: NativeWindow) -> Self {
        Self(window)
    }
}

impl HasWindowHandle for SurfaceWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        self.0.window_handle()
    }
}

impl HasDisplayHandle for SurfaceWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::android())
    }
}

/// Poll timeout: ~60 Hz. `poll_events` also returns early on a `Wake`.
const POLL_TIMEOUT: Duration = Duration::from_millis(16);

/// A driver reset can temporarily prevent opening a replacement swapchain.
const SURFACE_RETRY_DELAY: Duration = Duration::from_secs(1);

/// Maximum frame delta handed to `Game::update`, so a long pause or a slow
/// first frame cannot produce a giant simulation step.
const MAX_DELTA_SECONDS: f32 = 0.1;

/// Install the `log` backend exactly once.
///
/// `android_main` calls this before constructing the game so asset/audio startup
/// messages are not dropped, and [`run`] calls it again defensively. The second
/// call is a no-op.
pub fn init_logging() {
    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("MindPalace")
            .with_max_level(log::LevelFilter::Info),
    );
}

/// Drive `game` until the activity is destroyed.
pub fn run<G>(app: AndroidApp, mut game: G)
where
    G: Game + 'static,
{
    init_logging();

    log::info!("android_main entered (GameActivity backend)");

    let mut renderer = RenderManager::new();
    let platform = AndroidPlatform::new(app.clone());
    let session = crate::jni::attach_game_thread();
    let mut activity_paused = true;
    let mut window_focused = true;
    let mut destroyed = false;
    let mut explicit_insets_received = false;
    let mut last_frame = Instant::now();
    let mut stalled_frames = 0u32;
    let mut retry_surface_at = None;
    // Reused across frames so the lifecycle pump never allocates per poll.
    let mut events: Vec<LifecycleEvent> = Vec::with_capacity(8);
    let mut active_pointers: [Option<(u32, f32, f32, u64)>; 32] = [None; 32];

    loop {
        let mut init_window = false;
        let mut terminate_window = false;
        let mut resize_pending = false;
        let mut insets_pending = false;
        let mut input_available = false;
        events.clear();

        app.poll_events(Some(POLL_TIMEOUT), |event| match event {
            PollEvent::Wake | PollEvent::Timeout => {}
            PollEvent::Main(main) => match main {
                MainEvent::InitWindow { .. } => init_window = true,
                MainEvent::TerminateWindow { .. } => {
                    terminate_window = true;
                    init_window = false;
                }
                MainEvent::WindowResized { .. } => resize_pending = true,
                MainEvent::RedrawNeeded { .. } => {}
                MainEvent::ContentRectChanged { .. } => insets_pending = true,
                MainEvent::GainedFocus => {
                    window_focused = true;
                    events.push(LifecycleEvent::FocusGained);
                }
                MainEvent::LostFocus => {
                    window_focused = false;
                    events.push(LifecycleEvent::FocusLost);
                }
                MainEvent::ConfigChanged { .. } => events.push(LifecycleEvent::ConfigChanged),
                MainEvent::LowMemory => events.push(LifecycleEvent::LowMemory),
                MainEvent::Start => events.push(LifecycleEvent::Start),
                MainEvent::Resume { .. } => {
                    activity_paused = false;
                    last_frame = Instant::now();
                    events.push(LifecycleEvent::Resume);
                }
                MainEvent::Pause => {
                    activity_paused = true;
                    events.push(LifecycleEvent::Pause);
                }
                MainEvent::Stop => {
                    activity_paused = true;
                    events.push(LifecycleEvent::Stop);
                }
                MainEvent::Destroy => {
                    destroyed = true;
                    events.push(LifecycleEvent::Destroy);
                }
                MainEvent::InsetsChanged { .. } => insets_pending = true,
                MainEvent::InputAvailable => input_available = true,
                _ => {}
            },
            _ => {}
        });

        if destroyed {
            for event in events.drain(..) {
                game.on_lifecycle(event);
            }
            if let Some(audio) = game.audio_mut()
                && let Err(error) = audio.pause()
            {
                log::warn!("audio pause on destroy failed: {error}");
            }
            renderer.terminate_surface();
            crate::jni::teardown(session);
            break;
        }

        // Order matters: a `TerminateWindow` must tear the surface down before
        // an `InitWindow` in the same batch configures a new one.
        if terminate_window {
            renderer.terminate_surface();
            retry_surface_at = None;
        }

        if init_window
            || (!activity_paused
                && window_focused
                && retry_surface_at.is_some_and(|at| Instant::now() >= at))
        {
            retry_surface_at = init_window_surface(&app, &mut renderer, &mut game, false);
        }

        if resize_pending && let Some(window) = app.native_window() {
            let (w, h) = (window.width(), window.height());
            if w > 0 && h > 0 {
                renderer.resize(w as u32, h as u32);
            }
        }

        if insets_pending && !explicit_insets_received {
            let rect = app.content_rect();
            let content_rect = ContentRect {
                left: rect.left,
                top: rect.top,
                right: rect.right,
                bottom: rect.bottom,
            };
            let (window_width, window_height) = app
                .native_window()
                .map(|window| (window.width().max(0) as u32, window.height().max(0) as u32))
                .filter(|(width, height)| *width > 0 && *height > 0)
                .unwrap_or((content_rect.width(), content_rect.height()));
            events.push(LifecycleEvent::InsetsChanged(
                SafeAreaInsets::from_content_rect(content_rect, window_width, window_height),
            ));
        }

        for event in events.iter().copied() {
            if matches!(
                event,
                LifecycleEvent::Pause | LifecycleEvent::Stop | LifecycleEvent::FocusLost
            ) {
                // A drag cannot survive losing the activity or the window: emit
                // `Cancel` for every pointer we still track, or the game keeps
                // the pointer down forever.
                for pointer in active_pointers.iter().flatten() {
                    let (pointer_id, x, y, timestamp_us) = *pointer;
                    game.push_touch_event(TouchEvent {
                        pointer_id,
                        x,
                        y,
                        phase: TouchPhase::Cancel,
                        timestamp_us,
                    });
                }
                active_pointers.fill(None);
            }
            if matches!(event, LifecycleEvent::Resume) {
                platform.set_keep_screen_on(true);
            } else if matches!(event, LifecycleEvent::Pause | LifecycleEvent::Stop) {
                platform.set_keep_screen_on(false);
            }
            game.on_lifecycle(event);
        }

        if input_available {
            let canvas = game.canvas_size();
            let surface_size = app
                .native_window()
                .map(|window| (window.width().max(1) as u32, window.height().max(1) as u32));
            if let Ok(mut iter) = app.input_events_iter() {
                while iter.next(|event| {
                    if let InputEvent::MotionEvent(motion) = event {
                        // `Cancel` must reach every pointer, so the clear happens once
                        // after the whole motion event, never inside the pointer loop.
                        let mut clear_all_pointers = false;
                        let action = motion.action();
                        let phase = match action {
                            MotionAction::Down | MotionAction::PointerDown => TouchPhase::Down,
                            MotionAction::Move => TouchPhase::Move,
                            MotionAction::Up | MotionAction::PointerUp => TouchPhase::Up,
                            MotionAction::Cancel => TouchPhase::Cancel,
                            // Hover samples have no pressed pointer; forwarding
                            // them as `Move` would start a drag on some devices.
                            MotionAction::HoverMove => return InputStatus::Unhandled,
                            _ => return InputStatus::Unhandled,
                        };
                        // `Down`/`Up` name only the pointer that changed. Android
                        // also lists every other active pointer in the event, so
                        // iterating all of them would emit duplicate `Down`s and
                        // clear the wrong drag on a second-finger lift.
                        let changed = motion.pointer_index();
                        let all_pointers =
                            matches!(action, MotionAction::Move | MotionAction::Cancel);
                        for pointer in motion.pointers() {
                            if !all_pointers && pointer.pointer_index() != changed {
                                continue;
                            }
                            let (mut x, mut y) = (pointer.x(), pointer.y());
                            let pointer_id = pointer.pointer_id().max(0) as u32;
                            if let (Some((canvas_w, canvas_h)), Some((width, height))) =
                                (canvas, surface_size)
                            {
                                let mode = game.viewport_mode();
                                let canvas_f = [canvas_w as f32, canvas_h as f32];
                                if let Some([cx, cy]) = mp_runtime::viewport::physical_to_canvas(
                                    mode,
                                    [x, y],
                                    [width, height],
                                    canvas_f,
                                ) {
                                    x = cx;
                                    y = cy;
                                } else if phase == TouchPhase::Down {
                                    continue;
                                } else {
                                    let vp = mp_runtime::viewport::viewport_rect(
                                        mode,
                                        [width, height],
                                        canvas_f,
                                    );
                                    x = ((x - vp[0]) / vp[2].max(1.0) * canvas_f[0])
                                        .clamp(0.0, canvas_f[0]);
                                    y = ((y - vp[1]) / vp[3].max(1.0) * canvas_f[1])
                                        .clamp(0.0, canvas_f[1]);
                                }
                            }
                            // Android's event time is nanoseconds since boot;
                            // the engine speaks microseconds.
                            let timestamp_us = (motion.event_time() / 1_000).max(0) as u64;
                            if phase == TouchPhase::Down {
                                // A repeated `Down` for a live pointer must not
                                // consume a second slot.
                                if active_pointers
                                    .iter()
                                    .any(|slot| matches!(slot, Some((id, ..)) if *id == pointer_id))
                                {
                                    continue;
                                }
                                if let Some(slot) =
                                    active_pointers.iter_mut().find(|slot| slot.is_none())
                                {
                                    *slot = Some((pointer_id, x, y, timestamp_us));
                                } else {
                                    continue;
                                }
                            } else if phase == TouchPhase::Cancel {
                                clear_all_pointers = true;
                            } else {
                                let Some(slot) = active_pointers.iter_mut().find(
                                    |slot| matches!(slot, Some((id, ..)) if *id == pointer_id),
                                ) else {
                                    continue;
                                };
                                if phase == TouchPhase::Up {
                                    *slot = None;
                                } else {
                                    // `Move` refreshes the last canvas-space
                                    // sample so a later `Cancel` is positioned.
                                    *slot = Some((pointer_id, x, y, timestamp_us));
                                }
                            }
                            game.push_touch_event(TouchEvent {
                                pointer_id,
                                x,
                                y,
                                phase,
                                timestamp_us,
                            });
                        }
                        if clear_all_pointers {
                            active_pointers.fill(None);
                        }
                        InputStatus::Handled
                    } else {
                        InputStatus::Unhandled
                    }
                }) {}
            } else {
                log::warn!("failed to acquire Android input event iterator");
            }
        }

        // Drain JVM-delivered events on the game thread at tick start. The
        // queue is fixed-capacity and lock-free; there is no polling loop.
        while let Some(event) = platform.poll_event() {
            if let PlatformEvent::Insets([left, top, right, bottom]) = event {
                explicit_insets_received = true;
                let px = |v: f32| {
                    if v.is_finite() && v > 0.0 {
                        v.round().min(u32::MAX as f32) as u32
                    } else {
                        0
                    }
                };
                game.on_lifecycle(LifecycleEvent::InsetsChanged(SafeAreaInsets::new(
                    px(left),
                    px(top),
                    px(right),
                    px(bottom),
                )));
            }
            game.on_platform_event(event);
        }

        // Audio follows the *combined* state: activity resumed, window focused
        // (the shade steals focus via LostFocus), surface present, and the game
        // still holding Android audio focus. Resume/GainedFocus never unmute
        // over YouTube; they only re-enable output when the game may resume.
        let active = simulation_active(activity_paused, window_focused, renderer.has_surface());
        sync_audio(&mut game, active);

        if active {
            let now = Instant::now();
            let delta = now
                .duration_since(last_frame)
                .as_secs_f32()
                .min(MAX_DELTA_SECONDS);
            last_frame = now;

            game.update(delta);
            let status = if renderer.device_lost() {
                FrameStatus::DeviceLost
            } else {
                game.present(&mut renderer)
                    .unwrap_or_else(|| renderer.render_frame())
            };

            match status {
                FrameStatus::Presented | FrameStatus::FormatChanged(_) => stalled_frames = 0,
                FrameStatus::Skipped | FrameStatus::Reconfigured | FrameStatus::NoDevice => {
                    stalled_frames = stalled_frames.saturating_add(1);
                    if stalled_frames == 120 || stalled_frames.is_multiple_of(600) {
                        log::warn!("renderer stalled for {stalled_frames} frames: {status:?}");
                    }
                }
                FrameStatus::Lost | FrameStatus::DeviceLost => {
                    if status == FrameStatus::Lost {
                        log::warn!("surface lost; rebuilding from the current native window");
                    }
                    retry_surface_at = init_window_surface(
                        &app,
                        &mut renderer,
                        &mut game,
                        status == FrameStatus::DeviceLost,
                    );
                }
                FrameStatus::NoSurface => {}
            }
        } else {
            // Do not let accumulated time become a huge delta on resume.
            last_frame = Instant::now();
        }
    }

    renderer.terminate_surface();
    log::info!("android_main exiting");
}

/// Attach the current window, returning when to retry if recreation failed.
fn init_window_surface<G: Game>(
    app: &AndroidApp,
    renderer: &mut RenderManager,
    game: &mut G,
    reset_device: bool,
) -> Option<Instant> {
    if reset_device || renderer.device_lost() {
        game.on_device_lost();
        renderer.reset_device();
    }
    if let Some(window) = app.native_window() {
        let (w, h) = (window.width(), window.height());
        if w > 0 && h > 0 {
            match renderer.init_surface(SurfaceWindow::new(window.clone()), w as u32, h as u32) {
                Ok(()) => return None,
                Err(error) => {
                    log::error!("surface initialisation failed: {error}");
                    if !reset_device {
                        // Retry once through the existing device-reset path so an
                        // incompatible retained GPU does not wedge surface creation.
                        game.on_device_lost();
                        renderer.reset_device();
                        if renderer
                            .init_surface(SurfaceWindow::new(window), w as u32, h as u32)
                            .is_ok()
                        {
                            return None;
                        }
                    }
                }
            }
        }
    } else {
        renderer.terminate_surface();
    }
    Some(Instant::now() + SURFACE_RETRY_DELAY)
}

/// Reconcile AAudio with the combined lifecycle/window-focus/audio-focus state.
///
/// AAudio error callbacks only set flags, so a disconnected stream is reopened
/// here on the game/control thread. Output resumes only when the game is active
/// *and* [`Game::can_resume_audio`] is true; otherwise a running stream is
/// paused immediately (notification shade, background, or audio-focus loss).
fn sync_audio<G: Game>(game: &mut G, active: bool) {
    let can_resume = game.can_resume_audio();
    let Some(audio) = game.audio_mut() else {
        return;
    };
    if active && can_resume {
        if (audio.is_disconnected() || !audio.is_running())
            && let Err(error) = audio.resume()
        {
            log::warn!("audio resume failed: {error}");
        }
    } else if audio.is_running()
        && let Err(error) = audio.pause()
    {
        log::warn!("audio pause failed: {error}");
    }
}

/// Android implementation of the platform seam.
///
/// Guard rail: `UiDispatcher::dispatch` never touches an Android SDK object on
/// the game thread — it posts the command via JNI `EngineShim.dispatch` to
/// `activity.runOnUiThread { ... }`. `set_keep_screen_on` delegates to
/// `AndroidApp::set_window_flags` (`GameActivity_setWindowFlags`, which
/// marshals window-flag updates onto the UI thread internally without changing
/// the locked 61-ID `MessageId` wire table).
#[derive(Clone)]
pub struct AndroidPlatform {
    app: AndroidApp,
    storage: Arc<Mutex<StorageState>>,
}

impl AndroidPlatform {
    /// Wrap the `GameActivity` handle and initialize storage recovery state.
    pub fn new(app: AndroidApp) -> Self {
        Self {
            app,
            storage: Arc::new(Mutex::new(StorageState::new())),
        }
    }

    /// Borrow the underlying `AndroidApp` handle.
    pub fn app(&self) -> &AndroidApp {
        &self.app
    }

    /// Lock the corrupted-key tracker. Recovers a poisoned lock so a panic on
    /// another thread cannot disable storage recovery.
    fn storage_state(&self) -> std::sync::MutexGuard<'_, StorageState> {
        self.storage
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }
}

impl AndroidPlatform {
    /// A key rejected before dispatch must still get a `StorageEvent` reply:
    /// returning silently leaves the caller waiting forever.
    fn reject_storage_key(&self, operation: &str, key: &str, code: &str) {
        log::warn!("storage {operation} rejected ({code}) for key {key:?}");
        let reply = serde_json::json!({ "key": key, "error": code }).to_string();
        if !crate::jni::push_event(PlatformEvent::StorageEvent(reply.into_bytes())) {
            log::warn!("storage {operation} rejection dropped: event queue full");
        }
    }

    fn dispatch_wire(&self, id: MessageId, payload: &[u8]) {
        crate::jni::dispatch(id, payload);
    }

    fn dispatch_ad(&self, id: MessageId, payload: &[u8]) {
        #[cfg(any(feature = "admob", feature = "levelplay"))]
        {
            self.dispatch_wire(id, payload);
        }
        #[cfg(not(any(feature = "admob", feature = "levelplay")))]
        {
            let _ = payload;
            log::warn!("[ui-thread] {:?} dropped: no ad feature compiled in", id);
        }
    }

    fn dispatch_billing(&self, id: MessageId, payload: &[u8]) {
        #[cfg(feature = "play-billing")]
        {
            self.dispatch_wire(id, payload);
        }
        #[cfg(not(feature = "play-billing"))]
        {
            let _ = payload;
            log::warn!("[ui-thread] {:?} dropped: billing-googleplay disabled", id);
        }
    }

    fn dispatch_games(&self, id: MessageId, payload: &[u8]) {
        #[cfg(feature = "play-games")]
        {
            self.dispatch_wire(id, payload);
        }
        #[cfg(not(feature = "play-games"))]
        {
            let _ = payload;
            log::warn!("[ui-thread] {:?} dropped: play-games disabled", id);
        }
    }

    fn dispatch_feature(&self, command: UiCommand) {
        match command {
            UiCommand::ShowInterstitialAd { placement } => self.dispatch_ad(
                MessageId::AD_SHOW_INTERSTITIAL,
                &services::ad_placement_payload(&placement),
            ),
            UiCommand::ShowRewardedAd { placement } => self.dispatch_ad(
                MessageId::AD_SHOW_REWARDED,
                &services::ad_placement_payload(&placement),
            ),
            UiCommand::Purchase { product_type, sku } => self.dispatch_billing(
                MessageId::BILLING_PURCHASE,
                &services::billing_purchase_payload(product_type, &sku),
            ),
            UiCommand::RestorePurchases => self.dispatch_billing(
                MessageId::BILLING_RESTORE,
                &services::billing_restore_payload(),
            ),
            UiCommand::SignInPlayGames => self.dispatch_games(MessageId::GPGS_SIGN_IN, b"{}"),
            UiCommand::ShowLeaderboard { board_id } => self.dispatch_games(
                MessageId::GPGS_SHOW_LEADERBOARD,
                &services::gpgs_leaderboard_payload(Some(&board_id)),
            ),
            UiCommand::SubmitScore { board_id, score } => self.dispatch_games(
                MessageId::GPGS_SUBMIT_SCORE,
                &services::gpgs_score_payload(&board_id, score),
            ),
            other => log::info!("[ui-thread] {other}"),
        }
    }
}

impl UiDispatcher for AndroidPlatform {
    fn dispatch(&self, command: UiCommand) {
        // The JNI hop itself never touches an Android SDK object on the game
        // thread. Java `EngineShim.dispatch` posts SDK work with
        // `activity.runOnUiThread { ... }`.
        match command {
            UiCommand::OpenUrl { url } => {
                self.dispatch_wire(MessageId::OPEN_URL, &services::string_payload(&url))
            }
            UiCommand::Toast { message } => {
                self.dispatch_wire(MessageId::TOAST, &services::string_payload(&message))
            }
            UiCommand::ExitToHome => self.dispatch_wire(MessageId::EXIT_TO_HOME, &[]),
            UiCommand::FinishActivity => self.dispatch_wire(MessageId::FINISH_ACTIVITY, &[]),
            UiCommand::HandleScreenshot {
                file,
                width,
                height,
                label,
                action,
            } => {
                let payload = serde_json::json!({
                    "file": file,
                    "width": width,
                    "height": height,
                    "label": label,
                    "action": action,
                });
                self.dispatch_wire(MessageId::SCREENSHOT_HANDLE, payload.to_string().as_bytes());
            }
            UiCommand::ReadClipboard => self.dispatch_wire(MessageId::CLIPBOARD_READ, &[]),
            UiCommand::ShowIme {
                initial,
                hint,
                max_len,
            } => {
                let payload = serde_json::json!({
                    "initial": initial,
                    "hint": hint,
                    "max_len": max_len,
                });
                self.dispatch_wire(MessageId::IME_SHOW, payload.to_string().as_bytes());
            }
            UiCommand::HideIme => self.dispatch_wire(MessageId::IME_HIDE, &[]),
            other => self.dispatch_feature(other),
        }
    }
}

impl HapticService for AndroidPlatform {
    fn play(&self, kind: HapticKind) {
        self.dispatch_wire(MessageId::HAPTIC, &services::haptic_payload(kind));
    }

    fn play_primitive(&self, primitive: HapticPrimitive, intensity: f32) {
        self.dispatch_wire(
            MessageId::HAPTIC_PRIMITIVE,
            &services::haptic_primitive_payload(primitive, intensity),
        );
    }
}

impl StorageService for AndroidPlatform {
    fn internal_data_dir(&self) -> Option<PathBuf> {
        self.app.internal_data_path()
    }

    fn read(&self, key: &str) {
        if validate_key(key).is_err() {
            self.reject_storage_key("read", key, "bad_payload");
            return;
        }
        self.dispatch_wire(MessageId::STORAGE_READ, &services::storage_key_payload(key));
    }

    fn save(&self, key: &str, value: &[u8]) {
        if validate_key(key).is_err() {
            self.reject_storage_key("save", key, "bad_payload");
            return;
        }
        if !services::storage_value_fits(key, value.len()) {
            self.reject_storage_key("save", key, "value_too_large");
            return;
        }
        // A successful write replaces the ciphertext, so a key that failed to
        // decrypt is no longer corrupted.
        self.storage_state().clear(key);
        self.dispatch_wire(
            MessageId::STORAGE_WRITE,
            &services::storage_value_payload(key, value),
        );
    }

    fn delete(&self, key: &str) {
        if validate_key(key).is_err() {
            self.reject_storage_key("delete", key, "bad_payload");
            return;
        }
        self.storage_state().clear(key);
        self.dispatch_wire(
            MessageId::STORAGE_DELETE,
            &services::storage_key_payload(key),
        );
    }

    fn list(&self) {
        self.dispatch_wire(MessageId::STORAGE_LIST, b"{}");
    }

    fn flush(&self) {
        self.dispatch_wire(MessageId::STORAGE_FLUSH, &services::storage_flush_payload());
    }
}

#[cfg(any(feature = "admob", feature = "levelplay"))]
impl mp_platform::AdService for AndroidPlatform {
    fn load_app_open(&self, placement: &str) {
        self.dispatch_ad(
            MessageId::AD_LOAD_APP_OPEN,
            &services::ad_placement_payload(placement),
        );
    }
    fn show_app_open(&self, placement: &str) {
        self.dispatch_ad(
            MessageId::AD_SHOW_APP_OPEN,
            &services::ad_placement_payload(placement),
        );
    }
    fn load_rewarded_interstitial(&self, placement: &str) {
        self.dispatch_ad(
            MessageId::AD_LOAD_REWARDED_INTERSTITIAL,
            &services::ad_placement_payload(placement),
        );
    }
    fn show_rewarded_interstitial(&self, placement: &str) {
        self.dispatch_ad(
            MessageId::AD_SHOW_REWARDED_INTERSTITIAL,
            &services::ad_placement_payload(placement),
        );
    }
    fn load_native(&self, placement: &str) {
        self.dispatch_ad(
            MessageId::AD_LOAD_NATIVE,
            &services::ad_placement_payload(placement),
        );
    }
    fn show_native(&self, placement: &str, rect: [i32; 4], dark: bool) {
        self.dispatch_ad(
            MessageId::AD_SHOW_NATIVE,
            &services::ad_native_payload(placement, rect, dark),
        );
    }
    fn hide_native(&self) {
        self.dispatch_ad(MessageId::AD_HIDE_NATIVE, &[]);
    }
    fn load_interstitial(&self, placement: &str) {
        self.dispatch_ad(
            MessageId::AD_LOAD_INTERSTITIAL,
            &services::ad_placement_payload(placement),
        );
    }

    fn show_interstitial(&self, placement: &str) {
        self.dispatch_ad(
            MessageId::AD_SHOW_INTERSTITIAL,
            &services::ad_placement_payload(placement),
        );
    }

    fn load_rewarded(&self, placement: &str) {
        self.dispatch_ad(
            MessageId::AD_LOAD_REWARDED,
            &services::ad_placement_payload(placement),
        );
    }

    fn show_rewarded(&self, placement: &str) {
        self.dispatch_ad(
            MessageId::AD_SHOW_REWARDED,
            &services::ad_placement_payload(placement),
        );
    }

    fn request_consent(&self) {
        self.dispatch_ad(MessageId::CONSENT_REQUEST, &services::consent_payload());
    }

    fn consent_status(&self) {
        self.dispatch_ad(MessageId::CONSENT_STATUS, &services::consent_payload());
    }

    fn show_privacy_options(&self) {
        self.dispatch_ad(
            MessageId::CONSENT_PRIVACY_OPTIONS,
            &services::consent_payload(),
        );
    }

    fn load_banner(&self, placement: &str) {
        self.dispatch_ad(
            MessageId::AD_LOAD_BANNER,
            &services::ad_placement_payload(placement),
        );
    }

    fn show_banner(&self, placement: &str) {
        self.dispatch_ad(
            MessageId::AD_SHOW_BANNER,
            &services::ad_placement_payload(placement),
        );
    }

    fn hide_banner(&self) {
        self.dispatch_ad(MessageId::AD_HIDE_BANNER, &[]);
    }

    fn destroy_banner(&self) {
        self.dispatch_ad(MessageId::AD_DESTROY_BANNER, &[]);
    }
}

#[cfg(feature = "play-billing")]
impl mp_platform::BillingService for AndroidPlatform {
    fn query_products(&self, product_type: BillingProductType, product_ids: &[&str]) {
        self.dispatch_billing(
            MessageId::BILLING_QUERY_PRODUCTS,
            &services::billing_query_payload(product_type, product_ids),
        );
    }

    fn purchase(&self, product_type: BillingProductType, product_id: &str) {
        self.dispatch_billing(
            MessageId::BILLING_PURCHASE,
            &services::billing_purchase_payload(product_type, product_id),
        );
    }

    fn restore(&self) {
        self.dispatch_billing(
            MessageId::BILLING_RESTORE,
            &services::billing_restore_payload(),
        );
    }

    fn acknowledge_purchase(&self, token: &str) {
        self.dispatch_billing(
            MessageId::BILLING_ACKNOWLEDGE,
            &services::billing_token_payload(token),
        );
    }

    fn consume_purchase(&self, token: &str) {
        self.dispatch_billing(
            MessageId::BILLING_CONSUME,
            &services::billing_token_payload(token),
        );
    }
}

#[cfg(feature = "play-games")]
impl mp_platform::GameServices for AndroidPlatform {
    fn request_sign_in(&self) {
        self.dispatch_games(MessageId::GPGS_SIGN_IN, b"{}");
    }

    fn unlock_achievement(&self, id: &str) {
        self.dispatch_games(
            MessageId::GPGS_UNLOCK_ACHIEVEMENT,
            &services::gpgs_achievement_payload(id, None),
        );
    }

    fn increment_achievement(&self, id: &str, steps: u32) {
        self.dispatch_games(
            MessageId::GPGS_INCREMENT_ACHIEVEMENT,
            &services::gpgs_achievement_payload(id, Some(steps)),
        );
    }

    fn show_achievements_ui(&self) {
        self.dispatch_games(MessageId::GPGS_SHOW_ACHIEVEMENTS, b"{}");
    }

    fn submit_score(&self, leaderboard_id: &str, score: i64) {
        self.dispatch_games(
            MessageId::GPGS_SUBMIT_SCORE,
            &services::gpgs_score_payload(leaderboard_id, score),
        );
    }

    fn show_leaderboard_ui(&self, leaderboard_id: Option<&str>) {
        self.dispatch_games(
            MessageId::GPGS_SHOW_LEADERBOARD,
            &services::gpgs_leaderboard_payload(leaderboard_id),
        );
    }

    fn submit_event(&self, event_id: &str, amount: u64) {
        self.dispatch_games(
            MessageId::GPGS_SUBMIT_EVENT,
            &services::gpgs_event_payload(event_id, amount),
        );
    }

    fn snapshot_open(&self, name: &str, create: bool) {
        if !services::gpgs_snapshot_open_fits(name, create) {
            let reply = serde_json::json!({
                "op": "snapshot_open",
                "name": name,
                "ok": false,
                "error": "payload_too_large"
            })
            .to_string()
            .into_bytes();
            crate::jni::push_event(PlatformEvent::OpResult(reply));
            return;
        }
        self.dispatch_games(
            MessageId::GPGS_SNAPSHOT_OPEN,
            &services::gpgs_snapshot_open_payload(name, create),
        );
    }

    fn snapshot_read(&self, name: &str) {
        if !services::gpgs_snapshot_read_fits(name) {
            let reply = serde_json::json!({
                "op": "snapshot_read",
                "name": name,
                "ok": false,
                "error": "payload_too_large"
            })
            .to_string()
            .into_bytes();
            crate::jni::push_event(PlatformEvent::OpResult(reply));
            return;
        }
        self.dispatch_games(
            MessageId::GPGS_SNAPSHOT_READ,
            &services::gpgs_snapshot_read_payload(name),
        );
    }

    fn snapshot_commit(
        &self,
        name: &str,
        value: &[u8],
        policy: mp_platform::SnapshotConflictPolicy,
    ) {
        if !services::gpgs_snapshot_commit_fits(name, value.len(), policy) {
            let reply = serde_json::json!({
                "op": "snapshot_commit",
                "name": name,
                "ok": false,
                "error": "payload_too_large"
            })
            .to_string()
            .into_bytes();
            crate::jni::push_event(PlatformEvent::OpResult(reply));
            return;
        }
        self.dispatch_games(
            MessageId::GPGS_SNAPSHOT_COMMIT,
            &services::gpgs_snapshot_commit_payload(name, value, policy),
        );
    }
}

impl PlatformServices for AndroidPlatform {
    fn name(&self) -> &'static str {
        "android"
    }

    fn can_present(&self) -> bool {
        true
    }

    fn set_keep_screen_on(&self, keep_on: bool) {
        let flag = WindowManagerFlags::KEEP_SCREEN_ON;
        if keep_on {
            self.app.set_window_flags(flag, WindowManagerFlags::empty());
        } else {
            self.app.set_window_flags(WindowManagerFlags::empty(), flag);
        }
    }

    fn haptics(&self) -> &dyn HapticService {
        self
    }

    fn storage(&self) -> &dyn StorageService {
        self
    }

    #[cfg(any(feature = "admob", feature = "levelplay"))]
    fn ads(&self) -> Option<&dyn mp_platform::AdService> {
        Some(self)
    }

    #[cfg(feature = "play-billing")]
    fn billing(&self) -> Option<&dyn mp_platform::BillingService> {
        Some(self)
    }

    #[cfg(feature = "play-games")]
    fn game_services(&self) -> Option<&dyn mp_platform::GameServices> {
        Some(self)
    }

    fn poll_event(&self) -> Option<PlatformEvent> {
        crate::jni::poll_event()
    }
}
