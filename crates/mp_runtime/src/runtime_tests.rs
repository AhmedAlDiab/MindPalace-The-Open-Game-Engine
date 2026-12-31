use super::*;
use mp_schema::{Canvas, Components, ShapeKind};

#[path = "assets_tests.rs"]
mod assets_tests;
#[path = "input_tests.rs"]
mod input_tests;
#[path = "plugin_tests.rs"]
mod plugin_tests;
#[path = "quads_tests.rs"]
mod quads_tests;
#[path = "reload_tests.rs"]
mod reload_tests;
#[path = "snapshot_tests.rs"]
mod snapshot_tests;
#[path = "systems_tests.rs"]
mod systems_tests;
#[path = "transitions_tests.rs"]
mod transitions_tests;
#[path = "trimmed_frames_tests.rs"]
mod trimmed_frames_tests;

fn scene() -> Scene {
    Scene {
        version: 1,
        name: "test".into(),
        demo_motion: true,
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
        canvas: Canvas {
            width: 1080,
            height: 2400,
            background: [0.0, 0.0, 0.0, 1.0],
        },
        root_entities: vec![EntityDef {
            id: None,
            name: Some("card".into()),
            components: Components {
                transform: Some(Transform {
                    x: 540.0,
                    y: 1200.0,
                    ..Transform::default()
                }),
                camera_2d: None,
                shape_sdf: Some(ShapeSdf {
                    z_layer: 0.0,
                    shape: ShapeKind::RoundedRect,
                    size: [800.0, 500.0],
                    corner_radius: 64.0,
                    fill: [0.2, 0.6, 0.9, 1.0],
                    border: [1.0, 1.0, 1.0, 1.0],
                    border_width: 8.0,
                    shadow_feather: 0.0,
                    shadow_offset: [0.0, 0.0],
                    shadow_strength: 0.0,
                    clip_rect: None,
                }),
                ..Components::default()
            },
        }],
    }
}

#[test]
fn missing_ids_are_assigned_in_order() {
    fn empty(id: Option<u64>) -> EntityDef {
        EntityDef {
            id,
            name: None,
            components: Components::default(),
        }
    }
    let entities = vec![empty(Some(2)), empty(None), empty(None)];
    assert_eq!(assign_ids(&entities), vec![2, 1, 3]);
}

#[test]
fn quads_match_shapes() {
    let app = GameApp::from_scene(scene(), 1).unwrap();
    let quads = app.quads();
    assert_eq!(quads.len(), 1);
    assert_eq!(quads[0].flags[0], QUAD_FLAG_SDF);
    assert_eq!(quads[0].uv_min_max[0], 400.0);
    assert_eq!(quads[0].uv_min_max[1], 250.0);
}

#[test]
fn utc_date_override_drives_the_daily_seed() {
    let mut app = GameApp::from_scene(scene(), 1).unwrap();
    app.set_utc_date_override(Some((2026, 1, 1)));
    assert_eq!(app.utc_date(), (2026, 1, 1));
    assert_eq!(
        app.utc_day_index(),
        crate::calendar::days_from_civil((2026, 1, 1))
    );
    let first = app.daily_seed(7);
    app.set_utc_date_override(Some((2026, 1, 2)));
    assert_ne!(app.daily_seed(7), first, "the next day is a new seed");

    // Clearing the override returns to the live clock, never a panic.
    app.set_utc_date_override(None);
    let (year, month, day) = app.utc_date();
    assert!(year >= 1970);
    assert!((1..=12).contains(&month));
    assert!((1..=31).contains(&day));
}
