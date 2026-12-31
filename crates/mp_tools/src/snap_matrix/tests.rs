use super::*;

#[test]
fn touch_target_144px_passes_and_143px_fails_at_1080_width() {
    let make = |w: f32| WidgetAuditInput {
        target: "btn".into(),
        rect: [0.0, 0.0, w, 144.0],
        truncated: false,
        overflowed: false,
        out_of_bounds: false,
        interactive: true,
        container: false,
        disabled: false,
        has_label: false,
        font_px: 28.0,
        surface_srgb: [0.1, 0.1, 0.1, 1.0],
        text_srgb: [1.0, 1.0, 1.0, 1.0],
        bg_srgb: [0.0, 0.0, 0.0, 1.0],
    };
    let v_ok = collect_matrix_violations(
        &[make(144.0)],
        &[],
        [1080.0, 2400.0],
        DEFAULT_PROFILES[1],
        1.0,
        0.0,
    );
    assert!(v_ok.is_empty(), "{v_ok:?}");
    let v_bad = collect_matrix_violations(
        &[make(143.0)],
        &[],
        [1080.0, 2400.0],
        DEFAULT_PROFILES[1],
        1.0,
        0.0,
    );
    assert!(v_bad.iter().any(|v| v.kind == "touch_target_too_small"));
}

#[test]
fn translucent_surface_wcag_and_banner_collision() {
    let resolved = composite_over([0.0, 0.0, 0.0, 0.5], [1.0, 1.0, 1.0, 1.0]);
    let ratio = contrast_ratio([1.0, 1.0, 1.0, 1.0], resolved);
    assert!(ratio > 3.5 && ratio < 4.5, "got {ratio}");
    let text = TextAuditInput {
        target: "footer".into(),
        rect: Some([20.0, 2240.0, 200.0, 40.0]),
        font_px: 28.0,
        text_srgb: [1.0, 1.0, 1.0, 1.0],
        bg_srgb: [0.0, 0.0, 0.0, 1.0],
    };
    let v = collect_matrix_violations(
        &[],
        &[text],
        [1080.0, 2400.0],
        DEFAULT_PROFILES[3],
        1.0,
        150.0,
    );
    assert!(
        v.iter()
            .any(|x| x.kind == "banner_collision" && x.target == "footer")
    );
}

#[test]
fn landscape_profiles_use_short_edge_for_dp_density() {
    assert_eq!(profiles_for_orientation("landscape")[0].name, "phone_16_9");
    assert_eq!(profiles_for_orientation("portrait")[0].name, "phone_9_16");
    let button = WidgetAuditInput {
        target: "play".into(),
        rect: [20.0, 20.0, 160.0, 110.0],
        truncated: false,
        overflowed: false,
        out_of_bounds: false,
        interactive: true,
        container: false,
        disabled: false,
        has_label: true,
        font_px: 20.0,
        surface_srgb: [0.1, 0.1, 0.1, 1.0],
        text_srgb: [1.0, 1.0, 1.0, 1.0],
        bg_srgb: [0.0, 0.0, 0.0, 1.0],
    };
    let violations = collect_matrix_violations(
        &[button],
        &[],
        [1280.0, 720.0],
        LANDSCAPE_PROFILES[0],
        1.5,
        0.0,
    );
    assert!(violations.is_empty(), "{violations:?}");
}

#[test]
fn panel_container_wrapping_children_emits_zero_overlap_violations() {
    let base =
        |target: &str, rect: [f32; 4], container: bool, interactive: bool| WidgetAuditInput {
            target: target.into(),
            rect,
            truncated: false,
            overflowed: false,
            out_of_bounds: false,
            interactive,
            container,
            disabled: false,
            has_label: false,
            font_px: 24.0,
            surface_srgb: [0.1, 0.1, 0.1, 1.0],
            text_srgb: [1.0, 1.0, 1.0, 1.0],
            bg_srgb: [0.0, 0.0, 0.0, 1.0],
        };
    let widgets = [
        base("hud_row_panel", [16.0, 16.0, 800.0, 160.0], true, false),
        base("hp_bar", [32.0, 32.0, 300.0, 40.0], false, false),
        base("btn_pause", [640.0, 24.0, 160.0, 144.0], false, true),
    ];
    let violations = collect_matrix_violations(
        &widgets,
        &[],
        [1080.0, 2400.0],
        DEFAULT_PROFILES[1],
        1.0,
        0.0,
    );
    assert!(
        !violations.iter().any(|v| v.kind == "overlap"),
        "container panel must not trigger overlap with children: {violations:?}"
    );
}

