//! CLI wrapper for `mp snap --matrix` (forwards compiled runners or runs embedded).

use std::path::Path;

use mp_platform::SafeAreaInsets;
use mp_runtime::GameApp;
use mp_runtime::ui::{
    UiTree, WidgetKind, prepare_ui, styled_ui_for, ui_diagnostics_for, ui_style_for,
};
use mp_runtime::viewport::{canvas_to_physical_scale, physical_to_canvas_scale};
use mp_tools::snap_matrix::{
    MatrixProfile, MatrixProfileReport, TextAuditInput, WidgetAuditInput,
    collect_matrix_violations_with_threshold, matrix_policy,
};
use serde_json::json;

use crate::{CliError, EXIT_VALIDATION, print_json, print_json_verbose};

/// Options for `mp snap --scene FILE --matrix`.
pub(crate) struct MatrixOptions<'a> {
    pub(crate) scene_path: &'a Path,
    pub(crate) tick: u64,
    pub(crate) input: Option<&'a Path>,
    pub(crate) seed: Option<u64>,
    pub(crate) date: Option<&'a str>,
    pub(crate) matrix_profile: Option<&'a str>,
    pub(crate) cargo_profile: Option<&'a str>,
    pub(crate) no_build: bool,
    pub(crate) no_audio: bool,
    pub(crate) verbose: bool,
    pub(crate) json_output: bool,
}

/// Entry point for `mp snap --scene FILE --matrix`.
pub(crate) fn run_matrix(opts: MatrixOptions<'_>) -> Result<u8, CliError> {
    let resolved;
    let scene_path = if opts.scene_path.is_dir() {
        resolved = crate::project::resolve_scene(opts.scene_path)?;
        resolved.as_path()
    } else {
        opts.scene_path
    };
    if let Some((root, package)) = crate::project::compiled_runner(scene_path) {
        let mut args = vec![
            "--scene".to_owned(),
            crate::absolute_path(scene_path)?.display().to_string(),
            "--tick".to_owned(),
            opts.tick.to_string(),
            "--matrix".to_owned(),
        ];
        if let Some(input) = opts.input {
            args.extend([
                "--input".to_owned(),
                crate::absolute_path(input)?.display().to_string(),
            ]);
        }
        if let Some(seed) = opts.seed {
            args.extend(["--seed".to_owned(), seed.to_string()]);
        }
        if let Some(date) = opts.date {
            args.extend(["--date".to_owned(), date.to_owned()]);
        }
        if let Some(matrix_profile) = opts.matrix_profile {
            args.extend(["--matrix-profile".to_owned(), matrix_profile.to_owned()]);
        }
        if opts.json_output {
            args.push("--json".to_owned());
        }
        if opts.verbose {
            args.push("--verbose".to_owned());
        }
        if opts.no_build {
            return crate::run_compiled_no_build_with_profile(
                &root,
                &package,
                "snap",
                args,
                opts.cargo_profile,
            );
        }
        return crate::run_compiled_with_options(
            &root,
            &package,
            "snap",
            args,
            opts.cargo_profile,
            opts.no_audio,
        );
    }

    if opts.tick > mp_runtime::MAX_SIM_TICKS {
        return Err(CliError::validation(format!(
            "--tick {} exceeds maximum of {} ticks",
            opts.tick,
            mp_runtime::MAX_SIM_TICKS
        )));
    }
    let manifest = crate::manifest::Manifest::for_input(scene_path)?;
    let policy = matrix_policy(
        &manifest.game.orientation,
        &manifest.ui,
        opts.matrix_profile,
    )
    .map_err(CliError::validation)?;
    let (mut app, script) = crate::diagnostic::load_run(&crate::diagnostic::RunOptions {
        scene_path: scene_path.to_path_buf(),
        seed: opts.seed,
        input: opts.input.map(Path::to_path_buf),
        date: opts.date.map(str::to_owned),
    })?;
    let mut live_ui = if let Some(script) = script {
        mp_runtime::replay::run_replay_with_ui(&mut app, Some(script), opts.tick)
    } else {
        if opts.tick == 0 {
            app.prepare_initial_frame();
        } else {
            app.run_ticks(opts.tick);
        }
        None
    };
    let base_safe_area = app.safe_area();
    let canvas = (
        app.scene().canvas.width.max(1),
        app.scene().canvas.height.max(1),
    );
    let mut reports = Vec::with_capacity(policy.profiles.len());
    let mut total_violations = 0usize;
    for &profile in policy.profiles {
        let report = evaluate_profile(
            &mut app,
            &mut live_ui,
            canvas,
            base_safe_area,
            profile,
            policy.min_touch_dp,
        );
        total_violations += report.violation_count;
        reports.push(report);
    }
    app.set_safe_area(base_safe_area);
    let ok = total_violations == 0;
    if opts.json_output {
        let mut value = json!({
            "ok": ok,
            "scene": scene_path.display().to_string(),
            "tick": app.tick(),
            "canvas": [canvas.0, canvas.1],
            "profile_count": reports.len(),
            "violation_count": total_violations,
            "profiles": reports,
        });
        if !ok {
            value["exit_code"] = json!(EXIT_VALIDATION);
            value["error"] = json!(format!(
                "matrix audit found {total_violations} violation(s)"
            ));
        }
        if opts.verbose {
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
    live_ui: &mut Option<UiTree>,
    canvas: (u32, u32),
    base_safe_area: SafeAreaInsets,
    profile: MatrixProfile,
    min_touch_dp: f32,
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

    let mut owned = None;
    if live_ui.is_none() {
        match styled_ui_for(app) {
            Some((tree, _, _)) => owned = Some(tree),
            None => {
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
            }
        }
    }
    let (mut theme, font) = ui_style_for(app);
    theme.font_scale *= profile.font_scale_mult;
    let tree = match live_ui.as_mut() {
        Some(tree) => tree,
        None => owned.as_mut().expect("tree built when live UI is absent"),
    };
    prepare_ui(tree, app, canvas);
    let diag = ui_diagnostics_for(tree, &theme, font, canvas_f);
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
    let violations = collect_matrix_violations_with_threshold(
        &widgets,
        &texts,
        canvas_f,
        profile,
        c2p,
        banner_canvas_h,
        min_touch_dp,
    );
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
        let mut live_ui = None;
        let report = evaluate_profile(
            &mut app,
            &mut live_ui,
            (320, 240),
            SafeAreaInsets::ZERO,
            profile,
            mp_tools::snap_matrix::MIN_TOUCH_DP,
        );
        assert!(
            report.violations.is_empty(),
            "hidden panel should not report violations: {:?}",
            report.violations
        );
    }
}
