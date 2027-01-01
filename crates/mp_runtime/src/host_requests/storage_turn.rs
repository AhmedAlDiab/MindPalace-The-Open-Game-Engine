//! Allocation-free owned snapshots bound each host storage turn.

use super::storage_origin::{StorageEnvelope, StorageOrigin, is_unkeyed};
use super::{MAX_STORAGE_REPLIES, MAX_STORAGE_REQUESTS, StorageReply, StorageRequest};
use crate::GameApp;

impl GameApp {
    /// Free app completion slots, before accounting for provider-queued replies.
    /// Hosts must subtract those replies from their dispatch budget as well.
    pub fn storage_reply_slots_remaining(&self) -> usize {
        MAX_STORAGE_REPLIES - self.host_requests.replies.len
    }

    /// Capture at most `limit`, sixteen, and the free completion-slot budget.
    ///
    /// Capture candidates before producing/applying replies. Provider completions
    /// already queued must be accounted for by the host's `limit`. Requests that
    /// cannot be serviced remain queued in FIFO order for a later turn.
    pub fn take_storage_request_batch(
        &mut self,
        limit: usize,
    ) -> [Option<StorageRequest>; MAX_STORAGE_REQUESTS] {
        let count = limit
            .min(MAX_STORAGE_REQUESTS)
            .min(self.storage_reply_slots_remaining());
        std::array::from_fn(|index| {
            if index < count {
                self.pop_storage_request()
            } else {
                None
            }
        })
    }

    /// Consume only replies present at entry, without applying them again.
    ///
    /// These replies already updated RAM and have their ownership assigned.
    /// Snapshotting never consumes another outstanding request's origin.
    pub fn take_storage_reply_batch(&mut self) -> [Option<StorageReply>; MAX_STORAGE_REPLIES] {
        let count = self.host_requests.replies.len;
        std::array::from_fn(|index| {
            if index < count {
                self.take_storage_reply()
            } else {
                None
            }
        })
    }

    /// Queue a script-owned flush; `true` means accepted, not yet durable.
    /// Queue or unkeyed-origin ledger exhaustion returns `false`.
    pub fn request_script_storage_flush(&mut self) -> bool {
        self.request_storage_with_origin(StorageRequest::Flush, StorageOrigin::Script)
    }

    pub(super) fn pop_storage_request(&mut self) -> Option<StorageRequest> {
        let envelope = self.host_requests.storage.pop()?;
        if is_unkeyed(&envelope.value) {
            self.host_requests.storage_origins.dispatch(envelope.origin);
        }
        Some(envelope.value)
    }