#[test]
fn overlapping_sibling_buttons_still_trigger_overlap() {
    let btn = |target: &str, rect: [f32; 4]| WidgetAuditInput {
        target: target.into(),
        rect,
        truncated: false,
        overflowed: false,
        out_of_bounds: false,
        interactive: true,
        container: false,
        disabled: false,
        has_label: false,
        font_px: 24.0,
        surface_srgb: [0.1, 0.1, 0.1, 1.0],
        text_srgb: [1.0, 1.0, 1.0, 1.0],
        bg_srgb: [0.0, 0.0, 0.0, 1.0],
    };
    let widgets = [
        btn("btn_a", [20.0, 20.0, 200.0, 160.0]),
        btn("btn_b", [100.0, 60.0, 200.0, 160.0]),
    ];
    let violations = collect_matrix_violations(
        &widgets,
        &[],
        [1080.0, 2400.0],
        DEFAULT_PROFILES[1],
        1.0,
        0.0,
    );
    assert!(
        violations.iter().any(|v| v.kind == "overlap"
            && v.target == "btn_a"
            && v.other.as_deref() == Some("btn_b")),
        "overlapping sibling buttons must trigger overlap: {violations:?}"
    );
}

fn ui_section(target: Option<&str>, min_touch_dp: Option<f32>) -> crate::manifest::UiSection {
    crate::manifest::UiSection {
        target: target.map(str::to_owned),
        min_touch_dp,
    }
}

#[test]
fn matrix_policy_defaults_preserve_mobile_thresholds_and_landscape_skips_banners() {
    let portrait = matrix_policy("portrait", &ui_section(None, None), None).unwrap();
    assert_eq!(portrait.profiles.len(), 4);
    assert_eq!(
        portrait
            .profiles
            .iter()
            .map(|profile| profile.name)
            .collect::<Vec<_>>(),
        [
            "phone_9_16",
            "phone_9_20",
            "phone_9_20_scale_112",
            "phone_9_20_banner_150",
        ]
    );
    assert_eq!(portrait.min_touch_dp, MIN_TOUCH_DP);

    let landscape = matrix_policy("landscape", &ui_section(None, None), None).unwrap();
    assert_eq!(
        landscape
            .profiles
            .iter()
            .map(|profile| profile.name)
            .collect::<Vec<_>>(),
        ["phone_16_9", "phone_20_9", "phone_20_9_scale_112"]
    );
    assert!(
        landscape
            .profiles
            .iter()
            .all(|profile| profile.banner_height_px == 0),
        "landscape policy must skip banner profiles: {:?}",
        landscape.profiles
    );
    assert_eq!(landscape.min_touch_dp, MIN_TOUCH_DP);
}

#[test]
fn matrix_policy_desktop_selector_and_manifest_target_select_desktop_profile() {
    let selected = matrix_policy("portrait", &ui_section(None, None), Some("desktop")).unwrap();
    assert_eq!(selected.profiles.len(), 1);
    assert_eq!(selected.profiles[0].name, "desktop_16_9");
    assert_eq!(selected.profiles[0].width, 1920);
    assert_eq!(selected.profiles[0].height, 1080);
    assert_eq!(selected.profiles[0].banner_height_px, 0);
    assert_eq!(selected.min_touch_dp, MIN_TOUCH_DP);

    let manifest_desktop =
        matrix_policy("landscape", &ui_section(Some("desktop"), None), None).unwrap();
    assert_eq!(manifest_desktop.profiles.len(), 1);
    assert_eq!(manifest_desktop.profiles[0].name, "desktop_16_9");

    let mobile_override = matrix_policy(
        "portrait",
        &ui_section(Some("desktop"), None),
        Some("mobile"),
    )
    .unwrap();
    assert_eq!(mobile_override.profiles.len(), 4);
    assert_eq!(mobile_override.profiles[0].name, "phone_9_16");
}

#[test]
fn matrix_policy_honors_custom_touch_threshold_and_rejects_invalid_settings() {
    let default_ui =
        matrix_policy("portrait", &crate::manifest::UiSection::default(), None).unwrap();
    assert_eq!(default_ui.min_touch_dp, MIN_TOUCH_DP);

    let custom = matrix_policy("portrait", &ui_section(None, Some(60.0)), None).unwrap();
    assert_eq!(custom.min_touch_dp, 60.0);

    let invalid_target =
        matrix_policy("portrait", &ui_section(Some("tablet"), None), None).unwrap_err();
    assert!(invalid_target.contains("ui.target"), "{invalid_target}");

    let invalid_selector =
        matrix_policy("portrait", &ui_section(None, None), Some("tablet")).unwrap_err();
    assert!(
        invalid_selector.contains("--matrix-profile"),
        "{invalid_selector}"
    );

    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -1.0] {
        let error = matrix_policy("portrait", &ui_section(None, Some(bad)), None).unwrap_err();
        assert!(error.contains("min_touch_dp"), "{error}");
    }
}
