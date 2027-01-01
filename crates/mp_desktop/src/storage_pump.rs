//! One bounded storage turn per desktop host-event boundary, never per tick.

use mp_platform::storage::{StorageReply, SyncStorage, decode_reply};
use mp_platform::{PlatformEvent, StorageService};
use mp_runtime::{GameApp, StorageRequest};

use crate::DesktopStorageService;

/// Dispatch one capacity-bounded request snapshot and apply each completion once.
pub(crate) fn pump_storage(app: &mut GameApp, service: &DesktopStorageService) {
    let budget = app
        .storage_reply_slots_remaining()
        .saturating_sub(service.pending_event_count());
    let requests = app.take_storage_request_batch(budget);
    for request in requests.into_iter().flatten() {
        match request {
            StorageRequest::Read { key } => service.read(&key),
            StorageRequest::Save { key, value } => service.save(&key, &value),
            StorageRequest::Delete { key } => service.delete(&key),
            StorageRequest::List => service.list(),
            StorageRequest::Flush => service.flush(),
        }
    }
    let completions = service.take_event_batch(app.storage_reply_slots_remaining());
    for event in completions.into_iter().flatten() {
        if let PlatformEvent::StorageEvent(payload) = event {
            app.apply_storage_reply(decode_reply(&payload));
        }
    }
}

/// Retain the first failure while consuming only the current reply snapshot.
fn retain_close_failure(app: &mut GameApp, failure: &mut Option<StorageReply>) {
    for reply in app.take_storage_reply_batch().into_iter().flatten() {
        if failure.is_none()
            && matches!(
                reply,
                StorageReply::Failed { .. }
                    | StorageReply::BadPayload { .. }
                    | StorageReply::Corrupted { .. }
                    | StorageReply::ListFailed
                    | StorageReply::Invalid
            )
        {
            *failure = Some(reply);
        }
    }
}

/// Preserve queued failures across two bounded turns and the final disk flush.
pub(crate) fn close_storage_turn(
    app: &mut GameApp,
    service: &DesktopStorageService,
    turns: &mut u8,
    failure: &mut Option<StorageReply>,
) -> Result<bool, StorageReply> {
    // Closing code has no consumer; release already-applied replies, never reapply them.
    retain_close_failure(app, failure);
    pump_storage(app, service);
    retain_close_failure(app, failure);
    *turns = turns.saturating_sub(1);
    if *turns == 0 {
        let flush = service
            .file_storage()
            .flush()
            .map_err(|error| StorageReply::Failed {
                key: None,
                reason: error.to_string(),
            });
        match failure.take() {
            Some(reply) => Err(reply),
            None => flush.map(|()| true),
        }
    } else {
        Ok(false)
    }
}

#[cfg(test)]
#[path = "storage_close_tests.rs"]
mod close_tests;

