use super::*;

fn manifest(assets: &[&str], scene: &str) -> BundleManifest {
    BundleManifest {
        format: MANIFEST_FORMAT,
        project_id: "demo_1".to_owned(),
        scene: scene.to_owned(),
        seed: DEFAULT_SEED,
        scripting: false,
        script_entry: None,
        ads: false,
        billing: false,
        play_games: false,
        backend: WebBackend::Auto,
        max_ticks_per_frame: None,
        catch_up: false,
        assets: assets.iter().map(|asset| (*asset).to_owned()).collect(),
    }
}

#[test]
fn defaults_and_seed_flag_defaults_are_stable() {
    let options = WebOptions::default();
    assert_eq!(options.manifest_path, DEFAULT_MANIFEST_PATH);
    assert_eq!(options.canvas_id, DEFAULT_CANVAS_ID);
    assert_eq!(options.max_ticks_per_frame, 4);
    assert_eq!(options.max_assets, 1024);
    assert_eq!(options.max_total_asset_bytes, 64 * 1024 * 1024);
    assert_eq!(options.backend, WebBackend::Auto);
    let parsed: BundleManifest = serde_json::from_str(
        r#"{"format":1,"project_id":"demo_1","scene":"s.json","assets":["s.json"]}"#,
    )
    .unwrap();
    assert_eq!(parsed.seed, 42);
    assert_eq!(parsed.backend, WebBackend::Auto);
    assert!(!parsed.scripting && !parsed.ads && !parsed.billing && !parsed.play_games);
}

#[test]
fn manifest_backend_parses_explicit_values_and_rejects_unknown() {
    for (raw, expected) in [
        ("webgpu", WebBackend::WebGpu),
        ("webgl2", WebBackend::WebGl2),
        ("auto", WebBackend::Auto),
    ] {
        let json = format!(
            r#"{{"format":1,"project_id":"d","scene":"s.json","assets":["s.json"],"backend":"{raw}"}}"#
        );
        let parsed: BundleManifest = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.backend, expected);
        assert_eq!(expected.as_str(), raw);
    }
    let unknown =
        r#"{"format":1,"project_id":"d","scene":"s.json","assets":["s.json"],"backend":"vulkan"}"#;
    assert!(serde_json::from_str::<BundleManifest>(unknown).is_err());
}

#[test]
fn manifest_validation_rejects_conflicting_backends() {
    let mut options = WebOptions {
        backend: WebBackend::WebGpu,
        ..Default::default()
    };
    let mut manifest = manifest(&["s.json"], "s.json");
    manifest.backend = WebBackend::WebGl2;
    let error = manifest.validate(&options).unwrap_err();
    assert!(error.contains("backend conflict"), "{error}");
    manifest.backend = WebBackend::WebGpu;
    assert_eq!(manifest.validate(&options), Ok(()));
    options.backend = WebBackend::Auto;
    manifest.backend = WebBackend::WebGl2;
    assert_eq!(manifest.validate(&options), Ok(()));
}

#[test]
fn unknown_manifest_fields_are_rejected() {
    let json = r#"{"format":1,"project_id":"d","scene":"s.json","assets":["s.json"],"extra":true}"#;
    assert!(serde_json::from_str::<BundleManifest>(json).is_err());
}

#[test]
fn paths_reject_unsafe_forms() {
    for path in ["assets/a.rgba", "scenes/main.scene.json", "a-b_c.d/e"] {
        assert_eq!(validate_bundle_path(path), Ok(()), "{path}");
    }
    for path in [
        "", "/abs", "\\abs", "a\\b", "a/../b", "../x", "a/./b", "a//b", "a?", "a#b", "a\nb",
        "C:foo", "http://x",
    ] {
        assert!(validate_bundle_path(path).is_err(), "{path:?}");
    }
    let long = "a".repeat(MAX_BUNDLE_PATH_BYTES + 1);
    assert!(validate_bundle_path(&long).is_err());
}

#[test]
fn logical_asset_key_strips_gz_suffix() {
    assert_eq!(
        logical_asset_key("assets/textures/art.atlas.rgba.gz"),
        "assets/textures/art.atlas.rgba"
    );
    assert_eq!(
        logical_asset_key("scenes/main.scene.json"),
        "scenes/main.scene.json"
    );
}