    pub(super) fn request_storage_with_origin(
        &mut self,
        request: StorageRequest,
        origin: StorageOrigin,
    ) -> bool {
        if self.host_requests.storage.is_full()
            || (!is_unkeyed(&request) && !self.host_requests.pending_storage.can_record())
            || (is_unkeyed(&request) && !self.host_requests.storage_origins.reserve())
        {
            self.host_requests.storage.dropped =
                self.host_requests.storage.dropped.saturating_add(1);
            return false;
        }
        if !self.host_requests.external_storage
            && !matches!(request, StorageRequest::Flush)
            && self.host_requests.memory_storage.is_none()
        {
            // Keep FIFO state independent of later RAM-only edits and replacements.
            self.host_requests.memory_storage = Some(self.storage.clone());
        }
        if !is_unkeyed(&request) {
            self.host_requests
                .pending_storage
                .record(&request, &mut self.storage);
        }
        self.host_requests.storage.push(StorageEnvelope {
            value: request,
            origin,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host_requests::drain_memory_storage;
    use crate::{GamePlugin, MemoryStorage};
    use mp_schema::Scene;

    fn app(external: bool, plugin: Option<&dyn GamePlugin>) -> GameApp {
        let scene: Scene =
            serde_json::from_str(r#"{"name":"memory_fifo","canvas":{"width":64,"height":64}}"#)
                .unwrap();
        let storage = MemoryStorage::with_limits(1, 8, 8);
        let path = "main.scene.json";
        if external {
            GameApp::from_scene_with_external_storage(scene, 7, None, path, plugin, storage)
        } else {
            GameApp::from_scene_with_initial_storage(scene, 7, None, path, plugin, storage)
        }
        .unwrap()
    }

    fn save(value: u8) -> StorageRequest {
        StorageRequest::Save {
            key: "a".into(),
            value: vec![value],
        }
    }

    fn value(value: u8) -> StorageReply {
        StorageReply::Value {
            key: "a".into(),
            value: vec![value],
        }
    }

    #[test]
    fn first_list_seeds_memory_before_later_ram_edits() {
        let mut app = app(false, None);
        app.storage_mut().set("a", b"A").unwrap();
        assert!(app.host_requests.memory_storage.is_none());
        assert!(app.request_storage(StorageRequest::List));
        app.storage_mut().clear();
        app.storage_mut().set("b", b"B").unwrap();
        drain_memory_storage(&mut app);
        assert_eq!(
            app.take_storage_reply(),
            Some(StorageReply::Keys(vec!["a".into()]))
        );
        assert_eq!(app.storage().get("b"), Some(b"B".as_slice()));
    }

    #[test]
    fn flush_and_rejected_admissions_never_seed_memory() {
        let mut app = app(false, None);
        for _ in 0..MAX_STORAGE_REQUESTS {
            assert!(app.request_storage(StorageRequest::Flush));
        }
        assert!(!app.request_storage(StorageRequest::List));
        assert!(app.host_requests.memory_storage.is_none());
        drain_memory_storage(&mut app);
        for reply in app.take_storage_reply_batch().into_iter().flatten() {
            assert_eq!(reply, StorageReply::Flushed);
        }
        for _ in 0..4 {
            for _ in 0..MAX_STORAGE_REQUESTS {
                assert!(app.request_storage(StorageRequest::Flush));
            }
            assert_eq!(app.take_storage_requests().count(), MAX_STORAGE_REQUESTS);
        }
        assert!(!app.request_storage(StorageRequest::List));
        assert!(app.host_requests.memory_storage.is_none());
        assert_eq!(app.dropped_storage_count(), 2);
    }

    struct QueueDuringRegistration(bool);

    impl GamePlugin for QueueDuringRegistration {
        fn register(&self, app: &mut GameApp) {
            assert_eq!(app.host_requests.external_storage, self.0);
            assert!(app.request_storage(StorageRequest::List));
            assert_eq!(app.host_requests.memory_storage.is_none(), self.0);
        }

        fn on_scene_loaded(&self, app: &mut GameApp) {
            self.register(app);
        }
    }

    #[test]
    fn constructor_selects_storage_responsibility_before_callbacks() {
        for external in [false, true] {
            let app = app(external, Some(&QueueDuringRegistration(external)));
            assert_eq!(app.host_requests.memory_storage.is_none(), external);
            assert_eq!(app.host_requests.storage.len, 2);
        }
    }

    #[test]
    fn external_memory_drain_preserves_queued_work_replies_and_counters() {
        let mut app = app(true, None);
        let requests = [StorageRequest::List, save(b'A'), StorageRequest::Flush];
        for request in &requests {
            assert!(app.request_storage(request.clone()));
        }
        app.apply_storage_reply(StorageReply::Invalid);
        *app.storage_mut() = MemoryStorage::new();
        let head = app.host_requests.storage.head;
        for _ in 0..2 {
            drain_memory_storage(&mut app);
        }
        assert!(app.host_requests.external_storage);
        assert!(app.host_requests.memory_storage.is_none());
        assert_eq!(app.host_requests.storage.head, head);
        assert_eq!(app.host_requests.storage.len, requests.len());
        assert_eq!(app.storage_reply_slots_remaining(), MAX_STORAGE_REPLIES - 1);
        assert_eq!(app.dropped_storage_count(), 0);
        assert_eq!(app.dropped_storage_reply_count(), 0);
        assert_eq!(app.take_storage_requests().collect::<Vec<_>>(), requests);
        assert_eq!(app.take_storage_reply(), Some(StorageReply::Invalid));
        app.apply_storage_reply(StorageReply::Keys(Vec::new()));
        assert_eq!(
            app.take_storage_reply(),
            Some(StorageReply::Keys(Vec::new()))
        );
    }

    #[test]
    fn external_completions_keep_checkpoint_and_edit_stamp_guards() {
        for edited in [false, true] {
            let mut app = app(true, None);
            assert!(app.request_storage(save(b'A')));
            assert!(app.request_storage(save(b'B')));
            assert_eq!(app.take_storage_requests().count(), 2);
            let written = StorageReply::Written { key: "a".into() };
            app.apply_storage_reply(written.clone());
            assert_eq!(app.storage().get("a"), None);
            if edited {
                app.storage_mut().set("a", b"R").unwrap();
            }
            let failed = StorageReply::Failed {
                key: Some("a".into()),
                reason: "io: failed suffix".into(),
            };
            app.apply_storage_reply(failed.clone());
            let expected = if edited { b"R" } else { b"A" };
            assert_eq!(app.storage().get("a"), Some(expected.as_slice()));
            assert_eq!(app.take_storage_reply(), Some(written));
            assert_eq!(app.take_storage_reply(), Some(failed));
            assert!(app.host_requests.memory_storage.is_none());
        }
    }

    #[test]
    fn ram_replacement_never_restarts_or_detaches_memory_backend() {
        for replacement in ["clear", "fresh", "clone"] {
            let mut app = app(false, None);
            app.storage_mut().set("a", b"A").unwrap();
            assert!(app.request_storage(StorageRequest::List));
            drain_memory_storage(&mut app);
            let _ = app.take_storage_reply_batch();
            match replacement {
                "clear" => app.storage_mut().clear(),
                "fresh" => *app.storage_mut() = MemoryStorage::new(),
                _ => *app.storage_mut() = app.storage().clone(),
            }
            app.apply_storage_reply(value(b'R'));
            assert!(app.request_storage(StorageRequest::Read { key: "a".into() }));
            assert!(app.request_storage(StorageRequest::Save {
                key: "b".into(),
                value: vec![1],
            }));
            drain_memory_storage(&mut app);
            assert_eq!(app.take_storage_reply(), Some(value(b'R')));
            assert_eq!(app.take_storage_reply(), Some(value(b'A')));
            let failed = app.take_storage_reply().unwrap();
            assert_eq!(failed.key(), Some("b"));
            assert!(matches!(
                failed,
                StorageReply::Failed { reason, .. } if reason.starts_with("quota: ")
            ));
            assert_eq!(app.storage().rejected_writes(), 1);
            assert_eq!(app.storage().get("a"), Some(b"A".as_slice()));
            assert_eq!(app.storage().get("b"), None);
        }
        assert!(app(false, None).host_requests.memory_storage.is_none());
    }
}
