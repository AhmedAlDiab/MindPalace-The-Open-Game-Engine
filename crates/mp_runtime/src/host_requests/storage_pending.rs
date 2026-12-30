//! Bounded tracker for in-flight persistent storage requests so out-of-order
//! host replies never clobber newer optimistic RAM writes.

use std::collections::VecDeque;

const MAX_PENDING_STORAGE: usize = 64;

enum PendingStorageOp {
    Read { key: String },
    Save { key: String, value: Vec<u8> },
    Delete { key: String },
}

impl PendingStorageOp {
    fn key(&self) -> &str {
        match self {
            Self::Read { key } | Self::Save { key, .. } | Self::Delete { key } => key,
        }
    }
}

pub(crate) struct PendingStorage {
    ops: VecDeque<PendingStorageOp>,
    dropped: u32,
}

impl PendingStorage {
    pub(crate) fn new() -> Self {
        Self {
            ops: VecDeque::new(),
            dropped: 0,
        }
    }

    /// Number of oldest pending storage entries evicted due to queue saturation.
    #[allow(dead_code)]
    pub fn dropped(&self) -> u32 {
        self.dropped
    }

    fn push(&mut self, op: PendingStorageOp) {
        if self.ops.len() >= MAX_PENDING_STORAGE {
            self.ops.pop_front();
            self.dropped = self.dropped.saturating_add(1);
        }
        self.ops.push_back(op);
    }

    pub(crate) fn record_read(&mut self, key: &str) {
        self.push(PendingStorageOp::Read {
            key: key.to_owned(),
        });
    }

    pub(crate) fn record_save(&mut self, key: &str, value: &[u8]) {
        self.push(PendingStorageOp::Save {
            key: key.to_owned(),
            value: value.to_vec(),
        });
    }

    pub(crate) fn record_delete(&mut self, key: &str) {
        self.push(PendingStorageOp::Delete {
            key: key.to_owned(),
        });
    }

    pub(crate) fn pop_read(&mut self, key: &str) {
        if let Some(pos) = self
            .ops
            .iter()
            .position(|op| matches!(op, PendingStorageOp::Read { key: k } if k == key))
        {
            self.ops.remove(pos);
        }
    }

    pub(crate) fn pop_save(&mut self, key: &str) -> Option<Vec<u8>> {
        let pos = self
            .ops
            .iter()
            .position(|op| matches!(op, PendingStorageOp::Save { key: k, .. } if k == key))?;
        match self.ops.remove(pos) {
            Some(PendingStorageOp::Save { value, .. }) => Some(value),
            _ => None,
        }
    }

    pub(crate) fn pop_delete(&mut self, key: &str) {
        if let Some(pos) = self
            .ops
            .iter()
            .position(|op| matches!(op, PendingStorageOp::Delete { key: k } if k == key))
        {
            self.ops.remove(pos);
        }
    }

    pub(crate) fn pop_any(&mut self, key: &str) {
        if let Some(pos) = self.ops.iter().position(|op| op.key() == key) {
            self.ops.remove(pos);
        }
    }

    pub(crate) fn has_mutation(&self, key: &str) -> bool {
        self.ops.iter().any(|op| {
            matches!(
                op,
                PendingStorageOp::Save { key: k, .. } | PendingStorageOp::Delete { key: k }
                if k == key
            )
        })
    }

    pub(crate) fn has_save(&self, key: &str) -> bool {
        self.ops
            .iter()
            .any(|op| matches!(op, PendingStorageOp::Save { key: k, .. } if k == key))
    }
}

#[cfg(test)]
mod tests {
    use mp_platform::storage::StorageReply;
    use mp_schema::Scene;

    use crate::{GameApp, StorageRequest};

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
}
