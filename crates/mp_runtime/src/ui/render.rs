//! Styled, zero-allocation UI renderer: emits a laid-out [`UiTree`] into
//! caller-owned [`QuadBatch`]es as ordered Base / per-scroll-container
//! scissored / Overlay passes. Warmed batches allocate nothing per frame.

use mp_platform::SafeAreaInsets;
use mp_render_2d::{QuadBatch, QuadInstance, TextLayoutOptions, layout_text_opts_into};
use mp_schema::assets::MsdfFontMeta;
use mp_ui::{UINode, UIRect};

use super::render_overlays;
use super::theme::UiTheme;
use super::tree::UiTree;
use super::widgets::{MAX_WIDGETS, WidgetKind};

/// Font metadata + texture slot a text label is drawn with.
#[derive(Clone, Copy, Debug)]
pub struct FontRef<'a> {
    pub meta: &'a MsdfFontMeta,
    pub slot: u32,
}

/// Which ordered layer an emission pass belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiPass {
    Base,
    Scroll(u16),
    Overlay,
}

impl UiPass {
    fn z(self) -> f32 {
        let i = match self {
            UiPass::Base => 0,
            UiPass::Scroll(_) => 1,
            UiPass::Overlay => 2,
        };
        [100.0, 110.0, 200.0][i]
    }
}

/// Collect scroll-container widget ids (fixed buffer, no allocation).
pub fn scroll_widgets(tree: &UiTree, out: &mut [u16; MAX_WIDGETS]) -> usize {
    let mut n = 0usize;
    for i in 0..tree.widgets().len() as u16 {
        if let Some(slot) = tree.widgets().slot(i)
            && slot.kind == WidgetKind::ScrollContainer
        {
            out[n] = i;
            n += 1;
        }
    }
    n
}

struct Ctx<'a> {
    tree: &'a UiTree,
    theme: &'a UiTheme,
    font: Option<FontRef<'a>>,
    pass: UiPass,
}

/// Emit one UI pass into `out`. Hosts submit Base, then each Scroll pass
/// (scissored to the container rect), then Overlay, in that order.
pub fn emit_ui_pass(
    tree: &UiTree,
    theme: &UiTheme,
    font: Option<FontRef<'_>>,
    canvas: [f32; 2],
    insets: SafeAreaInsets,
    pass: UiPass,
    out: &mut QuadBatch,
) {
    let first = out.len();
    if pass == UiPass::Overlay {
        render_overlays::emit_modal_pass(tree, theme, font, canvas, out);
        render_overlays::emit_spotlight_pass(tree, theme, canvas, out);
        render_overlays::emit_toasts_pass(tree, theme, font, canvas, insets, out);
    }
    let ctx = Ctx {
        tree,
        theme,
        font,
        pass,
    };
    let mut index = 0usize;
    walk(&ctx, tree.root(), &mut index, 0.0, None, false, out);
    for (order, quad) in out.instances_mut()[first..].iter_mut().enumerate() {
        *quad = quad.with_z_layer(pass.z() + order as f32 * 0.01);
        quad.set_screen_space(true);
    }
}

/// `owner` = nearest enclosing scroll container widget; `offset` is the
/// cumulative scroll offset subtracted from this subtree's rects.
fn walk(
    ctx: &Ctx<'_>,
    node: &UINode,
    index: &mut usize,
    offset: f32,
    owner: Option<u16>,
    in_modal: bool,
    out: &mut QuadBatch,
) {
    let node_index = *index;
    *index += 1;
    let raw = ctx.tree.rect(node_index).unwrap_or_default();
    let rect = UIRect {
        y: raw.y - offset,
        ..raw
    };
    let widgets = ctx.tree.widgets();
    let Some(node_id) = u16::try_from(node_index).ok() else {
        *index += node.node_count() - 1;
        return;
    };
    let widget_id = widgets.widget_for_node(node_id);
    let slot = widget_id.and_then(|w| widgets.slot(w));
    let kind = slot.map(|s| s.kind);
    if kind == Some(WidgetKind::Modal) && widget_id.is_some_and(|id| !widgets.modal_is_open(id)) {
        *index += node.node_count() - 1;
        return;
    }
    let now_modal = in_modal || kind == Some(WidgetKind::Modal);

    let emit = match ctx.pass {
        UiPass::Base => !now_modal && owner.is_none(),
        UiPass::Scroll(id) => owner == Some(id),
        UiPass::Overlay => now_modal && kind != Some(WidgetKind::Modal),
    };
    if emit {
        emit_node(ctx, rect, node_id, slot, out);
    }

    let (child_offset, child_owner) = match kind {
        Some(WidgetKind::ScrollContainer) => {
            let add = slot.map_or(0.0, |s| s.scroll.offset);
            (offset + add, widget_id.or(owner))
        }
        _ => (offset, owner),
    };
    for child in &node.children {
        walk(ctx, child, index, child_offset, child_owner, now_modal, out);
    }
}