#[test]
fn manifest_validation_rejects_bad_fields_and_flags() {
    let options = WebOptions::default();
    let good = manifest(&["assets/a.rgba", "s.json"], "s.json");
    assert_eq!(good.validate(&options), Ok(()));
    let mut bad = good.clone();
    bad.format = 2;
    assert!(bad.validate(&options).is_err());
    for project_id in ["", &"a".repeat(129), "bad id", "bad/id"] {
        let mut bad = good.clone();
        bad.project_id = project_id.to_owned();
        assert!(bad.validate(&options).is_err(), "{project_id:?}");
    }
    for flag in 0..3 {
        let mut bad = good.clone();
        match flag {
            0 => bad.ads = true,
            1 => bad.billing = true,
            _ => bad.play_games = true,
        }
        let error = bad.validate(&options).unwrap_err();
        assert!(error.contains("does not support"), "{error}");
    }
    let mut missing_entry = good.clone();
    missing_entry.scripting = true;
    assert!(missing_entry.validate(&options).is_err());

    let mut stray_entry = good.clone();
    stray_entry.script_entry = Some("scripts/main.luau".to_owned());
    assert!(stray_entry.validate(&options).is_err());

    let mut bad_prefix = manifest(&["s.json", "assets/main.luau"], "s.json");
    bad_prefix.scripting = true;
    bad_prefix.script_entry = Some("assets/main.luau".to_owned());
    assert!(bad_prefix.validate(&options).is_err());

    let mut unlisted = good.clone();
    unlisted.scripting = true;
    unlisted.script_entry = Some("scripts/main.luau".to_owned());
    assert!(unlisted.validate(&options).is_err());

    let mut valid_scripted = manifest(&["s.json", "scripts/main.luau"], "s.json");
    valid_scripted.scripting = true;
    valid_scripted.script_entry = Some("scripts/main.luau".to_owned());
    assert_eq!(valid_scripted.validate(&options), Ok(()));
    assert!(
        !serde_json::to_string(&good)
            .unwrap()
            .contains("script_entry")
    );
}

#[test]
fn manifest_validation_enforces_assets_and_caps() {
    let mut options = WebOptions::default();
    assert!(manifest(&[], "s.json").validate(&options).is_err());
    let duplicated = manifest(&["s.json", "s.json"], "s.json");
    assert!(duplicated.validate(&options).is_err());
    let missing_scene = manifest(&["assets/a.rgba"], "s.json");
    assert!(missing_scene.validate(&options).is_err());
    let unsafe_asset = manifest(&["../s.json", "s.json"], "s.json");
    assert!(unsafe_asset.validate(&options).is_err());
    options.max_assets = 1;
    assert!(
        manifest(&["assets/a.rgba", "s.json"], "s.json")
            .validate(&options)
            .is_err()
    );
    options.max_assets = 1024;
    options.max_total_asset_bytes = 3;
    assert!(manifest(&["s.json"], "s.json").validate(&options).is_err());
}

#[test]
fn manifest_validation_rejects_zero_max_ticks_per_frame() {
    let valid = manifest(&["s.json"], "s.json");
    let mut options = WebOptions {
        max_ticks_per_frame: 0,
        ..Default::default()
    };
    let error = valid.validate(&options).unwrap_err();
    assert!(error.contains("max_ticks_per_frame"), "{error}");
    options.max_ticks_per_frame = 1;
    assert_eq!(valid.validate(&options), Ok(()));

    let mut bad_manifest = valid.clone();
    bad_manifest.max_ticks_per_frame = Some(0);
    assert!(
        bad_manifest
            .validate(&options)
            .unwrap_err()
            .contains("max_ticks_per_frame")
    );
    bad_manifest.max_ticks_per_frame = Some(8);
    bad_manifest.catch_up = true;
    assert_eq!(bad_manifest.validate(&options), Ok(()));
}

#[test]
fn readme_starter_mp_web_json_validates() {
    let readme = include_str!("../README.md");
    let (_, after_label) = readme
        .split_once("`mp_web.json`:\n\n```json\n")
        .expect("README mp_web.json snippet");
    let (snippet, _) = after_label.split_once("\n```").expect("closing fence");
    let parsed: BundleManifest =
        serde_json::from_str(snippet).expect("README mp_web.json must deserialize");
    assert_eq!(parsed.validate(&WebOptions::default()), Ok(()));
}
