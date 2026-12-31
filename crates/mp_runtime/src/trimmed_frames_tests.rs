use super::*;

fn trimmed_frame() -> AtlasFrame {
    AtlasFrame {
        x: 0,
        y: 0,
        w: 20,
        h: 10,
        source_w: Some(40),
        source_h: Some(30),
        trim_x: Some(6),
        trim_y: Some(4),
    }
}

#[test]
fn untrimmed_frames_keep_the_transform_origin() {
    let frame = AtlasFrame::new(0, 0, 16, 8);
    let transform = Transform {
        x: 100.0,
        y: 50.0,
        rot: 0.7,
        scale_x: 2.0,
        scale_y: 3.0,
    };
    let (center, size) = frame_placement(&frame, &transform);
    assert_eq!(center, [transform.x, transform.y]);
    assert_eq!(size, [32.0, 24.0]);
}

#[test]
fn trimmed_frames_keep_their_trimmed_size_and_shift_to_the_source_centre() {
    let frame = trimmed_frame();
    let transform = Transform {
        x: 100.0,
        y: 50.0,
        ..Transform::default()
    };
    let (center, size) = frame_placement(&frame, &transform);
    assert_eq!(
        size,
        [20.0, 10.0],
        "the quad must stay frame.w x frame.h, never stretched to the source size"
    );
    // Trimmed rect centre (6 + 10, 4 + 5) = (16, 9) in a 40x30 source whose
    // centre is (20, 15): the kept pixels sit up-left of the sprite centre.
    assert_eq!(center, [96.0, 44.0]);
}

#[test]
fn trimmed_offsets_scale_with_the_transform() {
    let frame = trimmed_frame();
    let transform = Transform {
        x: 0.0,
        y: 0.0,
        scale_x: -2.0,
        scale_y: 4.0,
        ..Transform::default()
    };
    let (center, size) = frame_placement(&frame, &transform);
    assert_eq!(size, [40.0, 40.0]);
    // Negative x scale mirrors the trim offset (+8 instead of -8); y is 4x.
    assert_eq!(center, [8.0, -24.0]);

    let mut out = Vec::new();
    push_sprite_quad(
        &mut out,
        &frame,
        &transform,
        [0.1, 0.2, 0.9, 0.8],
        [1.0; 4],
        1,
        0.0,
        false,
        0,
        [0.0; 4],
    );
    assert_eq!(out[0].uv_min_max, [0.9, 0.2, 0.1, 0.8]);
}

#[test]
fn trimmed_sprite_emits_the_trimmed_quad() {
    let mut frames = std::collections::BTreeMap::new();
    frames.insert("sprite".to_owned(), trimmed_frame());
    let mut app = GameApp::from_scene(
        Scene {
            version: 1,
            name: "trim".into(),
            demo_motion: false,
            ui: None,
            tweens: Vec::new(),
            transitions: Vec::new(),
            particle_emitters: Vec::new(),
            flipbooks: Vec::new(),
            prefabs: Default::default(),
            instances: Vec::new(),
            canvas: Canvas {
                width: 128,
                height: 128,
                background: [0.0, 0.0, 0.0, 1.0],
            },
            root_entities: vec![EntityDef {
                id: None,
                name: None,
                components: Components {
                    transform: Some(Transform {
                        x: 64.0,
                        y: 64.0,
                        ..Transform::default()
                    }),
                    sprite_renderer: Some(SpriteRenderer {
                        atlas: "trim.atlas.json".into(),
                        frame: "sprite".into(),
                        color: [1.0, 1.0, 1.0, 1.0],
                        z_layer: 0.0,
                    }),
                    ..Components::default()
                },
            }],
        },
        1,
    )
    .unwrap();
    app.atlases.insert(
        "trim.atlas.json".to_owned(),
        AtlasAsset {
            reference: "trim.atlas.json".into(),
            meta_path: "trim.atlas.json".into(),
            image_path: "trim.rgba".into(),
            meta: AtlasMeta {
                version: 1,
                image: "trim.rgba".into(),
                width: 64,
                height: 64,
                frames,
                filter: Default::default(),
            },
            texture_slot_id: 1,
        },
    );
    let quads = app.quads();
    assert_eq!(quads.len(), 1);
    assert_eq!(quads[0].flags[0], 0, "sprite mode");
    // model_matrix translation is cols 12..14.
    assert_eq!(quads[0].model_matrix[12], 60.0);
    assert_eq!(quads[0].model_matrix[13], 58.0);
    // Half extents are the trimmed half size (20x10 -> 10x5).
    assert_eq!(quads[0].model_matrix[0], 10.0);
    assert_eq!(quads[0].model_matrix[5], 5.0);
}
