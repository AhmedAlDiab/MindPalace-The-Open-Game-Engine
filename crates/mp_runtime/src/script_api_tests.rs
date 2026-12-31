use mp_core::StableId;
use mp_schema::{Scene, Tilemap, Visible};

use crate::{GameApp, PlaytestHint};

fn ui_scene() -> Scene {
    serde_json::from_str(
        r#"{
            "version": 1,
            "name": "script-api-ui",
            "canvas": { "width": 320, "height": 240 },
            "ui": {
                "root": {
                    "type": "stack",
                    "name": "panel",
                    "children": [
                        { "type": "text", "name": "score", "text": "0" },
                        { "type": "button", "name": "play", "label": "Play" },
                        { "type": "toggle", "name": "audio", "label": "Audio" }
                    ]
                }
            }
        }"#,
    )
    .expect("scene")
}

fn shape_scene() -> Scene {
    serde_json::from_str(
        r#"{
            "version": 1,
            "name": "script-api-shape",
            "canvas": { "width": 320, "height": 240 },
            "root_entities": [
                {
                    "id": 3,
                    "name": "hero",
                    "components": {
                        "Transform": { "x": 20, "y": 20 },
                        "ShapeSdf": {
                            "shape": "rounded_rect",
                            "size": [40, 20],
                            "fill": [1, 0, 0, 1],
                            "border": [1, 1, 1, 1],
                            "border_width": 3
                        }
                    }
                }
            ]
        }"#,
    )
    .expect("scene")
}

fn tilemap_scene() -> Scene {
    serde_json::from_str(
        r#"{
            "version": 1,
            "name": "script-api-tilemap",
            "canvas": { "width": 320, "height": 240 },
            "root_entities": [
                {
                    "id": 7,
                    "name": "map",
                    "components": {
                        "Transform": {},
                        "Tilemap": {
                            "atlas": "tiles.atlas.json",
                            "tile_size": [16, 16],
                            "legend": {
                                "A": { "frame": "grass", "color": [1, 0, 0, 1], "tag": 5 }
                            },
                            "rows": ["A"]
                        }
                    }
                },
                {
                    "id": 8,
                    "name": "plain",
                    "components": {
                        "Transform": {},
                        "Tilemap": {
                            "tile_size": [16, 16],
                            "legend": { "B": {} },
                            "rows": ["B"]
                        }
                    }
                }
            ]
        }"#,
    )
    .expect("scene")
}

#[test]
fn ui_get_text_resolves_authored_and_queued_labels_including_text_nodes() {
    let mut app = GameApp::from_scene(ui_scene(), 1).expect("app");
    assert_eq!(app.ui_get_text("score"), Some("0"));
    assert_eq!(app.ui_get_text("play"), Some("Play"));
    assert_eq!(app.ui_get_text("audio"), Some("Audio"));
    assert_eq!(app.ui_get_text("panel"), None);
    assert_eq!(app.ui_get_text("missing"), None);

    assert!(app.ui_set_label("score", "42"));
    assert_eq!(app.ui_get_text("score"), Some("42"));
    assert!(app.ui_set_label("play", "Go"));
    assert_eq!(app.ui_get_text("play"), Some("Go"));
    assert_eq!(app.ui_get_text("audio"), Some("Audio"));
}

#[test]
fn ui_has_widget_covers_authored_nodes_and_pending_mutations() {
    let app = GameApp::from_scene(ui_scene(), 1).expect("app");
    assert!(app.ui_has_widget("panel"));
    assert!(app.ui_has_widget("score"));
    assert!(app.ui_has_widget("play"));
    assert!(!app.ui_has_widget("missing"));
    assert!(!app.ui_has_widget(""));

    let mut app = GameApp::from_scene(ui_scene(), 1).expect("app");
    assert!(app.ui_set_label("pending_name", "queued"));
    assert!(app.ui_has_widget("pending_name"));
    assert!(app.ui_widget_exists("pending_name"));
    assert!(!app.ui_widget_exists("missing"));
}

#[test]
fn ui_queries_track_live_badges_and_byte_length_names() {
    let mut app = GameApp::from_scene(ui_scene(), 1).expect("app");
    let long = "é".repeat(16);
    let handle = app.ui_create_badge(&long, "0").expect("badge");
    assert!(app.ui_has_widget(&long));
    assert_eq!(app.ui_get_text(&long), Some("0"));
    assert!(app.ui_set_label(&long, "42"));
    assert_eq!(app.ui_get_text(&long), Some("42"));
    assert!(!app.ui_has_widget(&format!("{long}x")));
    assert!(app.ui_remove(handle));
    assert!(!app.ui_has_widget(&long));
    assert_eq!(app.ui_get_text(&long), None);

    let fresh = app.ui_create_badge(&long, "new").expect("fresh badge");
    assert_eq!(app.ui_get_text(&long), Some("new"));
    assert!(app.ui_remove(fresh));

    let nul = "play\0x";
    let nul_handle = app.ui_create_badge(nul, "init").expect("nul badge");
    assert!(app.ui_has_widget(nul));
    assert_eq!(app.ui_get_text(nul), Some("init"));
    assert!(app.ui_remove(nul_handle));
    assert!(!app.ui_has_widget(nul));

    assert!(app.ui_has_widget("score"));
    assert_eq!(app.ui_get_text("score"), Some("0"));
    assert!(!app.ui_has_widget("missing"));
    assert_eq!(app.ui_get_text("missing"), None);

    let mut bare = GameApp::from_scene(shape_scene(), 1).expect("bare");
    let solo = bare.ui_create_badge("solo", "ok").expect("solo badge");
    assert!(bare.ui_has_widget("solo"));
    assert_eq!(bare.ui_get_text("solo"), Some("ok"));
    assert!(bare.ui_remove(solo));
    assert_eq!(bare.ui_get_text("solo"), None);
}

