//! Bounded game-to-host requests; haptics never allocate.
use mp_platform::storage::StorageReply;
use mp_platform::storage::{StorageError, SyncStorage};
use mp_platform::{HapticKind, HapticPrimitive};

use crate::GameApp;
mod ads;
mod input_bridge;
mod screenshot;
mod services;
mod storage_origin;
mod storage_pending;
mod storage_turn;
pub use ads::{AdRequest, AdState};
pub use input_bridge::{
    ClipboardReply, ImeEvent, ImeEventKind, ImeRequest, MAX_CLIPBOARD_BYTES, MAX_CLIPBOARD_REPLIES,
    MAX_CLIPBOARD_REQUESTS, MAX_IME_EVENTS, MAX_IME_REQUESTS, MAX_IME_TEXT_BYTES,
};
pub use screenshot::{
    MAX_SCREENSHOT_REPLIES, MAX_SCREENSHOT_REQUESTS, ScreenshotAction, ScreenshotCapture,
    ScreenshotReply, ScreenshotRequest,
};
pub use services::{BillingRequest, GamesRequest};
use storage_origin::{StorageEnvelope, StorageOrigin, StorageOrigins};

/// Maximum haptic requests constant.
pub const MAX_HAPTIC_REQUESTS: usize = 32;
/// Maximum storage requests constant.
pub const MAX_STORAGE_REQUESTS: usize = 16;
/// Maximum storage replies constant.
pub const MAX_STORAGE_REPLIES: usize = 16;
/// Maximum url requests constant.
pub const MAX_URL_REQUESTS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
/// Haptic request enumeration.
pub enum HapticRequest {
    /// Kind variant.
    Kind(HapticKind),
    /// Primitive variant.
    Primitive {
        /// Primitive.
        primitive: HapticPrimitive,
        /// Intensity.
        intensity: f32,
    },
}

impl From<HapticKind> for HapticRequest {
    fn from(kind: HapticKind) -> Self {
        Self::Kind(kind)
    }
}

