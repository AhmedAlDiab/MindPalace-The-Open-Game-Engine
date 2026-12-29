//! CLI wrapper for `mp snap --matrix` (forwards compiled runners or runs embedded).

use std::path::Path;

use mp_platform::SafeAreaInsets;
use mp_runtime::GameApp;
use mp_runtime::ui::{WidgetKind, prepare_ui, styled_ui_for, ui_diagnostics_for};
use mp_runtime::viewport::{canvas_to_physical_scale, physical_to_canvas_scale};
use mp_tools::snap_matrix::{
    MatrixProfile, MatrixProfileReport, TextAuditInput, WidgetAuditInput,
    collect_matrix_violations, profiles_for_orientation,
};
use serde_json::json;

use crate::{CliError, EXIT_VALIDATION, print_json, print_json_verbose};

/// Entry point for `mp snap --scene FILE --matrix`.
pub fn run_matrix(
    scene_path: &Path,
    tick: u64,
    seed: Option<u64>,
    date: Option<&str>,
    verbose: bool,
    json_output: bool,
) -> Result<u8, CliError> {
    let resolved;
    let scene_path = if scene_path.is_dir() {
        resolved = crate::project::resolve_scene(scene_path)?;
        resolved.as_path()
    } else {
        scene_path
    };
    if let Some((root, package)) = crate::project::compiled_runner(scene_path) {
        let mut args = vec![
            "--scene".to_owned(),
            crate::absolute_path(scene_path)?.display().to_string(),
            "--tick".to_owned(),
            tick.to_string(),
            "--matrix".to_owned(),
        ];
        if let Some(seed) = seed {
            args.extend(["--seed".to_owned(), seed.to_string()]);
        }
        if let Some(date) = date {
            args.extend(["--date".to_owned(), date.to_owned()]);
        }
        if json_output {
            args.push("--json".to_owned());
        }
        if verbose {
            args.push("--verbose".to_owned());
        }
        return crate::run_compiled(&root, &package, "snap", args);
    }

    let orientation = crate::manifest::Manifest::for_input(scene_path)
        .map(|m| m.game.orientation)
        .unwrap_or_else(|_| "portrait".to_owned());
    let profiles = profiles_for_orientation(&orientation);
    let mut app = crate::load_snap_app(scene_path, tick, seed, date)?;
    let base_safe_area = app.safe_area();
    let canvas = (
        app.scene().canvas.width.max(1),
        app.scene().canvas.height.max(1),
    );
    let mut reports = Vec::with_capacity(profiles.len());
    let mut total_violations = 0usize;
    for &profile in profiles {
        let report = evaluate_profile(&mut app, canvas, base_safe_area, profile);
        total_violations += report.violation_count;
        reports.push(report);
    }
    app.set_safe_area(base_safe_area);
    let ok = total_violations == 0;
    if json_output {
        let value = json!({
            "ok": ok,
            "scene": scene_path.display().to_string(),
            "tick": app.tick(),
            "canvas": [canvas.0, canvas.1],
            "profile_count": reports.len(),
            "violation_count": total_violations,
            "profiles": reports,
        });
        if verbose {
            print_json_verbose(&value);
        } else {
            print_json(&value);
        }
    } else {
        println!(
            "matrix {}: {} profile(s), {} violation(s)",
            scene_path.display(),
            reports.len(),
            total_violations
        );
        for r in &reports {
            println!(
                "  {} ({}x{}): {}",
                r.profile, r.width, r.height, r.violation_count
            );
            for v in &r.violations {
                println!("    - [{}] {}: {}", v.kind, v.target, v.detail);
            }
        }
    }
    Ok(if ok { 0 } else { EXIT_VALIDATION })
}

