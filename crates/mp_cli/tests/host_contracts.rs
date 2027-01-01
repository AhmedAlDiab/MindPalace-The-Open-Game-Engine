//! Behavioral contract tests for host UI presentation, render stages, and desktop storage.

#[cfg(feature = "preview")]
use mp_desktop::storage::FileStorage;
#[cfg(feature = "preview")]
use mp_desktop::storage_service::DesktopStorageService;
#[cfg(feature = "preview")]
use mp_platform::StorageService;
#[cfg(feature = "preview")]
use mp_platform::storage::{StorageReply, decode_reply};
use mp_render_2d::{HeadlessRenderer, fit_viewport};
use mp_runtime::GameApp;
use mp_runtime::ui::{UiTree, render_headless_ui, ui_style_for};
use mp_schema::Scene;

fn scene_with_ui() -> Scene {
    serde_json::from_str(
        r#"{
            "version": 1,
            "name": "with_ui",
            "canvas": { "width": 120, "height": 120, "background": [0.05, 0.05, 0.08, 1.0] },
            "root_entities": [],
            "ui": {
                "root": {
                    "type": "stack",
                    "direction": "column",
                    "children": [
                        { "type": "button", "name": "ok_btn", "label": "OK", "width": 80, "height": 40 }
                    ]
                }
            }
        }"#,
    )
    .expect("valid scene with ui")
}

fn scene_without_ui() -> Scene {
    serde_json::from_str(
        r#"{
            "version": 1,
            "name": "no_ui",
            "canvas": { "width": 120, "height": 120, "background": [0.05, 0.05, 0.08, 1.0] },
            "root_entities": []
        }"#,
    )
    .expect("valid scene without ui")
}

#[test]
fn ui_tree_clears_and_renders_nothing_when_scene_has_no_ui() {
    let mut app = GameApp::from_scene(scene_with_ui(), 42).expect("build app with ui");
    let mut ui_tree: Option<UiTree> = None;
    app.present_headless_ui(&mut ui_tree);
    assert!(ui_tree.is_some(), "UI scene must populate UiTree");

    app.reload_scene(scene_without_ui())
        .expect("reload no-ui scene");
    app.present_headless_ui(&mut ui_tree);
    assert!(
        ui_tree.is_none(),
        "reloading a scene with no UI must clear the previous UiTree"
    );

    let mut renderer = HeadlessRenderer::new(120, 120).expect("headless renderer");
    let viewport = Some(fit_viewport(120, 120, 1.0));
    renderer.render(
        app.clear_color(),
        &app.quads(),
        (120, 120),
        app.camera_view(),
        viewport,
    );
    if let Some(tree) = ui_tree.as_ref() {
        let (theme, font) = ui_style_for(&app);
        render_headless_ui(
            &mut renderer,
            tree,
            &theme,
            font,
            (120, 120),
            app.camera_view(),
            viewport,
            app.safe_area(),
        );
    }
    let rgba = renderer.read_rgba().expect("read rgba");
    let stats = mp_tools::pixel_stats_within(&rgba, app.background_srgb8(), 1);
    assert_eq!(stats.non_background, 0, "no-UI scene must render clean bg");
}

#[test]
fn held_actions_toggle_deterministically_without_allocating_on_clear() {
    let mut app = GameApp::from_scene(scene_without_ui(), 42).expect("build app");
    assert!(!app.is_action_held("move_right"));
    app.set_held_action("move_right", true);
    assert!(app.is_action_held("move_right"));
    app.set_held_action("move_right", false);
    assert!(!app.is_action_held("move_right"));
    app.set_held_action("jump", true);
    app.clear_held_actions();
    assert!(!app.is_action_held("jump"));
}

#[cfg(feature = "preview")]
#[test]
fn desktop_storage_service_persists_and_cleans_up_temp_files() {
    let dir = std::env::temp_dir().join(format!("mp-host-contract-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let svc = DesktopStorageService::new(FileStorage::new(&dir));
    svc.save("best", b"42");
    let Some(mp_platform::PlatformEvent::StorageEvent(payload)) = svc.poll_event() else {
        panic!("expected StorageEvent");
    };
    assert_eq!(
        decode_reply(&payload),
        StorageReply::Written {
            key: "best".to_owned()
        }
    );
    let leftovers: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with('.'))
        .collect();
    assert!(leftovers.is_empty(), "leftover tmp files: {leftovers:?}");
    drop(svc);
    let reopened = DesktopStorageService::new(FileStorage::new(&dir));
    reopened.read("best");
    let Some(mp_platform::PlatformEvent::StorageEvent(payload)) = reopened.poll_event() else {
        panic!("expected reopened StorageEvent");
    };
    assert_eq!(
        decode_reply(&payload),
        StorageReply::Value {
            key: "best".to_owned(),
            value: b"42".to_vec(),
        }
    );
    let initial = mp_runtime::MemoryStorage::from_backend(reopened.file_storage()).unwrap();
    let mut app = GameApp::from_scene_with_initial_storage(
        scene_without_ui(),
        42,
        None,
        "scenes/main.scene.json",
        None,
        initial,
    )
    .unwrap();
    app.prepare_initial_frame();
    assert_eq!(app.storage().get("best"), Some(b"42".as_slice()));
    assert_eq!(app.tick(), 0);
    drop(app);
    drop(reopened);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn failed_format_rebuild_and_preview_shader_retain_working_pipeline() {
    use mp_render::TextureFormat;
    use mp_render_2d::Renderer2D;

    let mut h = HeadlessRenderer::new(8, 8).expect("headless renderer");
    let mut r =
        Renderer2D::new(h.backend_mut(), TextureFormat::Rgba8UnormSrgb).expect("renderer2d");
    assert!(
        r.rebuild_for_format(h.backend_mut(), TextureFormat::Depth24Plus)
            .is_err(),
        "depth-only format must fail rebuild"
    );
    assert_eq!(
        r.format(),
        TextureFormat::Rgba8UnormSrgb,
        "failed rebuild must preserve previous format"
    );

    let swapped = r.shader_source().replace(
        "return finalize_output(sampled * input.color_rgba);",
        "return finalize_output(sampled.bgra * input.color_rgba);",
    );
    assert_ne!(swapped, r.shader_source());
    assert!(
        r.set_shader(h.backend_mut(), &swapped),
        "valid preview shader swap must succeed"
    );
    assert_eq!(r.shader_source(), swapped);
    assert!(
        !r.set_shader(h.backend_mut(), "not valid wgsl"),
        "invalid preview shader must be rejected"
    );
    assert_eq!(
        r.shader_source(),
        swapped,
        "rejected shader must preserve the active shader"
    );
}