impl From<(HapticPrimitive, f32)> for HapticRequest {
    fn from((primitive, intensity): (HapticPrimitive, f32)) -> Self {
        Self::Primitive {
            primitive,
            intensity: intensity.clamp(0., 1.),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// Storage request enumeration.
pub enum StorageRequest {
    /// Read a stored value by key.
    Read {
        /// Key.
        key: String,
    },
    /// Persist a value under a key.
    Save {
        /// Key.
        key: String,
        /// Value.
        value: Vec<u8>,
    },
    /// Delete a stored key.
    Delete {
        /// Key.
        key: String,
    },
    /// List variant.
    List,
    /// Flush variant.
    Flush,
}

fn storage_error_reply(key: Option<String>, error: StorageError) -> StorageReply {
    match error {
        StorageError::NotFound => {
            key.map_or(StorageReply::Invalid, |key| StorageReply::Missing { key })
        }
        StorageError::CorruptedOrInvalidated => key.map_or(
            StorageReply::Failed {
                key: None,
                reason: "corrupted".to_owned(),
            },
            |key| StorageReply::Corrupted { key },
        ),
        StorageError::InvalidKey(_) => StorageReply::BadPayload { key },
        StorageError::Unsupported => StorageReply::Failed {
            key,
            reason: "unsupported".to_owned(),
        },
        StorageError::QuotaExceeded(message) => StorageReply::Failed {
            key,
            reason: format!("quota: {message}"),
        },
        StorageError::Io(message) => StorageReply::Failed {
            key,
            reason: format!("io: {message}"),
        },
    }
}

pub(crate) struct Queue<T, const N: usize> {
    slots: Box<[Option<T>]>,
    head: usize,
    len: usize,
    dropped: u32,
}

impl<T, const N: usize> Queue<T, N> {
    pub(crate) fn new() -> Self {
        let mut slots = Vec::with_capacity(N);
        slots.resize_with(N, || None);
        Self {
            slots: slots.into_boxed_slice(),
            head: 0,
            len: 0,
            dropped: 0,
        }
    }
    pub(crate) fn is_full(&self) -> bool {
        self.len == N
    }
    pub(crate) fn push(&mut self, value: T) -> bool {
        if self.len == N {
            self.dropped = self.dropped.saturating_add(1);
            return false;
        }
        self.slots[(self.head + self.len) % N] = Some(value);
        self.len += 1;
        true
    }
    pub(crate) fn pop(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }
        let result = self.slots[self.head].take();
        self.head = (self.head + 1) % N;
        self.len -= 1;
        result
    }
}

pub(crate) struct HostRequests {
    haptics: Queue<HapticRequest, MAX_HAPTIC_REQUESTS>,
    haptics_enabled: bool,
    open_urls: Queue<String, MAX_URL_REQUESTS>,
    exit_to_home: bool,
    storage: Queue<StorageEnvelope<StorageRequest>, MAX_STORAGE_REQUESTS>,
    external_storage: bool,
    memory_storage: Option<crate::MemoryStorage>,
    storage_origins: StorageOrigins,
    pending_storage: storage_pending::PendingStorage,
    pub(crate) back: bool,
    replies: Queue<StorageEnvelope<StorageReply>, MAX_STORAGE_REPLIES>,
    ads: Queue<AdRequest, 16>,
    ad_events: ads::AdEvents,
    consent_events: Queue<mp_platform::ConsentReply, 16>,
    consent_state: Option<mp_platform::ConsentReply>,
    pub(crate) services: services::ServiceQueues,
    pub(crate) screenshots: screenshot::ScreenshotQueues,
    pub(crate) input_bridge: input_bridge::InputBridgeQueues,
    resumed: bool,
}

impl HostRequests {
    pub(crate) fn new(external_storage: bool) -> Self {
        Self {
            haptics: Queue::new(),
            haptics_enabled: true,
            open_urls: Queue::new(),
            exit_to_home: false,
            storage: Queue::new(),
            external_storage,
            memory_storage: None,
            storage_origins: StorageOrigins::new(),
            pending_storage: storage_pending::PendingStorage::new(),
            back: false,
            replies: Queue::new(),
            ads: Queue::new(),
            ad_events: ads::AdEvents::new(),
            consent_events: Queue::new(),
            consent_state: None,
            services: services::ServiceQueues::new(),
            screenshots: screenshot::ScreenshotQueues::new(),
            input_bridge: input_bridge::InputBridgeQueues::new(),
            resumed: false,
        }
    }
}

impl GameApp {
    /// Convert UI detent transitions queued for this tick into tactile ticks.
    pub(crate) fn flush_ui_detent_haptics(&mut self) {
        let ticks = self
            .ui_events
            .as_slice()
            .iter()
            .filter(|event| matches!(event, crate::ui::WidgetEvent::DetentTick { .. }))
            .count() as u32;
        for _ in 0..ticks {
            self.request_haptic((HapticPrimitive::Tick, 1.0));
        }
    }
    /// Enable or disable runtime haptic feedback (gates `trigger_haptic`,
    /// `request_haptic`, UI detent ticks, and touch-down feedback).
    pub fn set_haptics_enabled(&mut self, enabled: bool) {
        self.host_requests.haptics_enabled = enabled;
    }
    /// Haptics enabled.
    pub fn haptics_enabled(&self) -> bool {
        self.host_requests.haptics_enabled
    }
    /// Enqueue a gated tactile kind request; returns `false` when disabled or full.
    pub fn trigger_haptic(&mut self, kind: HapticKind) -> bool {
        if !self.host_requests.haptics_enabled {
            return false;
        }
        self.host_requests.haptics.push(kind.into())
    }
    /// Enqueue tactile feedback. A full queue or disabled setting rejects the request.
    pub fn request_haptic(&mut self, request: impl Into<HapticRequest>) -> bool {
        if !self.host_requests.haptics_enabled {
            return false;
        }
        self.host_requests.haptics.push(request.into())
    }
    /// Enqueue an external URL open request (`EG-02`).
    pub fn request_open_url(&mut self, url: impl Into<String>) -> bool {
        self.host_requests.open_urls.push(url.into())
    }
    /// Take open url requests.
    pub fn take_open_url_requests(&mut self) -> impl Iterator<Item = String> + '_ {
        std::iter::from_fn(|| self.host_requests.open_urls.pop())
    }
    /// Dropped open url count.
    pub fn dropped_open_url_count(&self) -> u32 {
        self.host_requests.open_urls.dropped
    }
    /// Request moving the app task to the home screen (`EG-02`).
    pub fn request_exit_to_home(&mut self) {
        self.host_requests.exit_to_home = true;
    }
    /// Take exit to home request.
    pub fn take_exit_to_home_request(&mut self) -> bool {
        std::mem::take(&mut self.host_requests.exit_to_home)
    }
    /// Drain on the host after each fixed tick.
    pub fn take_haptics(&mut self) -> impl Iterator<Item = HapticRequest> + '_ {
        std::iter::from_fn(|| self.host_requests.haptics.pop())
    }
    /// Dropped haptic count.
    pub fn dropped_haptic_count(&self) -> u32 {
        self.host_requests.haptics.dropped
    }
    /// Queue host-owned storage work; keyed script replies retain namespace routing.
    pub fn request_storage(&mut self, request: StorageRequest) -> bool {
        self.request_storage_with_origin(request, StorageOrigin::Host)
    }
    /// Take serviceable requests, registering unkeyed ownership on dispatch.
    /// Hosts with queued provider completions should use a budgeted batch instead.
    pub fn take_storage_requests(&mut self) -> impl Iterator<Item = StorageRequest> + '_ {
        let mut remaining = self
            .host_requests
            .storage
            .len
            .min(self.storage_reply_slots_remaining());
        std::iter::from_fn(move || {
            if remaining == 0 {
                return None;
            }
            remaining -= 1;
            self.pop_storage_request()
        })
    }
    /// Dropped storage count.
    pub fn dropped_storage_count(&self) -> u32 {
        self.host_requests.storage.dropped
    }
    /// Deliver a platform storage result into the app-owned memory view and
    /// enqueue it once for game code to drain via [`Self::take_storage_reply`].
    ///
    /// **Host-only**: game systems must drain replies with
    /// [`Self::take_storage_reply`] and read [`Self::storage`]. Do not pass a
    /// drained reply back into `apply_storage_reply` inside a drain loop.
    pub fn apply_storage_reply(&mut self, reply: StorageReply) {
        let origin = self.host_requests.storage_origins.complete(&reply);
        let cache_read = self
            .host_requests
            .pending_storage
            .complete(&reply, &mut self.storage);
        let reply = match reply {
            StorageReply::Value { key, value } => {
                if !cache_read || self.host_requests.pending_storage.has_mutation(&key) {
                    StorageReply::Value { key, value }
                } else {
                    match self.storage.set_from_reply(&key, &value) {
                        Ok(()) | Err(StorageError::QuotaExceeded(_)) => {
                            StorageReply::Value { key, value }
                        }
                        Err(error) => storage_error_reply(Some(key), error),
                    }
                }
            }
            StorageReply::Missing { key } => {
                if !cache_read || self.host_requests.pending_storage.has_mutation(&key) {
                    StorageReply::Missing { key }
                } else {
                    match self.storage.remove_from_reply(&key) {
                        Ok(()) => StorageReply::Missing { key },
                        Err(error) => storage_error_reply(Some(key), error),
                    }
                }
            }
            StorageReply::Deleted { key } => {
                if !cache_read || self.host_requests.pending_storage.has_mutation(&key) {
                    StorageReply::Deleted { key }
                } else {
                    match self.storage.remove_from_reply(&key) {
                        Ok(()) => StorageReply::Deleted { key },
                        Err(error) => storage_error_reply(Some(key), error),
                    }
                }
            }
            StorageReply::Corrupted { key } => {
                if !cache_read || self.host_requests.pending_storage.has_mutation(&key) {
                    StorageReply::Corrupted { key }
                } else {
                    match self.storage.remove_from_reply(&key) {
                        Ok(()) => StorageReply::Corrupted { key },
                        Err(error) => storage_error_reply(Some(key), error),
                    }
                }
            }
            other => other,
        };
        self.host_requests.replies.push(StorageEnvelope {
            value: reply,
            origin,
        });
    }
    /// Consume each reply once, in host delivery order.
    ///
    /// Game code should read the updated state via [`Self::storage`] after
    /// draining; never pass the returned reply back to
    /// [`Self::apply_storage_reply`].
    pub fn take_storage_reply(&mut self) -> Option<StorageReply> {
        self.host_requests
            .replies
            .pop()
            .map(|envelope| envelope.value)
    }
    /// Consume the next script-keyed or script-flush reply, preserving host replies.
    pub fn take_script_storage_reply(&mut self) -> Option<StorageReply> {
        let len = self.host_requests.replies.len;
        let head = self.host_requests.replies.head;
        let cap = self.host_requests.replies.slots.len();
        for offset in 0..len {
            let idx = (head + offset) % cap;
            let is_script = self.host_requests.replies.slots[idx]
                .as_ref()
                .is_some_and(|envelope| envelope.origin == StorageOrigin::Script);
            if is_script {
                let taken = self.host_requests.replies.slots[idx].take();
                for shift in offset..len.saturating_sub(1) {
                    let dst = (head + shift) % cap;
                    let src = (head + shift + 1) % cap;
                    self.host_requests.replies.slots[dst] =
                        self.host_requests.replies.slots[src].take();
                }
                self.host_requests.replies.len -= 1;
                return taken.map(|envelope| envelope.value);
            }
        }
        None
    }
    /// Dropped storage reply count.
    pub fn dropped_storage_reply_count(&self) -> u32 {
        self.host_requests.replies.dropped
    }
    /// Queue Back for all systems in the next fixed tick; cleared at tick end.
    pub fn push_back_press(&mut self) {
        self.host_requests.back = true;
    }
    /// Back pressed.
    pub fn back_pressed(&self) -> bool {
        self.host_requests.back
    }
    /// Consume a queued Back press, returning whether one was pending.
    pub fn consume_back_press(&mut self) -> bool {
        std::mem::take(&mut self.host_requests.back)
    }
}

