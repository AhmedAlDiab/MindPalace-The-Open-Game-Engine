//! Regression tests for `mp_runner::filmstrip` 3D `RenderStage` composition.

use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};

use mp_runtime::render::{FrameContext, GpuBackend, TextureFormat};
use mp_runtime::{GameApp, GamePlugin, RenderStage};

use crate::host::run_with_args;

static PREPARE_CALLS: AtomicUsize = AtomicUsize::new(0);
static DRAW_CALLS: AtomicUsize = AtomicUsize::new(0);

#[derive(Default)]
struct CountingStagePlugin;

struct CountingStage;

impl RenderStage for CountingStage {
    fn name(&self) -> &'static str {
        "counting_test_stage"
    }

    fn clears_color(&self) -> bool {
        false
    }

    fn prepare(&mut self, _app: &GameApp, _width: u32, _height: u32) {
        PREPARE_CALLS.fetch_add(1, Ordering::SeqCst);
    }

    fn draw(&mut self, _frame: &mut FrameContext<'_>) {
        DRAW_CALLS.fetch_add(1, Ordering::SeqCst);
    }
}

impl GamePlugin for CountingStagePlugin {
    fn register(&self, _app: &mut GameApp) {}

    fn render_stage(
        &self,
        _backend: &mut dyn GpuBackend,
        _format: TextureFormat,
    ) -> Option<Box<dyn RenderStage>> {
        Some(Box::new(CountingStage))
    }
}

#[test]
fn filmstrip_renders_plugin_render_stage() {
    PREPARE_CALLS.store(0, Ordering::SeqCst);
    DRAW_CALLS.store(0, Ordering::SeqCst);

    let dir = std::env::temp_dir().join(format!("mp-runner-filmstrip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let scene = dir.join("scene.json");
    let out = dir.join("filmstrip.png");
    std::fs::write(
        &scene,
        r#"{"version":1,"name":"fs-3d","canvas":{"width":64,"height":64,"background":[0.0,0.2,0.0,1.0]},"root_entities":[]}"#,
    )
    .expect("write scene");

    let args = vec![
        "snap".to_owned(),
        "--filmstrip".to_owned(),
        "--scene".to_owned(),
        scene.display().to_string(),
        "--ticks".to_owned(),
        "0,2".to_owned(),
        "--width".to_owned(),
        "32".to_owned(),
        "--height".to_owned(),
        "32".to_owned(),
        "--out".to_owned(),
        out.display().to_string(),
        "--json".to_owned(),
    ];
    let code = run_with_args::<CountingStagePlugin>(&args);
    assert_eq!(code, ExitCode::SUCCESS, "filmstrip must succeed");
    assert_eq!(
        PREPARE_CALLS.load(Ordering::SeqCst),
        2,
        "stage.prepare must run per frame"
    );
    assert_eq!(
        DRAW_CALLS.load(Ordering::SeqCst),
        2,
        "stage.draw must run per frame"
    );
    let img = mp_tools::png_ops::read_png(&out).expect("read filmstrip png");
    assert_eq!((img.width, img.height), (64, 48));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn filmstrip_replays_input_script_across_frames() {
    let dir = std::env::temp_dir().join(format!("mp-runner-filmstrip-in-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let scene = dir.join("scene.json");
    let input = dir.join("input.json");
    let out = dir.join("filmstrip.png");
    std::fs::write(
        &scene,
        r#"{"version":1,"name":"fs-in","canvas":{"width":64,"height":64,"background":[0.0,0.0,0.0,1.0]},"root_entities":[]}"#,
    )
    .expect("write scene");
    std::fs::write(
        &input,
        r#"{"seed":77,"date":"2026-06-15","events":[{"tick":1,"phase":"key_down","key":"ArrowRight"}]}"#,
    )
    .expect("write input");

    let args = vec![
        "snap".to_owned(),
        "--filmstrip".to_owned(),
        "--scene".to_owned(),
        scene.display().to_string(),
        "--input".to_owned(),
        input.display().to_string(),
        "--ticks".to_owned(),
        "0,3".to_owned(),
        "--width".to_owned(),
        "32".to_owned(),
        "--height".to_owned(),
        "32".to_owned(),
        "--out".to_owned(),
        out.display().to_string(),
        "--json".to_owned(),
    ];
    let code = run_with_args::<CountingStagePlugin>(&args);
    assert_eq!(code, ExitCode::SUCCESS, "filmstrip --input must succeed");
    assert!(out.is_file(), "filmstrip png must be written");
    let _ = std::fs::remove_dir_all(&dir);
}
