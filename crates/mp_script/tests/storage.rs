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

#[test]
fn storage_flush_is_exact_queued_and_routes_only_script_completions() {
    use mp_platform::storage::StorageReply;
    use mp_runtime::StorageRequest;

    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    eval(
        &mut app,
        r#"
        assert(mp.storage_flush(nil) == false)
        assert(mp.storage_flush(1, 'extra') == false)
        local s, k, d = mp.storage_poll()
        assert(s == nil and k == nil and d == nil)
    "#,
    );
    assert!(app.take_storage_requests().next().is_none());
    assert!(app.request_storage(StorageRequest::List));
    eval(&mut app, "assert(mp.storage_flush() == true)");
    assert!(app.request_storage(StorageRequest::Flush));
    eval(&mut app, "assert(mp.storage_flush() == true)");
    assert_eq!(app.take_storage_requests().count(), 4);
    app.apply_storage_reply(StorageReply::ListFailed);
    app.apply_storage_reply(StorageReply::Flushed);
    app.apply_storage_reply(StorageReply::Failed {
        key: None,
        reason: "io: host".into(),
    });
    app.apply_storage_reply(StorageReply::Failed {
        key: None,
        reason: "io: script".into(),
    });
    eval(
        &mut app,
        r#"
        local s, k, d = mp.storage_poll()
        assert(s == 'flushed' and k == '' and d == nil)
        s, k, d = mp.storage_poll()
        assert(s == 'failed' and k == '' and d == 'io: script')
        s, k, d = mp.storage_poll()
        assert(s == nil and k == nil and d == nil)
    "#,
    );
    assert_eq!(app.take_storage_reply(), Some(StorageReply::ListFailed));
    assert_eq!(
        app.take_storage_reply(),
        Some(StorageReply::Failed {
            key: None,
            reason: "io: host".into(),
        })
    );
}

#[test]
fn storage_flush_rejects_queue_and_ledger_exhaustion_then_recovers() {
    use mp_platform::storage::StorageReply;

    let mut app = GameApp::from_scene(scene(), 42).unwrap();
    for _ in 0..4 {
        eval(
            &mut app,
            r#"
            for _ = 1, 16 do assert(mp.storage_flush()) end
            assert(mp.storage_flush() == false)
        "#,
        );
        assert_eq!(app.take_storage_requests().count(), 16);
    }
    eval(&mut app, "assert(mp.storage_flush() == false)");
    app.apply_storage_reply(StorageReply::Flushed);
    eval(
        &mut app,
        r#"
        local s, k, d = mp.storage_poll()
        assert(s == 'flushed' and k == '' and d == nil)
        assert(mp.storage_flush() == true)
    "#,
    );
}

#[test]
fn initial_storage_is_visible_to_real_script_init_without_ticks() {
    use mp_runtime::MemoryStorage;

    let mut initial = MemoryStorage::new();
    initial.set("script.slot", b"preloaded").unwrap();
    let plugin = ScriptPlugin::from_source(
        "game.luau",
        r#"--!strict
        return {on_init = function(state: any)
            state.loaded = mp.storage_get('slot')
            assert(state.loaded == 'preloaded')
        end}
    "#,
        ScriptConfig::default(),
    );
    let mut app = GameApp::from_scene_with_initial_storage(
        scene(),
        42,
        None,
        "scenes/main.scene.json",
        Some(&plugin),
        initial,
    )
    .unwrap();
    app.prepare_initial_frame();
    assert_eq!(app.script_error(), None);
    assert_eq!(app.snapshot().script_state.unwrap()["loaded"], "preloaded");
    assert_eq!(app.tick(), 0);
}

#[test]
fn initial_storage_init_queues_storage_request_serviced_later() {
    use mp_platform::storage::StorageReply;
    use mp_runtime::{MemoryStorage, StorageRequest};

    let mut initial = MemoryStorage::new();
    initial.set("script.slot", b"preloaded").unwrap();
    let plugin = ScriptPlugin::from_source(
        "game.luau",
        r#"--!strict
        return {
            on_init = function(state: any)
                state.loaded = mp.storage_get('slot')
                assert(state.loaded == 'preloaded')
                assert(mp.storage_save('next', state.loaded))
                state.completed = false
            end,
            on_tick = function(state: any)
                local status, key, detail = mp.storage_poll()
                assert(status == 'written' and key == 'next' and detail == nil)
                state.completed = true
            end,
        }
    "#,
        ScriptConfig::default(),
    );
    let mut app = GameApp::from_scene_with_initial_storage(
        scene(),
        42,
        None,
        "scenes/main.scene.json",
        Some(&plugin),
        initial,
    )
    .unwrap();
    app.prepare_initial_frame();
    assert_eq!(app.script_error(), None);
    assert_eq!(app.tick(), 0);
    let requests = app.take_storage_request_batch(16);
    assert_eq!(
        requests[0],
        Some(StorageRequest::Save {
            key: "script.next".into(),
            value: b"preloaded".to_vec(),
        })
    );
    assert!(requests[1..].iter().all(Option::is_none));
    app.apply_storage_reply(StorageReply::Written {
        key: "script.next".into(),
    });
    assert_eq!(app.tick(), 0);
    assert_eq!(app.snapshot().script_state.unwrap()["completed"], false);
    app.step();
    assert_eq!(app.script_error(), None);
    assert_eq!(app.snapshot().script_state.unwrap()["completed"], true);
    assert_eq!(app.tick(), 1);
}

