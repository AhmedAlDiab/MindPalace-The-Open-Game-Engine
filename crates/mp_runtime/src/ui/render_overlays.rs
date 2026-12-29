//! Overlay emission for the top UI pass: modal scrim/card, tutorial
//! spotlight cutout and non-blocking toast banners.

use mp_platform::SafeAreaInsets;
use mp_render_2d::{QuadBatch, QuadInstance, TextLayoutOptions, layout_text_opts_into};
use mp_ui::UIRect;

use super::FontRef;
use super::theme::UiTheme;
use super::tree::UiTree;

/// Draw the dimmed full-canvas scrim and the modal card plate. The modal's
/// children are emitted separately by the Overlay pass walk in `render`.
pub fn emit_modal_pass(
    tree: &UiTree,
    theme: &UiTheme,
    _font: Option<FontRef<'_>>,
    canvas: [f32; 2],
    out: &mut QuadBatch,
) {
    let Some(modal) = tree.widgets().modal() else {
        return;
    };
    let Some(slot) = tree.widgets().slot(modal) else {
        return;
    };
    let Some(rect) = tree.rect(slot.node as usize) else {
        return;
    };
    let center = [canvas[0] * 0.5, canvas[1] * 0.5];
    out.push(QuadInstance::sdf(
        center,
        [canvas[0] * 0.5, canvas[1] * 0.5],
        0.0,
        0.0,
        theme.lin(theme.scrim),
        theme.lin(theme.scrim),
        0.0,
    ));
    let pad = theme.spacing;
    let card = UIRect {
        x: rect.x - pad,
        y: rect.y - pad,
        width: rect.width + pad * 2.0,
        height: rect.height + pad * 2.0,
    };
    let radius = theme.corner_radius.min(card.width.min(card.height) * 0.5);
    out.push(QuadInstance::sdf_shadowed(
        card.center(),
        [card.width * 0.5, card.height * 0.5],
        0.0,
        radius,
        theme.lin(theme.surface),
        theme.lin(theme.border),
        theme.border_width,
        theme.shadow_feather,
        [0.0, 6.0],
        0.4,
        200.0,
    ));
}

fn scrim_rect(theme: &UiTheme, rect: UIRect, z: f32, out: &mut QuadBatch) {
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }
    out.push(
        QuadInstance::sdf(
            rect.center(),
            [rect.width * 0.5, rect.height * 0.5],
            0.0,
            0.0,
            theme.lin(theme.scrim),
            theme.lin(theme.scrim),
            0.0,
        )
        .with_z_layer(z),
    );
}

/// Dim everything outside the spotlight target (four scrim rects, hole cut).
pub fn emit_spotlight_pass(tree: &UiTree, theme: &UiTheme, canvas: [f32; 2], out: &mut QuadBatch) {
    let Some(target) = tree.spotlight().target() else {
        return;
    };
    let (w, h) = (canvas[0].max(0.0), canvas[1].max(0.0));
    let (x0, y0) = (target.x.max(0.0), target.y.max(0.0));
    let (x1, y1) = (
        (target.x + target.width).min(w),
        (target.y + target.height).min(h),
    );
    scrim_rect(
        theme,
        UIRect {
            x: 0.0,
            y: 0.0,
            width: w,
            height: y0,
        },
        195.0,
        out,
    );
    scrim_rect(
        theme,
        UIRect {
            x: 0.0,
            y: y1,
            width: w,
            height: h - y1,
        },
        195.0,
        out,
    );
    scrim_rect(
        theme,
        UIRect {
            x: 0.0,
            y: y0,
            width: x0,
            height: y1 - y0,
        },
        195.0,
        out,
    );
    scrim_rect(
        theme,
        UIRect {
            x: x1,
            y: y0,
            width: w - x1,
            height: y1 - y0,
        },
        195.0,
        out,
    );
}

