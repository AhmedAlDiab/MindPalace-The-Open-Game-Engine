//! Compiled-runner entry point for `snap --matrix`.

use std::path::Path;

use mp_platform::SafeAreaInsets;
use mp_runtime::ui::{
    UiTree, WidgetKind, prepare_ui, styled_ui_for, ui_diagnostics_for, ui_style_for,
};
use mp_runtime::viewport::{canvas_to_physical_scale, physical_to_canvas_scale};
use mp_runtime::{GameApp, GamePlugin};
use mp_tools::snap_matrix::{
    MatrixProfile, MatrixProfileReport, TextAuditInput, WidgetAuditInput,
    collect_matrix_violations_with_threshold, matrix_policy,
};
use serde_json::json;

use crate::host::{
    Args, EXIT_VALIDATION, RunnerError, SIM_DEFAULT_DATE, load_app, load_scene, print_json_capped,
    validate_ticks,
};

pub(crate) fn run_matrix<G: GamePlugin + Default>(args: &Args) -> Result<(), RunnerError> {
    let scene_path = args
        .value("--scene")
        .map(Path::new)
        .or_else(|| args.positional.as_deref().map(Path::new))
        .ok_or_else(|| RunnerError::validation("snap --matrix requires --scene FILE"))?;
    let scene = load_scene(scene_path)?;
    let canvas = (scene.canvas.width.max(1), scene.canvas.height.max(1));
    let tick = validate_ticks("--tick", args.number("--tick", 0u64)?)?;
    let defaults = mp_tools::launch_defaults::LaunchDefaults::load(scene_path)
        .map_err(RunnerError::validation)?;
    let script = args
        .value("--input")
        .map(crate::host::read_input_script)
        .transpose()?;
    let seed = args.number(
        "--seed",
        mp_tools::launch_defaults::effective_seed(
            script.as_ref().and_then(|s| s.seed),
            defaults.sim.as_ref(),
        ),
    )?;
    let date = resolve_matrix_date(
        args.value("--date")
            .or_else(|| script.as_ref().and_then(|s| s.date.as_deref())),
        defaults
            .sim
            .as_ref()
            .and_then(|sim| sim.default_date.as_deref()),
    )?;
    let policy = matrix_policy(
        &defaults.game.orientation,
        &defaults.ui,
        args.value("--matrix-profile"),
    )
    .map_err(RunnerError::validation)?;
    let mut app = load_app::<G>(scene_path, seed)?;
    app.set_utc_date_override(Some(date));
    let mut live_ui = if let Some(script) = script {
        mp_runtime::replay::run_replay_with_ui(&mut app, Some(script), tick)
    } else {
        if tick == 0 {
            app.prepare_initial_frame();
        } else {
            app.run_ticks(tick);
        }
        None
    };

    let base_safe_area = app.safe_area();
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
    if args.flag("--json") {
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
        print_json_capped(&value, args.flag("--verbose"));
    } else {
        println!(
            "matrix {}: {} profile(s), {} violation(s)",
            scene_path.display(),
            reports.len(),
            total_violations
        );
    }
    if ok {
        Ok(())
    } else {
        Err(RunnerError::validation(format!(
            "matrix audit found {total_violations} violation(s)"
        ))
        .reported_if(args.flag("--json")))
    }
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

fn resolve_matrix_date(
    cli_date: Option<&str>,
    default_date: Option<&str>,
) -> Result<(i32, u32, u32), RunnerError> {
    match cli_date.or(default_date) {
        Some(text) => mp_runtime::calendar::parse_utc_date(text)
            .ok_or_else(|| RunnerError::validation(format!("invalid --date value: {text}"))),
        None => Ok(SIM_DEFAULT_DATE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_pins_sim_default_date_when_unspecified() {
        assert_eq!(resolve_matrix_date(None, None).unwrap(), SIM_DEFAULT_DATE);
        assert_eq!(
            resolve_matrix_date(None, Some("2027-02-03")).unwrap(),
            (2027, 2, 3)
        );
    }
}
