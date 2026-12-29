//! Zero/non-finite scale culling (pixel proof) and `prepare_initial_frame` tests.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use mp_platform::assets::MemoryAssetSource;
use mp_render_2d::HeadlessRenderer;
use mp_runtime::{FixedStage, GameApp, GamePlugin, RuntimeHook};
use mp_schema::{
    Canvas, Components, EntityDef, SCENE_VERSION, Scene, ShapeKind, ShapeSdf, TextAlign, TextMsdf,
    Transform,
};

const FONT_JSON: &str = r#"{
  "image": "font.rgba",
  "width": 16,
  "height": 16,
  "size": 16.0,
  "px_range": 4.0,
  "line_height": 16.0,
  "glyphs": {
    "A": { "x": 0, "y": 0, "w": 8, "h": 12, "advance": 9.0 }
  }
}"#;

fn source_with_font() -> Arc<MemoryAssetSource> {
    let mut mem = MemoryAssetSource::new(65_536, 16);
    mem.insert("scenes/font.msdf.json", FONT_JSON.as_bytes().to_vec())
        .expect("insert font");
    Arc::new(mem)
}

fn shape_entity(id: u64, scale_x: f32, scale_y: f32) -> EntityDef {
    EntityDef {
        id: Some(id),
        name: Some(format!("shape_{id}")),
        components: Components {
            transform: Some(Transform {
                x: 32.0,
                y: 32.0,
                rot: 0.0,
                scale_x,
                scale_y,
            }),
            shape_sdf: Some(ShapeSdf {
                shape: ShapeKind::RoundedRect,
                size: [40.0, 40.0],
                z_layer: 1.0,
                corner_radius: 6.0,
                fill: [1.0, 0.2, 0.2, 1.0],
                border: [1.0, 1.0, 0.0, 1.0],
                border_width: 4.0,
                shadow_feather: 4.0,
                shadow_offset: [2.0, 2.0],
                shadow_strength: 0.8,
                clip_rect: None,
            }),
            ..Components::default()
        },
    }
}

fn text_entity(id: u64, scale_x: f32, scale_y: f32) -> EntityDef {
    EntityDef {
        id: Some(id),
        name: Some(format!("text_{id}")),
        components: Components {
            transform: Some(Transform {
                x: 32.0,
                y: 32.0,
                rot: 0.0,
                scale_x,
                scale_y,
            }),
            text_msdf: Some(TextMsdf {
                font: "font.msdf.json".into(),
                text: "A".into(),
                size: 32.0,
                color: [1.0, 1.0, 1.0, 1.0],
                z_layer: 2.0,
                max_width: None,
                align: TextAlign::Center,
                dynamic: false,
            }),
            ..Components::default()
        },
    }
}

fn scene_with(entities: Vec<EntityDef>) -> Scene {
    Scene {
        version: SCENE_VERSION,
        name: "zero_scale_pixel".into(),
        demo_motion: false,
        canvas: Canvas {
            width: 64,
            height: 64,
            background: [0.0, 0.0, 0.0, 1.0],
        },
        root_entities: entities,
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
    }
}

fn non_bg_pixels(rgba: &[u8]) -> usize {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[0] > 1 || px[1] > 1 || px[2] > 1)
        .count()
}

#[test]
fn zero_and_non_finite_scale_shapes_and_text_render_zero_non_bg_pixels() {
    let scales = [
        (0.0, 0.0),
        (0.0, 1.0),
        (1.0, 0.0),
        (f32::NAN, 1.0),
        (1.0, f32::INFINITY),
        (f32::NEG_INFINITY, 1.0),
    ];
    let mut entities = Vec::new();
    let mut next_id = 1;
    for (sx, sy) in scales {
        entities.push(shape_entity(next_id, sx, sy));
        next_id += 1;
        entities.push(text_entity(next_id, sx, sy));
        next_id += 1;
    }

    let app = GameApp::from_scene_with_source(
        scene_with(entities),
        42,
        source_with_font(),
        PathBuf::from("scenes/main.scene.json"),
    )
    .expect("build app");
    assert!(
        app.quads().is_empty(),
        "expected 0 quads for zero/non-finite scale drawables"
    );

    let mut renderer = HeadlessRenderer::new(64, 64).expect("headless renderer");
    renderer.render(
        app.clear_color(),
        &app.quads(),
        (64, 64),
        app.camera_view(),
        None,
    );
    let rgba = renderer.read_rgba().expect("readback");
    assert_eq!(non_bg_pixels(&rgba), 0, "expected 0 non-background pixels");
}