/// Service the session's independent memory FIFO outside the simulation step.
/// External-only apps retain queued work for their host provider instead.
pub fn drain_memory_storage(app: &mut GameApp) {
    if app.host_requests.external_storage {
        return;
    }
    let requests = app.take_storage_request_batch(MAX_STORAGE_REQUESTS);
    for request in requests.into_iter().flatten() {
        let reply = match request {
            StorageRequest::Read { key } => match app
                .host_requests
                .memory_storage
                .as_ref()
                .expect("accepted non-flush requests initialize memory storage")
                .read(&key)
            {
                Ok(value) => StorageReply::Value { key, value },
                Err(error) => storage_error_reply(Some(key), error),
            },
            StorageRequest::Save { key, value } => match app
                .host_requests
                .memory_storage
                .as_mut()
                .expect("accepted non-flush requests initialize memory storage")
                .set_from_reply(&key, &value)
            {
                Ok(()) => StorageReply::Written { key },
                Err(error) => {
                    if matches!(error, StorageError::QuotaExceeded(_)) {
                        app.storage.record_quota_rejection();
                    }
                    storage_error_reply(Some(key), error)
                }
            },
            StorageRequest::Delete { key } => match app
                .host_requests
                .memory_storage
                .as_mut()
                .expect("accepted non-flush requests initialize memory storage")
                .remove_from_reply(&key)
            {
                Ok(()) => StorageReply::Deleted { key },
                Err(error) => storage_error_reply(Some(key), error),
            },
            StorageRequest::List => StorageReply::Keys(
                app.host_requests
                    .memory_storage
                    .as_ref()
                    .expect("accepted non-flush requests initialize memory storage")
                    .keys(),
            ),
            StorageRequest::Flush => StorageReply::Flushed,
        };
        app.apply_storage_reply(reply);
    }
}

/// Process synchronous host storage outside gameplay systems.
pub fn drain_storage(app: &mut GameApp, storage: &impl SyncStorage) {
    let requests = app.take_storage_request_batch(MAX_STORAGE_REQUESTS);
    for request in requests.into_iter().flatten() {
        let reply = match request {
            StorageRequest::Read { key } => match storage.read(&key) {
                Ok(value) => StorageReply::Value { key, value },
                Err(error) => storage_error_reply(Some(key), error),
            },
            StorageRequest::Save { key, value } => match storage.save(&key, &value) {
                Ok(()) => StorageReply::Written { key },
                Err(error) => storage_error_reply(Some(key), error),
            },
            StorageRequest::Delete { key } => match storage.delete(&key) {
                Ok(()) => StorageReply::Deleted { key },
                Err(error) => storage_error_reply(Some(key), error),
            },
            StorageRequest::List => match storage.list() {
                Ok(keys) => StorageReply::Keys(keys),
                Err(error) => storage_error_reply(None, error),
            },
            StorageRequest::Flush => match storage.flush() {
                Ok(()) => StorageReply::Flushed,
                Err(error) => storage_error_reply(None, error),
            },
        };
        app.apply_storage_reply(reply);
    }
}
