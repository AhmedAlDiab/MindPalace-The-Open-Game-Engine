//! Asset-reference validation contract
//!
//! Covers the happy path plus every containment failure (ASSET_OUTSIDE_PROJECT)
//! against real files in a temp directory.

use std::collections::BTreeMap;
use std::path::Path;

use mp_schema::assets::{AtlasFrame, AtlasMeta, MsdfFontMeta};
use mp_schema::{
    Canvas, Components, EntityDef, InstanceTable, NineSlice, PrefabDef, SCENE_VERSION, Scene,
    SpriteRenderer, TextMsdf,
};
use mp_tools::assets::validate_scene_assets;

fn scene_with(components: Components) -> Scene {
    Scene {
        version: SCENE_VERSION,
        name: "assets".to_owned(),
        demo_motion: false,
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
        canvas: Canvas {
            width: 100,
            height: 100,
            background: [0.0, 0.0, 0.0, 1.0],
        },
        root_entities: vec![EntityDef {
            id: Some(1),
            name: None,
            components,
        }],
    }
}

fn write_atlas(dir: &Path, frame: &str) {
    let mut frames = BTreeMap::new();
    frames.insert(frame.to_owned(), AtlasFrame::new(0, 0, 2, 2));
    let meta = AtlasMeta {
        version: 1,
        image: "ui.rgba".to_owned(),
        width: 2,
        height: 2,
        filter: Default::default(),
        frames,
    };
    std::fs::write(
        dir.join("ui.atlas.json"),
        serde_json::to_string(&meta).unwrap(),
    )
    .unwrap();
    std::fs::write(dir.join("ui.rgba"), vec![0u8; 16]).unwrap();
}