static PRE_RUNS: AtomicUsize = AtomicUsize::new(0);
static UPDATE_RUNS: AtomicUsize = AtomicUsize::new(0);
static POST_RUNS: AtomicUsize = AtomicUsize::new(0);
static HOOK_INITS: AtomicUsize = AtomicUsize::new(0);

struct InitHook;
impl RuntimeHook for InitHook {
    fn on_init(&mut self, _app: &mut GameApp) {
        HOOK_INITS.fetch_add(1, Ordering::Relaxed);
    }

    fn on_fixed_tick(&mut self, _app: &mut GameApp) {}
}

struct InitPlugin;
impl GamePlugin for InitPlugin {
    fn register(&self, app: &mut GameApp) {
        app.add_fixed_system(FixedStage::PreUpdate, |app| {
            PRE_RUNS.fetch_add(1, Ordering::Relaxed);
            // Hide the screen during initialize.
            let id = app.find_named("shape_1").expect("entity");
            let e = app.entity(id).expect("hecs");
            if let Ok(mut tr) = app.world_mut().world_mut().get::<&mut Transform>(e) {
                tr.scale_x = 0.0;
                tr.scale_y = 0.0;
            }
        });
        app.add_fixed_system(FixedStage::Update, |_| {
            UPDATE_RUNS.fetch_add(1, Ordering::Relaxed);
        });
        app.add_fixed_system(FixedStage::PostUpdate, |_| {
            POST_RUNS.fetch_add(1, Ordering::Relaxed);
        });
        app.set_runtime_hook(Box::new(InitHook));
    }
}

#[test]
fn prepare_initial_frame_runs_init_and_present_once_without_advancing_tick() {
    PRE_RUNS.store(0, Ordering::Relaxed);
    UPDATE_RUNS.store(0, Ordering::Relaxed);
    POST_RUNS.store(0, Ordering::Relaxed);
    HOOK_INITS.store(0, Ordering::Relaxed);

    let mut app = GameApp::from_scene_with_plugin(
        scene_with(vec![shape_entity(1, 1.0, 1.0)]),
        7,
        &InitPlugin,
    )
    .expect("build app");
    assert_eq!(app.quads().len(), 1, "authored entity starts visible");

    app.prepare_initial_frame();
    assert_eq!(app.tick(), 0, "tick must stay 0");
    assert_eq!(PRE_RUNS.load(Ordering::Relaxed), 1);
    assert_eq!(HOOK_INITS.load(Ordering::Relaxed), 1);
    assert_eq!(POST_RUNS.load(Ordering::Relaxed), 1);
    assert_eq!(UPDATE_RUNS.load(Ordering::Relaxed), 0);
    assert!(app.quads().is_empty(), "hidden screen culled on tick 0");

    // Calling prepare_initial_frame again is a no-op.
    app.prepare_initial_frame();
    assert_eq!(PRE_RUNS.load(Ordering::Relaxed), 1);
    assert_eq!(HOOK_INITS.load(Ordering::Relaxed), 1);
    assert_eq!(POST_RUNS.load(Ordering::Relaxed), 1);

    // Stepping to tick 1 advances Update normally without re-running PreUpdate or hook on_init.
    app.step();
    assert_eq!(app.tick(), 1);
    assert_eq!(PRE_RUNS.load(Ordering::Relaxed), 1);
    assert_eq!(UPDATE_RUNS.load(Ordering::Relaxed), 1);
    assert_eq!(HOOK_INITS.load(Ordering::Relaxed), 1);

    // Tick 2 resumes running PreUpdate normally.
    app.step();
    assert_eq!(app.tick(), 2);
    assert_eq!(PRE_RUNS.load(Ordering::Relaxed), 2);
    assert_eq!(UPDATE_RUNS.load(Ordering::Relaxed), 2);
}