#[test]
fn keys_just_pressed_delegates_and_clears_after_end_tick() {
    let mut app = GameApp::from_scene(shape_scene(), 1).expect("app");
    assert_eq!(app.keys_just_pressed().count(), 0);
    app.on_key_down("KeyW");
    app.on_key_down("KeyE");
    assert_eq!(
        app.keys_just_pressed().collect::<Vec<_>>(),
        vec!["KeyW", "KeyE"]
    );
    app.keyboard.end_tick();
    assert_eq!(app.keys_just_pressed().count(), 0);
    assert_eq!(app.keys_pressed().count(), 2);
}

#[test]
fn playtest_state_maps_states_metrics_and_resets_with_scene_input() {
    let mut app = GameApp::from_scene(shape_scene(), 1).expect("app");
    assert_eq!(app.playtest_hint(), PlaytestHint::Playing);
    assert_eq!(app.playtest_progress(), None);
    assert_eq!(app.playtest_metric(), None);

    assert!(app.set_playtest_state("progress", Some(0.5)));
    assert_eq!(app.playtest_hint(), PlaytestHint::Playing);
    assert_eq!(app.playtest_progress(), Some(0.5));
    assert_eq!(app.playtest_metric(), None);

    assert!(app.set_playtest_state("won", Some(120.0)));
    assert_eq!(app.playtest_hint(), PlaytestHint::Won);
    assert_eq!(app.playtest_progress(), None);
    assert_eq!(app.playtest_metric(), Some(120.0));

    assert!(app.set_playtest_state("lost", None));
    assert_eq!(app.playtest_hint(), PlaytestHint::Lost);
    assert_eq!(app.playtest_metric(), None);

    assert!(!app.set_playtest_state("bogus", None));
    assert!(!app.set_playtest_state("won", Some(f32::NAN)));
    assert!(!app.set_playtest_state("progress", Some(f32::INFINITY)));

    assert!(app.set_playtest_state("progress", Some(0.25)));
    app.clear_scene_input();
    assert_eq!(app.playtest_hint(), PlaytestHint::Playing);
    assert_eq!(app.playtest_progress(), None);
    assert_eq!(app.playtest_metric(), None);
}

#[test]
fn tilemap_set_legend_validates_and_preserves_existing_metadata() {
    let mut app = GameApp::from_scene(tilemap_scene(), 1).expect("app");
    let map = StableId(7);
    let plain = StableId(8);

    assert!(app.tilemap_set_legend(map, 'A', Some("bush".to_owned()), true));
    let entry = app
        .with_component::<Tilemap, _>(map, |tm| tm.legend.get("A").cloned())
        .flatten()
        .expect("A entry");
    assert_eq!(entry.frame.as_deref(), Some("bush"));
    assert!(entry.solid);
    assert_eq!(entry.color, Some([1.0, 0.0, 0.0, 1.0]));
    assert_eq!(entry.tag, 5);

    assert!(app.tilemap_set_legend(map, 'C', None, true));
    let created = app
        .with_component::<Tilemap, _>(map, |tm| tm.legend.get("C").cloned())
        .flatten()
        .expect("C entry");
    assert_eq!(created.frame, None);
    assert!(created.solid);
    assert_eq!(created.color, None);
    assert_eq!(created.tag, 0);

    assert!(!app.tilemap_set_legend(map, ' ', None, true));
    assert!(!app.tilemap_set_legend(map, '.', None, true));
    assert!(!app.tilemap_set_legend(map, '\n', None, true));
    assert!(!app.tilemap_set_legend(map, 'é', None, true));
    assert!(!app.tilemap_set_legend(map, 'D', Some(String::new()), true));
    assert!(!app.tilemap_set_legend(map, 'D', Some("   ".to_owned()), true));
    assert!(!app.tilemap_set_legend(StableId(99), 'D', None, true));

    assert!(!app.tilemap_set_legend(plain, 'B', Some("frame".to_owned()), false));
    assert!(app.tilemap_set_legend(plain, 'B', None, true));
    let plain_b = app
        .with_component::<Tilemap, _>(plain, |tm| tm.legend.get("B").cloned())
        .flatten()
        .expect("B entry");
    assert!(plain_b.solid);
    assert_eq!(plain_b.frame, None);
}

#[test]
fn set_visible_attaches_component_and_hides_shape_fill_and_border() {
    let mut app = GameApp::from_scene(shape_scene(), 1).expect("app");
    let hero = StableId(3);
    assert!(!app.quads().is_empty());
    assert_eq!(app.with_component::<Visible, _>(hero, |v| v.0), None);
    assert!(app.set_visible(hero, false));
    assert_eq!(app.with_component::<Visible, _>(hero, |v| v.0), Some(false));
    assert!(!app.is_visible(hero));
    assert!(app.quads().is_empty());
    assert!(app.set_visible(hero, true));
    assert!(!app.quads().is_empty());
}
