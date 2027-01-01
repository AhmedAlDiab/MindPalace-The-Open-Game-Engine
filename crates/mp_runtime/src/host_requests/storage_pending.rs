//! Bounded tracker for in-flight persistent storage requests so out-of-order
//! host replies never clobber newer optimistic RAM writes.

use std::collections::VecDeque;

use mp_platform::storage::StorageReply;

use crate::{MemoryStorage, StorageRequest};

const MAX_PENDING_STORAGE: usize = 64;

enum PendingKind {
    Read,
    Save(Vec<u8>),
    Delete,
}

struct PendingStorageOp {
    key: String,
    kind: PendingKind,
    order: u64,
    stamp: Option<u64>,
}

enum ConfirmedMutation {
    Save(Vec<u8>),
    Delete,
}

struct Checkpoint {
    key: String,
    mutation: ConfirmedMutation,
    order: u64,
    stamp: Option<u64>,
}

pub(crate) struct PendingStorage {
    ops: VecDeque<PendingStorageOp>,
    confirmed: Vec<Checkpoint>,
    next_order: u64,
}

impl PendingStorage {
    pub(crate) fn new() -> Self {
        Self {
            ops: VecDeque::new(),
            confirmed: Vec::new(),
            next_order: 0,
        }
    }

    pub(crate) fn can_record(&self) -> bool {
        self.ops.len() < MAX_PENDING_STORAGE && self.next_order < u64::MAX
    }

    pub(crate) fn record(&mut self, request: &StorageRequest, storage: &mut MemoryStorage) {
        let (key, kind) = match request {
            StorageRequest::Read { key } => (key, PendingKind::Read),
            StorageRequest::Save { key, value } => (key, PendingKind::Save(value.clone())),
            StorageRequest::Delete { key } => (key, PendingKind::Delete),
            StorageRequest::List | StorageRequest::Flush => return,
        };
        if !self.ops.iter().any(|op| op.key == *key) {
            storage.watch_pending_key(key);
        }
        self.ops.push_back(PendingStorageOp {
            key: key.clone(),
            kind,
            order: self.next_order,
            stamp: storage.pending_key_stamp(key),
        });
        self.next_order += 1;
    }

    pub(crate) fn has_mutation(&self, key: &str) -> bool {
        self.ops
            .iter()
            .any(|op| op.key == key && !matches!(op.kind, PendingKind::Read))
    }

    /// Settle one typed success or FIFO keyed error; return whether a read or untracked delete may update RAM.
    pub(crate) fn complete(&mut self, reply: &StorageReply, storage: &mut MemoryStorage) -> bool {
        let key = match reply {
            StorageReply::Value { key, .. }
            | StorageReply::Missing { key }
            | StorageReply::Written { key }
            | StorageReply::Deleted { key }
            | StorageReply::Corrupted { key }
            | StorageReply::Failed { key: Some(key), .. }
            | StorageReply::BadPayload { key: Some(key) } => key,
            _ => return false,
        };
        let position = self.ops.iter().position(|op| {
            op.key == *key
                && match reply {
                    StorageReply::Value { .. } | StorageReply::Missing { .. } => {
                        matches!(op.kind, PendingKind::Read)
                    }
                    StorageReply::Written { .. } => matches!(op.kind, PendingKind::Save(_)),
                    StorageReply::Deleted { .. } => matches!(op.kind, PendingKind::Delete),
                    _ => true,
                }
        });
        let Some(op) = position.and_then(|pos| self.ops.remove(pos)) else {
            return true;
        };
        let cache_read = matches!(op.kind, PendingKind::Read)
            && op.stamp.is_some()
            && op.stamp == storage.pending_key_stamp(key);
        let mutation = match (reply, op.kind) {
            (StorageReply::Written { .. }, PendingKind::Save(value)) => {
                Some(ConfirmedMutation::Save(value))
            }
            (StorageReply::Deleted { .. }, PendingKind::Delete) => Some(ConfirmedMutation::Delete),
            _ => None,
        };
        if let Some(mutation) = mutation {
            let checkpoint = Checkpoint {
                key: op.key,
                mutation,
                order: op.order,
                stamp: op.stamp,
            };
            if let Some(previous) = self.confirmed.iter_mut().find(|saved| saved.key == *key) {
                if checkpoint.order > previous.order {
                    *previous = checkpoint;
                }
            } else {
                self.confirmed.push(checkpoint);
            }
        }
        let mutations_pending = self.has_mutation(key);
        if let Some(pos) = self.confirmed.iter().position(|saved| saved.key == *key) {
            let checkpoint = &self.confirmed[pos];
            if checkpoint.stamp.is_some() && checkpoint.stamp == storage.pending_key_stamp(key) {
                match &checkpoint.mutation {
                    ConfirmedMutation::Save(value) if !mutations_pending => {
                        let _ = storage.set_from_reply(key, value);
                    }
                    ConfirmedMutation::Delete => {
                        let _ = storage.remove_from_reply(key);
                    }
                    ConfirmedMutation::Save(_) => {}
                }
            }
            if !mutations_pending {
                self.confirmed.remove(pos);
            }
        }
        if !self.ops.iter().any(|op| op.key == *key) {
            storage.unwatch_pending_key(key);
        }
        cache_read
    }
}