#[cfg(test)]
/// Minimal shared scene for desktop persistence and host-turn regressions.
pub(crate) fn scene() -> mp_schema::Scene {
    mp_schema::Scene {
        version: mp_schema::SCENE_VERSION,
        name: "storage".into(),
        demo_motion: false,
        canvas: mp_schema::Canvas {
            width: 64,
            height: 64,
            background: [0.; 4],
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::FileStorage;
    use mp_platform::storage::StorageReply;
    use mp_runtime::host_requests::{MAX_STORAGE_REPLIES, MAX_STORAGE_REQUESTS};

    fn fixture(name: &str) -> (GameApp, DesktopStorageService, std::path::PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("mp-storage-pump-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        (
            GameApp::from_scene(scene(), 42).unwrap(),
            DesktopStorageService::new(FileStorage::new(&dir)),
            dir,
        )
    }

    #[test]
    fn full_app_and_provider_replies_defer_requests_without_loss_or_ticks() {
        let (mut app, service, dir) = fixture("backpressure");
        for index in 0..MAX_STORAGE_REPLIES {
            app.apply_storage_reply(StorageReply::Written {
                key: format!("old{index}"),
            });
        }
        // Dispatch an old host flush, leaving its completion at the provider.
        assert!(app.request_storage(StorageRequest::Flush));
        let _ = app.take_storage_reply_batch();
        let old = app.take_storage_request_batch(1);
        assert!(matches!(old[0], Some(StorageRequest::Flush)));
        service.flush();
        for index in 0..MAX_STORAGE_REPLIES {
            app.apply_storage_reply(StorageReply::Written {
                key: format!("old{index}"),
            });
        }
        assert!(app.request_script_storage_flush());
        assert!(app.request_storage(StorageRequest::Save {
            key: "slot".into(),
            value: vec![0, 255],
        }));
        pump_storage(&mut app, &service);
        assert_eq!(service.pending_event_count(), 1);
        assert!(!service.file_storage().root().exists());
        assert_eq!(
            app.take_storage_reply(),
            Some(StorageReply::Written { key: "old0".into() })
        );
        pump_storage(&mut app, &service);
        assert_eq!(service.pending_event_count(), 0);
        assert!(app.take_script_storage_reply().is_none());
        let old = app.take_storage_reply_batch();
        assert_eq!(old.last().unwrap(), &Some(StorageReply::Flushed));
        pump_storage(&mut app, &service);
        assert_eq!(app.take_script_storage_reply(), Some(StorageReply::Flushed));
        assert_eq!(
            app.take_storage_reply(),
            Some(StorageReply::Written { key: "slot".into() })
        );
        assert_eq!(service.file_storage().read("slot").unwrap(), [0, 255]);
        assert_eq!(app.tick(), 0);
        assert_eq!(app.dropped_storage_count(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn completion_snapshot_defers_requeued_work_until_next_turn() {
        let (mut app, service, dir) = fixture("snapshot");
        assert!(app.request_storage(StorageRequest::List));
        assert!(app.request_script_storage_flush());
        pump_storage(&mut app, &service);
        let replies = app.take_storage_reply_batch();
        assert_eq!(replies[0], Some(StorageReply::Keys(Vec::new())));
        assert_eq!(replies[1], Some(StorageReply::Flushed));
        // A reply consumer queues follow-up work; it cannot join the captured turn.
        assert!(app.request_storage(StorageRequest::Save {
            key: "next".into(),
            value: b"later".to_vec(),
        }));
        assert!(!service.file_storage().root().exists());
        pump_storage(&mut app, &service);
        assert_eq!(service.file_storage().read("next").unwrap(), b"later");
        assert_eq!(app.tick(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn close_finishes_full_entry_backlog_in_two_bounded_turns() {
        let (mut app, service, dir) = fixture("close");
        for _ in 0..MAX_STORAGE_REQUESTS {
            assert!(app.request_storage(StorageRequest::Flush));
        }
        for request in app
            .take_storage_request_batch(MAX_STORAGE_REQUESTS)
            .into_iter()
            .flatten()
        {
            assert!(matches!(request, StorageRequest::Flush));
            service.flush();
        }
        for index in 0..MAX_STORAGE_REQUESTS {
            assert!(app.request_storage(StorageRequest::Save {
                key: format!("k{index}"),
                value: vec![index as u8],
            }));
            app.apply_storage_reply(StorageReply::Written {
                key: format!("old{index}"),
            });
        }
        let mut turns = 2;
        let mut failure = None;
        assert!(!close_storage_turn(&mut app, &service, &mut turns, &mut failure).unwrap());
        assert!(!service.file_storage().root().exists());
        assert!(close_storage_turn(&mut app, &service, &mut turns, &mut failure).unwrap());
        assert_eq!(
            service.file_storage().list().unwrap().len(),
            MAX_STORAGE_REQUESTS
        );
        assert_eq!(service.pending_event_count(), 0);
        assert_eq!(app.tick(), 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn preview_has_only_one_storage_turn_per_boundary() {
        let source = include_str!("lib.rs");
        assert!(!source.contains("host_requests::drain_storage"));
        let redraw = source.split("    fn redraw(").nth(1).unwrap();
        assert!(!redraw.contains("pump_storage("));
        let boundary = source
            .split("    fn about_to_wait(")
            .nth(1)
            .unwrap()
            .split("impl PreviewApp")
            .next()
            .unwrap();
        assert_eq!(boundary.matches("pump_storage(").count(), 1);
        assert_eq!(boundary.matches("close_storage_turn(").count(), 1);
    }
}