#[test]
fn missing_frame_is_reported() {
    let dir = std::env::temp_dir().join(format!("mp-assets-frame-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    write_atlas(&dir, "button");

    let scene = scene_with(Components {
        sprite_renderer: Some(SpriteRenderer {
            atlas: "ui.atlas.json".to_owned(),
            frame: "missing".to_owned(),
            color: [1.0; 4],
            z_layer: 0.0,
        }),
        ..Components::default()
    });
    let report = validate_scene_assets(&scene, &dir.join("main.scene.json"));
    assert!(
        report
            .errors
            .iter()
            .any(|error| error.code == "MISSING_ATLAS_FRAME")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_glyph_is_reported() {
    let dir = std::env::temp_dir().join(format!("mp-assets-glyph-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let meta = MsdfFontMeta {
        version: 1,
        image: "font.msdf.rgba".to_owned(),
        width: 2,
        height: 2,
        size: 32.0,
        px_range: 4.0,
        line_height: 40.0,
        glyphs: BTreeMap::new(),
    };
    std::fs::write(
        dir.join("font.msdf.json"),
        serde_json::to_string(&meta).unwrap(),
    )
    .unwrap();
    std::fs::write(dir.join("font.msdf.rgba"), vec![0u8; 16]).unwrap();

    let scene = scene_with(Components {
        text_msdf: Some(TextMsdf {
            font: "font.msdf.json".to_owned(),
            text: "A".to_owned(),
            size: 32.0,
            color: [1.0; 4],
            z_layer: 0.0,
            max_width: None,
            align: mp_schema::TextAlign::Left,
            dynamic: false,
        }),
        ..Components::default()
    });
    let report = validate_scene_assets(&scene, &dir.join("main.scene.json"));
    assert!(
        report
            .errors
            .iter()
            .any(|error| error.code == "MISSING_GLYPH")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bad_texture_size_is_reported() {
    let dir = std::env::temp_dir().join(format!("mp-assets-size-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    write_atlas(&dir, "button");
    // Corrupt the raw image so it no longer matches 2x2 RGBA.
    std::fs::write(dir.join("ui.rgba"), vec![0u8; 8]).unwrap();

    let scene = scene_with(Components {
        nine_slice: Some(NineSlice {
            atlas: "ui.atlas.json".to_owned(),
            frame: "button".to_owned(),
            border: [1.0, 1.0, 1.0, 1.0],
            color: [1.0; 4],
            z_layer: 0.0,
        }),
        ..Components::default()
    });
    let report = validate_scene_assets(&scene, &dir.join("main.scene.json"));
    assert!(
        report
            .errors
            .iter()
            .any(|error| error.code == "BAD_TEXTURE_DIMENSIONS")
    );
    let _ = std::fs::remove_dir_all(&dir);
}
fn sprite_scene(atlas: &str) -> Scene {
    scene_with(Components {
        sprite_renderer: Some(SpriteRenderer {
            atlas: atlas.to_owned(),
            frame: "button".to_owned(),
            color: [1.0; 4],
            z_layer: 0.0,
        }),
        ..Components::default()
    })
}

#[test]
fn absolute_atlas_reference_is_reported_outside_project() {
    let dir =
        std::env::temp_dir().join(format!("mp-assets-contain-absolute-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    write_atlas(&dir, "button");
    // JSON needs `/`, and the reference must stay absolute on every host.
    let absolute = dir
        .join("ui.atlas.json")
        .to_string_lossy()
        .replace('\\', "/");
    let report = validate_scene_assets(&sprite_scene(&absolute), &dir.join("main.scene.json"));
    assert!(
        report
            .errors
            .iter()
            .any(|error| error.code == "ASSET_OUTSIDE_PROJECT"),
        "{:?}",
        report.errors
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parent_traversal_is_reported_outside_project() {
    let dir = std::env::temp_dir().join(format!("mp-assets-contain-escape-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    write_atlas(&dir, "button");
    let report = validate_scene_assets(
        &sprite_scene("../../escape.atlas.json"),
        &dir.join("main.scene.json"),
    );
    assert!(
        report
            .errors
            .iter()
            .any(|error| error.code == "ASSET_OUTSIDE_PROJECT"),
        "{:?}",
        report.errors
    );
    // Nothing is read from the escaping path: the walk stops there.
    assert!(
        !report
            .errors
            .iter()
            .any(|error| error.code == "MISSING_ASSET"),
        "{:?}",
        report.errors
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_atlas_image_that_escapes_is_reported() {
    let dir = std::env::temp_dir().join(format!("mp-assets-contain-image-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    write_atlas(&dir, "button");
    // Rewrite the meta so its own `image` climbs out of the project.
    let mut frames = BTreeMap::new();
    frames.insert("button".to_owned(), AtlasFrame::new(0, 0, 2, 2));
    let meta = mp_schema::assets::AtlasMeta {
        version: 1,
        image: "../../secret.rgba".to_owned(),
        width: 2,
        height: 2,
        filter: Default::default(),
        frames,
    };
    std::fs::write(
        dir.join("ui.atlas.json"),
        serde_json::to_string(&meta).unwrap(),
    )
    .unwrap();
    let report =
        validate_scene_assets(&sprite_scene("ui.atlas.json"), &dir.join("main.scene.json"));
    assert!(
        report
            .errors
            .iter()
            .any(|error| error.code == "ASSET_OUTSIDE_PROJECT" && error.path.ends_with(".atlas")),
        "{:?}",
        report.errors
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn flipbook_validates_every_frame_and_caches_failed_atlas() {
    let dir = std::env::temp_dir().join(format!("mp-assets-clip-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    write_atlas(&dir, "button");
    let mut scene = scene_with(Components::default());
    for name in [
        "ui.atlas.json",
        "missing.json",
        "missing.json",
        "../escape.json",
    ] {
        scene.flipbooks.push(mp_schema::FlipbookDef {
            entity: 1,
            atlas: name.into(),
            frames: vec!["a".into(), "button".into(), "b".into()],
            fps: 10.,
            looping: true,
            z_layer: 0.,
        });
    }
    let report = validate_scene_assets(&scene, &dir.join("main.scene.json"));
    assert_eq!(report.errors.len(), 4);
    assert_eq!(report.errors[0].path, "$.flipbooks[0].frames[0]");
    assert_eq!(report.errors[1].path, "$.flipbooks[0].frames[2]");
    assert_eq!(report.errors[2].code, "MISSING_ASSET");
    assert_eq!(report.errors[3].code, "ASSET_OUTSIDE_PROJECT");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn out_of_bounds_atlas_frame_and_invalid_font_line_height_are_rejected() {
    let dir = std::env::temp_dir().join(format!("mp-assets-bounds-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ui.rgba"), vec![255u8; 2 * 2 * 4]).unwrap();
    std::fs::write(
        dir.join("ui.atlas.json"),
        r#"{"version":1,"image":"ui.rgba","width":2,"height":2,"frames":{"oob":{"x":1,"y":0,"w":2,"h":2}}}"#,
    )
    .unwrap();
    let mut scene = sprite_scene("ui.atlas.json");
    scene.root_entities[0]
        .components
        .sprite_renderer
        .as_mut()
        .unwrap()
        .frame = "oob".into();
    let report = validate_scene_assets(&scene, &dir.join("main.scene.json"));
    assert!(
        report
            .errors
            .iter()
            .any(|e| e.code == "ATLAS_FRAME_OUT_OF_BOUNDS"),
        "{:?}",
        report.errors
    );

    std::fs::write(dir.join("font.rgba"), vec![255u8; 2 * 2 * 4]).unwrap();
    std::fs::write(
        dir.join("font.msdf.json"),
        r#"{"version":1,"image":"font.rgba","width":2,"height":2,"size":32,"px_range":4,"line_height":0,"glyphs":{}}"#,
    )
    .unwrap();
    let mut fscene = scene_with(Components {
        text_msdf: Some(mp_schema::TextMsdf {
            font: "font.msdf.json".into(),
            text: "".into(),
            size: 32.0,
            color: [1.0; 4],
            z_layer: 0.0,
            max_width: None,
            align: mp_schema::TextAlign::Left,
            dynamic: false,
        }),
        ..Components::default()
    });
    fscene.root_entities[0].id = Some(1);
    let report = validate_scene_assets(&fscene, &dir.join("main.scene.json"));
    assert!(
        report.errors.iter().any(|e| e.code == "INVALID_FONT_META"),
        "{:?}",
        report.errors
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn scene_with_instance(components: Components, frame: &str) -> Scene {
    let mut scene = scene_with(Components::default());
    scene
        .prefabs
        .insert("s".to_owned(), PrefabDef { components });
    scene.instances.push(InstanceTable {
        prefab: "s".to_owned(),
        fields: vec!["frame".to_owned()],
        rows: vec![vec![serde_json::json!(frame)]],
    });
    scene
}

#[test]
fn prefab_instance_rows_validate_assets_with_instance_paths() {
    let dir = std::env::temp_dir().join(format!("mp-assets-instance-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    write_atlas(&dir, "button");

    let sprite = |atlas: &str, frame: &str| Components {
        sprite_renderer: Some(SpriteRenderer {
            atlas: atlas.to_owned(),
            frame: frame.to_owned(),
            color: [1.0; 4],
            z_layer: 0.0,
        }),
        ..Components::default()
    };

    let valid = scene_with_instance(sprite("ui.atlas.json", "button"), "button");
    let report = validate_scene_assets(&valid, &dir.join("main.scene.json"));
    assert!(report.is_ok(), "{:?}", report.errors);

    let missing = scene_with_instance(sprite("ui.atlas.json", "button"), "missing");
    let report = validate_scene_assets(&missing, &dir.join("main.scene.json"));
    assert!(
        report.errors.iter().any(|e| {
            e.code == "MISSING_ATLAS_FRAME"
                && e.path == "$.instances[0].rows[0].components.SpriteRenderer.frame"
        }),
        "{:?}",
        report.errors
    );

    let escaping = scene_with_instance(sprite("../../escape.atlas.json", "button"), "button");
    let report = validate_scene_assets(&escaping, &dir.join("main.scene.json"));
    assert!(
        report.errors.iter().any(|e| {
            e.code == "ASSET_OUTSIDE_PROJECT"
                && e.path == "$.instances[0].rows[0].components.SpriteRenderer"
        }),
        "{:?}",
        report.errors
    );
    let _ = std::fs::remove_dir_all(&dir);
}