#[cfg(test)]
mod tests {
    use mp_platform::storage::StorageReply;
    use mp_schema::Scene;

    use crate::{GameApp, MemoryStorage, StorageRequest};

    fn test_app() -> GameApp {
        let scene: Scene =
            serde_json::from_str(r#"{"name":"storage_pending","canvas":{"width":64,"height":64}}"#)
                .unwrap();
        GameApp::from_scene(scene, 7).unwrap()
    }

    #[test]
    fn stale_read_and_missing_replies_do_not_clobber_optimistic_save() {
        let mut app = test_app();
        assert!(app.request_storage(StorageRequest::Read {
            key: "script.k".into(),
        }));
        assert!(app.storage_mut().set("script.k", b"newer").is_ok());
        assert!(app.request_storage(StorageRequest::Save {
            key: "script.k".into(),
            value: b"newer".to_vec(),
        }));

        app.apply_storage_reply(StorageReply::Missing {
            key: "script.k".into(),
        });
        assert_eq!(app.storage().get("script.k"), Some(b"newer".as_slice()));

        assert!(app.request_storage(StorageRequest::Read {
            key: "script.k".into(),
        }));
        app.apply_storage_reply(StorageReply::Value {
            key: "script.k".into(),
            value: b"old".to_vec(),
        });
        assert_eq!(app.storage().get("script.k"), Some(b"newer".as_slice()));

        app.apply_storage_reply(StorageReply::Written {
            key: "script.k".into(),
        });
        assert_eq!(app.storage().get("script.k"), Some(b"newer".as_slice()));
    }

    #[test]
    fn save_then_delete_does_not_resurrect_on_written() {
        let mut app = test_app();
        assert!(app.request_storage(StorageRequest::Save {
            key: "script.k".into(),
            value: b"v1".to_vec(),
        }));
        assert!(app.request_storage(StorageRequest::Delete {
            key: "script.k".into(),
        }));
        app.apply_storage_reply(StorageReply::Written {
            key: "script.k".into(),
        });
        assert_eq!(app.storage().get("script.k"), None);
        app.apply_storage_reply(StorageReply::Deleted {
            key: "script.k".into(),
        });
        assert_eq!(app.storage().get("script.k"), None);
    }

    #[test]
    fn delete_then_save_does_not_erase_newer_save() {
        let mut app = test_app();
        assert!(app.request_storage(StorageRequest::Delete {
            key: "script.k".into(),
        }));
        assert!(app.storage_mut().set("script.k", b"v2").is_ok());
        assert!(app.request_storage(StorageRequest::Save {
            key: "script.k".into(),
            value: b"v2".to_vec(),
        }));
        app.apply_storage_reply(StorageReply::Deleted {
            key: "script.k".into(),
        });
        assert_eq!(app.storage().get("script.k"), Some(b"v2".as_slice()));
        app.apply_storage_reply(StorageReply::Written {
            key: "script.k".into(),
        });
        assert_eq!(app.storage().get("script.k"), Some(b"v2".as_slice()));
    }

    #[test]
    fn failed_reply_clears_pending_op_so_later_read_updates_ram() {
        let mut app = test_app();
        assert!(app.storage_mut().set("script.k", b"optimistic").is_ok());
        assert!(app.request_storage(StorageRequest::Save {
            key: "script.k".into(),
            value: b"optimistic".to_vec(),
        }));
        app.apply_storage_reply(StorageReply::Failed {
            key: Some("script.k".into()),
            reason: "io: disk full".into(),
        });
        app.apply_storage_reply(StorageReply::Missing {
            key: "script.k".into(),
        });
        assert_eq!(app.storage().get("script.k"), None);
    }

    #[test]
    fn confirmed_mutations_restore_after_failed_suffixes() {
        for (requests, replies, expected) in [
            ("AB", "Af", Some(b"A".as_slice())),
            ("AB-", "ABf", Some(b"B".as_slice())),
            ("-B", "df", None),
            ("A-", "Af", Some(b"A".as_slice())),
            ("A-", "dA", None),
            ("AB?", "Af", Some(b"A".as_slice())),
        ] {
            let mut app = test_app();
            for kind in requests.bytes() {
                let key = "slot".into();
                assert!(app.request_storage(match kind {
                    b'-' => StorageRequest::Delete { key },
                    b'?' => StorageRequest::Read { key },
                    value => StorageRequest::Save {
                        key,
                        value: vec![value],
                    },
                }));
            }
            assert_eq!(app.take_storage_requests().count(), requests.len());
            for kind in replies.bytes() {
                let key = "slot".into();
                let reply = match kind {
                    b'f' => StorageReply::Failed {
                        key: Some(key),
                        reason: "io: original suffix failure".into(),
                    },
                    b'd' => StorageReply::Deleted { key },
                    _ => StorageReply::Written { key },
                };
                app.apply_storage_reply(reply.clone());
                assert_eq!(app.take_storage_reply(), Some(reply));
                if app.host_requests.pending_storage.has_mutation("slot") {
                    assert_eq!(app.storage().get("slot"), None, "{requests}/{replies}");
                    assert_eq!(app.host_requests.pending_storage.confirmed.len(), 1);
                }
            }
            assert_eq!(app.storage().get("slot"), expected, "{requests}/{replies}");
            assert!(app.host_requests.pending_storage.confirmed.is_empty());
            if requests.ends_with('?') {
                assert_eq!(app.host_requests.pending_storage.ops.len(), 1);
                assert!(app.storage().pending_key_stamp("slot").is_some());
                let reply = StorageReply::Value {
                    key: "slot".into(),
                    value: b"A".to_vec(),
                };
                app.apply_storage_reply(reply.clone());
                assert_eq!(app.take_storage_reply(), Some(reply));
            }
            assert!(app.host_requests.pending_storage.ops.is_empty());
            assert_eq!(app.storage().pending_key_stamp("slot"), None);
        }
    }

    #[test]
    fn confirmed_deletes_release_capacity_before_failed_suffixes() {
        for (max_keys, max_bytes, reason) in [
            (1, 8, "quota: storage holds 1 keys, limit is 1"),
            (2, 1, "quota: storage would hold 2 bytes, limit is 1"),
        ] {
            let scene: Scene = serde_json::from_str(
                r#"{"name":"delete_capacity","canvas":{"width":64,"height":64}}"#,
            )
            .unwrap();
            let mut storage = MemoryStorage::with_limits(max_keys, 8, max_bytes);
            storage.set("a", b"A").unwrap();
            let mut app = GameApp::from_scene_with_external_storage(
                scene,
                7,
                None,
                "main.scene.json",
                None,
                storage,
            )
            .unwrap();
            let requests = vec![
                StorageRequest::Delete { key: "a".into() },
                StorageRequest::Save {
                    key: "b".into(),
                    value: b"B".to_vec(),
                },
                StorageRequest::Save {
                    key: "a".into(),
                    value: b"C".to_vec(),
                },
            ];
            for request in &requests {
                assert!(app.request_storage(request.clone()));
            }
            assert_eq!(app.take_storage_requests().collect::<Vec<_>>(), requests);
            let stamp = app.storage().pending_key_stamp("a");
            let b_stamp = app.storage().pending_key_stamp("b");
            assert!(stamp.is_some() && b_stamp.is_some());
            for (turn, reply) in [
                StorageReply::Deleted { key: "a".into() },
                StorageReply::Written { key: "b".into() },
                StorageReply::Failed {
                    key: Some("a".into()),
                    reason: reason.into(),
                },
            ]
            .into_iter()
            .enumerate()
            {
                app.apply_storage_reply(reply.clone());
                assert_eq!(app.storage().get("a"), None);
                assert_eq!(app.storage().len(), usize::from(turn > 0));
                assert_eq!(app.storage().total_bytes(), usize::from(turn > 0));
                assert_eq!(app.storage().rejected_writes(), 0);
                if turn == 0 {
                    assert!(app.storage().keys().is_empty());
                    assert_eq!(app.storage().get("b"), None);
                    assert_eq!(app.storage().pending_key_stamp("b"), b_stamp);
                } else {
                    assert_eq!(app.storage().keys(), ["b"]);
                    assert_eq!(app.storage().get("b"), Some(b"B".as_slice()));
                    assert_eq!(app.storage().pending_key_stamp("b"), None);
                }
                let pending = &app.host_requests.pending_storage;
                assert_eq!(pending.ops.len(), 2 - turn);
                if turn < 2 {
                    assert_eq!(pending.confirmed.len(), 1);
                    let checkpoint = &pending.confirmed[0];
                    assert_eq!(checkpoint.key, "a");
                    assert_eq!(checkpoint.order, 0);
                    assert_eq!(checkpoint.stamp, stamp);
                    assert!(matches!(
                        checkpoint.mutation,
                        super::ConfirmedMutation::Delete
                    ));
                    assert_eq!(app.storage().pending_key_stamp("a"), stamp);
                } else {
                    assert!(pending.confirmed.is_empty());
                    assert_eq!(app.storage().pending_key_stamp("a"), None);
                }
                assert_eq!(app.take_storage_reply(), Some(reply));
                assert_eq!(app.take_storage_reply(), None);
            }
            assert_eq!(app.take_script_storage_reply(), None);
            assert_eq!(app.dropped_storage_count(), 0);
            assert_eq!(app.dropped_storage_reply_count(), 0);
        }
    }

    #[test]
    fn confirmed_deletes_preserve_newer_ram_edits() {
        for after_delete in [false, true] {
            for case in [
                "set",
                "same",
                "remove",
                "clear",
                "aba",
                "fresh",
                "clone",
                "optimistic",
            ] {
                let mut app = test_app();
                if case != "aba" {
                    app.storage_mut().set("slot", b"A").unwrap();
                }
                assert!(app.request_storage(StorageRequest::Delete { key: "slot".into() }));
                let stamp = app.storage().pending_key_stamp("slot");
                assert!(stamp.is_some());
                if case == "optimistic" {
                    app.storage_mut().set("slot", b"new").unwrap();
                }
                assert!(app.request_storage(StorageRequest::Save {
                    key: "slot".into(),
                    value: b"new".to_vec(),
                }));
                assert_eq!(app.take_storage_requests().count(), 2);
                let deleted = StorageReply::Deleted { key: "slot".into() };
                if after_delete {
                    let before_reply = app.storage().pending_key_stamp("slot");
                    app.apply_storage_reply(deleted.clone());
                    assert_eq!(app.take_storage_reply(), Some(deleted.clone()));
                    assert_eq!(app.storage().pending_key_stamp("slot"), before_reply);
                    assert_eq!(
                        app.storage().get("slot"),
                        if case == "optimistic" {
                            Some(b"new".as_slice())
                        } else {
                            None
                        }
                    );
                    assert_eq!(app.host_requests.pending_storage.confirmed.len(), 1);
                }
                match case {
                    "set" => app.storage_mut().set("slot", b"new").unwrap(),
                    "same" => {
                        if after_delete {
                            app.storage_mut().set("slot", b"A").unwrap();
                        }
                        let before_same = app.storage().pending_key_stamp("slot");
                        app.storage_mut().set("slot", b"A").unwrap();
                        assert_ne!(app.storage().pending_key_stamp("slot"), before_same);
                    }
                    "remove" => app.storage_mut().remove("slot").unwrap(),
                    "clear" => app.storage_mut().clear(),
                    "aba" => {
                        assert_eq!(app.storage().get("slot"), None);
                        app.storage_mut().set("slot", b"temp").unwrap();
                        app.storage_mut().remove("slot").unwrap();
                    }
                    "fresh" => {
                        let mut replacement = MemoryStorage::new();
                        replacement.set("slot", b"fresh").unwrap();
                        *app.storage_mut() = replacement;
                    }
                    "clone" => {
                        if after_delete {
                            app.storage_mut().set("slot", b"copy").unwrap();
                        }
                        let replacement = app.storage().clone();
                        *app.storage_mut() = replacement;
                    }
                    "optimistic" => {}
                    _ => unreachable!(),
                }
                let edited_stamp = app.storage().pending_key_stamp("slot");
                assert_ne!(edited_stamp, stamp, "{case}/{after_delete}");
                if matches!(case, "fresh" | "clone") {
                    assert_eq!(edited_stamp, None);
                }
                let expected = match case {
                    "set" | "optimistic" => Some(b"new".as_slice()),
                    "same" => Some(b"A".as_slice()),
                    "fresh" => Some(b"fresh".as_slice()),
                    "clone" if after_delete => Some(b"copy".as_slice()),
                    "clone" => Some(b"A".as_slice()),
                    _ => None,
                };
                assert_eq!(app.storage().get("slot"), expected);
                if !after_delete {
                    app.apply_storage_reply(deleted.clone());
                    assert_eq!(app.take_storage_reply(), Some(deleted));
                }
                assert_eq!(app.storage().get("slot"), expected);
                assert_eq!(app.storage().pending_key_stamp("slot"), edited_stamp);
                let pending = &app.host_requests.pending_storage;
                assert_eq!(pending.ops.len(), 1);
                assert_eq!(pending.confirmed.len(), 1);
                assert_eq!(pending.confirmed[0].order, 0);
                assert_eq!(pending.confirmed[0].stamp, stamp);
                assert!(matches!(
                    pending.confirmed[0].mutation,
                    super::ConfirmedMutation::Delete
                ));
                let failure = StorageReply::Failed {
                    key: Some("slot".into()),
                    reason: "io: original save failure".into(),
                };
                app.apply_storage_reply(failure.clone());
                assert_eq!(app.storage().get("slot"), expected);
                assert_eq!(app.storage().len(), usize::from(expected.is_some()));
                assert_eq!(app.storage().total_bytes(), expected.map_or(0, <[u8]>::len));
                assert_eq!(app.storage().rejected_writes(), 0);
                assert_eq!(app.take_storage_reply(), Some(failure));
                assert_eq!(app.take_storage_reply(), None);
                assert_eq!(app.storage().get("slot"), expected);
                assert!(app.host_requests.pending_storage.ops.is_empty());
                assert!(app.host_requests.pending_storage.confirmed.is_empty());
                assert_eq!(app.storage().pending_key_stamp("slot"), None);
                assert_eq!(app.dropped_storage_count(), 0);
                assert_eq!(app.dropped_storage_reply_count(), 0);
            }
        }
    }

    #[test]
    fn confirmed_delete_checkpoints_preserve_order() {
        for (requests, replies, first_order, expected) in [
            ("A-B", "dAf", 1, None),
            ("-AB", "Adf", 1, Some(b"A".as_slice())),
            ("-AB", "dAf", 0, Some(b"A".as_slice())),
            ("-A", "dA", 0, Some(b"A".as_slice())),
        ] {
            let mut app = test_app();
            app.storage_mut().set("slot", b"seed").unwrap();
            for kind in requests.bytes() {
                let key = "slot".into();
                assert!(app.request_storage(match kind {
                    b'-' => StorageRequest::Delete { key },
                    value => StorageRequest::Save {
                        key,
                        value: vec![value],
                    },
                }));
            }
            assert_eq!(app.take_storage_requests().count(), requests.len());
            let stamp = app.storage().pending_key_stamp("slot");
            assert!(stamp.is_some());
            let mut cached = Some(b"seed".as_slice());
            for (turn, kind) in replies.bytes().enumerate() {
                let key = "slot".into();
                let reply = match kind {
                    b'd' => StorageReply::Deleted { key },
                    b'f' => StorageReply::Failed {
                        key: Some(key),
                        reason: "io: original suffix failure".into(),
                    },
                    _ => StorageReply::Written { key },
                };
                app.apply_storage_reply(reply.clone());
                let pending = &app.host_requests.pending_storage;
                assert_eq!(pending.ops.len(), requests.len() - turn - 1);
                if turn + 1 < replies.len() {
                    assert_eq!(pending.confirmed.len(), 1);
                    let checkpoint = &pending.confirmed[0];
                    assert_eq!(checkpoint.order, if turn == 0 { first_order } else { 1 });
                    assert_eq!(checkpoint.stamp, stamp);
                    assert_eq!(app.storage().pending_key_stamp("slot"), stamp);
                    match &checkpoint.mutation {
                        super::ConfirmedMutation::Delete => cached = None,
                        super::ConfirmedMutation::Save(value) => assert_eq!(value.as_slice(), b"A"),
                    }
                } else {
                    cached = expected;
                    assert!(pending.confirmed.is_empty());
                    assert_eq!(app.storage().pending_key_stamp("slot"), None);
                }
                assert_eq!(
                    app.storage().get("slot"),
                    cached,
                    "{requests}/{replies}/{turn}"
                );
                assert_eq!(app.storage().len(), usize::from(cached.is_some()));
                assert_eq!(app.storage().total_bytes(), cached.map_or(0, <[u8]>::len));
                assert_eq!(app.storage().rejected_writes(), 0);
                assert_eq!(app.take_storage_reply(), Some(reply));
                assert_eq!(app.take_storage_reply(), None);
                assert_eq!(app.storage().get("slot"), cached);
            }
            assert!(app.host_requests.pending_storage.ops.is_empty());
            assert!(app.host_requests.pending_storage.confirmed.is_empty());
            assert_eq!(app.dropped_storage_count(), 0);
            assert_eq!(app.dropped_storage_reply_count(), 0);
        }
    }

    #[test]
    fn later_ram_edits_invalidate_confirmed_fallback() {
        for case in [
            "set", "remove", "clear", "same", "aba", "fresh", "clone", "other", "rejected",
        ] {
            let mut app = test_app();
            *app.storage_mut() = MemoryStorage::with_limits(8, 8, 32);
            if case != "aba" {
                app.storage_mut().set("slot", b"base").unwrap();
            }
            for value in [b"A", b"B"] {
                assert!(app.request_storage(StorageRequest::Save {
                    key: "slot".into(),
                    value: value.to_vec(),
                }));
            }
            if matches!(case, "fresh" | "clone") {
                assert!(app.request_storage(StorageRequest::Read { key: "slot".into() }));
            }
            assert_eq!(
                app.take_storage_requests().count(),
                if matches!(case, "fresh" | "clone") {
                    3
                } else {
                    2
                }
            );
            app.apply_storage_reply(StorageReply::Written { key: "slot".into() });
            assert_eq!(
                app.take_storage_reply(),
                Some(StorageReply::Written { key: "slot".into() })
            );
            assert_eq!(
                app.storage().get("slot"),
                if case == "aba" {
                    None
                } else {
                    Some(b"base".as_slice())
                }
            );
            let stamp = app.storage().pending_key_stamp("slot");
            let expected = match case {
                "set" => {
                    app.storage_mut().set("slot", b"new").unwrap();
                    Some(b"new".as_slice())
                }
                "remove" => {
                    app.storage_mut().remove("slot").unwrap();
                    None
                }
                "clear" => {
                    app.storage_mut().clear();
                    None
                }
                "same" => {
                    app.storage_mut().set("slot", b"base").unwrap();
                    Some(b"base".as_slice())
                }
                "aba" => {
                    app.storage_mut().set("slot", b"temp").unwrap();
                    app.storage_mut().remove("slot").unwrap();
                    None
                }
                "fresh" => {
                    let mut replacement = MemoryStorage::new();
                    replacement.set("slot", b"fresh").unwrap();
                    *app.storage_mut() = replacement;
                    Some(b"fresh".as_slice())
                }
                "clone" => {
                    let replacement = app.storage().clone();
                    *app.storage_mut() = replacement;
                    Some(b"base".as_slice())
                }
                "other" => {
                    app.storage_mut().set("other", b"edit").unwrap();
                    Some(b"A".as_slice())
                }
                _ => {
                    assert!(app.storage_mut().set("slot", b"too large").is_err());
                    Some(b"A".as_slice())
                }
            };
            if matches!(case, "fresh" | "clone") {
                assert_eq!(app.storage().pending_key_stamp("slot"), None);
            } else if matches!(case, "other" | "rejected") {
                assert_eq!(app.storage().pending_key_stamp("slot"), stamp);
            }
            let failure = StorageReply::Failed {
                key: Some("slot".into()),
                reason: "io: B failed".into(),
            };
            app.apply_storage_reply(failure.clone());
            assert_eq!(app.storage().get("slot"), expected, "case {case}");
            assert_eq!(app.take_storage_reply(), Some(failure));
            if matches!(case, "fresh" | "clone") {
                let old_read = StorageReply::Value {
                    key: "slot".into(),
                    value: b"old".to_vec(),
                };
                app.apply_storage_reply(old_read.clone());
                assert_eq!(app.take_storage_reply(), Some(old_read));
                assert_eq!(app.storage().get("slot"), expected);
            }
            assert!(app.host_requests.pending_storage.ops.is_empty());
            assert!(app.host_requests.pending_storage.confirmed.is_empty());
            assert_eq!(app.storage().pending_key_stamp("slot"), None);
        }
    }

    #[test]
    fn keyed_tracking_rejects_without_eviction_and_releases_state() {
        let mut app = test_app();
        for batch in 0..4 {
            for index in batch * 16..(batch + 1) * 16 {
                assert!(app.request_storage(StorageRequest::Save {
                    key: format!("key{index}"),
                    value: vec![index as u8],
                }));
            }
            assert_eq!(
                app.take_storage_request_batch(16)
                    .into_iter()
                    .flatten()
                    .count(),
                16
            );
        }
        assert_eq!(app.host_requests.pending_storage.ops.len(), 64);
        let order = app.host_requests.pending_storage.next_order;
        let stamp = app.storage().pending_key_stamp("key0");
        assert!(stamp.is_some());
        assert!(!app.request_storage(StorageRequest::Delete {
            key: "overflow".into(),
        }));
        assert_eq!(app.host_requests.pending_storage.next_order, order);
        assert_eq!(app.host_requests.pending_storage.ops.len(), 64);
        assert_eq!(app.storage().pending_key_stamp("key0"), stamp);
        assert_eq!(app.storage().pending_key_stamp("overflow"), None);
        for index in 0..64 {
            let key = format!("key{index}");
            assert!(app.storage().pending_key_stamp(&key).is_some());
            let reply = StorageReply::Written { key: key.clone() };
            app.apply_storage_reply(reply.clone());
            assert_eq!(app.storage().get(&key), Some([index as u8].as_slice()));
            assert_eq!(app.take_storage_reply(), Some(reply));
            assert_eq!(app.storage().pending_key_stamp(&key), None);
            assert_eq!(app.host_requests.pending_storage.ops.len(), 63 - index);
        }
        assert!(app.host_requests.pending_storage.confirmed.is_empty());
        app.storage_mut().clear();
        for index in 0..80 {
            let key = format!("cycle{index}");
            assert!(app.request_storage(StorageRequest::Save {
                key: key.clone(),
                value: vec![1],
            }));
            assert_eq!(app.take_storage_requests().count(), 1);
            let reply = StorageReply::Written { key: key.clone() };
            app.apply_storage_reply(reply.clone());
            assert_eq!(app.take_storage_reply(), Some(reply));
            assert_eq!(app.storage().get(&key), Some([1].as_slice()));
            assert!(app.host_requests.pending_storage.ops.is_empty());
            assert!(app.host_requests.pending_storage.confirmed.is_empty());
            assert_eq!(app.storage().pending_key_stamp(&key), None);
            app.storage_mut().remove(&key).unwrap();
        }
        assert!(app.request_storage(StorageRequest::Save {
            key: "retained".into(),
            value: vec![3],
        }));
        assert_eq!(app.take_storage_requests().count(), 1);
        let retained_order = app.host_requests.pending_storage.ops[0].order;
        let retained_stamp = app.storage().pending_key_stamp("retained");
        app.host_requests.pending_storage.next_order = u64::MAX;
        assert!(!app.request_storage(StorageRequest::Read {
            key: "exhausted".into(),
        }));
        assert_eq!(app.host_requests.pending_storage.next_order, u64::MAX);
        assert_eq!(app.host_requests.pending_storage.ops.len(), 1);
        assert_eq!(app.host_requests.pending_storage.ops[0].key, "retained");
        assert_eq!(
            app.host_requests.pending_storage.ops[0].order,
            retained_order
        );
        assert_eq!(app.storage().pending_key_stamp("retained"), retained_stamp);
        assert!(app.host_requests.pending_storage.confirmed.is_empty());
        assert_eq!(app.storage().pending_key_stamp("exhausted"), None);
        assert_eq!(app.take_storage_requests().count(), 0);
        let reply = StorageReply::Written {
            key: "retained".into(),
        };
        app.apply_storage_reply(reply.clone());
        assert_eq!(app.take_storage_reply(), Some(reply));
        assert_eq!(app.storage().get("retained"), Some([3].as_slice()));
        assert!(app.host_requests.pending_storage.ops.is_empty());
        assert!(app.host_requests.pending_storage.confirmed.is_empty());
        assert_eq!(app.storage().pending_key_stamp("retained"), None);
        assert_eq!(app.dropped_storage_reply_count(), 0);
    }

    #[test]
    fn terminal_replies_preserve_attribution_and_do_not_reapply() {
        for terminal in [
            StorageReply::Failed {
                key: Some("slot".into()),
                reason: "io: original".into(),
            },
            StorageReply::BadPayload {
                key: Some("slot".into()),
            },
        ] {
            let mut app = test_app();
            for request in [
                StorageRequest::Save {
                    key: "other".into(),
                    value: vec![9],
                },
                StorageRequest::Read { key: "slot".into() },
                StorageRequest::Save {
                    key: "slot".into(),
                    value: vec![1],
                },
                StorageRequest::Delete { key: "slot".into() },
                StorageRequest::Read {
                    key: "read_only".into(),
                },
            ] {
                assert!(app.request_storage(request));
            }
            assert_eq!(app.take_storage_requests().count(), 5);
            let unkeyed = StorageReply::Failed {
                key: None,
                reason: "io: unkeyed".into(),
            };
            app.apply_storage_reply(unkeyed.clone());
            assert_eq!(app.take_storage_reply(), Some(unkeyed));
            assert_eq!(app.host_requests.pending_storage.ops.len(), 5);
            for key in ["ghost", "read_only"] {
                for reply in [
                    StorageReply::Written { key: key.into() },
                    StorageReply::Deleted { key: key.into() },
                ] {
                    app.apply_storage_reply(reply.clone());
                    assert_eq!(app.take_storage_reply(), Some(reply));
                    assert!(app.host_requests.pending_storage.confirmed.is_empty());
                    assert_eq!(app.host_requests.pending_storage.ops.len(), 5);
                    assert_eq!(app.storage().get(key), None);
                }
            }
            for remaining in [3, 2] {
                app.apply_storage_reply(terminal.clone());
                assert_eq!(app.take_storage_reply(), Some(terminal.clone()));
                let pending = &app.host_requests.pending_storage;
                assert_eq!(pending.ops.len(), remaining + 1);
                let next = pending.ops.iter().find(|op| op.key == "slot").unwrap();
                assert!(if remaining == 3 {
                    matches!(next.kind, super::PendingKind::Save(_))
                } else {
                    matches!(next.kind, super::PendingKind::Delete)
                });
                assert_eq!(pending.ops.front().unwrap().key, "other");
            }
            for reply in [
                StorageReply::Deleted { key: "slot".into() },
                StorageReply::Written {
                    key: "other".into(),
                },
                StorageReply::Missing {
                    key: "read_only".into(),
                },
            ] {
                app.apply_storage_reply(reply.clone());
                assert_eq!(app.take_storage_reply(), Some(reply));
            }
            assert_eq!(app.storage().get("other"), Some([9].as_slice()));
            assert!(app.host_requests.pending_storage.ops.is_empty());
            assert!(app.host_requests.pending_storage.confirmed.is_empty());
        }
        for poll in 0..3 {
            let mut app = test_app();
            let key = if poll == 1 { "script.slot" } else { "slot" };
            for value in [b"A", b"B"] {
                assert!(app.request_storage(StorageRequest::Save {
                    key: key.into(),
                    value: value.to_vec(),
                }));
            }
            assert_eq!(app.take_storage_requests().count(), 2);
            let written = StorageReply::Written { key: key.into() };
            let failure = StorageReply::Failed {
                key: Some(key.into()),
                reason: "io: suffix".into(),
            };
            app.apply_storage_reply(written.clone());
            app.apply_storage_reply(failure.clone());
            assert_eq!(app.storage().get(key), Some(b"A".as_slice()));
            app.storage_mut().set(key, b"newer").unwrap();
            let received = if poll == 2 {
                app.take_storage_reply_batch()
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
            } else {
                let mut received = Vec::new();
                while let Some(reply) = if poll == 1 {
                    app.take_script_storage_reply()
                } else {
                    app.take_storage_reply()
                } {
                    received.push(reply);
                    assert_eq!(app.storage().get(key), Some(b"newer".as_slice()));
                }
                received
            };
            assert_eq!(received, vec![written, failure]);
            assert_eq!(app.storage().get(key), Some(b"newer".as_slice()));
            assert!(app.take_storage_reply().is_none());
            assert!(app.take_script_storage_reply().is_none());
            assert!(app.host_requests.pending_storage.ops.is_empty());
            assert!(app.host_requests.pending_storage.confirmed.is_empty());
        }
    }

    #[test]
    fn fallback_obeys_current_quota_and_preserves_failure() {
        let mut app = test_app();
        *app.storage_mut() = MemoryStorage::with_limits(2, 4, 4);
        for value in [b"A", b"B"] {
            assert!(app.request_storage(StorageRequest::Save {
                key: "slot".into(),
                value: value.to_vec(),
            }));
        }
        assert_eq!(app.take_storage_requests().count(), 2);
        app.apply_storage_reply(StorageReply::Written { key: "slot".into() });
        assert_eq!(
            app.take_storage_reply(),
            Some(StorageReply::Written { key: "slot".into() })
        );
        assert_eq!(app.storage().get("slot"), None);
        app.storage_mut().set("other", b"full").unwrap();
        assert_eq!(app.storage().rejected_writes(), 0);
        let failure = StorageReply::Failed {
            key: Some("slot".into()),
            reason: "quota_exceeded: original B".into(),
        };
        app.apply_storage_reply(failure.clone());
        assert_eq!(app.storage().get("slot"), None);
        assert_eq!(app.storage().get("other"), Some(b"full".as_slice()));
        assert_eq!(app.storage().total_bytes(), 4);
        assert_eq!(app.storage().len(), 1);
        assert_eq!(app.storage().rejected_writes(), 1);
        assert!(app.host_requests.pending_storage.confirmed.is_empty());
        app.storage_mut().remove("other").unwrap();
        assert_eq!(app.take_storage_reply(), Some(failure));
        assert_eq!(app.storage().get("slot"), None);
        assert_eq!(app.storage().total_bytes(), 0);
        assert!(
            app.take_storage_reply_batch()
                .into_iter()
                .all(|reply| reply.is_none())
        );
        assert_eq!(app.storage().rejected_writes(), 1);
        app.storage_mut().set("slot", b"keep").unwrap();
        assert!(app.request_storage(StorageRequest::Read { key: "slot".into() }));
        assert_eq!(app.take_storage_requests().count(), 1);
        let oversized = StorageReply::Value {
            key: "slot".into(),
            value: vec![7; 5],
        };
        app.apply_storage_reply(oversized.clone());
        assert_eq!(app.take_storage_reply(), Some(oversized));
        assert_eq!(app.storage().get("slot"), Some(b"keep".as_slice()));
        assert_eq!(app.storage().total_bytes(), 4);
        assert_eq!(app.storage().rejected_writes(), 2);
        assert!(app.host_requests.pending_storage.ops.is_empty());
        assert!(app.host_requests.pending_storage.confirmed.is_empty());
        assert_eq!(app.storage().pending_key_stamp("slot"), None);
    }

    #[test]
    fn untracked_deleted_updates_ram_only_without_pending_mutation() {
        let mut app = test_app();
        app.storage_mut().set("slot", b"save").unwrap();
        app.apply_storage_reply(StorageReply::Deleted { key: "slot".into() });
        assert_eq!(app.storage().get("slot"), None);
        assert_eq!(
            app.take_storage_reply(),
            Some(StorageReply::Deleted { key: "slot".into() })
        );

        app.apply_storage_reply(StorageReply::Deleted {
            key: "../bad".into(),
        });
        assert_eq!(
            app.take_storage_reply(),
            Some(StorageReply::BadPayload {
                key: Some("../bad".into()),
            })
        );

        app.storage_mut().set("slot", b"new").unwrap();
        assert!(app.request_storage(StorageRequest::Save {
            key: "slot".into(),
            value: b"new".to_vec(),
        }));
        assert_eq!(app.take_storage_requests().count(), 1);
        app.apply_storage_reply(StorageReply::Deleted { key: "slot".into() });
        assert_eq!(app.storage().get("slot"), Some(b"new".as_slice()));
        assert_eq!(
            app.take_storage_reply(),
            Some(StorageReply::Deleted { key: "slot".into() })
        );
    }
}
