//! Disk quota, namespace validation and pre-callback hydration regressions.

use super::tests::scratch;
use super::*;
use crate::storage_pump::scene;
use mp_platform::storage::{MAX_STORAGE_KEYS, MAX_TOTAL_BYTES};
use mp_runtime::{GameApp, GamePlugin, MemoryStorage, RuntimeHook};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[test]
fn recreated_namespace_preserves_binary_empty_overwrites_and_delete() {
    let (storage, dir) = scratch("recreate-binary");
    storage.save("binary", &[0, 255, 128, 0]).unwrap();
    storage.save("empty", b"").unwrap();
    storage.flush().unwrap();
    let reopened = FileStorage::new(&dir);
    assert_eq!(reopened.read("binary").unwrap(), [0, 255, 128, 0]);
    assert!(reopened.read("empty").unwrap().is_empty());
    reopened.save("binary", b"").unwrap();
    reopened.save("empty", &[255, 0]).unwrap();
    let ram = MemoryStorage::from_backend(&FileStorage::new(&dir)).unwrap();
    assert_eq!(ram.get("binary"), Some(b"".as_slice()));
    assert_eq!(ram.get("empty"), Some([255, 0].as_slice()));
    reopened.delete("binary").unwrap();
    reopened.delete("binary").unwrap();
    assert_eq!(FileStorage::new(&dir).list().unwrap(), ["empty"]);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn canonical_key_and_value_boundaries_reject_without_disk_mutation() {
    let (storage, dir) = scratch("quota-keys-value");
    let oversized = vec![7; MAX_VALUE_BYTES + 1];
    assert!(matches!(
        storage.save("../bad", &oversized),
        Err(StorageError::InvalidKey(_))
    ));
    assert!(matches!(
        storage.save("slot", &oversized),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert!(!dir.exists());
    storage.ensure_dir().unwrap();
    for index in 0..MAX_STORAGE_KEYS {
        fs::write(dir.join(format!("k{index}")), b"").unwrap();
    }
    // Inventory must see external files, and Some(0) must remain an existing slot.
    storage.save("k0", &oversized[..MAX_VALUE_BYTES]).unwrap();
    assert!(matches!(
        storage.save("extra", b""),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert!(matches!(
        storage.save("k0", &oversized),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert_eq!(storage.read("k0").unwrap(), oversized[..MAX_VALUE_BYTES]);
    assert_eq!(storage.list().unwrap().len(), MAX_STORAGE_KEYS);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), MAX_STORAGE_KEYS);
    storage.delete("k1").unwrap();
    storage.save("extra", b"").unwrap();
    assert_eq!(storage.list().unwrap().len(), MAX_STORAGE_KEYS);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn canonical_raw_total_boundary_and_replacement_are_atomic() {
    let (storage, dir) = scratch("quota-total");
    storage.ensure_dir().unwrap();
    let bytes = vec![3; MAX_VALUE_BYTES];
    let count = MAX_TOTAL_BYTES / MAX_VALUE_BYTES;
    for index in 0..count {
        fs::write(dir.join(format!("k{index}")), &bytes).unwrap();
    }
    storage.save("k0", &bytes).unwrap();
    assert!(matches!(
        storage.save("extra", &[1]),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert_eq!(storage.read("k0").unwrap(), bytes);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), count);
    storage.save("k0", &bytes[1..]).unwrap();
    storage.save("extra", &[1]).unwrap();
    assert_eq!(storage.list().unwrap().len(), count + 1);
    assert_eq!(
        MemoryStorage::from_backend(&storage).unwrap().total_bytes(),
        MAX_TOTAL_BYTES
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn visible_invalid_and_nonregular_slots_fail_but_hidden_artifacts_are_ignored() {
    let (storage, dir) = scratch("visible-inventory");
    storage.save("slot", b"unchanged").unwrap();
    fs::write(dir.join(".slot.1.tmp"), b"partial").unwrap();
    fs::write(dir.join(".slot.1.pre_migrate.bak"), b"backup").unwrap();
    fs::create_dir(dir.join(".hidden")).unwrap();
    assert_eq!(storage.list().unwrap(), ["slot"]);
    fs::write(dir.join("bad name"), b"invalid").unwrap();
    assert!(matches!(storage.list(), Err(StorageError::InvalidKey(_))));
    assert!(matches!(
        storage.save("slot", b"new"),
        Err(StorageError::InvalidKey(_))
    ));
    assert!(MemoryStorage::from_backend(&storage).is_err());
    assert_eq!(fs::read(dir.join("slot")).unwrap(), b"unchanged");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 5);
    fs::remove_file(dir.join("bad name")).unwrap();
    fs::create_dir(dir.join("visible_dir")).unwrap();
    assert!(matches!(
        storage.read("visible_dir"),
        Err(StorageError::Io(_))
    ));
    assert!(matches!(storage.list(), Err(StorageError::Io(_))));
    assert!(matches!(
        storage.save("slot", b"new"),
        Err(StorageError::Io(_))
    ));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 5);
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn invalid_utf8_and_symlink_slots_are_not_lossily_accepted() {
    use std::ffi::OsString;
    use std::os::unix::{ffi::OsStringExt, fs::symlink};
    let (storage, dir) = scratch("invalid-utf8-symlink");
    storage.ensure_dir().unwrap();
    let invalid = dir.join(OsString::from_vec(vec![b's', 255]));
    fs::write(&invalid, b"bad").unwrap();
    assert!(matches!(storage.list(), Err(StorageError::InvalidKey(_))));
    fs::remove_file(invalid).unwrap();
    let hidden = dir.join(OsString::from_vec(vec![b'.', 255]));
    fs::write(hidden, b"ignored").unwrap();
    assert!(storage.list().unwrap().is_empty());
    symlink(dir.join("missing"), dir.join("link")).unwrap();
    assert!(matches!(storage.read("link"), Err(StorageError::Io(_))));
    assert!(matches!(storage.list(), Err(StorageError::Io(_))));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn oversized_metadata_and_growth_after_open_remain_bounded() {
    let (storage, dir) = scratch("read-growth");
    storage.save("slot", b"").unwrap();
    let (reader, length) = storage.open_slot("slot").unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(dir.join("slot"))
        .unwrap()
        .set_len(MAX_VALUE_BYTES as u64 + 1)
        .unwrap();
    assert!(matches!(
        read_bounded(reader, length),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert!(matches!(
        storage.read("slot"),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert!(matches!(
        storage.list(),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert!(matches!(
        storage.save("other", b""),
        Err(StorageError::QuotaExceeded(_))
    ));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    fs::remove_dir_all(dir).unwrap();
}

struct Observe(Arc<AtomicUsize>);

impl GamePlugin for Observe {
    fn register(&self, app: &mut GameApp) {
        assert_eq!(app.storage().get("script.slot"), Some(b"disk".as_slice()));
        self.0.fetch_add(1, Ordering::SeqCst);
        app.set_runtime_hook(Box::new(Observe(self.0.clone())));
    }
}

impl RuntimeHook for Observe {
    fn on_init(&mut self, app: &mut GameApp) {
        assert_eq!(app.storage().get("script.slot"), Some(b"disk".as_slice()));
        self.0.fetch_add(1, Ordering::SeqCst);
    }
    fn on_fixed_tick(&mut self, _: &mut GameApp) {
        panic!("storage startup must not tick");
    }
}

#[test]
fn disk_hydration_is_transactional_and_visible_before_registration_and_init() {
    let (storage, dir) = scratch("startup-hydration");
    storage.save("script.slot", b"disk").unwrap();
    let service = crate::DesktopStorageService::new(FileStorage::new(&dir));
    let calls = Arc::new(AtomicUsize::new(0));
    let plugin = Observe(calls.clone());
    let initial = MemoryStorage::from_backend(service.file_storage()).unwrap();
    let mut app = GameApp::from_scene_with_initial_storage(
        scene(),
        42,
        None,
        "scenes/main.scene.json",
        Some(&plugin),
        initial,
    )
    .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    app.prepare_initial_frame();
    app.prepare_initial_frame();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(app.tick(), 0);
    fs::create_dir(dir.join("broken")).unwrap();
    let result = MemoryStorage::from_backend(service.file_storage()).map(|initial| {
        GameApp::from_scene_with_initial_storage(
            scene(),
            42,
            None,
            "scenes/main.scene.json",
            Some(&plugin),
            initial,
        )
        .unwrap()
    });
    assert!(result.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(app.storage().get("script.slot"), Some(b"disk".as_slice()));
    fs::remove_dir_all(dir).unwrap();
}
