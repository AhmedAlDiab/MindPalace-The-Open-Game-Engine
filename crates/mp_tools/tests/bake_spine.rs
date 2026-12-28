//! Unit/integration tests for `mp_tools::bake_spine`.

use mp_tools::bake_spine::{BakedSpine, SpineBakeOptions, bake_spine};

fn temp_file(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("mp-spine-test-{name}-{}", std::process::id()))
}

#[test]
fn flattens_hierarchy_curves_and_attachments_deterministically() {
    let fixture = r#"{
        "skeleton": { "spine": "4.1.0" },
        "bones": [
            { "name": "root", "x": 10, "y": 20, "rotation": 0 },
            { "name": "arm", "parent": "root", "x": 50, "y": 0, "rotation": 90 }
        ],
        "slots": [
            { "name": "body_slot", "bone": "root", "attachment": "body" },
            { "name": "hand_slot", "bone": "arm", "attachment": "open" }
        ],
        "ik": [{ "name": "unused_ik" }],
        "animations": {
            "walk": {
                "bones": {
                    "root": {
                        "translate": [
                            { "time": 0, "x": 0, "y": 0, "curve": [0.25, 0.0, 0.75, 1.0, 0.0, 0.0, 1.0, 1.0] },
                            { "time": 0.5, "x": 100, "y": 0 }
                        ],
                        "rotate": [
                            { "time": 0, "value": 0, "curve": "stepped" },
                            { "time": 0.5, "value": 90 }
                        ]
                    }
                },
                "slots": {
                    "hand_slot": {
                        "attachment": [
                            { "time": 0, "name": "open" },
                            { "time": 0.25, "name": null },
                            { "time": 0.5, "name": "fist" }
                        ]
                    }
                }
            }
        }
    }"#;
    let src = temp_file("valid.json");
    let out_a = temp_file("out_a.spine.baked.json");
    let out_b = temp_file("out_b.spine.baked.json");
    std::fs::write(&src, fixture).expect("write fixture");

    let opts = SpineBakeOptions {
        fps: 10,
        scale: 2.0,
    };
    let rep_a = bake_spine(&src, &out_a, &opts).expect("bake a");
    let rep_b = bake_spine(&src, &out_b, &opts).expect("bake b");
    assert_eq!(rep_a.digest, rep_b.digest);
    assert_eq!(
        std::fs::read(&out_a).unwrap(),
        std::fs::read(&out_b).unwrap()
    );
    assert!(rep_a.warnings.iter().any(|w| w.contains("ik")));
    assert_eq!(rep_a.bone_count, 2);
    assert_eq!(rep_a.slot_count, 2);

    let baked: BakedSpine = serde_json::from_slice(&std::fs::read(&out_a).unwrap()).unwrap();
    let walk = &baked.animations["walk"];
    assert_eq!(walk.frame_count, 6);
    assert_eq!(walk.slots[0].name, "body_slot");
    assert_eq!(walk.slots[1].name, "hand_slot");
    assert_eq!(walk.slots[1].frames[0].attachment.as_deref(), Some("open"));
    assert!(!walk.slots[1].frames[3].visible);
    assert_eq!(walk.slots[1].frames[5].attachment.as_deref(), Some("fist"));
    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&out_a);
    let _ = std::fs::remove_file(&out_b);
}

#[test]
fn rejects_cycles_missing_parents_and_negative_times() {
    let src = temp_file("bad.json");
    let out = temp_file("bad.out.json");
    for bad in [
        r#"{ "bones": [{ "name": "a", "parent": "b" }, { "name": "b", "parent": "a" }] }"#,
        r#"{ "bones": [{ "name": "a", "parent": "ghost" }] }"#,
        r#"{ "bones": [{ "name": "a" }], "animations": { "x": { "bones": { "a": { "rotate": [{ "time": -1, "angle": 0 }] } } } } }"#,
    ] {
        std::fs::write(&src, bad).expect("write bad");
        assert!(bake_spine(&src, &out, &SpineBakeOptions::default()).is_err());
    }
    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&out);
}

#[test]
fn warns_on_unsupported_slot_color_twocolor_and_draw_order_tracks() {
    let fixture = r#"{
        "skeleton": { "spine": "4.1.0" },
        "bones": [{ "name": "root" }],
        "slots": [{ "name": "s", "bone": "root", "attachment": "a" }],
        "animations": {
            "fx": {
                "slots": { "s": {
                    "color": [{ "time": 0, "color": "ffffffff" }],
                    "twoColor": [{ "time": 0, "light": "ffffffff", "dark": "000000" }]
                } },
                "drawOrder": [{ "time": 0 }]
            }
        }
    }"#;
    let src = temp_file("tracks.json");
    let out = temp_file("tracks.out.json");
    std::fs::write(&src, fixture).expect("write fixture");
    let rep = bake_spine(&src, &out, &SpineBakeOptions::default()).expect("bake");
    let baked: BakedSpine = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
    for w in [
        "unsupported slot track: color",
        "unsupported slot track: twoColor",
        "unsupported animation track: drawOrder",
    ] {
        assert!(rep.warnings.iter().any(|x| x == w), "report missing {w}");
        assert!(baked.warnings.iter().any(|x| x == w), "baked missing {w}");
    }
    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&out);
}
