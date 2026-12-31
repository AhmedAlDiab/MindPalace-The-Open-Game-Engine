//! Integration tests proving `GamePlugin::render_stage` executes ahead of the
//! 2D sprite pass in `mp_runner` headless snapshots without being cleared over.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use mp_core::Color;
use mp_runner::host::run_with_args;
use mp_runtime::render::{FrameContext, GpuBackend, TextureFormat};
use mp_runtime::{GameApp, GamePlugin, RenderStage};

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let n = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "mp_render_stage_snap_{tag}_{}_{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn minimal_scene_json() -> &'static str {
    r#"{
  "version": 1,
  "name": "render_stage_snap",
  "canvas": { "width": 64, "height": 64, "background": [0.05, 0.05, 0.08, 1.0] },
  "root_entities": [
    {
      "id": 1,
      "name": "box_2d",
      "components": {
        "Transform": { "x": 32.0, "y": 32.0, "rot": 0.0, "scale_x": 1.0, "scale_y": 1.0 },
        "ShapeSdf": { "shape": "rounded_rect", "size": [16.0, 16.0], "corner_radius": 0.0, "fill": [1.0, 0.2, 0.2, 1.0] }
      }
    }
  ]
}"#
}

struct ClearTealStage;

impl RenderStage for ClearTealStage {
    fn name(&self) -> &'static str {
        "clear-teal"
    }

    fn clears_color(&self) -> bool {
        true
    }

    fn prepare(&mut self, _app: &GameApp, _width: u32, _height: u32) {}

    fn draw(&mut self, frame: &mut FrameContext<'_>) {
        frame
            .cmd
            .clear_color(frame.target, Color::rgb(0.0, 0.5, 0.5));
    }
}

thread_local! {
    static STAGES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[derive(Default)]
struct ClearingStagePlugin(AtomicBool);

impl GamePlugin for ClearingStagePlugin {
    fn register(&self, app: &mut GameApp) {
        mp_runtime::DeclarativePlugin.register(app);
        self.0.store(true, Ordering::Relaxed);
    }

    fn render_stage(
        &self,
        _backend: &mut dyn GpuBackend,
        format: TextureFormat,
    ) -> Option<Box<dyn RenderStage>> {
        assert!(self.0.swap(false, Ordering::Relaxed), "unregistered plugin");
        assert_eq!(format, TextureFormat::Rgba8UnormSrgb);
        STAGES.set(STAGES.get() + 1);
        Some(Box::new(ClearTealStage))
    }
}

struct NonClearingStage {
    saw_clear_flag: bool,
    fail_depth: bool,
}

impl RenderStage for NonClearingStage {
    fn name(&self) -> &'static str {
        "non-clearing"
    }

    fn clears_color(&self) -> bool {
        false
    }

    fn prepare(&mut self, _app: &GameApp, _width: u32, _height: u32) {}

    fn draw(&mut self, frame: &mut FrameContext<'_>) {
        self.saw_clear_flag = frame.clear_this_pass;
        if self.fail_depth {
            frame.backend.mark_depth_failed();
        }
    }
}

#[derive(Default)]
struct NonClearingStagePlugin<const FAIL_DEPTH: bool = false>;

impl<const FAIL_DEPTH: bool> GamePlugin for NonClearingStagePlugin<FAIL_DEPTH> {
    fn register(&self, app: &mut GameApp) {
        mp_runtime::DeclarativePlugin.register(app);
    }

    fn render_stage(
        &self,
        backend: &mut dyn GpuBackend,
        _format: TextureFormat,
    ) -> Option<Box<dyn RenderStage>> {
        // A diagnostic from setup must not taint the recorded frame.
        backend.mark_depth_failed();
        Some(Box::new(NonClearingStage {
            saw_clear_flag: true,
            fail_depth: FAIL_DEPTH,
        }))
    }
}

#[derive(Default)]
struct TestPlugin;

