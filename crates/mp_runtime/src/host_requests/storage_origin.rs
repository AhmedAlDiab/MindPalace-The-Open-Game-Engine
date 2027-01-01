//! Private ownership for unkeyed replies; the unchanged protocol requires FIFO.

use super::{Queue, StorageReply, StorageRequest};

const MAX_UNKEYED_STORAGE: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum StorageOrigin {
    Host,
    Script,
}

pub(super) struct StorageEnvelope<T> {
    pub(super) value: T,
    pub(super) origin: StorageOrigin,
}

pub(super) fn is_unkeyed(request: &StorageRequest) -> bool {
    matches!(request, StorageRequest::List | StorageRequest::Flush)
}

pub(super) struct StorageOrigins {
    queued: usize,
    dispatched: Queue<StorageOrigin, MAX_UNKEYED_STORAGE>,
}

impl StorageOrigins {
    pub(super) fn new() -> Self {
        Self {
            queued: 0,
            dispatched: Queue::new(),
        }
    }

    /// Reserve for queued plus dispatched requests, without eviction.
    pub(super) fn reserve(&mut self) -> bool {
        if self.queued + self.dispatched.len == MAX_UNKEYED_STORAGE {
            return false;
        }
        self.queued += 1;
        true
    }

    pub(super) fn dispatch(&mut self, origin: StorageOrigin) {
        self.queued -= 1;
        let accepted = self.dispatched.push(origin);
        debug_assert!(
            accepted,
            "unkeyed request must reserve its origin before acceptance"
        );
    }

    pub(super) fn complete(&mut self, reply: &StorageReply) -> StorageOrigin {
        if let Some(key) = reply.key() {
            if key.starts_with("script.") {
                StorageOrigin::Script
            } else {
                StorageOrigin::Host
            }
        } else {
            self.dispatched.pop().unwrap_or(StorageOrigin::Host)
        }
    }
}
