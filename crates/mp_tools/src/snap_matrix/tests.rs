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