fn plate(ctx: &Ctx<'_>, rect: UIRect, fill: [f32; 4], radius: f32, out: &mut QuadBatch) {
    let theme = ctx.theme;
    out.push(QuadInstance::sdf_shadowed(
        rect.center(),
        [rect.width * 0.5, rect.height * 0.5],
        0.0,
        radius,
        theme.lin(fill),
        theme.lin(theme.border),
        theme.border_width,
        theme.shadow_feather,
        [0.0, 4.0],
        0.35,
        ctx.pass.z(),
    ));
}

fn draw_label(ctx: &Ctx<'_>, rect: UIRect, text: &str, color: [f32; 4], out: &mut QuadBatch) {
    let Some(font) = ctx.font else { return };
    if text.is_empty() {
        return;
    }
    let size = (ctx.theme.font_size * ctx.theme.font_scale).max(1.0);
    let opts = TextLayoutOptions {
        max_width: Some((rect.width - 2.0 * ctx.theme.spacing).max(1.0)),
        max_height: Some(rect.height.max(1.0)),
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
        ctx.theme.lin(color),
        ctx.pass.z(),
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

fn emit_node(
    ctx: &Ctx<'_>,
    rect: UIRect,
    node_id: u16,
    slot: Option<&super::set::WidgetSlot>,
    out: &mut QuadBatch,
) {
    let theme = ctx.theme;
    let Some(slot) = slot else {
        if let Some(text) = ctx.tree.widgets().text_for_node(node_id) {
            draw_label(ctx, rect, text, theme.text, out);
        }
        return;
    };
    match slot.kind {
        WidgetKind::Button => {
            let fill = if slot.button.disabled {
                theme.surface_disabled
            } else if slot.button.pressed {
                theme.surface_pressed
            } else {
                theme.surface
            };
            let radius = theme.corner_radius.min(rect.width.min(rect.height) * 0.5);
            plate(ctx, rect, fill, radius, out);
            let color = if slot.button.disabled {
                theme.text_disabled
            } else {
                theme.text
            };
            draw_label(ctx, rect, slot.label.as_str(), color, out);
        }
        WidgetKind::Toggle => {
            let fill = if slot.toggle.on {
                theme.accent
            } else {
                theme.surface
            };
            let r = rect.height * 0.5;
            plate(ctx, rect, fill, r, out);
            let thumb_r = (r - 4.0).max(1.0);
            let cx = if slot.toggle.on {
                rect.x + rect.width - thumb_r - 4.0
            } else {
                rect.x + thumb_r + 4.0
            };
            let thumb_color = if slot.toggle.on {
                theme.lin(theme.text)
            } else {
                theme.lin(theme.surface_pressed)
            };
            out.push(
                QuadInstance::circle([cx, rect.center()[1]], thumb_r, thumb_color)
                    .with_z_layer(ctx.pass.z()),
            );
            let label_color = if slot.toggle.on {
                [1.0, 1.0, 1.0, 1.0]
            } else {
                theme.text
            };
            draw_label(ctx, rect, slot.label.as_str(), label_color, out);
        }
        WidgetKind::Slider => {
            let r = rect.height * 0.5;
            out.push(
                QuadInstance::sdf(
                    rect.center(),
                    [rect.width * 0.5, r],
                    0.0,
                    r,
                    theme.lin(theme.surface),
                    theme.lin(theme.border),
                    theme.border_width,
                )
                .with_z_layer(ctx.pass.z()),
            );
            let range = (slot.slider.max - slot.slider.min).max(f32::EPSILON);
            let t = ((slot.slider.value - slot.slider.min) / range).clamp(0.0, 1.0);
            let active_w = rect.width * t;
            if active_w > 1.0 {
                out.push(
                    QuadInstance::sdf(
                        [rect.x + active_w * 0.5, rect.center()[1]],
                        [active_w * 0.5, r],
                        0.0,
                        r.min(active_w * 0.5),
                        theme.lin(theme.accent),
                        theme.lin(theme.accent),
                        0.0,
                    )
                    .with_z_layer(ctx.pass.z()),
                );
            }
            out.push(
                QuadInstance::circle(
                    [rect.x + active_w, rect.center()[1]],
                    (r - 2.0).max(1.0),
                    theme.lin(theme.text),
                )
                .with_z_layer(ctx.pass.z()),
            );
        }
        WidgetKind::ScrollContainer => {
            let radius = theme.corner_radius.min(rect.width.min(rect.height) * 0.5);
            plate(ctx, rect, theme.surface, radius, out);
        }
        WidgetKind::Image => super::image::emit_image(rect, &slot.image, ctx.pass.z(), out),
        WidgetKind::Modal => {}
    }
}
