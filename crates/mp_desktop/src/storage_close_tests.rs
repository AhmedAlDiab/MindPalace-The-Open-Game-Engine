//! Shutdown failures survive both bounded host turns without simulation ticks.

use super::*;
use crate::storage::FileStorage;
use mp_runtime::host_requests::{MAX_STORAGE_REPLIES, MAX_STORAGE_REQUESTS};

fn fixture(name: &str) -> (GameApp, DesktopStorageService, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("mp-storage-close-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    (
        GameApp::from_scene(scene(), 42).unwrap(),
        DesktopStorageService::new(FileStorage::new(&dir)),
        dir,
    )
}

#[test]
fn existing_fifo_failures_survive_successful_directory_flush() {
    for first in [
        StorageReply::Failed {
            key: Some("slot".into()),
            reason: "io: original".into(),
        },
        StorageReply::BadPayload {
            key: Some("bad/key".into()),
        },
        StorageReply::Corrupted { key: "slot".into() },
        StorageReply::ListFailed,
        StorageReply::Invalid,
    ] {
        let (mut app, service, dir) = fixture("existing");
        service.file_storage().ensure_dir().unwrap();
        app.apply_storage_reply(StorageReply::Missing { key: "gone".into() });
        app.apply_storage_reply(first.clone());
        app.apply_storage_reply(StorageReply::Invalid);
        service.save("bad/key", b"later provider failure");
        let mut turns = 2;
        let mut failure = None;
        assert_eq!(
            close_storage_turn(&mut app, &service, &mut turns, &mut failure),
            Ok(false)
        );
        assert_eq!(turns, 1);
        assert_eq!(failure.as_ref(), Some(&first));
        assert!(service.file_storage().flush().is_ok());
        assert_eq!(
            close_storage_turn(&mut app, &service, &mut turns, &mut failure),
            Err(first)
        );
        assert_eq!(turns, 0);
        assert!(app.take_storage_reply().is_none());
        assert_eq!(app.tick(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn turn_one_pump_failure_survives_later_success() {
    let (mut app, service, dir) = fixture("first-pump");
    assert!(app.request_storage(StorageRequest::Save {
        key: "bad/key".into(),
        value: vec![1],
    }));
    let first = StorageReply::BadPayload {
        key: Some("bad/key".into()),
    };
    let mut turns = 2;
    let mut failure = None;
    assert_eq!(
        close_storage_turn(&mut app, &service, &mut turns, &mut failure),
        Ok(false)
    );
    assert_eq!(failure.as_ref(), Some(&first));
    assert!(app.request_storage(StorageRequest::Save {
        key: "slot".into(),
        value: vec![7],
    }));
    assert_eq!(
        close_storage_turn(&mut app, &service, &mut turns, &mut failure),
        Err(first)
    );
    assert_eq!(service.file_storage().read("slot").unwrap(), [7]);
    assert_eq!(app.tick(), 0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn final_pump_io_failure_is_not_masked_by_directory_flush() {
    let (mut app, service, dir) = fixture("last-pump");
    // A directory in the visible slot namespace fails on every OS, even as root.
    std::fs::create_dir_all(dir.join("slot")).unwrap();
    let mut turns = 2;
    let mut failure = None;
    assert_eq!(
        close_storage_turn(&mut app, &service, &mut turns, &mut failure),
        Ok(false)
    );
    assert!(failure.is_none());
    assert!(app.request_storage(StorageRequest::Save {
        key: "slot".into(),
        value: vec![1],
    }));
    assert_eq!(
        close_storage_turn(&mut app, &service, &mut turns, &mut failure),
        Err(StorageReply::Failed {
            key: Some("slot".into()),
            reason: "io: storage slot is not a regular file".into(),
        })
    );
    assert!(service.file_storage().flush().is_ok());
    assert_eq!(app.tick(), 0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn final_directory_flush_fails_without_masking_an_earlier_failure() {
    for earlier in [None, Some(StorageReply::ListFailed)] {
        let (mut app, _, dir) = fixture("directory-flush");
        let saves = dir.join("saves");
        // A regular-file ancestor fails open; syncing a regular-file root can succeed.
        let service = DesktopStorageService::new(FileStorage::new(saves.join("child")));
        assert!(app.request_storage(StorageRequest::Save {
            key: "slot".into(),
            value: b"saved".to_vec(),
        }));
        if let Some(reply) = earlier.as_ref() {
            app.apply_storage_reply(reply.clone());
        }
        let mut turns = 2;
        let mut failure = None;
        assert_eq!(
            close_storage_turn(&mut app, &service, &mut turns, &mut failure),
            Ok(false)
        );
        assert_eq!(turns, 1);
        assert_eq!(failure, earlier);
        assert_eq!(service.file_storage().read("slot").unwrap(), b"saved");
        assert_eq!(app.storage().get("slot"), Some(b"saved".as_slice()));
        assert_eq!(app.tick(), 0);
        std::fs::rename(&saves, dir.join("backup")).unwrap();
        std::fs::write(&saves, b"not a directory").unwrap();
        let flush_error = StorageReply::Failed {
            key: None,
            reason: service.file_storage().flush().unwrap_err().to_string(),
        };
        assert_eq!(
            close_storage_turn(&mut app, &service, &mut turns, &mut failure),
            Err(earlier.unwrap_or(flush_error))
        );
        assert_eq!(turns, 0);
        assert_eq!(app.tick(), 0);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn full_backlog_closes_in_two_fifo_turns_at_tick_zero() {
    let (mut app, service, dir) = fixture("fifo");
    for _ in 0..MAX_STORAGE_REQUESTS {
        assert!(app.request_storage(StorageRequest::Read { key: "gone".into() }));
    }
    for request in app
        .take_storage_request_batch(MAX_STORAGE_REQUESTS)
        .into_iter()
        .flatten()
    {
        let StorageRequest::Read { key } = request else {
            panic!("expected read");
        };
        service.read(&key);
    }
    for index in 0..MAX_STORAGE_REQUESTS {
        assert!(app.request_storage(StorageRequest::Save {
            key: "slot".into(),
            value: vec![index as u8],
        }));
    }
    for _ in 0..MAX_STORAGE_REPLIES {
        app.apply_storage_reply(StorageReply::Missing { key: "old".into() });
    }
    let mut turns = 2;
    let mut failure = None;
    assert_eq!(
        close_storage_turn(&mut app, &service, &mut turns, &mut failure),
        Ok(false)
    );
    assert!(!dir.exists());
    assert!(failure.is_none());
    assert_eq!(service.pending_event_count(), 0);
    assert_eq!(
        close_storage_turn(&mut app, &service, &mut turns, &mut failure),
        Ok(true)
    );
    let last = [(MAX_STORAGE_REQUESTS - 1) as u8];
    assert_eq!(service.file_storage().read("slot").unwrap(), last);
    assert_eq!(app.storage().get("slot"), Some(last.as_slice()));
    assert!(app.take_storage_request_batch(MAX_STORAGE_REQUESTS)[0].is_none());
    assert!(app.take_storage_reply().is_none());
    assert_eq!(app.dropped_storage_count(), 0);
    assert_eq!(app.dropped_storage_reply_count(), 0);
    assert_eq!(app.tick(), 0);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn repeated_preview_close_does_not_reset_the_failure_or_turns() {
    let source = include_str!("lib.rs");
    let close = source
        .split("    fn request_close(")
        .nth(1)
        .unwrap()
        .split("    fn redraw(")
        .next()
        .unwrap();
    assert!(close.contains("closing_turns.get_or_insert(2)"));
    assert!(!close.contains("close_storage_failure"));
    assert!(source.contains("close_storage_failure: None"));
}
