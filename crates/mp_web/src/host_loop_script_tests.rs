//! Host tests for `#[cfg(feature = "scripting")]` Luau initialization and storage verbs in hybrid mode.

use std::sync::Arc;

use mp_platform::assets::MemoryAssetSource;
use mp_platform::storage::StorageReply;
use mp_runtime::StorageRequest;

use super::test_support::{MockBrowserBacking, MockStoragePort, test_manifest, test_scene};
use super::*;
use crate::host_storage::{flush_storage_unload, hydrate_browser_storage, pump_storage_turn};

fn scripted_source(script: &str) -> Arc<dyn AssetSource> {
    let mut mem = MemoryAssetSource::new(64 * 1024, 16);
    mem.insert("scripts/main.luau", script.as_bytes().to_vec())
        .unwrap();
    Arc::new(mem)
}

#[test]
fn scripted_hybrid_hydrates_before_on_init_and_roundtrips_storage_verbs() {
    let script = r#"--!strict
local M = {}

function M.on_init(state: any)
    state.boot_seed = mp.storage_get("seed")
    state.boot_gone = mp.storage_get("gone")
    state.polled = {}
    state.step = 0
end

function M.on_tick(state: any, _dt: number)
    state.step += 1
    if state.step == 1 then
        assert(mp.storage_save("hero", "aria"))
        assert(mp.storage_save("gone", "temp"))
        assert(mp.storage_flush())
    elseif state.step == 2 then
        assert(mp.storage_load("hero"))
        assert(mp.storage_delete("gone"))
    end
    while true do
        local kind, key = mp.storage_poll()
        if kind == nil then
            break
        end
        table.insert(state.polled, kind .. ":" .. (key or ""))
    end
end

return M
"#;
    let backing = MockBrowserBacking::default();
    let port = MockStoragePort::new("hybrid.test", Ok(true), backing.clone());
    // Pre-populate legacy hex value ("ok") before first boot.
    backing.insert_raw("mp_web:hybrid.test:script.seed", "6f6b");

    let manifest = test_manifest(true);
    let source = scripted_source(script);
    let initial = hydrate_browser_storage(&port.namespace, &port.probe, backing.clone()).unwrap();
    let plugin = build_script_plugin(&manifest, &source, false)
        .unwrap()
        .expect("script plugin");
    let mut app = build_web_app(
        test_scene(),
        &manifest,
        Arc::clone(&source),
        Some(plugin.as_ref()),
        initial,
        true,
    )
    .unwrap();
    finish_web_app_init(&mut app).unwrap();
    assert_eq!(app.snapshot().script_state.unwrap()["boot_seed"], "ok");

    let mut frame = FrameState::new();
    // Interleave a host List reply alongside script save/flush traffic.
    assert!(app.request_storage(StorageRequest::List));
    frame.step_fixed(&mut app, FIXED_DELTA, 4, || {}).unwrap();
    pump_storage_turn(&mut app, &port).unwrap();
    frame.step_fixed(&mut app, FIXED_DELTA, 4, || {}).unwrap();
    pump_storage_turn(&mut app, &port).unwrap();
    frame.step_fixed(&mut app, FIXED_DELTA, 4, || {}).unwrap();
    // Host-owned List completion stayed isolated across Luau mp.storage_poll() calls.
    assert_eq!(
        app.take_storage_reply(),
        Some(StorageReply::Keys(vec!["script.seed".into()]))
    );
    flush_storage_unload(&mut app, &port).unwrap();
    let polled = app.snapshot().script_state.unwrap()["polled"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert!(polled.contains(&"written:hero".to_owned()), "{polled:?}");
    assert!(polled.contains(&"written:gone".to_owned()), "{polled:?}");
    assert!(polled.contains(&"flushed:".to_owned()), "{polled:?}");
    assert!(polled.contains(&"value:hero".to_owned()), "{polled:?}");
    assert!(polled.contains(&"deleted:gone".to_owned()), "{polled:?}");

    // Restart fresh hybrid host: persisted keys are visible synchronously in on_init at tick 0.
    let restart_script = r#"--!strict
local M = {}
function M.on_init(state: any)
    state.seed = mp.storage_get("seed")
    state.hero = mp.storage_get("hero")
    state.gone = mp.storage_get("gone")
end
return M
"#;
    let restart_source = scripted_source(restart_script);
    let initial = hydrate_browser_storage(&port.namespace, &port.probe, backing).unwrap();
    let plugin = build_script_plugin(&manifest, &restart_source, false)
        .unwrap()
        .expect("restart script plugin");
    let mut fresh = build_web_app(
        test_scene(),
        &manifest,
        restart_source,
        Some(plugin.as_ref()),
        initial,
        true,
    )
    .unwrap();
    finish_web_app_init(&mut fresh).unwrap();
    let state = fresh.snapshot().script_state.unwrap();
    assert_eq!(fresh.tick(), 0);
    assert_eq!(state["seed"], "ok");
    assert_eq!(state["hero"], "aria");
    assert!(state["gone"].is_null());
}

#[test]
fn scripted_hybrid_unavailable_storage_and_error_propagation() {
    let ok_script = r#"--!strict
local M = {}
function M.on_init(state: any)
    state.saved = mp.storage_save("temp", "ram")
    state.flushed = mp.storage_flush()
end
function M.on_tick(state: any, _dt: number)
    local kind, key = mp.storage_poll()
    if kind then state.last = kind .. ":" .. (key or "") end
end
return M
"#;
    let backing = MockBrowserBacking::default();
    let port = MockStoragePort::new("hybrid.test", Ok(false), backing.clone());
    let manifest = test_manifest(true);
    let source = scripted_source(ok_script);
    let initial = hydrate_browser_storage(&port.namespace, &port.probe, backing.clone()).unwrap();
    let plugin = build_script_plugin(&manifest, &source, false)
        .unwrap()
        .unwrap();
    let mut app = build_web_app(
        test_scene(),
        &manifest,
        source,
        Some(plugin.as_ref()),
        initial,
        false,
    )
    .unwrap();
    finish_web_app_init(&mut app).unwrap();
    pump_storage_turn(&mut app, &port).unwrap();
    let mut frame = FrameState::new();
    frame.step_fixed(&mut app, FIXED_DELTA, 4, || {}).unwrap();
    assert_eq!(app.snapshot().script_state.unwrap()["last"], "written:temp");
    assert!(
        hydrate_browser_storage("hybrid.test", &Ok(true), backing)
            .unwrap()
            .is_empty()
    );

    let init_err_src =
        scripted_source("--!strict\nreturn { on_init = function() error(\"boom_init\") end }\n");
    let plugin = build_script_plugin(&manifest, &init_err_src, false)
        .unwrap()
        .unwrap();
    let mut app = build_web_app(
        test_scene(),
        &manifest,
        init_err_src,
        Some(plugin.as_ref()),
        MemoryStorage::new(),
        false,
    )
    .unwrap();
    let err = finish_web_app_init(&mut app).unwrap_err();
    assert!(err.message().contains("script init failed"), "{err}");

    let tick_err_src =
        scripted_source("--!strict\nreturn { on_tick = function() error(\"boom_tick\") end }\n");
    let plugin = build_script_plugin(&manifest, &tick_err_src, false)
        .unwrap()
        .unwrap();
    let mut app = build_web_app(
        test_scene(),
        &manifest,
        tick_err_src,
        Some(plugin.as_ref()),
        MemoryStorage::new(),
        false,
    )
    .unwrap();
    finish_web_app_init(&mut app).unwrap();
    let err = frame
        .step_fixed(&mut app, FIXED_DELTA, 4, || {})
        .unwrap_err();
    assert!(err.message().contains("script runtime error"), "{err}");
}
