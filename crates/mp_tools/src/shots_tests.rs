use super::*;

#[test]
fn resolves_presets_safe_area_and_hide_ui() {
    let root = Path::new("/tmp/proj");
    let spec = r#"{
        "out_dir": "store/shots",
        "scene": "scenes/main.scene.json",
        "preset": "play-phone-1080x1920",
        "safe_area": [0, 48, 0, 24],
        "shots": [
            { "name": "hero", "tick": 10 },
            { "name": "feature", "preset": "play-feature-1024x500", "hide_ui": true }
        ]
    }"#;
    let shots = parse_shots_spec(spec, root).unwrap();
    assert_eq!(shots.len(), 2);
    assert_eq!((shots[0].width, shots[0].height), (Some(1080), Some(1920)));
    assert_eq!(shots[0].safe_area, Some([0.0, 48.0, 0.0, 24.0]));
    assert_eq!(shots[0].out_path, root.join("store/shots/hero.png"));
    assert!(!shots[0].hide_ui);
    assert_eq!((shots[1].width, shots[1].height), (Some(1024), Some(500)));
    assert!(shots[1].hide_ui);
}

#[test]
fn rejects_traversal_duplicates_unknown_fields_and_bad_bounds() {
    let root = Path::new("/tmp/proj");
    let dup = r#"{"out_dir":"o","scene":"s.json","preset":"play-feature-1024x500","shots":[{"name":"a"},{"name":"a"}]}"#;
    assert!(
        parse_shots_spec(dup, root)
            .unwrap_err()
            .contains("duplicate")
    );

    let trav = r#"{"out_dir":"../escape","scene":"s.json","preset":"play-feature-1024x500","shots":[{"name":"a"}]}"#;
    assert!(parse_shots_spec(trav, root).unwrap_err().contains("escape"));

    let abs = r#"{"out_dir":"o","scene":"/etc/passwd","preset":"play-feature-1024x500","shots":[{"name":"a"}]}"#;
    assert!(
        parse_shots_spec(abs, root)
            .unwrap_err()
            .contains("relative")
    );

    let unknown = r#"{"out_dir":"o","scene":"s.json","preset":"play-feature-1024x500","bogus":1,"shots":[{"name":"a"}]}"#;
    assert!(parse_shots_spec(unknown, root).is_err());

    let tick = r#"{"out_dir":"o","scene":"s.json","preset":"play-feature-1024x500","shots":[{"name":"a","tick":1000001}]}"#;
    assert!(
        parse_shots_spec(tick, root)
            .unwrap_err()
            .contains("maximum")
    );
}

#[test]
fn rejects_rooted_and_drive_prefixed_paths() {
    let root = Path::new("proj");
    for raw in [
        "/etc/passwd",
        "\\Windows\\System32",
        "C:\\foo\\scene.json",
        "C:foo",
    ] {
        let err = resolve_project_path(root, raw, "scene").unwrap_err();
        assert!(err.contains("relative"), "{raw}: {err}");
    }
    let err = resolve_project_path(root, "../escape.json", "scene").unwrap_err();
    assert!(err.contains("escape"), "{err}");
    assert!(resolve_project_path(root, "scenes/a.json", "scene").is_ok());
}

#[test]
fn omitted_size_defaults_to_none_for_scene_canvas_and_partial_fails() {
    let root = Path::new("/tmp/proj");
    let spec = r#"{
        "out_dir": "store/shots",
        "scene": "scenes/main.scene.json",
        "shots": [{ "name": "auto", "tick": 5 }]
    }"#;
    let shots = parse_shots_spec(spec, root).unwrap();
    assert_eq!(shots[0].width, None);
    assert_eq!(shots[0].height, None);

    let partial = r#"{
        "out_dir": "store/shots",
        "scene": "scenes/main.scene.json",
        "shots": [{ "name": "bad", "width": 640 }]
    }"#;
    assert!(parse_shots_spec(partial, root).is_err());

    let dot_scene = r#"{
        "out_dir": "store/shots",
        "scene": ".",
        "shots": [{ "name": "dot" }]
    }"#;
    let resolved = parse_shots_spec(dot_scene, root).unwrap();
    assert_eq!(resolved[0].scene, root.join("."));
    assert_eq!((resolved[0].width, resolved[0].height), (None, None));
}
