//! Pure-Rust debug overlay compositor for `mp snap --debug-overlay`.
//!
//! Draws crisp 1–2 px color-coded outlines directly onto the captured RGBA
//! buffer without altering simulation state or `state_hash`.

use mp_render_2d::ViewportRect;
use mp_runtime::GameApp;
use mp_runtime::ui::{UiTree, WidgetKind};
use mp_schema::{Collider2d, ColliderShape2d, ScreenSpace};

use crate::CliError;
#[path = "snap_overlay_extra.rs"]
mod extra;

const COLOR_BOUNDS: [u8; 4] = [0, 229, 255, 255];
const COLOR_COLLIDER: [u8; 4] = [57, 255, 20, 255];
const COLOR_UI: [u8; 4] = [255, 196, 0, 255];
const COLOR_TOUCH_TARGET: [u8; 4] = [255, 64, 220, 255];
const COLOR_SAFE_AREA: [u8; 4] = [255, 255, 255, 255];
const STROKE_PX: i32 = 2;

/// Parsed overlay layer selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct OverlayLayers {
    pub(crate) bounds: bool,
    pub(crate) colliders: bool,
    pub(crate) ui: bool,
    pub(crate) grid: bool,
    pub(crate) ids: bool,
    pub(crate) pivots: bool,
    pub(crate) margins: bool,
}

impl OverlayLayers {
    /// Parse a comma-separated layer list (`bounds`, `colliders`, `ui`, `grid`, `ids`, `pivots`, `margins`, `all`); unknown exits `1`.
    pub(crate) fn parse(raw: &str) -> Result<Self, CliError> {
        let mut layers = Self::default();
        for part in raw.split(',') {
            match part.trim().to_ascii_lowercase().as_str() {
                "bounds" => layers.bounds = true,
                "colliders" => layers.colliders = true,
                "ui" => layers.ui = true,
                "grid" => layers.grid = true,
                "ids" => layers.ids = true,
                "pivots" => layers.pivots = true,
                "margins" => layers.margins = true,
                "all" => {
                    layers = Self {
                        bounds: true,
                        colliders: true,
                        ui: true,
                        grid: true,
                        ids: true,
                        pivots: true,
                        margins: true,
                    }
                }
                "" => {
                    return Err(CliError::validation(format!(
                        "empty layer name in --debug-overlay `{raw}` (valid: bounds, colliders, ui, grid, ids, pivots, margins, all)"
                    )));
                }
                other => {
                    return Err(CliError::validation(format!(
                        "unknown --debug-overlay layer `{other}` (valid: bounds, colliders, ui, grid, ids, pivots, margins, all)"
                    )));
                }
            }
        }
        Ok(layers)
    }

    /// Active layer names in canonical sorted order.
    pub(crate) fn names(self) -> Vec<&'static str> {
        [
            (self.bounds, "bounds"),
            (self.colliders, "colliders"),
            (self.ui, "ui"),
            (self.grid, "grid"),
            (self.ids, "ids"),
            (self.pivots, "pivots"),
            (self.margins, "margins"),
        ]
        .into_iter()
        .filter_map(|(on, name)| on.then_some(name))
        .collect()
    }
}

/// Counts of drawn overlay primitives and pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct OverlayCounts {
    pub(crate) bounds: usize,
    pub(crate) colliders: usize,
    pub(crate) ui: usize,
    pub(crate) grid: usize,
    pub(crate) ids: usize,
    pub(crate) pivots: usize,
    pub(crate) margins: usize,
    pub(crate) safe_area: usize,
    pub(crate) pixels_drawn: usize,
}

struct Canvas<'a> {
    rgba: &'a mut [u8],
    width: i32,
    height: i32,
    vp_x: f32,
    vp_y: f32,
    scale_x: f32,
    scale_y: f32,
    pixels_drawn: usize,
}

