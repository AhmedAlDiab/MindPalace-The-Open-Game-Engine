use super::{MINIMAL_SCENE, fixture_dir, run, stdout_json, write};
use serde_json::{Value, json};

fn scene_with_transitions(transitions: Value) -> Value {
    let mut scene: Value = serde_json::from_str(MINIMAL_SCENE).unwrap();
    scene["transitions"] = transitions;
    scene
}

#[test]
fn validate_zero_or_one_transition_keeps_clean_output() {
    let path = fixture_dir("clean-transitions").join("main.scene.json");
    let file = path.to_str().unwrap();
    for transitions in [json!([]), json!([{"kind":"fade"}])] {
        write(&path, &scene_with_transitions(transitions).to_string());
        let output = run(&["validate", "--json", file]);
        assert!(output.status.success());
        let value = stdout_json(&output);
        assert_eq!(value["ok"], true);
        assert!(value.get("warnings").is_none());
        let text = run(&["validate", file]);
        assert!(text.status.success());
        assert!(text.stderr.is_empty());
        assert!(String::from_utf8_lossy(&text.stdout).contains(": ok ("));
    }
}

#[test]
fn validate_extra_transitions_warn_once_with_or_without_asset_errors() {
    let path = fixture_dir("extra-transitions").join("main.scene.json");
    let file = path.to_str().unwrap();
    let mut scene = scene_with_transitions(json!([{}, {"kind":"slide_up"}, {}]));
    for missing_asset in [false, true] {
        if missing_asset {
            scene["root_entities"][0]["components"] = json!({
                "Transform": {},
                "SpriteRenderer": {"atlas":"missing.atlas.json", "frame":"idle"}
            });
        }
        write(&path, &scene.to_string());
        let output = run(&["validate", "--json", file]);
        assert_eq!(output.status.code(), Some(i32::from(missing_asset)));
        let value = stdout_json(&output);
        assert_eq!(value["ok"], !missing_asset);
        let warnings = value["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0]["code"], "IGNORED_TRANSITIONS");
        assert_eq!(warnings[0]["path"], "$.transitions[1]");
        assert_eq!(warnings[0]["file"], value["file"]);
        if missing_asset {
            assert!(!value["errors"].as_array().unwrap().is_empty());
        }
        let text = run(&["validate", file]);
        assert_eq!(text.status.code(), output.status.code());
        let stderr = String::from_utf8_lossy(&text.stderr);
        assert_eq!(stderr.matches("IGNORED_TRANSITIONS").count(), 1);
        assert!(stderr.contains("$.transitions[1] [IGNORED_TRANSITIONS] warning:"));
        assert_eq!(stderr.contains("asset error(s)"), missing_asset);
        assert_eq!(
            String::from_utf8_lossy(&text.stdout).contains(": ok ("),
            !missing_asset
        );
    }
}

#[test]
fn validate_invalid_later_duration_still_fails_semantics() {
    let path = fixture_dir("invalid-transition").join("main.scene.json");
    let file = path.to_str().unwrap();
    let scene = scene_with_transitions(json!([{}, {}, {"in_seconds":-1}]));
    write(&path, &scene.to_string());
    let output = run(&["validate", "--json", file]);
    assert_eq!(output.status.code(), Some(1));
    let value = stdout_json(&output);
    assert_eq!(value["ok"], false);
    assert_eq!(value["errors"][0]["code"], "INVALID_TRANSITION");
    assert_eq!(value["errors"][0]["path"], "$.transitions[2].in_seconds");
    assert!(value["warnings"].as_array().unwrap().is_empty());
    let text = run(&["validate", file]);
    assert_eq!(text.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&text.stderr);
    assert!(stderr.contains("INVALID_TRANSITION"));
    assert!(!stderr.contains("IGNORED_TRANSITIONS"));
}