/// Toast banners stacked under the top safe-area inset. Render-only: they
/// never enter the hit map, so gameplay touches fall through.
pub fn emit_toasts_pass(
    tree: &UiTree,
    theme: &UiTheme,
    font: Option<FontRef<'_>>,
    canvas: [f32; 2],
    insets: SafeAreaInsets,
    out: &mut QuadBatch,
) {
    let height = 56.0f32;
    let width = (canvas[0] * 0.8).clamp(1.0, 560.0);
    for i in 0..tree.toasts().len() {
        let Some(toast) = tree.toasts().get(i) else {
            continue;
        };
        let y = insets.top as f32 + 12.0 + i as f32 * (height + 8.0);
        let rect = UIRect {
            x: (canvas[0] - width) * 0.5,
            y,
            width,
            height,
        };
        let radius = theme.corner_radius.min(height * 0.5);
        out.push(QuadInstance::sdf_shadowed(
            rect.center(),
            [rect.width * 0.5, rect.height * 0.5],
            0.0,
            radius,
            theme.lin(theme.surface),
            theme.lin(theme.border),
            theme.border_width,
            theme.shadow_feather,
            [0.0, 4.0],
            0.4,
            210.0,
        ));
        if let Some(font) = font {
            let size = (theme.font_size * theme.font_scale).max(1.0);
            let opts = TextLayoutOptions {
                max_width: Some((width - 2.0 * theme.spacing).max(1.0)),
                max_height: Some(height),
                align: mp_schema::TextAlign::Center,
                wrap: false,
                ellipsis: true,
                min_scale: 0.5,
            };
            let before = out.len();
            let metrics = layout_text_opts_into(
                font.meta,
                font.slot,
                toast.text.as_str(),
                [rect.center()[0], rect.y],
                size,
                theme.lin(theme.text),
                210.0,
                &opts,
                out.instances_vec_mut(),
            );
            if metrics.bounds[3] > 0.0 {
                let dy = rect.center()[1] - (metrics.bounds[1] + metrics.bounds[3] * 0.5);
                for quad in &mut out.instances_vec_mut()[before..] {
                    quad.model_matrix[13] += dy;
                }
            }
        }
    }
}

/// Draw the active [`crate::overlay::OverlayState`] text banner below any toasts.
///
/// Allocates zero heap bytes and emits nothing when no overlay text is active.
pub fn emit_overlay_banner_pass(
    tree: &UiTree,
    theme: &UiTheme,
    font: Option<FontRef<'_>>,
    canvas: [f32; 2],
    insets: SafeAreaInsets,
    out: &mut QuadBatch,
) {
    let Some(text) = tree.overlay_text() else {
        return;
    };
    let height = 56.0f32;
    let width = (canvas[0] * 0.8).clamp(1.0, 560.0);
    let y = insets.top as f32 + 12.0 + tree.toasts().len() as f32 * (height + 8.0);
    let rect = UIRect {
        x: (canvas[0] - width) * 0.5,
        y,
        width,
        height,
    };
    let radius = theme.corner_radius.min(height * 0.5);
    out.push(QuadInstance::sdf_shadowed(
        rect.center(),
        [rect.width * 0.5, rect.height * 0.5],
        0.0,
        radius,
        theme.lin(theme.surface),
        theme.lin(theme.border),
        theme.border_width,
        theme.shadow_feather,
        [0.0, 4.0],
        0.4,
        215.0,
    ));
    if let Some(font) = font {
        let size = (theme.font_size * theme.font_scale).max(1.0);
        let opts = TextLayoutOptions {
            max_width: Some((width - 2.0 * theme.spacing).max(1.0)),
            max_height: Some(height),
            align: mp_schema::TextAlign::Center,
            wrap: false,
            ellipsis: true,
            min_scale: 0.5,
        };
        let before = out.len();
        let metrics = layout_text_opts_into(
            font.meta,
            font.slot,
            text,
            [rect.center()[0], rect.y],
            size,
            theme.lin(theme.text),
            215.0,
            &opts,
            out.instances_vec_mut(),
        );
        if metrics.bounds[3] > 0.0 {
            let dy = rect.center()[1] - (metrics.bounds[1] + metrics.bounds[3] * 0.5);
            for quad in &mut out.instances_vec_mut()[before..] {
                quad.model_matrix[13] += dy;
            }
        }
    }
}
