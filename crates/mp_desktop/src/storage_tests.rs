use super::*;

fn scratch(name: &str) -> (FileStorage, PathBuf) {
    let dir = std::env::temp_dir().join(format!("mp-filestorage-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    (FileStorage::new(&dir), dir)
}

#[test]
fn round_trip_overwrite_and_delete() {
    let (storage, dir) = scratch("roundtrip");
    storage.save("slot1", b"one").unwrap();
    assert_eq!(storage.read("slot1").unwrap(), b"one");
    storage.save("slot1", b"two").unwrap();
    assert_eq!(storage.read("slot1").unwrap(), b"two");
    storage.delete("slot1").unwrap();
    assert_eq!(storage.read("slot1"), Err(StorageError::NotFound));
    storage.delete("slot1").unwrap();
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn invalid_keys_are_rejected() {
    let (storage, dir) = scratch("keys");
    for key in ["../escape", "a/b", ".hidden", "a..b", ""] {
        assert!(
            matches!(storage.read(key), Err(StorageError::InvalidKey(_))),
            "read {key:?}"
        );
        assert!(
            matches!(storage.save(key, b"x"), Err(StorageError::InvalidKey(_))),
            "save {key:?}"
        );
        assert!(
            matches!(storage.delete(key), Err(StorageError::InvalidKey(_))),
            "delete {key:?}"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn json_round_trips_and_reports_corruption() {
    let (storage, dir) = scratch("json");
    storage.save_json("cfg", &vec![1u32, 2, 3]).unwrap();
    assert_eq!(storage.load_json::<Vec<u32>>("cfg").unwrap(), vec![1, 2, 3]);
    storage.save("bad", b"{not json").unwrap();
    assert_eq!(
        storage.load_json::<Vec<u32>>("bad"),
        Err(StorageError::CorruptedOrInvalidated)
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn list_is_sorted_and_skips_temporaries() {
    let (storage, dir) = scratch("list");
    storage.save("b", b"2").unwrap();
    storage.save("a", b"1").unwrap();
    assert_eq!(
        storage.list().unwrap(),
        vec!["a".to_owned(), "b".to_owned()]
    );
    assert!(storage.flush().is_ok());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn no_temporary_file_survives_a_save() {
    let (storage, dir) = scratch("tmp");
    storage.save("slot", b"value").unwrap();
    let leftovers: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with('.'))
        .collect();
    assert!(leftovers.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn host_queue_round_trips_through_files_into_game_storage() {
    use mp_runtime::{GameApp, StorageRequest};
    let (storage, dir) = scratch("host-queue");
    let scene = mp_schema::Scene {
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
    };
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    app.request_storage(StorageRequest::Save {
        key: "slot".into(),
        value: b"data".to_vec(),
    });
    app.request_storage(StorageRequest::Read { key: "slot".into() });
    mp_runtime::host_requests::drain_storage(&mut app, &storage);
    assert_eq!(app.storage().get("slot"), Some(b"data".as_slice()));
    app.request_storage(StorageRequest::Delete { key: "slot".into() });
    mp_runtime::host_requests::drain_storage(&mut app, &storage);
    assert!(app.storage().get("slot").is_none());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn migrate_slot_restores_original_bytes_on_injected_step_failure() {
    let (storage, dir) = scratch("migrate-fail");
    let original = br#"{"version":1,"data":{"score":41}}"#;
    storage.save("slot1", original).unwrap();

    let err = storage
        .migrate_slot_with_backup("slot1", |_raw| -> Result<Vec<u8>, &'static str> {
            Err("injected failure")
        })
        .unwrap_err();
    assert_eq!(err, MigrateSlotError::Transform("injected failure"));
    assert_eq!(storage.read("slot1").unwrap(), original);
    let leftovers: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with('.'))
        .collect();
    assert!(
        leftovers.is_empty(),
        "leftover temp/bak files: {leftovers:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_saves_on_same_key_leave_no_temp_files() {
    let (storage, dir) = scratch("concurrent-save");
    let handles: Vec<_> = (0..4)
        .map(|t| {
            let st = storage.clone();
            std::thread::spawn(move || {
                for i in 0..25 {
                    let payload = format!("thread-{t}-iter-{i}");
                    st.save("shared", payload.as_bytes()).unwrap();
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let final_val = storage.read("shared").unwrap();
    assert!(
        std::str::from_utf8(&final_val)
            .unwrap()
            .starts_with("thread-")
    );
    let leftovers: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with('.'))
        .collect();
    assert!(leftovers.is_empty(), "leftover tmp files: {leftovers:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn migrate_reports_restore_failure_and_preserves_backup_on_transform_error() {
    let (storage, dir) = scratch("migrate-restore-fail-transform");
    let original = br#"{"version":1,"data":{"score":99}}"#;
    storage.save("slot1", original).unwrap();
    let target = dir.join("slot1");
    let err = storage
        .migrate_slot_with_backup("slot1", |_raw| -> Result<Vec<u8>, &'static str> {
            // Replace target file with a non-empty directory so fs::rename fails even as root.
            fs::remove_file(&target).unwrap();
            fs::create_dir_all(target.join("block")).unwrap();
            fs::write(target.join("block/keep"), b"x").unwrap();
            Err("transform boom")
        })
        .unwrap_err();
    match err {
        MigrateSlotError::RestoreFailed {
            cause,
            restore_error,
            backup_path,
        } => {
            assert_eq!(cause, Ok("transform boom"));
            assert!(matches!(restore_error, StorageError::Io(_)));
            assert!(backup_path.is_file());
            assert_eq!(fs::read(&backup_path).unwrap(), original);
        }
        other => panic!("expected RestoreFailed, got {other:?}"),
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn migrate_reports_restore_failure_and_preserves_backup_on_unwritable_target() {
    let (storage, dir) = scratch("migrate-restore-fail-save");
    let original = br#"{"version":1,"data":{"score":55}}"#;
    storage.save("slot1", original).unwrap();
    let target = dir.join("slot1");
    let err = storage
        .migrate_slot_with_backup("slot1", |_raw| -> Result<Vec<u8>, &'static str> {
            // Replace target file with a non-empty directory so both save and restore fail even as root.
            fs::remove_file(&target).unwrap();
            fs::create_dir_all(target.join("block")).unwrap();
            fs::write(target.join("block/keep"), b"x").unwrap();
            Ok(br#"{"version":2,"data":{"score":56}}"#.to_vec())
        })
        .unwrap_err();
    match err {
        MigrateSlotError::RestoreFailed {
            cause,
            restore_error,
            backup_path,
        } => {
            assert!(matches!(cause, Err(StorageError::Io(_))));
            assert!(matches!(restore_error, StorageError::Io(_)));
            assert!(backup_path.is_file());
            assert_eq!(fs::read(&backup_path).unwrap(), original);
        }
        other => panic!("expected RestoreFailed, got {other:?}"),
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn list_and_read_report_unreadable_save_root_or_slot_errors() {
    let dir = std::env::temp_dir().join(format!("mp-filestorage-badroot-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let not_a_dir = dir.join("file_root");
    fs::write(&not_a_dir, b"not a directory").unwrap();
    let bad_root = FileStorage::new(&not_a_dir);
    assert!(matches!(bad_root.list(), Err(StorageError::Io(_))));

    let storage_dir = dir.join("saves");
    fs::create_dir_all(storage_dir.join("slot_dir")).unwrap();
    let storage = FileStorage::new(&storage_dir);
    assert!(matches!(storage.read("slot_dir"), Err(StorageError::Io(_))));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn flush_succeeds_before_and_after_save() {
    let (storage, dir) = scratch("flush-durability");
    assert!(storage.flush().is_ok());
    storage.save("slot1", b"hello").unwrap();
    assert!(storage.flush().is_ok());
    assert_eq!(storage.read("slot1").unwrap(), b"hello");
    let _ = fs::remove_dir_all(&dir);
}
