//! Browser platform services: identity, event FIFO, haptics/UI no-ops, draining.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use mp_platform::storage::StorageError;
use mp_platform::storage::browser::sanitize_browser_namespace;
use mp_platform::{
    AdService, BillingService, GameServices, HapticKind, HapticService, PlatformEvent,
    PlatformServices, StorageService, UiCommand, UiDispatcher,
};
use mp_runtime::host_requests::{ImeRequest, MAX_STORAGE_REPLIES};
use mp_runtime::{GameApp, HapticRequest, StorageRequest};

/// Browser platform with startup-selected namespaced `localStorage` or session RAM.
#[derive(Clone, Debug)]
pub struct BrowserPlatform {
    namespace: String,
    events: Arc<Mutex<VecDeque<PlatformEvent>>>,
    /// Startup accessor outcome shared by all clones; operations never change the mode.
    pub(crate) storage_probe: Result<bool, StorageError>,
}

impl BrowserPlatform {
    /// Sanitize the namespace and probe once; unavailable accessors select session RAM.
    /// Other probe failures are retained for startup hydration to report.
    pub fn new(namespace: impl Into<String>) -> Self {
        Self {
            namespace: sanitize_browser_namespace(&namespace.into()),
            events: Arc::new(Mutex::new(VecDeque::new())),
            storage_probe: crate::platform_storage::probe_storage(),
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

    fn pending_storage_events(&self) -> usize {
        self.events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .filter(|event| matches!(event, PlatformEvent::StorageEvent(_)))
            .count()
    }

    fn take_storage_events(&self, limit: usize) -> [Option<PlatformEvent>; MAX_STORAGE_REPLIES] {
        let mut events = self
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let count = limit.min(MAX_STORAGE_REPLIES);
        std::array::from_fn(|index| {
            if index >= count {
                return None;
            }
            let position = events
                .iter()
                .position(|event| matches!(event, PlatformEvent::StorageEvent(_)))?;
            events.remove(position)
        })
    }

    fn pending_other_events(&self) -> usize {
        self.events
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .filter(|event| !matches!(event, PlatformEvent::StorageEvent(_)))
            .count()
    }

    fn take_other_event(&self) -> Option<PlatformEvent> {
        let mut events = self
            .events
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let position = events
            .iter()
            .position(|event| !matches!(event, PlatformEvent::StorageEvent(_)))?;
        events.remove(position)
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

/// Service one bounded storage turn per RAF, independently of fixed tick count.
/// Other platform completions are consumed only from their entry snapshot.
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
    let pending = platform.pending_storage_events();
    if platform.storage_is_persistent() {
        let budget = app.storage_reply_slots_remaining().saturating_sub(pending);
        let requests = app.take_storage_request_batch(budget);
        for request in requests.into_iter().flatten() {
            match request {
                StorageRequest::Read { key } => platform.storage().read(&key),
                StorageRequest::Save { key, value } => platform.storage().save(&key, &value),
                StorageRequest::Delete { key } => platform.storage().delete(&key),
                StorageRequest::List => platform.storage().list(),
                StorageRequest::Flush => platform.storage().flush(),
            }
        }
    } else if pending != 0 {
        return Err(crate::WebError::new(
            "unexpected storage completion in nonpersistent session",
        ));
    } else if let Err(error) = &platform.storage_probe {
        return Err(crate::WebError::new(format!(
            "browser storage startup failed: {error}"
        )));
    } else {
        mp_runtime::host_requests::drain_memory_storage(app);
    }
    for request in app.drain_ad_requests() {
        crate::portal_bridge::dispatch_ad_request(window, &request, platform);
    }
    app.drain_billing_requests().for_each(drop);
    app.drain_games_requests().for_each(drop);
    while app.take_screenshot_request().is_some() {
        log::debug!("browser platform ignores screenshot request");
    }
    let completions = platform.take_storage_events(app.storage_reply_slots_remaining());
    let other_count = platform.pending_other_events();
    for event in completions.into_iter().flatten() {
        if let PlatformEvent::StorageEvent(payload) = event {
            app.apply_storage_reply(mp_platform::decode_reply(&payload));
        }
    }
    for _ in 0..other_count {
        let Some(event) = platform.take_other_event() else {
            break;
        };
        match event {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_event_snapshots_preserve_fifo_capacity_and_other_events() {
        let platform = BrowserPlatform {
            namespace: "test".into(),
            events: Arc::new(Mutex::new(VecDeque::new())),
            storage_probe: Ok(true),
        };
        platform.enqueue(PlatformEvent::BackPress);
        for index in 0..=MAX_STORAGE_REPLIES {
            platform.enqueue(PlatformEvent::StorageEvent(vec![index as u8]));
        }
        assert!(platform.take_storage_events(0).iter().all(Option::is_none));
        let captured = platform.take_storage_events(MAX_STORAGE_REPLIES);
        platform.enqueue(PlatformEvent::StorageEvent(vec![99]));
        for (index, event) in captured.into_iter().enumerate() {
            assert!(matches!(event, Some(PlatformEvent::StorageEvent(payload))
                if payload == [index as u8]));
        }
        assert_eq!(platform.pending_storage_events(), 2);
        assert_eq!(platform.pending_other_events(), 1);
        assert!(matches!(
            platform.take_other_event(),
            Some(PlatformEvent::BackPress)
        ));
        let retained = platform.take_storage_events(1);
        assert!(
            matches!(&retained[0], Some(PlatformEvent::StorageEvent(payload))
            if payload == &[MAX_STORAGE_REPLIES as u8])
        );
        assert!(retained[1..].iter().all(Option::is_none));
        assert_eq!(platform.pending_storage_events(), 1);
    }
}
