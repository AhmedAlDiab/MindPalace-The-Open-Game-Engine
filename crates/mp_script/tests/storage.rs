//! Flat, scoped script storage shares the app's bounded RAM store.

use mp_runtime::GameApp;
use mp_schema::Scene;
use mp_script::{ScriptConfig, ScriptPlugin, ScriptVm, with_app_scope};

fn scene() -> Scene {
    serde_json::from_str(r#"{"name":"storage","canvas":{"width":320,"height":240}}"#).unwrap()
}

fn eval(app: &mut GameApp, source: &str) {
    let vm = ScriptVm::new(ScriptConfig::default()).unwrap();
    with_app_scope(app, || vm.eval_chunk("storage.luau", source)).unwrap();
}

#[test]
fn exact_byte_bounds_namespace_and_host_preloads() {
    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    let store = app.storage_mut();
    store.set("x", b"native").unwrap();
    store.set("script.raw", &[0xff]).unwrap();
    store.set("script.big", &[b'z'; 4097]).unwrap();
    store.set("script.host", b"a\0b").unwrap();
    eval(
        &mut app,
        r#"
        local get, set = mp.storage_get, mp.storage_set
        assert(get('x') == nil and get('raw') == nil and get('big') == nil)
        assert(get('host') == 'a\0b')
        assert(set('x', '') == true and get('x') == '')
        assert(set('script.x', 'nested') == true and get('x') == '')
        assert(get('script.x') == 'nested')
        local key = 'A_9-.' .. string.rep('k', 52)
        local value = string.rep('界', 1365) .. '\0'
        assert(#key == 57 and #value == 4096)
        assert(set(key, value) == true)
        assert(set(key, value .. 'x') == false)
        assert(set(key .. 'k', 'bad') == false and get(key .. 'k') == nil)
        assert(get(key) == value)
        "#,
    );
    let store = app.storage();
    assert_eq!(store.get("x").unwrap(), b"native");
    assert_eq!(store.get("script.x").unwrap(), b"");
    assert_eq!(store.get("script.script.x").unwrap(), b"nested");
    let key = format!("script.A_9-.{}", "k".repeat(52));
    assert_eq!(
        store.get(&key).unwrap(),
        ("界".repeat(1365) + "\0").as_bytes()
    );
    assert_eq!(store.len(), 7);
}

#[test]
fn malformed_arguments_never_coerce_or_overwrite() {
    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    eval(
        &mut app,
        r#"
        local get, set = mp.storage_get, mp.storage_set
        assert(set('1', 'good') == true)
        assert(get() == nil and get(nil) == nil and get('1', nil) == nil)
        assert(set() == false and set(nil, 'x') == false)
        assert(set('1') == false and set('1', nil) == false)
        assert(set('1', 'bad', nil) == false)
        for _, key in ipairs({'', '.hidden', 'a..b', 'a/b', 'a\\b', 'a b', '界',
                              '1\0', string.char(255), 1, false, {}, get}) do
            assert(get(key) == nil and set(key, 'bad') == false)
        end
        for _, value in ipairs({1, false, {}, set, string.char(255)}) do
            assert(set('1', value) == false)
        end
        assert(get('1') == 'good')
        "#,
    );
    assert_eq!(app.storage().len(), 1);
    assert_eq!(app.storage().total_bytes(), 4);
    assert_eq!(app.storage().rejected_writes(), 0);
}

#[test]
fn shared_key_cap_allows_overwrite_even_for_empty_values() {
    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    for i in 0..255 {
        app.storage_mut().set(&format!("native{i}"), b"").unwrap();
    }
    eval(
        &mut app,
        r#"
        assert(mp.storage_set('last', '') == true)
        assert(mp.storage_set('extra', 'x') == false)
        assert(mp.storage_get('extra') == nil and mp.storage_get('last') == '')
        assert(mp.storage_set('last', 'new') == true)
        assert(mp.storage_get('last') == 'new')
        "#,
    );
    assert_eq!(app.storage().len(), 256);
    assert_eq!(app.storage().total_bytes(), 3);
    assert_eq!(app.storage().rejected_writes(), 1);
}

#[test]
fn shared_byte_cap_rejects_growth_atomically() {
    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    let mib = vec![0; 1 << 20];
    for i in 0..15 {
        app.storage_mut().set(&format!("native{i}"), &mib).unwrap();
    }
    app.storage_mut().set("tail", &mib[1..]).unwrap();
    eval(
        &mut app,
        r#"
        assert(mp.storage_set('k', 'a') == true)
        assert(mp.storage_set('k', 'ab') == false and mp.storage_get('k') == 'a')
        assert(mp.storage_set('k', 'b') == true and mp.storage_get('k') == 'b')
        "#,
    );
    assert_eq!(app.storage().total_bytes(), 16 << 20);
    assert_eq!(app.storage().rejected_writes(), 1);
}

#[test]
fn app_ram_survives_reload_without_automatic_snapshot_state() {
    let plugin =
        ScriptPlugin::from_source("game.luau", "--!strict\nreturn {}", ScriptConfig::default());
    let mut app = GameApp::from_scene_with_plugin(scene(), 42, &plugin).unwrap();
    let before = app.snapshot();
    eval(&mut app, "assert(mp.storage_set('slot', 'saved'))");
    let after = app.snapshot();
    assert_eq!(after.state_hash, before.state_hash);
    assert_eq!(after.script_state, before.script_state);
    app.reload_script(
        "game.luau",
        "--!strict\nreturn {on_tick = function(s) s.read = mp.storage_get('slot') end}",
    )
    .unwrap();
    app.run_ticks(1);
    assert_eq!(app.snapshot().script_state.unwrap()["read"], "saved");
    let mut next = scene();
    next.name = "next".to_owned();
    app.reload_scene(next).unwrap();
    eval(&mut app, "assert(mp.storage_get('slot') == 'saved')");
    let mut fresh = GameApp::from_scene(scene(), 42).unwrap();
    eval(&mut fresh, "assert(mp.storage_get('slot') == nil)");
    assert!(fresh.storage().is_empty());
}

#[test]
fn output_memory_failure_releases_scope_and_preserves_value() {
    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    app.storage_mut().set("script.slot", &[b'q'; 4096]).unwrap();
    let vm = ScriptVm::new(ScriptConfig::default()).unwrap();
    let mp = vm.load_module("storage.luau", "return mp").unwrap();
    let get: mlua::Function = mp.get("storage_get").unwrap();
    let key = vm.lua().create_string("slot").unwrap();
    vm.gc_collect().unwrap();
    let old = vm.lua().set_memory_limit(vm.used_memory() + 1024).unwrap();
    let failed = with_app_scope(&mut app, || get.call::<mlua::LuaString>(&key));
    vm.lua().set_memory_limit(old).unwrap();
    assert!(failed.is_err());
    assert!(get.call::<mlua::LuaString>(&key).is_err());
    let value = with_app_scope(&mut app, || get.call::<mlua::LuaString>(&key)).unwrap();
    assert_eq!(&*value.as_bytes(), &[b'q'; 4096]);
}

#[test]
fn persistent_storage_save_load_delete_bridges_across_app_restarts() {
    use mp_platform::storage::{StorageError, SyncStorage};
    use mp_runtime::host_requests::drain_storage;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct DiskMock(RefCell<BTreeMap<String, Vec<u8>>>);
    impl SyncStorage for DiskMock {
        fn read(&self, key: &str) -> Result<Vec<u8>, StorageError> {
            self.0
                .borrow()
                .get(key)
                .cloned()
                .ok_or(StorageError::NotFound)
        }
        fn save(&self, key: &str, value: &[u8]) -> Result<(), StorageError> {
            self.0.borrow_mut().insert(key.to_owned(), value.to_vec());
            Ok(())
        }
        fn delete(&self, key: &str) -> Result<(), StorageError> {
            self.0.borrow_mut().remove(key);
            Ok(())
        }
        fn list(&self) -> Result<Vec<String>, StorageError> {
            Ok(self.0.borrow().keys().cloned().collect())
        }
        fn flush(&self) -> Result<(), StorageError> {
            Ok(())
        }
    }

    let disk = DiskMock::default();
    let mut app1 = GameApp::from_scene(scene(), 42).unwrap();
    eval(
        &mut app1,
        "assert(mp.storage_save('progress', 'level-3') == true)",
    );
    eval(&mut app1, "assert(mp.storage_get('progress') == 'level-3')");
    eval(&mut app1, "assert(mp.storage_save('../bad', 'x') == false)");
    drain_storage(&mut app1, &disk);
    assert_eq!(disk.read("script.progress").unwrap(), b"level-3");

    let mut app2 = GameApp::from_scene(scene(), 42).unwrap();
    eval(&mut app2, "assert(mp.storage_get('progress') == nil)");
    eval(&mut app2, "assert(mp.storage_load('progress') == true)");
    drain_storage(&mut app2, &disk);
    eval(&mut app2, "assert(mp.storage_get('progress') == 'level-3')");

    eval(&mut app2, "assert(mp.storage_delete('progress') == true)");
    eval(&mut app2, "assert(mp.storage_get('progress') == nil)");
    drain_storage(&mut app2, &disk);
    assert_eq!(disk.read("script.progress"), Err(StorageError::NotFound));

    let mut app3 = GameApp::from_scene(scene(), 42).unwrap();
    eval(&mut app3, "assert(mp.storage_load('progress') == true)");
    drain_storage(&mut app3, &disk);
    eval(&mut app3, "assert(mp.storage_get('progress') == nil)");
}

#[test]
fn storage_save_and_delete_roll_back_ram_when_request_queue_is_full() {
    use mp_runtime::StorageRequest;
    use mp_runtime::host_requests::MAX_STORAGE_REQUESTS;

    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    eval(&mut app, "assert(mp.storage_set('keep', 'old') == true)");
    for i in 0..MAX_STORAGE_REQUESTS {
        assert!(app.request_storage(StorageRequest::Read {
            key: format!("script.fill{i}"),
        }));
    }
    eval(
        &mut app,
        r#"
        assert(mp.storage_save('keep', 'new') == false)
        assert(mp.storage_get('keep') == 'old')
        assert(mp.storage_save('fresh', 'val') == false)
        assert(mp.storage_get('fresh') == nil)
        assert(mp.storage_delete('keep') == false)
        assert(mp.storage_get('keep') == 'old')
        "#,
    );
}

#[test]
fn queued_load_does_not_clobber_newer_save_after_drain() {
    use mp_platform::storage::{StorageError, SyncStorage};
    use mp_runtime::host_requests::drain_storage;
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct DiskMock(RefCell<BTreeMap<String, Vec<u8>>>);
    impl SyncStorage for DiskMock {
        fn read(&self, key: &str) -> Result<Vec<u8>, StorageError> {
            self.0
                .borrow()
                .get(key)
                .cloned()
                .ok_or(StorageError::NotFound)
        }
        fn save(&self, key: &str, value: &[u8]) -> Result<(), StorageError> {
            self.0.borrow_mut().insert(key.to_owned(), value.to_vec());
            Ok(())
        }
        fn delete(&self, key: &str) -> Result<(), StorageError> {
            self.0.borrow_mut().remove(key);
            Ok(())
        }
        fn list(&self) -> Result<Vec<String>, StorageError> {
            Ok(self.0.borrow().keys().cloned().collect())
        }
        fn flush(&self) -> Result<(), StorageError> {
            Ok(())
        }
    }

    let disk = DiskMock::default();
    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    eval(
        &mut app,
        r#"
        assert(mp.storage_load('k') == true)
        assert(mp.storage_save('k', 'newer') == true)
        "#,
    );
    drain_storage(&mut app, &disk);
    assert_eq!(app.storage().get("script.k"), Some(b"newer".as_slice()));
}

#[test]
fn async_out_of_order_read_and_missing_replies_keep_optimistic_save() {
    use mp_platform::storage::StorageReply;

    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    eval(
        &mut app,
        r#"
        assert(mp.storage_load('k') == true)
        assert(mp.storage_save('k', 'newer') == true)
        assert(mp.storage_get('k') == 'newer')
        "#,
    );
    app.apply_storage_reply(StorageReply::Missing {
        key: "script.k".into(),
    });
    eval(&mut app, "assert(mp.storage_get('k') == 'newer')");
    app.apply_storage_reply(StorageReply::Value {
        key: "script.k".into(),
        value: b"old".to_vec(),
    });
    eval(&mut app, "assert(mp.storage_get('k') == 'newer')");
    app.apply_storage_reply(StorageReply::Written {
        key: "script.k".into(),
    });
    eval(
        &mut app,
        r#"
        assert(mp.storage_get('k') == 'newer')
        local s1, k1, d1 = mp.storage_poll()
        local s2, k2, d2 = mp.storage_poll()
        local s3, k3, d3 = mp.storage_poll()
        assert(s1 == 'missing' and k1 == 'k' and d1 == nil)
        assert(s2 == 'value' and k2 == 'k' and d2 == nil)
        assert(s3 == 'written' and k3 == 'k' and d3 == nil)
        "#,
    );
}

#[test]
fn storage_poll_reports_status_distinguishes_failures_and_isolates_host_keys() {
    use mp_platform::storage::StorageReply;

    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    app.apply_storage_reply(StorageReply::Written {
        key: "host_only".into(),
    });
    app.apply_storage_reply(StorageReply::Written {
        key: "script.ok_slot".into(),
    });
    app.apply_storage_reply(StorageReply::Failed {
        key: Some("script.bad_slot".into()),
        reason: "io: disk full".into(),
    });
    app.apply_storage_reply(StorageReply::Deleted {
        key: "script.gone".into(),
    });
    app.apply_storage_reply(StorageReply::Corrupted {
        key: "script.broken".into(),
    });
    app.apply_storage_reply(StorageReply::BadPayload {
        key: Some("script.malformed".into()),
    });
    eval(
        &mut app,
        r#"
        local es, ek, ed = mp.storage_poll('extra')
        assert(es == nil and ek == nil and ed == nil)
        local s, k, d = mp.storage_poll()
        assert(s == 'written' and k == 'ok_slot' and d == nil)
        s, k, d = mp.storage_poll()
        assert(s == 'failed' and k == 'bad_slot' and d == 'io: disk full')
        s, k, d = mp.storage_poll()
        assert(s == 'deleted' and k == 'gone' and d == nil)
        s, k, d = mp.storage_poll()
        assert(s == 'corrupted' and k == 'broken' and d == nil)
        s, k, d = mp.storage_poll()
        assert(s == 'bad_payload' and k == 'malformed' and d == nil)
        s, k, d = mp.storage_poll()
        assert(s == nil and k == nil and d == nil)
        "#,
    );
    assert_eq!(
        app.take_storage_reply(),
        Some(StorageReply::Written {
            key: "host_only".into()
        })
    );
}
