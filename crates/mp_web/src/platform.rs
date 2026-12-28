//! Browser platform services: identity, event FIFO, haptics/UI no-ops, draining.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use mp_platform::{
    AdService, BillingService, GameServices, HapticKind, HapticService, PlatformEvent,
    PlatformServices, StorageService, UiCommand, UiDispatcher,
};
use mp_runtime::host_requests::ImeRequest;
use mp_runtime::{GameApp, HapticRequest, StorageRequest};

/// Browser platform backed only by namespaced `localStorage` and an event FIFO.
#[derive(Clone, Debug)]
pub struct BrowserPlatform {
    namespace: String,
    events: Arc<Mutex<VecDeque<PlatformEvent>>>,
}

impl BrowserPlatform {
    /// Create a platform for a project id, sanitizing its storage namespace.
    pub fn new(namespace: impl Into<String>) -> Self {
        Self {
            namespace: sanitize_namespace(&namespace.into()),
            events: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    /// Sanitized namespace used as the logical key prefix.
    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    pub(crate) fn enqueue(&self, event: PlatformEvent) {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push_back(event);
    }
}

fn sanitize_namespace(namespace: &str) -> String {
    let cleaned: String = namespace
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
        .take(128)
        .collect();
    if cleaned.is_empty() {
        "default".to_owned()
    } else {
        cleaned
    }
}

impl UiDispatcher for BrowserPlatform {
    fn dispatch(&self, command: UiCommand) {
        log::info!("browser platform ignores unsupported UI command: {command}");
    }
}

impl HapticService for BrowserPlatform {
    fn play(&self, kind: HapticKind) {
        log::debug!("browser platform ignores haptic: {kind:?}");
    }
}

impl PlatformServices for BrowserPlatform {
    fn name(&self) -> &'static str {
        "browser"
    }

    fn can_present(&self) -> bool {
        true
    }

    fn set_keep_screen_on(&self, keep_on: bool) {
        log::debug!("browser platform ignores keep_screen_on={keep_on}");
    }

    fn haptics(&self) -> &dyn HapticService {
        self
    }

    fn storage(&self) -> &dyn StorageService {
        self
    }

    fn ads(&self) -> Option<&dyn AdService> {
        None
    }

    fn billing(&self) -> Option<&dyn BillingService> {
        None
    }

    fn game_services(&self) -> Option<&dyn GameServices> {
        None
    }

    fn poll_event(&self) -> Option<PlatformEvent> {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pop_front()
    }
}

/// Drain runtime requests into the browser platform and poll replies back.
#[allow(dead_code)]
pub(crate) fn drain_platform(
    app: &mut GameApp,
    platform: &BrowserPlatform,
    window: &web_sys::Window,
) -> Result<(), crate::WebError> {
    for request in app.take_haptics() {
        match request {
            HapticRequest::Kind(kind) => platform.haptics().play(kind),
            HapticRequest::Primitive {
                primitive,
                intensity,
            } => platform.haptics().play_primitive(primitive, intensity),
        }
    }
    while app.take_clipboard_request() {
        platform.dispatch(UiCommand::ReadClipboard);
    }
    while let Some(request) = app.take_ime_request() {
        match request {
            ImeRequest::Show {
                initial,
                hint,
                max_len,
            } => platform.dispatch(UiCommand::ShowIme {
                initial,
                hint,
                max_len,
            }),
            ImeRequest::Hide => platform.dispatch(UiCommand::HideIme),
        }
    }
    for request in app.take_storage_requests() {
        match request {
            StorageRequest::Read { key } => platform.storage().read(&key),
            StorageRequest::Save { key, value } => platform.storage().save(&key, &value),
            StorageRequest::Delete { key } => platform.storage().delete(&key),
            StorageRequest::List => platform.storage().list(),
            StorageRequest::Flush => platform.storage().flush(),
        }
    }
    for request in app.drain_ad_requests() {
        crate::portal_bridge::dispatch_ad_request(window, &request, platform);
    }
    app.drain_billing_requests().for_each(drop);
    app.drain_games_requests().for_each(drop);
    while app.take_screenshot_request().is_some() {
        log::debug!("browser platform ignores screenshot request");
    }
    while let Some(event) = platform.poll_event() {
        match event {
            PlatformEvent::StorageEvent(payload) => {
                app.apply_storage_reply(mp_platform::decode_reply(&payload));
            }
            PlatformEvent::AdEvent(_) | PlatformEvent::BannerEvent(_) => {
                if let Some(reply) = mp_platform::decode_ad_event(&event) {
                    app.push_ad_event(reply);
                }
            }
            PlatformEvent::BackPress => app.push_back_press(),
            other => log::debug!("browser platform ignores event: {other:?}"),
        }
    }
    Ok(())
}