#[test]
fn real_script_callback_self_requeues_after_host_reply_and_completes_next_turn() {
    use mp_runtime::host_requests::drain_memory_storage;

    let plugin = ScriptPlugin::from_source(
        "game.luau",
        r#"--!strict
        return {
            on_init = function(state: any)
                state.completed = 0
                assert(mp.storage_flush())
            end,
            on_tick = function(state: any)
                local status, key, detail = mp.storage_poll()
                assert(status == 'flushed' and key == '' and detail == nil)
                state.completed += 1
                if state.completed == 1 then assert(mp.storage_flush()) end
                assert(mp.storage_poll() == nil)
            end,
        }
    "#,
        ScriptConfig::default(),
    );
    let mut app = GameApp::from_scene_with_plugin(scene(), 42, &plugin).unwrap();
    app.prepare_initial_frame();
    assert_eq!(app.script_error(), None);
    drain_memory_storage(&mut app);
    // Applying a host reply never invokes the real script callback inline.
    assert_eq!(app.snapshot().script_state.unwrap()["completed"], 0);
    assert_eq!(app.tick(), 0);
    app.step();
    assert_eq!(app.script_error(), None);
    assert_eq!(app.snapshot().script_state.unwrap()["completed"], 1);
    eval(&mut app, "assert(mp.storage_poll() == nil)");
    drain_memory_storage(&mut app);
    assert_eq!(app.snapshot().script_state.unwrap()["completed"], 1);
    assert_eq!(app.tick(), 1);
    app.step();
    assert_eq!(app.script_error(), None);
    assert_eq!(app.snapshot().script_state.unwrap()["completed"], 2);
    assert_eq!(app.tick(), 2);
    assert!(
        app.take_storage_request_batch(16)
            .iter()
            .all(Option::is_none)
    );
    assert_eq!(app.dropped_storage_reply_count(), 0);
}

fn fifo_script_app(storage: mp_runtime::MemoryStorage, source: &str) -> GameApp {
    let plugin = ScriptPlugin::from_source("fifo.luau", source, ScriptConfig::default());
    GameApp::from_scene_with_initial_storage(
        scene(),
        42,
        None,
        "main.scene.json",
        Some(&plugin),
        storage,
    )
    .unwrap()
}

fn reserve_fifo_flushes(app: &mut GameApp, turns: usize) {
    use mp_runtime::StorageRequest;
    use mp_runtime::host_requests::MAX_STORAGE_REPLIES;

    for _ in 0..turns {
        for _ in 0..MAX_STORAGE_REPLIES - 1 {
            assert!(app.request_storage(StorageRequest::Flush));
        }
        assert_eq!(
            app.take_storage_requests().collect::<Vec<_>>(),
            vec![StorageRequest::Flush; MAX_STORAGE_REPLIES - 1]
        );
    }
}

fn service_fifo_turn(app: &mut GameApp, one_slot: bool) {
    use mp_platform::storage::StorageReply;
    use mp_runtime::host_requests::{MAX_STORAGE_REPLIES, drain_memory_storage};

    if one_slot {
        for _ in 0..MAX_STORAGE_REPLIES - 1 {
            app.apply_storage_reply(StorageReply::Flushed);
        }
        assert_eq!(app.storage_reply_slots_remaining(), 1);
    }
    drain_memory_storage(app);
    if one_slot {
        assert_eq!(app.storage_reply_slots_remaining(), 0);
        for _ in 0..MAX_STORAGE_REPLIES - 1 {
            assert_eq!(app.take_storage_reply(), Some(StorageReply::Flushed));
        }
    }
    assert_eq!(app.dropped_storage_reply_count(), 0);
}