fn evaluate_profile(
    app: &mut GameApp,
    canvas: (u32, u32),
    base_safe_area: SafeAreaInsets,
    profile: MatrixProfile,
) -> MatrixProfileReport {
    let canvas_f = [canvas.0 as f32, canvas.1 as f32];
    let surface = [profile.width, profile.height];
    let banner_canvas_h =
        profile.banner_height_px as f32 * physical_to_canvas_scale(surface, canvas_f);
    let mut safe_area = base_safe_area;
    safe_area.bottom = safe_area
        .bottom
        .saturating_add(banner_canvas_h.ceil() as u32);
    app.set_safe_area(safe_area);

    let Some((mut tree, mut theme, font)) = styled_ui_for(app) else {
        app.set_safe_area(base_safe_area);
        return MatrixProfileReport {
            profile: profile.name,
            width: profile.width,
            height: profile.height,
            font_scale_mult: profile.font_scale_mult,
            banner_height_px: profile.banner_height_px,
            widget_count: 0,
            violation_count: 0,
            violations: Vec::new(),
        };
    };
    theme.font_scale *= profile.font_scale_mult;
    prepare_ui(&mut tree, app, canvas);
    let diag = ui_diagnostics_for(&tree, &theme, font, canvas_f);
    let c2p = canvas_to_physical_scale(surface, canvas_f);
    let widgets: Vec<WidgetAuditInput> = diag
        .widgets
        .iter()
        .filter_map(|w| {
            let slot = tree.widgets().slot(w.widget)?;
            if tree.node_hidden(slot.node)
                || tree.inside_closed_modal(slot.node)
                || (slot.kind == WidgetKind::Modal && !tree.widgets().modal_is_open(w.widget))
            {
                return None;
            }
            let target = w
                .name
                .clone()
                .unwrap_or_else(|| format!("{}#{}", w.kind, w.widget));
            Some(WidgetAuditInput {
                target,
                rect: w.rect,
                truncated: w.truncated,
                overflowed: w.overflowed,
                out_of_bounds: w.out_of_bounds,
                interactive: matches!(
                    slot.kind,
                    WidgetKind::Button | WidgetKind::Toggle | WidgetKind::Slider
                ),
                container: matches!(
                    slot.kind,
                    WidgetKind::Modal | WidgetKind::ScrollContainer | WidgetKind::Panel
                ),
                disabled: slot.disabled,
                has_label: !slot.label.is_empty(),
                font_px: theme.font_size * theme.font_scale,
                surface_srgb: theme.surface,
                text_srgb: theme.text,
                bg_srgb: theme.bg,
            })
        })
        .collect();
    let texts: Vec<TextAuditInput> = tree
        .widgets()
        .texts()
        .iter()
        .enumerate()
        .filter(|(_, t)| {
            !tree.node_hidden(t.node)
                && !tree.inside_closed_modal(t.node)
                && !tree.pin_state(t.node).0
        })
        .map(|(idx, t)| {
            let target = tree
                .widgets()
                .name_for_node(t.node)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("text#{idx}"));
            let rect = tree
                .effective_rect(t.node)
                .map(|r| [r.x, r.y, r.width, r.height]);
            let size = tree.widgets().text_size(t.node).unwrap_or(theme.font_size);
            TextAuditInput {
                target,
                rect,
                font_px: size * theme.font_scale,
                text_srgb: theme.text,
                bg_srgb: theme.bg,
            }
        })
        .collect();
    let violations =
        collect_matrix_violations(&widgets, &texts, canvas_f, profile, c2p, banner_canvas_h);
    app.set_safe_area(base_safe_area);
    MatrixProfileReport {
        profile: profile.name,
        width: profile.width,
        height: profile.height,
        font_scale_mult: profile.font_scale_mult,
        banner_height_px: profile.banner_height_px,
        widget_count: diag.widgets.len(),
        violation_count: violations.len(),
        violations,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_tall_panel_does_not_trigger_out_of_bounds() {
        let scene: mp_schema::Scene = serde_json::from_str(
            r#"{
                "version": 1,
                "name": "panels",
                "canvas": { "width": 320, "height": 240 },
                "root_entities": [],
                "ui": {
                    "root": {
                        "type": "stack",
                        "children": [
                            { "type": "stack", "name": "panel_a", "fill": [0.2, 0.2, 0.2, 1.0], "height": 120 },
                            { "type": "stack", "name": "panel_b", "fill": [0.3, 0.2, 0.2, 1.0], "height": 500 }
                        ]
                    }
                }
            }"#,
        )
        .unwrap();
        let mut app = GameApp::from_scene(scene, 1).unwrap();
        app.ui_set_visible("panel_b", false);
        let profile = MatrixProfile {
            name: "test",
            width: 320,
            height: 240,
            font_scale_mult: 1.0,
            banner_height_px: 0,
        };
        let report = evaluate_profile(&mut app, (320, 240), SafeAreaInsets::ZERO, profile);
        assert!(
            !report.violations.iter().any(|v| v.kind == "out_of_bounds"),
            "hidden panel should not report out_of_bounds: {:?}",
            report.violations
        );
    }
}
