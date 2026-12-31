//! Pure host-side rules for `mp snap --matrix` layout, touch-target, banner, and WCAG audits.

use serde::Serialize;

/// Minimum touch dp constant.
pub const MIN_TOUCH_DP: f32 = 48.0;
/// Large text dp constant.
pub const LARGE_TEXT_DP: f32 = 18.0;
/// Wcag normal constant.
pub const WCAG_NORMAL: f32 = 4.5;
/// Wcag large constant.
pub const WCAG_LARGE: f32 = 3.0;
/// Banner height pixels constant.
pub const BANNER_HEIGHT_PX: u32 = 150;

#[derive(Clone, Copy, Debug, PartialEq)]
/// Matrix profile.
pub struct MatrixProfile {
    /// Name.
    pub name: &'static str,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Font scale mult.
    pub font_scale_mult: f32,
    /// Banner height in pixels.
    pub banner_height_px: u32,
}

/// Default profiles constant.
pub const DEFAULT_PROFILES: [MatrixProfile; 4] = [
    MatrixProfile {
        name: "phone_9_16",
        width: 1080,
        height: 1920,
        font_scale_mult: 1.0,
        banner_height_px: 0,
    },
    MatrixProfile {
        name: "phone_9_20",
        width: 1080,
        height: 2400,
        font_scale_mult: 1.0,
        banner_height_px: 0,
    },
    MatrixProfile {
        name: "phone_9_20_scale_112",
        width: 1080,
        height: 2400,
        font_scale_mult: 1.12,
        banner_height_px: 0,
    },
    MatrixProfile {
        name: "phone_9_20_banner_150",
        width: 1080,
        height: 2400,
        font_scale_mult: 1.0,
        banner_height_px: BANNER_HEIGHT_PX,
    },
];

/// Default landscape profiles (`16:9`, `20:9`, font scale `1.12`, and banner safe area).
pub const LANDSCAPE_PROFILES: [MatrixProfile; 4] = [
    MatrixProfile {
        name: "phone_16_9",
        width: 1920,
        height: 1080,
        font_scale_mult: 1.0,
        banner_height_px: 0,
    },
    MatrixProfile {
        name: "phone_20_9",
        width: 2400,
        height: 1080,
        font_scale_mult: 1.0,
        banner_height_px: 0,
    },
    MatrixProfile {
        name: "phone_20_9_scale_112",
        width: 2400,
        height: 1080,
        font_scale_mult: 1.12,
        banner_height_px: 0,
    },
    MatrixProfile {
        name: "phone_20_9_banner_150",
        width: 2400,
        height: 1080,
        font_scale_mult: 1.0,
        banner_height_px: BANNER_HEIGHT_PX,
    },
];

/// Desktop landscape canvas profile audited when `ui.target = "desktop"`.
pub const DESKTOP_PROFILES: [MatrixProfile; 1] = [MatrixProfile {
    name: "desktop_16_9",
    width: 1920,
    height: 1080,
    font_scale_mult: 1.0,
    banner_height_px: 0,
}];

const LANDSCAPE_POLICY_PROFILES: [MatrixProfile; 3] = [
    LANDSCAPE_PROFILES[0],
    LANDSCAPE_PROFILES[1],
    LANDSCAPE_PROFILES[2],
];

/// Resolved matrix audit policy for a project and optional CLI selector.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MatrixPolicy {
    /// Profiles audited for the resolved target and orientation.
    pub profiles: &'static [MatrixProfile],
    /// Minimum interactive touch target size in dp.
    pub min_touch_dp: f32,
}

/// Resolve matrix audit profiles and touch threshold from manifest UI settings.
///
/// Defaults preserve the mobile thresholds (`48dp`). `selector` comes from the
/// internal CLI `--matrix-profile` override; `desktop` is reserved and wins
/// over the manifest target. Desktop audits use landscape canvas profiles
/// without phone banners.
pub fn matrix_policy(
    orientation: &str,
    ui: &crate::manifest::UiSection,
    selector: Option<&str>,
) -> Result<MatrixPolicy, String> {
    let mut target: &str = match ui.target.as_deref() {
        None | Some("mobile") => "mobile",
        Some("desktop") => "desktop",
        Some(other) => {
            return Err(format!(
                "invalid ui.target `{other}`; expected `mobile` or `desktop`"
            ));
        }
    };
    if let Some(selected) = selector {
        match selected {
            "desktop" | "mobile" => target = selected,
            other => {
                return Err(format!(
                    "invalid --matrix-profile selector `{other}`; expected `mobile` or `desktop`"
                ));
            }
        }
    }
    let min_touch_dp = match ui.min_touch_dp {
        Some(value) if !value.is_finite() || value < 0.0 => {
            return Err(format!(
                "ui.min_touch_dp must be finite and non-negative, got {value}"
            ));
        }
        Some(value) => value,
        None => MIN_TOUCH_DP,
    };
    let profiles: &'static [MatrixProfile] = if target == "desktop" {
        &DESKTOP_PROFILES
    } else if orientation == "landscape" {
        &LANDSCAPE_POLICY_PROFILES
    } else {
        &DEFAULT_PROFILES
    };
    Ok(MatrixPolicy {
        profiles,
        min_touch_dp,
    })
}