#[test]
fn first_script_save_and_delete_attach_memory_before_later_service() {
    use mp_runtime::MemoryStorage;

    for one_slot in [false, true] {
        for first_delete in [false, true] {
            let mut initial = MemoryStorage::with_limits(1, 8, 8);
            let (first, second, statuses, cached) = if first_delete {
                initial.set("script.a", b"A").unwrap();
                (
                    "mp.storage_delete('a')",
                    "mp.storage_save('a', 'A')",
                    "{'deleted', 'missing', 'written', 'value'}",
                    "'A'",
                )
            } else {
                (
                    "mp.storage_save('a', 'A')",
                    "mp.storage_delete('a')",
                    "{'written', 'value', 'deleted', 'missing'}",
                    "nil",
                )
            };
            let polls = if one_slot { 1 } else { 4 };
            let first_cached = if first_delete { "nil" } else { "'A'" };
            let source = format!(
                r#"--!strict
                local expected = {statuses}
                return {{
                    on_init = function(state: any)
                        state.completed = 0
                        assert({first})
                        assert(mp.storage_get('a') == {first_cached})
                        assert(mp.storage_load('a'))
                        assert({second})
                        assert(mp.storage_load('a'))
                        assert(mp.storage_get('a') == {cached})
                        assert(mp.storage_poll() == nil)
                    end,
                    on_tick = function(state: any)
                        for _ = 1, {polls} do
                            local s, k, d = mp.storage_poll()
                            state.completed += 1
                            assert(s == expected[state.completed] and k == 'a' and d == nil)
                        end
                        assert(mp.storage_get('a') == {cached})
                        assert(mp.storage_poll() == nil)
                    end,
                }}
                "#
            );
            let mut app = fifo_script_app(initial, &source);
            if one_slot {
                reserve_fifo_flushes(&mut app, 4);
            }
            app.prepare_initial_frame();
            assert_eq!(app.script_error(), None);
            assert_eq!(app.tick(), 0);
            for turn in 0..if one_slot { 4 } else { 1 } {
                service_fifo_turn(&mut app, one_slot);
                let completed = if one_slot { turn } else { 0 };
                assert_eq!(app.snapshot().script_state.unwrap()["completed"], completed);
                app.step();
                assert_eq!(app.script_error(), None);
            }
            assert_eq!(app.snapshot().script_state.unwrap()["completed"], 4);
            let expected = if first_delete {
                Some(b"A".as_slice())
            } else {
                None
            };
            assert_eq!(app.storage().get("script.a"), expected);
            assert_eq!(app.storage().len(), usize::from(first_delete));
            assert_eq!(app.storage().total_bytes(), usize::from(first_delete));
            assert_eq!(app.storage().rejected_writes(), 0);
            assert_eq!(app.take_script_storage_reply(), None);
            assert_eq!(app.take_storage_reply(), None);
            assert!(app.take_storage_requests().next().is_none());
            assert_eq!(app.dropped_storage_count(), 0);
        }
    }
}

#[test]
fn native_fifo_read_precedes_later_script_save_or_delete_even_under_backpressure() {
    use mp_platform::storage::StorageReply;
    use mp_runtime::{MemoryStorage, StorageRequest};

    for one_slot in [false, true] {
        for delete in [false, true] {
            let (action, status, cached) = if delete {
                ("mp.storage_delete('a')", "deleted", "nil")
            } else {
                ("mp.storage_save('a', 'B')", "written", "'B'")
            };
            let source = format!(
                r#"--!strict
                return {{
                    on_init = function(state: any) assert({action}) end,
                    on_tick = function(state: any)
                        local s, k, d = mp.storage_poll()
                        assert(s == '{status}' and k == 'a' and d == nil)
                        assert(mp.storage_poll() == nil)
                        assert(mp.storage_get('a') == {cached})
                        state.done = true
                    end,
                }}
                "#
            );
            let mut app = fifo_script_app(MemoryStorage::with_limits(1, 8, 8), &source);
            if one_slot {
                reserve_fifo_flushes(&mut app, 3);
            }
            assert!(app.request_storage(StorageRequest::Save {
                key: "script.a".into(),
                value: b"A".to_vec(),
            }));
            assert!(app.request_storage(StorageRequest::Read {
                key: "script.a".into(),
            }));
            app.prepare_initial_frame();
            assert_eq!(app.script_error(), None);
            for turn in 0..if one_slot { 3 } else { 1 } {
                service_fifo_turn(&mut app, one_slot);
                // Native requests with script-prefixed keys have script-owned replies too.
                if !one_slot || turn == 0 {
                    assert_eq!(
                        app.take_script_storage_reply(),
                        Some(StorageReply::Written {
                            key: "script.a".into(),
                        })
                    );
                }
                if !one_slot || turn == 1 {
                    assert_eq!(
                        app.take_script_storage_reply(),
                        Some(StorageReply::Value {
                            key: "script.a".into(),
                            value: b"A".to_vec(),
                        })
                    );
                }
                let expected = if delete { None } else { Some(b"B".as_slice()) };
                assert_eq!(app.storage().get("script.a"), expected);
            }
            app.step();
            assert_eq!(app.script_error(), None);
            assert_eq!(app.snapshot().script_state.unwrap()["done"], true);
            assert!(app.request_storage(StorageRequest::Read {
                key: "script.a".into(),
            }));
            service_fifo_turn(&mut app, false);
            let expected = if delete {
                StorageReply::Missing {
                    key: "script.a".into(),
                }
            } else {
                StorageReply::Value {
                    key: "script.a".into(),
                    value: b"B".to_vec(),
                }
            };
            assert_eq!(app.take_script_storage_reply(), Some(expected));
            assert_eq!(app.take_script_storage_reply(), None);
            assert_eq!(app.take_storage_reply(), None);
            assert_eq!(app.storage().len(), usize::from(!delete));
            assert_eq!(app.storage().total_bytes(), usize::from(!delete));
            assert_eq!(app.storage().rejected_writes(), 0);
            assert!(app.take_storage_requests().next().is_none());
            assert_eq!(app.dropped_storage_count(), 0);
        }
    }
}