impl GamePlugin for TestPlugin {
    fn register(&self, app: &mut GameApp) {
        mp_runtime::DeclarativePlugin.register(app);
        app.add_fixed_system(mp_runtime::FixedStage::Update, |app| {
            assert!(app.ui_set_label("play_btn", "UPDATED"));
        });
    }
}

#[test]
fn snap_expect_text_uses_live_hud_with_and_without_replay_or_ui_rendering() {
    let dir = temp_dir("live_text");
    let scene = dir.join("scene.scene.json");
    let replay = dir.join("input.json");
    let mut document: serde_json::Value = serde_json::from_str(minimal_scene_json()).unwrap();
    document["ui"] = serde_json::json!({"root":{"type":"stack","children":[
        {"type":"button","name":"play_btn","label":"START","width":64,"height":16}
    ]}});
    fs::write(&scene, serde_json::to_vec(&document).unwrap()).unwrap();
    fs::write(&replay, r#"{"events":[]}"#).unwrap();
    for scripted in [false, true] {
        for hide_ui in [false, true] {
            let mut evidence = None;
            for (expected, code) in [("UPDATED", 0), ("START", 3)] {
                let out = dir.join(format!("{scripted}-{hide_ui}-{expected}.png"));
                let assertion = format!("play_btn={expected}");
                let mut args = vec![
                    "snap".to_owned(),
                    "--scene".to_owned(),
                    scene.display().to_string(),
                    "--out".to_owned(),
                    out.display().to_string(),
                    "--tick".to_owned(),
                    "1".to_owned(),
                    "--expect-text".to_owned(),
                    assertion.clone(),
                    "--expect-text".to_owned(),
                    assertion,
                    "--json".to_owned(),
                ];
                if scripted {
                    args.extend(["--input".to_owned(), replay.display().to_string()]);
                }
                if hide_ui {
                    args.push("--hide-ui".to_owned());
                }
                assert_eq!(
                    run_with_args::<TestPlugin>(&args),
                    std::process::ExitCode::from(code)
                );
                let png = mp_tools::png_ops::read_png(&out).unwrap();
                assert_eq!((png.width, png.height), (64, 64));
                let center = ((32 * png.width + 32) * 4) as usize;
                assert!(png.rgba[center] > 200, "nonblank gameplay must survive");
                if let Some(previous) = &evidence {
                    assert_eq!(&png.rgba, previous, "assertions must preserve PNG evidence");
                }
                evidence = Some(png.rgba);
            }
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn depth_failure_stops_snap_and_shots_before_png() {
    let dir = temp_dir("depth");
    let scene = dir.join("scene.scene.json");
    let spec = dir.join("shots.json");
    let out = dir.join("out.png");
    fs::write(&scene, minimal_scene_json()).unwrap();
    fs::write(
        &spec,
        r#"{"scene":"scene.scene.json","out_dir":"shots","shots":[{"name":"frame","width":64,"height":64}]}"#,
    )
    .unwrap();
    for (flag, path, crop) in [
        ("--out", &out, false),
        ("--out", &out, true),
        ("--shots", &spec, false),
    ] {
        let mut args = vec![
            "snap".to_owned(),
            "--json".to_owned(),
            "--scene".to_owned(),
            scene.display().to_string(),
            flag.to_owned(),
            path.display().to_string(),
        ];
        if crop {
            args.extend(["--crop", "4,4,16,16"].map(str::to_owned));
        }
        let code = run_with_args::<NonClearingStagePlugin<true>>(&args);
        assert_eq!(code, std::process::ExitCode::from(4));
        assert!(!out.exists());
        assert!(!dir.join("shots/frame.png").exists());
    }
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn clearing_render_stage_survives_under_2d_overlay_in_snap() {
    let dir = temp_dir("clearing");
    let scene = dir.join("scene.scene.json");
    let out = dir.join("out.png");
    fs::write(&scene, minimal_scene_json()).expect("write scene");

    let mut args = vec![
        "snap".to_owned(),
        scene.display().to_string(),
        "--out".to_owned(),
        out.display().to_string(),
    ];
    let code = run_with_args::<ClearingStagePlugin>(&args);
    assert_eq!(
        code,
        std::process::ExitCode::SUCCESS,
        "runner snap should exit 0"
    );

    let img = mp_tools::png_ops::read_png(&out).expect("read png");
    assert_eq!((img.width, img.height), (64, 64));
    let px = |x: u32, y: u32| {
        let i = ((y * img.width + x) * 4) as usize;
        &img.rgba[i..i + 4]
    };
    let corner = px(2, 2);
    assert!(
        corner[1] > 100 && corner[2] > 100 && corner[0] < 40,
        "corner pixel should retain teal RenderStage clear, got {corner:?}"
    );
    let center = px(32, 32);
    assert!(
        center[0] > 200 && center[1] < 100 && center[2] < 100,
        "center pixel should show red 2D quad composited over stage, got {center:?}"
    );

    fs::remove_file(&out).unwrap();
    args.extend(["--crop", "8,12,36,32"].map(str::to_owned));
    let code = run_with_args::<ClearingStagePlugin>(&args);
    assert_eq!(code, std::process::ExitCode::SUCCESS);
    let crop = mp_tools::png_ops::read_png(&out).unwrap();
    assert_eq!((crop.width, crop.height), (36, 32));
    assert_eq!(crop.rgba.len(), 36 * 32 * 4);
    for y in 0..32usize {
        for x in 0..36usize {
            let dst = (y * 36 + x) * 4;
            let src = ((y + 12) * 64 + (x + 8)) * 4;
            assert_eq!(
                &crop.rgba[dst..dst + 4],
                &img.rgba[src..src + 4],
                "crop pixel mismatch at ({x}, {y})"
            );
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn shots_reuse_stage_only_for_matching_scene_and_size() {
    let dir = temp_dir("batch");
    let scene = dir.join("a.scene.json");
    let spec = dir.join("shots.json");
    fs::write(&scene, minimal_scene_json()).unwrap();
    fs::write(dir.join("b.scene.json"), minimal_scene_json()).unwrap();
    let batch = r#"{"scene":"a.scene.json","out_dir":"shots","shots":[
        {"name":"first","width":64,"height":64},
        {"name":"same","width":64,"height":64},
        {"name":"other","scene":"b.scene.json","width":64,"height":64},
        {"name":"resize","scene":"b.scene.json","width":96,"height":64}
    ]}"#;
    fs::write(&spec, batch).unwrap();
    let args = [
        "snap".to_owned(),
        "--scene".to_owned(),
        scene.display().to_string(),
        "--shots".to_owned(),
        spec.display().to_string(),
    ];
    STAGES.set(0);
    let code = run_with_args::<ClearingStagePlugin>(&args);
    assert_eq!(code, std::process::ExitCode::SUCCESS);
    assert_eq!(STAGES.get(), 3);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn non_clearing_render_stage_keeps_framework_clear_in_snap() {
    let dir = temp_dir("non_clearing");
    let scene = dir.join("scene.scene.json");
    let out = dir.join("out.png");
    fs::write(&scene, minimal_scene_json()).expect("write scene");

    let args = [
        "snap".to_owned(),
        scene.display().to_string(),
        "--out".to_owned(),
        out.display().to_string(),
    ];
    let code = run_with_args::<NonClearingStagePlugin>(&args);
    assert_eq!(
        code,
        std::process::ExitCode::SUCCESS,
        "runner snap should exit 0"
    );

    let img = mp_tools::png_ops::read_png(&out).expect("read png");
    let corner = &img.rgba[..4];
    let center_i = ((32 * img.width + 32) * 4) as usize;
    let center = &img.rgba[center_i..center_i + 4];
    assert!(
        corner[0] < 80 && corner[1] < 80 && corner[2] < 100,
        "corner pixel should reflect framework dark clear color, got {corner:?}"
    );
    assert!(
        center[0] > 200,
        "center pixel should show red 2D quad, got {center:?}"
    );

    let _ = fs::remove_dir_all(&dir);
}