/// Select the matrix audit profiles for the given manifest orientation.
pub fn profiles_for_orientation(orientation: &str) -> &'static [MatrixProfile; 4] {
    if orientation == "landscape" {
        &LANDSCAPE_PROFILES
    } else {
        &DEFAULT_PROFILES
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
/// Matrix violation.
pub struct MatrixViolation {
    /// Kind.
    pub kind: &'static str,
    /// Target.
    pub target: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    /// Other.
    pub other: Option<String>,
    /// Detail.
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
/// Matrix profile report.
pub struct MatrixProfileReport {
    /// Profile.
    pub profile: &'static str,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Font scale mult.
    pub font_scale_mult: f32,
    /// Banner height in pixels.
    pub banner_height_px: u32,
    /// Widget count.
    pub widget_count: usize,
    /// Violation count.
    pub violation_count: usize,
    /// Violations.
    pub violations: Vec<MatrixViolation>,
}

#[derive(Clone, Debug)]
/// Widget audit input.
pub struct WidgetAuditInput {
    /// Target.
    pub target: String,
    /// Rectangle.
    pub rect: [f32; 4],
    /// Whether truncated is enabled.
    pub truncated: bool,
    /// Whether overflowed is enabled.
    pub overflowed: bool,
    /// Whether out of bounds is enabled.
    pub out_of_bounds: bool,
    /// Whether interactive is enabled.
    pub interactive: bool,
    /// Whether container is enabled.
    pub container: bool,
    /// Whether disabled is enabled.
    pub disabled: bool,
    /// Has label.
    pub has_label: bool,
    /// Font in pixels.
    pub font_px: f32,
    /// Surface srgb.
    pub surface_srgb: [f32; 4],
    /// Text srgb.
    pub text_srgb: [f32; 4],
    /// Background srgb.
    pub bg_srgb: [f32; 4],
}

#[derive(Clone, Debug)]
/// Text audit input.
pub struct TextAuditInput {
    /// Target.
    pub target: String,
    /// Rectangle.
    pub rect: Option<[f32; 4]>,
    /// Font in pixels.
    pub font_px: f32,
    /// Text srgb.
    pub text_srgb: [f32; 4],
    /// Background srgb.
    pub bg_srgb: [f32; 4],
}

/// Evaluate all 6 matrix violation kinds for one profile.
pub fn collect_matrix_violations(
    widgets: &[WidgetAuditInput],
    texts: &[TextAuditInput],
    canvas_f: [f32; 2],
    profile: MatrixProfile,
    canvas_to_phys: f32,
    banner_canvas_h: f32,
) -> Vec<MatrixViolation> {
    collect_matrix_violations_with_threshold(
        widgets,
        texts,
        canvas_f,
        profile,
        canvas_to_phys,
        banner_canvas_h,
        MIN_TOUCH_DP,
    )
}

/// Evaluate all 6 matrix violation kinds for one profile with an explicit
/// minimum interactive touch-target threshold in dp.
pub fn collect_matrix_violations_with_threshold(
    widgets: &[WidgetAuditInput],
    texts: &[TextAuditInput],
    canvas_f: [f32; 2],
    profile: MatrixProfile,
    canvas_to_phys: f32,
    banner_canvas_h: f32,
    min_touch_dp: f32,
) -> Vec<MatrixViolation> {
    let mut out = Vec::new();
    let px_per_dp = profile.width.min(profile.height) as f32 / 360.0;
    let banner_top = canvas_f[1] - banner_canvas_h;
    let threshold_text = min_touch_dp.to_string();
    let mut leaf_boxes: Vec<(&str, [f32; 4])> = Vec::new();

    for w in widgets {
        if w.truncated || w.overflowed {
            out.push(violation(
                "clipped",
                w.target.clone(),
                None,
                format!("truncated={} overflowed={}", w.truncated, w.overflowed),
            ));
        }
        if w.out_of_bounds {
            out.push(violation(
                "offscreen",
                w.target.clone(),
                None,
                format!("rect={:?} outside canvas={canvas_f:?}", w.rect),
            ));
        }
        if profile.banner_height_px > 0 && w.rect[1] + w.rect[3] > banner_top + 0.5 {
            out.push(violation(
                "banner_collision",
                w.target.clone(),
                None,
                format!(
                    "bottom={:.1} crosses banner_top={:.1}",
                    w.rect[1] + w.rect[3],
                    banner_top
                ),
            ));
        }
        if w.interactive {
            let w_dp = w.rect[2] * canvas_to_phys / px_per_dp;
            let h_dp = w.rect[3] * canvas_to_phys / px_per_dp;
            if w_dp < min_touch_dp - 1e-4 || h_dp < min_touch_dp - 1e-4 {
                out.push(violation(
                    "touch_target_too_small",
                    w.target.clone(),
                    None,
                    format!("{w_dp:.1}x{h_dp:.1}dp < {threshold_text}dp"),
                ));
            }
        }
        if !w.disabled && w.has_label {
            let font_dp = w.font_px * canvas_to_phys / px_per_dp;
            let bg = composite_over(w.surface_srgb, w.bg_srgb);
            let fg = composite_over(w.text_srgb, bg);
            check_contrast(&mut out, w.target.clone(), fg, bg, font_dp);
        }
        if !w.container {
            leaf_boxes.push((&w.target, w.rect));
        }
    }

    for t in texts {
        if profile.banner_height_px > 0
            && let Some(rect) = t.rect
            && rect[1] + rect[3] > banner_top + 0.5
        {
            out.push(violation(
                "banner_collision",
                t.target.clone(),
                None,
                format!(
                    "bottom={:.1} crosses banner_top={:.1}",
                    rect[1] + rect[3],
                    banner_top
                ),
            ));
        }
        let font_dp = t.font_px * canvas_to_phys / px_per_dp;
        let bg = composite_over(t.bg_srgb, [0.0, 0.0, 0.0, 1.0]);
        let fg = composite_over(t.text_srgb, bg);
        check_contrast(&mut out, t.target.clone(), fg, bg, font_dp);
    }

    for i in 0..leaf_boxes.len() {
        for j in (i + 1)..leaf_boxes.len() {
            if rects_overlap_area(leaf_boxes[i].1, leaf_boxes[j].1) > 1.0 {
                out.push(violation(
                    "overlap",
                    leaf_boxes[i].0.to_owned(),
                    Some(leaf_boxes[j].0.to_owned()),
                    format!(
                        "overlap between {:?} and {:?}",
                        leaf_boxes[i].1, leaf_boxes[j].1
                    ),
                ));
            }
        }
    }
    out
}

fn violation(
    kind: &'static str,
    target: String,
    other: Option<String>,
    detail: String,
) -> MatrixViolation {
    MatrixViolation {
        kind,
        target,
        other,
        detail,
    }
}

fn check_contrast(
    out: &mut Vec<MatrixViolation>,
    target: String,
    fg: [f32; 4],
    bg: [f32; 4],
    font_dp: f32,
) {
    let ratio = contrast_ratio(fg, bg);
    let min = if font_dp >= LARGE_TEXT_DP {
        WCAG_LARGE
    } else {
        WCAG_NORMAL
    };
    if ratio < min {
        out.push(violation(
            "low_contrast_wcag",
            target,
            None,
            format!("contrast {ratio:.2}:1 < {min:.1}:1 ({font_dp:.1}dp)"),
        ));
    }
}

/// Alpha-composite sRGB `src` over sRGB `dst`.
pub fn composite_over(src: [f32; 4], dst: [f32; 4]) -> [f32; 4] {
    let sa = src[3].clamp(0.0, 1.0);
    let da = dst[3].clamp(0.0, 1.0);
    let out_a = sa + da * (1.0 - sa);
    if out_a <= f32::EPSILON {
        return [0.0, 0.0, 0.0, 0.0];
    }
    let ch = |s: f32, d: f32| ((s * sa + d * da * (1.0 - sa)) / out_a).clamp(0.0, 1.0);
    [
        ch(src[0], dst[0]),
        ch(src[1], dst[1]),
        ch(src[2], dst[2]),
        out_a,
    ]
}

/// Relative luminance.
pub fn relative_luminance(srgb: [f32; 4]) -> f32 {
    let lin = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(srgb[0]) + 0.7152 * lin(srgb[1]) + 0.0722 * lin(srgb[2])
}

/// Contrast ratio.
pub fn contrast_ratio(a: [f32; 4], b: [f32; 4]) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

fn rects_overlap_area(a: [f32; 4], b: [f32; 4]) -> f32 {
    let x = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let y = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    if x > 0.0 && y > 0.0 { x * y } else { 0.0 }
}

#[cfg(test)]
#[path = "snap_matrix/tests.rs"]
mod tests;