impl<'a> Canvas<'a> {
    fn new(
        rgba: &'a mut [u8],
        width: u32,
        height: u32,
        canvas: (u32, u32),
        viewport: Option<ViewportRect>,
    ) -> Self {
        let (vp_x, vp_y, vp_w, vp_h) = viewport
            .map_or((0.0, 0.0, width as f32, height as f32), |v| {
                (v.x, v.y, v.width, v.height)
            });
        Self {
            rgba,
            width: width as i32,
            height: height as i32,
            vp_x,
            vp_y,
            scale_x: vp_w / canvas.0.max(1) as f32,
            scale_y: vp_h / canvas.1.max(1) as f32,
            pixels_drawn: 0,
        }
    }

    fn set_px(&mut self, x: i32, y: i32, color: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let off = ((y * self.width + x) as usize) * 4;
        if off + 4 <= self.rgba.len() {
            self.rgba[off..off + 4].copy_from_slice(&color);
            self.pixels_drawn += 1;
        }
    }

    fn stroke_rect(&mut self, rect: [f32; 4], thickness: i32, color: [u8; 4]) {
        let x0 = (self.vp_x + rect[0] * self.scale_x).round() as i32;
        let y0 = (self.vp_y + rect[1] * self.scale_y).round() as i32;
        let x1 = ((self.vp_x + (rect[0] + rect[2]) * self.scale_x).round() as i32).max(x0 + 1);
        let y1 = ((self.vp_y + (rect[1] + rect[3]) * self.scale_y).round() as i32).max(y0 + 1);
        for d in 0..thickness.max(1) {
            for x in x0..x1 {
                self.set_px(x, y0 + d, color);
                self.set_px(x, y1 - 1 - d, color);
            }
            for y in y0..y1 {
                self.set_px(x0 + d, y, color);
                self.set_px(x1 - 1 - d, y, color);
            }
        }
    }

    fn stroke_circle(&mut self, center: [f32; 2], rx: f32, ry: f32, color: [u8; 4]) {
        let (cx, cy) = (
            self.vp_x + center[0] * self.scale_x,
            self.vp_y + center[1] * self.scale_y,
        );
        let (sx, sy) = ((rx * self.scale_x).max(1.0), (ry * self.scale_y).max(1.0));
        let steps = ((sx + sy) * 3.0).clamp(24.0, 256.0) as usize;
        for i in 0..steps {
            let angle = (i as f32 / steps as f32) * std::f32::consts::TAU;
            self.set_px(
                (cx + angle.cos() * sx).round() as i32,
                (cy + angle.sin() * sy).round() as i32,
                color,
            );
        }
    }
}

/// Composite requested debug overlay layers onto `rgba`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn composite(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    canvas_size: (u32, u32),
    viewport: Option<ViewportRect>,
    app: &GameApp,
    ui: Option<&UiTree>,
    layers: OverlayLayers,
) -> OverlayCounts {
    let mut canvas = Canvas::new(rgba, width, height, canvas_size, viewport);
    let mut counts = OverlayCounts::default();
    if layers.bounds {
        for b in crate::snap_query::collect_entity_spatial_boxes(app, canvas_size) {
            if b.visible && b.rect[2] > 0.0 && b.rect[3] > 0.0 {
                canvas.stroke_rect(b.rect, STROKE_PX, COLOR_BOUNDS);
                counts.bounds += 1;
            }
        }
    }
    if layers.colliders {
        draw_colliders(&mut canvas, app, canvas_size, &mut counts);
    }
    if layers.ui {
        draw_ui(&mut canvas, app, ui, canvas_size, &mut counts);
    }
    if layers.grid {
        extra::draw_grid(&mut canvas, canvas_size, &mut counts);
    }
    if layers.ids {
        extra::draw_ids(&mut canvas, app, canvas_size, &mut counts);
    }
    if layers.pivots {
        extra::draw_pivots(&mut canvas, app, canvas_size, &mut counts);
    }
    if layers.margins {
        extra::draw_margins(&mut canvas, ui, &mut counts);
    }
    counts.pixels_drawn = canvas.pixels_drawn;
    counts
}

