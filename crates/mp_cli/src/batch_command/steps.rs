use std::path::Path;
use std::sync::Arc;

use mp_platform::FsAssetSource;
use mp_render_2d::{HeadlessRenderer, fit_viewport};
use mp_runtime::GameApp;
use mp_runtime::ui::{WidgetKind, prepare_ui, styled_ui_for, ui_diagnostics_for};
use mp_runtime::viewport::{canvas_to_physical_scale, physical_to_canvas_scale};
use mp_tools::snap_matrix::{
    MatrixPolicy, TextAuditInput, WidgetAuditInput, collect_matrix_violations_with_threshold,
};

use super::SnapStepSpec;
use crate::{EXIT_ASSET, EXIT_VALIDATION};

#[derive(Debug)]
pub(super) struct StepFail {
    pub step: &'static str,
    pub exit_code: u8,
    pub error: String,
    pub hint: String,
}

impl StepFail {
    pub(super) fn new(
        step: &'static str,
        exit_code: u8,
        error: impl Into<String>,
        hint: impl Into<String>,
    ) -> Self {
        Self {
            step,
            exit_code,
            error: error.into(),
            hint: hint.into(),
        }
    }
}

pub(super) fn eval_matrix(app: &mut GameApp, policy: MatrixPolicy) -> Result<(), StepFail> {
    let base_safe_area = app.safe_area();
    let canvas = app.canvas_size();
    let canvas_f = [canvas.0 as f32, canvas.1 as f32];
    for &profile in policy.profiles {
        let surface = [profile.width, profile.height];
        let banner_h =
            profile.banner_height_px as f32 * physical_to_canvas_scale(surface, canvas_f);
        let mut safe_area = base_safe_area;
        safe_area.bottom = safe_area.bottom.saturating_add(banner_h.ceil() as u32);
        app.set_safe_area(safe_area);
        let Some((mut tree, mut theme, font)) = styled_ui_for(app) else {
            app.set_safe_area(base_safe_area);
            continue;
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
        let violations = collect_matrix_violations_with_threshold(
            &widgets,
            &texts,
            canvas_f,
            profile,
            c2p,
            banner_h,
            policy.min_touch_dp,
        );
        if let Some(first) = violations.first() {
            app.set_safe_area(base_safe_area);
            return Err(StepFail::new(
                "matrix",
                EXIT_VALIDATION,
                format!("[{}] {}: {}", first.kind, first.target, first.detail),
                "run `mp snap --matrix --json` for full profile diagnostics",
            ));
        }
    }
    app.set_safe_area(base_safe_area);
    Ok(())
}

pub(super) fn render_snap(
    app: &GameApp,
    out_path: &Path,
    snap: &SnapStepSpec,
    dry_run: bool,
) -> Result<bool, StepFail> {
    let canvas = app.canvas_size();
    let width = snap.width.unwrap_or(canvas.0);
    let height = snap.height.unwrap_or(canvas.1);
    if !(1..=16_384).contains(&width) || !(1..=16_384).contains(&height) {
        return Err(StepFail::new(
            "snap",
            EXIT_VALIDATION,
            format!("snapshot size {width}x{height} is outside 1..=16384"),
            "set width and height in 1..=16384",
        ));
    }
    if dry_run {
        return Ok(false);
    }
    let mut renderer = HeadlessRenderer::new(width, height).map_err(|e| {
        StepFail::new(
            "snap",
            4,
            e.to_string(),
            "check headless GPU adapter availability",
        )
    })?;
    let _textures = crate::upload_headless_assets(app, &mut renderer)
        .map_err(|e| StepFail::new("snap", EXIT_ASSET, e.message, "verify referenced assets"))?;
    let viewport = Some(fit_viewport(
        width,
        height,
        canvas.0 as f32 / canvas.1 as f32,
    ));
    renderer.render(
        app.clear_color(),
        &app.quads(),
        canvas,
        app.camera_view(),
        viewport,
    );
    if let Some((mut tree, theme, font)) = styled_ui_for(app) {
        prepare_ui(&mut tree, app, canvas);
        mp_runtime::ui::render_headless_ui(
            &mut renderer,
            &tree,
            &theme,
            font,
            canvas,
            app.camera_view(),
            viewport,
            app.safe_area(),
        );
    }
    let rgba = renderer
        .read_rgba()
        .map_err(|e| StepFail::new("snap", 4, e.to_string(), "check GPU readback"))?;
    let stats = mp_tools::pixel_stats_within(&rgba, app.background_srgb8(), 1);
    if stats.non_background == 0 {
        return Err(StepFail::new(
            "snap",
            EXIT_VALIDATION,
            format!("rendered frame is blank ({width}x{height})"),
            "check scene rendering and referenced assets",
        ));
    }
    mp_tools::write_png(out_path, width, height, &rgba)
        .map_err(|e| StepFail::new("snap", EXIT_ASSET, e, "ensure snap output path is writable"))?;
    Ok(true)
}

pub(super) fn build_app(
    scene: mp_schema::Scene,
    scene_path: &Path,
    seed: u64,
    date_text: Option<&str>,
    default_date: Option<&str>,
) -> Result<GameApp, StepFail> {
    let date = crate::sim_date(date_text, None, default_date).map_err(|e| {
        StepFail::new(
            "sim",
            EXIT_VALIDATION,
            e.message,
            "use YYYY-MM-DD for sim.date",
        )
    })?;
    let source: Arc<dyn mp_platform::AssetSource> = Arc::new(FsAssetSource::new(
        mp_platform::assets::project_root(scene_path),
    ));
    let mut app = GameApp::from_scene_with_source(scene, seed, source, scene_path.to_path_buf())
        .map_err(|e| {
            StepFail::new(
                "validate",
                EXIT_VALIDATION,
                e.to_string(),
                "fix scene schema",
            )
        })?;
    app.set_utc_date_override(Some(date));
    Ok(app)
}
