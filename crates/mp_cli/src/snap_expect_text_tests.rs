use super::*;
use mp_schema::{Canvas, Components, EntityDef, SCENE_VERSION, Scene, TextMsdf};

fn app_with_text() -> GameApp {
    let scene = Scene {
        version: SCENE_VERSION,
        name: "text_assert".into(),
        demo_motion: false,
        canvas: Canvas {
            width: 320,
            height: 240,
            background: [0.0; 4],
        },
        root_entities: vec![EntityDef {
            id: Some(1),
            name: Some("banner".into()),
            components: Components {
                text_msdf: Some(TextMsdf {
                    font: "font.msdf.json".into(),
                    text: "READY".into(),
                    size: 16.0,
                    color: [1.0; 4],
                    z_layer: 0.0,
                    max_width: None,
                    align: mp_schema::TextAlign::Left,
                    dynamic: false,
                }),
                ..Components::default()
            },
        }],
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
    };
    GameApp::from_scene(scene, 1).expect("app builds")
}

#[test]
fn parses_and_evaluates_matching_and_mismatching_text() {
    let mut app = app_with_text();
    let ok = vec![TextAssertion::parse("banner=READY").unwrap()];
    assert_eq!(evaluate_all(&app, None, &ok), Ok(1));

    let bad = vec![TextAssertion::parse("banner=GAME OVER").unwrap()];
    let err = evaluate_all(&app, None, &bad).unwrap_err();
    assert_eq!(err.target, "banner");
    assert_eq!(err.expected, "GAME OVER");
    assert_eq!(err.actual.as_deref(), Some("READY"));

    let missing = vec![TextAssertion::parse("nope=x").unwrap()];
    assert_eq!(evaluate_all(&app, None, &missing).unwrap_err().actual, None);

    assert!(app.set_text(mp_core::StableId(1), "UPDATED"));
    let live = vec![
        TextAssertion::parse("banner=UPDATED").unwrap(),
        TextAssertion::parse("1=UPDATED").unwrap(),
    ];
    assert_eq!(evaluate_all(&app, None, &live), Ok(2));
    let stale = evaluate_all(&app, None, &ok).unwrap_err();
    assert_eq!(stale.actual.as_deref(), Some("UPDATED"));
    assert_eq!(stale.expected, "READY");
}

#[test]
fn rejects_malformed_expect_text() {
    assert!(TextAssertion::parse("no_equals").is_err());
    assert!(TextAssertion::parse("=value").is_err());
}