#[test]
fn earlier_native_quota_checks_ignore_later_optimistic_script_writes() {
    use mp_platform::storage::StorageReply;
    use mp_runtime::{MemoryStorage, StorageRequest};

    for one_slot in [false, true] {
        let source = r#"--!strict
            return {
                on_init = function(state: any) assert(mp.storage_save('a', 'B')) end,
                on_tick = function(state: any)
                    local s, k, d = mp.storage_poll()
                    assert(s == 'failed' and k == 'a')
                    assert(d == 'quota: storage holds 1 keys, limit is 1')
                    assert(mp.storage_get('a') == 'B' and mp.storage_poll() == nil)
                    state.done = true
                end,
            }
        "#;
        let mut app = fifo_script_app(MemoryStorage::with_limits(1, 8, 8), source);
        if one_slot {
            reserve_fifo_flushes(&mut app, 3);
        }
        for key in ["host_a", "host_b"] {
            assert!(app.request_storage(StorageRequest::Save {
                key: key.into(),
                value: b"A".to_vec(),
            }));
        }
        app.prepare_initial_frame();
        assert_eq!(app.script_error(), None);
        let mut host_replies = Vec::new();
        for turn in 0..if one_slot { 3 } else { 1 } {
            service_fifo_turn(&mut app, one_slot);
            assert_eq!(app.storage().get("script.a"), Some(b"B".as_slice()));
            if !one_slot || turn < 2 {
                host_replies.push(app.take_storage_reply().unwrap());
            }
            if !one_slot {
                host_replies.push(app.take_storage_reply().unwrap());
            }
        }
        assert_eq!(
            host_replies,
            vec![
                StorageReply::Written {
                    key: "host_a".into(),
                },
                StorageReply::Failed {
                    key: Some("host_b".into()),
                    reason: "quota: storage holds 1 keys, limit is 1".into(),
                },
            ]
        );
        app.step();
        assert_eq!(app.script_error(), None);
        assert_eq!(app.snapshot().script_state.unwrap()["done"], true);
        assert_eq!(app.storage().len(), 1);
        assert_eq!(app.storage().total_bytes(), 1);
        assert_eq!(app.storage().rejected_writes(), 3);
        app.storage_mut().remove("script.a").unwrap();
        assert!(app.request_storage(StorageRequest::Read {
            key: "host_a".into(),
        }));
        service_fifo_turn(&mut app, false);
        assert_eq!(
            app.take_storage_reply(),
            Some(StorageReply::Value {
                key: "host_a".into(),
                value: b"A".to_vec(),
            })
        );
        assert_eq!(app.storage().get("host_a"), Some(b"A".as_slice()));
        assert_eq!(app.storage().keys(), ["host_a"]);
        assert_eq!(app.storage().len(), 1);
        assert_eq!(app.storage().total_bytes(), 1);
        assert_eq!(app.storage().rejected_writes(), 3);
        assert_eq!(app.take_storage_reply(), None);
        assert_eq!(app.take_script_storage_reply(), None);
        assert!(app.take_storage_requests().next().is_none());
        assert_eq!(app.dropped_storage_count(), 0);
    }
}