fn draw_colliders(
    canvas: &mut Canvas<'_>,
    app: &GameApp,
    canvas_size: (u32, u32),
    counts: &mut OverlayCounts,
) {
    let world = app.world().world();
    let canvas_f = [canvas_size.0 as f32, canvas_size.1 as f32];
    for id in app.world().ids() {
        let Some(entity) = app.entity(id) else {
            continue;
        };
        let Ok(col) = world.get::<&Collider2d>(entity) else {
            continue;
        };
        let tr = app.world_transform(id).unwrap_or_default();
        let camera = world
            .get::<&ScreenSpace>(entity)
            .is_err()
            .then(|| app.camera_view());
        let cx = tr.x + col.offset[0] * tr.scale_x;
        let cy = tr.y + col.offset[1] * tr.scale_y;
        let (hw, hh, is_circle) = match col.shape {
            ColliderShape2d::Aabb { half_extents: h } => {
                ((h[0] * tr.scale_x).abs(), (h[1] * tr.scale_y).abs(), false)
            }
            ColliderShape2d::Circle { radius } => (
                (radius * tr.scale_x).abs(),
                (radius * tr.scale_y).abs(),
                true,
            ),
        };
        let s0 = camera.map_or([cx - hw, cy - hh], |v| {
            v.world_to_screen([cx - hw, cy - hh], canvas_f)
        });
        let s1 = camera.map_or([cx + hw, cy + hh], |v| {
            v.world_to_screen([cx + hw, cy + hh], canvas_f)
        });
        let (rx, ry) = ((s1[0] - s0[0]).abs() * 0.5, (s1[1] - s0[1]).abs() * 0.5);
        let rect = [s0[0].min(s1[0]), s0[1].min(s1[1]), rx * 2.0, ry * 2.0];
        if rect[2] > 0.0 && rect[3] > 0.0 {
            canvas.stroke_rect(rect, STROKE_PX, COLOR_COLLIDER);
            if is_circle {
                canvas.stroke_circle([rect[0] + rx, rect[1] + ry], rx, ry, COLOR_COLLIDER);
            }
            counts.colliders += 1;
        }
    }
}

fn draw_ui(
    canvas: &mut Canvas<'_>,
    app: &GameApp,
    ui: Option<&UiTree>,
    canvas_size: (u32, u32),
    counts: &mut OverlayCounts,
) {
    if let Some(tree) = ui {
        for w in 0..tree.widgets().len() as u16 {
            let Some(slot) = tree.widgets().slot(w) else {
                continue;
            };
            if tree.node_hidden(slot.node) || tree.inside_closed_modal(slot.node) {
                continue;
            }
            if let Some(r) = tree.effective_rect(slot.node)
                && r.width > 0.0
                && r.height > 0.0
            {
                let touch = matches!(
                    slot.kind,
                    WidgetKind::Button | WidgetKind::Toggle | WidgetKind::Slider
                );
                let color = if touch { COLOR_TOUCH_TARGET } else { COLOR_UI };
                canvas.stroke_rect([r.x, r.y, r.width, r.height], STROKE_PX, color);
                counts.ui += 1;
            }
        }
        for t in tree.widgets().texts() {
            if tree.node_hidden(t.node) || tree.inside_closed_modal(t.node) {
                continue;
            }
            if let Some(r) = tree.effective_rect(t.node)
                && r.width > 0.0
                && r.height > 0.0
            {
                canvas.stroke_rect([r.x, r.y, r.width, r.height], 1, COLOR_UI);
                counts.ui += 1;
            }
        }
    }
    let insets = app.safe_area();
    let safe_w = (canvas_size.0 as f32 - insets.left as f32 - insets.right as f32).max(1.0);
    let safe_h = (canvas_size.1 as f32 - insets.top as f32 - insets.bottom as f32).max(1.0);
    canvas.stroke_rect(
        [insets.left as f32, insets.top as f32, safe_w, safe_h],
        1,
        COLOR_SAFE_AREA,
    );
    counts.safe_area = 1;
}
