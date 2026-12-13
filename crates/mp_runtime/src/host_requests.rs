//! Bounded game-to-host requests; haptics never allocate.
use mp_platform::storage::StorageReply;
use mp_platform::storage::{StorageError, SyncStorage};
use mp_platform::{HapticKind, HapticPrimitive};

use crate::GameApp;
mod ads;
pub use ads::{AdRequest, AdState};

pub const MAX_HAPTIC_REQUESTS: usize = 32;
pub const MAX_STORAGE_REQUESTS: usize = 16;
pub const MAX_STORAGE_REPLIES: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HapticRequest {
    Kind(HapticKind),
    Primitive {
        primitive: HapticPrimitive,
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
pub enum StorageRequest {
    Read { key: String },
    Save { key: String, value: Vec<u8> },
    Delete { key: String },
    List,
    Flush,
}

pub(crate) struct Queue<T, const N: usize> {
    slots: [Option<T>; N],
    head: usize,
    len: usize,
    dropped: u32,
}

impl<T, const N: usize> Queue<T, N> {
    pub(crate) fn new() -> Self {
        Self {
            slots: std::array::from_fn(|_| None),
            head: 0,
            len: 0,
            dropped: 0,
        }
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
    storage: Queue<StorageRequest, MAX_STORAGE_REQUESTS>,
    pub(crate) back: bool,
    replies: Queue<StorageReply, MAX_STORAGE_REPLIES>,
    ads: Queue<AdRequest, 16>,
    ad_events: ads::AdEvents,
    consent_events: Queue<mp_platform::ConsentReply, 16>,
    consent_state: Option<mp_platform::ConsentReply>,
    resumed: bool,
}

impl HostRequests {
    pub(crate) fn new() -> Self {
        Self {
            haptics: Queue::new(),
            storage: Queue::new(),
            back: false,
            replies: Queue::new(),
            ads: Queue::new(),
            ad_events: ads::AdEvents::new(),
            consent_events: Queue::new(),
            consent_state: None,
            resumed: false,
        }
    }
}

impl GameApp {
    /// Enqueue tactile feedback. A full queue rejects the request and counts it.
    pub fn request_haptic(&mut self, request: impl Into<HapticRequest>) -> bool {
        self.host_requests.haptics.push(request.into())
    }
    /// Drain on the host after each fixed tick.
    pub fn take_haptics(&mut self) -> impl Iterator<Item = HapticRequest> + '_ {
        std::iter::from_fn(|| self.host_requests.haptics.pop())
    }
    pub fn dropped_haptic_count(&self) -> u32 {
        self.host_requests.haptics.dropped
    }
    pub fn request_storage(&mut self, request: StorageRequest) -> bool {
        self.host_requests.storage.push(request)
    }
    pub fn take_storage_requests(&mut self) -> impl Iterator<Item = StorageRequest> + '_ {
        std::iter::from_fn(|| self.host_requests.storage.pop())
    }
    pub fn dropped_storage_count(&self) -> u32 {
        self.host_requests.storage.dropped
    }
    /// Deliver a platform result into the app-owned memory view.
    pub fn apply_storage_reply(&mut self, reply: StorageReply) {
        match &reply {
            StorageReply::Value { key, value } => {
                let _ = self.storage.set(key, value);
            }
            StorageReply::Missing { key }
            | StorageReply::Deleted { key }
            | StorageReply::Corrupted { key } => {
                let _ = self.storage.remove(key);
            }
            _ => {}
        }
        self.host_requests.replies.push(reply);
    }
    /// Consume each reply once, in host delivery order.
    pub fn take_storage_reply(&mut self) -> Option<StorageReply> {
        self.host_requests.replies.pop()
    }
    pub fn dropped_storage_reply_count(&self) -> u32 {
        self.host_requests.replies.dropped
    }
    /// Queue Back for all systems in the next fixed tick; cleared at tick end.
    pub fn push_back_press(&mut self) {
        self.host_requests.back = true;
    }
    pub fn back_pressed(&self) -> bool {
        self.host_requests.back
    }
}

/// Headless host service phase, outside the allocation-free simulation step.
pub fn drain_memory_storage(app: &mut GameApp) {
    loop {
        let Some(request) = app.take_storage_requests().next() else {
            break;
        };
        let reply = match request {
            StorageRequest::Read { key } => match app.storage.read(&key) {
                Ok(value) => StorageReply::Value { key, value },
                Err(StorageError::NotFound) => StorageReply::Missing { key },
                Err(_) => StorageReply::Corrupted { key },
            },
            StorageRequest::Save { key, value } => {
                if app.storage.set(&key, &value).is_ok() {
                    StorageReply::Written { key }
                } else {
                    StorageReply::BadPayload { key: Some(key) }
                }
            }
            StorageRequest::Delete { key } => {
                if app.storage.remove(&key).is_ok() {
                    StorageReply::Deleted { key }
                } else {
                    StorageReply::BadPayload { key: Some(key) }
                }
            }
            StorageRequest::List => StorageReply::Keys(app.storage.keys()),
            StorageRequest::Flush => StorageReply::Flushed,
        };
        app.apply_storage_reply(reply);
    }
}

/// Process synchronous host storage outside gameplay systems.
pub fn drain_storage(app: &mut GameApp, storage: &impl SyncStorage) {
    loop {
        let Some(request) = app.take_storage_requests().next() else {
            break;
        };
        let reply = match request {
            StorageRequest::Read { key } => match storage.read(&key) {
                Ok(value) => StorageReply::Value { key, value },
                Err(StorageError::NotFound) => StorageReply::Missing { key },
                Err(_) => StorageReply::Corrupted { key },
            },
            StorageRequest::Save { key, value } => {
                if storage.save(&key, &value).is_ok() {
                    StorageReply::Written { key }
                } else {
                    StorageReply::BadPayload { key: Some(key) }
                }
            }
            StorageRequest::Delete { key } => {
                if storage.delete(&key).is_ok() {
                    StorageReply::Deleted { key }
                } else {
                    StorageReply::BadPayload { key: Some(key) }
                }
            }
            StorageRequest::List => storage
                .list()
                .map(StorageReply::Keys)
                .unwrap_or(StorageReply::ListFailed),
            StorageRequest::Flush => {
                if storage.flush().is_ok() {
                    StorageReply::Flushed
                } else {
                    StorageReply::Invalid
                }
            }
        };
        app.apply_storage_reply(reply);
    }
}
