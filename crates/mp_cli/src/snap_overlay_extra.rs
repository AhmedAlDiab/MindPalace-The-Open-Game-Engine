//! Extended debug overlay layers (`grid`, `ids`, `pivots`, `margins`).

use mp_runtime::GameApp;
use mp_runtime::ui::UiTree;

use super::{Canvas, OverlayCounts};

const COLOR_GRID: [u8; 4] = [120, 120, 160, 255];
const COLOR_ID: [u8; 4] = [255, 110, 110, 255];
const COLOR_PIVOT: [u8; 4] = [255, 255, 0, 255];
const COLOR_MARGIN: [u8; 4] = [0, 200, 150, 255];

pub(super) fn draw_grid(
    canvas: &mut Canvas<'_>,
    canvas_size: (u32, u32),
    counts: &mut OverlayCounts,
) {
    let step = 64u32;
    for x in (0..canvas_size.0).step_by(step as usize) {
        for y in (0..canvas_size.1).step_by(4) {
            let px = (canvas.vp_x + x as f32 * canvas.scale_x).round() as i32;
            let py = (canvas.vp_y + y as f32 * canvas.scale_y).round() as i32;
            canvas.set_px(px, py, COLOR_GRID);
        }
        // Tick mark at top edge.
        let px = (canvas.vp_x + x as f32 * canvas.scale_x).round() as i32;
        for d in 0..6 {
            canvas.set_px(px, canvas.vp_y.round() as i32 + d, COLOR_GRID);
        }
        counts.grid += 1;
    }
    for y in (0..canvas_size.1).step_by(step as usize) {
        for x in (0..canvas_size.0).step_by(4) {
            let px = (canvas.vp_x + x as f32 * canvas.scale_x).round() as i32;
            let py = (canvas.vp_y + y as f32 * canvas.scale_y).round() as i32;
            canvas.set_px(px, py, COLOR_GRID);
        }
        counts.grid += 1;
    }
}

pub(super) fn draw_ids(
    canvas: &mut Canvas<'_>,
    app: &GameApp,
    canvas_size: (u32, u32),
    counts: &mut OverlayCounts,
) {
    let canvas_f = [canvas_size.0 as f32, canvas_size.1 as f32];
    let cam = app.camera_view();
    for id in app.world().ids() {
        let tr = app.world_transform(id).unwrap_or_default();
        let pos = cam.world_to_screen([tr.x, tr.y], canvas_f);
        canvas.stroke_rect([pos[0] + 2.0, pos[1] + 2.0, 10.0, 8.0], 1, COLOR_ID);
        counts.ids += 1;
    }
}

pub(super) fn draw_pivots(
    canvas: &mut Canvas<'_>,
    app: &GameApp,
    canvas_size: (u32, u32),
    counts: &mut OverlayCounts,
) {
    let canvas_f = [canvas_size.0 as f32, canvas_size.1 as f32];
    let cam = app.camera_view();
    for id in app.world().ids() {
        let tr = app.world_transform(id).unwrap_or_default();
        let pos = cam.world_to_screen([tr.x, tr.y], canvas_f);
        let cx = (canvas.vp_x + pos[0] * canvas.scale_x).round() as i32;
        let cy = (canvas.vp_y + pos[1] * canvas.scale_y).round() as i32;
        for d in -4..=4 {
            canvas.set_px(cx + d, cy, COLOR_PIVOT);
            canvas.set_px(cx, cy + d, COLOR_PIVOT);
        }
        counts.pivots += 1;
    }
}

pub(super) fn draw_margins(
    canvas: &mut Canvas<'_>,
    ui: Option<&UiTree>,
    counts: &mut OverlayCounts,
) {
    let Some(tree) = ui else {
        return;
    };
    for w in 0..tree.widgets().len() as u16 {
        let Some(slot) = tree.widgets().slot(w) else {
            continue;
        };
        if tree.node_hidden(slot.node) || tree.inside_closed_modal(slot.node) {
            continue;
        }
        if let Some(r) = tree.effective_rect(slot.node)
            && r.width > 4.0
            && r.height > 4.0
        {
            canvas.stroke_rect(
                [r.x + 2.0, r.y + 2.0, r.width - 4.0, r.height - 4.0],
                1,
                COLOR_MARGIN,
            );
            counts.margins += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{OverlayLayers, composite};
    use mp_runtime::GameApp;

    #[test]
    fn extra_overlay_layers_parse_and_draw_pixels() {
        let layers = OverlayLayers::parse("grid,ids,pivots,margins").expect("parse");
        assert!(layers.grid && layers.ids && layers.pivots && layers.margins);
        assert_eq!(layers.names(), vec!["grid", "ids", "pivots", "margins"]);

        let scene = serde_json::from_str(
            r#"{"version":1,"name":"ov","canvas":{"width":128,"height":128,"background":[0,0,0,1]},"root_entities":[{"id":1,"name":"e","components":{"Transform":{"x":64,"y":64}}}]}"#,
        )
        .expect("scene");
        let app = GameApp::from_scene(scene, 1).expect("app");
        let mut rgba = vec![0u8; 128 * 128 * 4];
        let counts = composite(&mut rgba, 128, 128, (128, 128), None, &app, None, layers);
        assert!(counts.grid > 0);
        assert!(counts.ids > 0);
        assert!(counts.pivots > 0);
        assert!(counts.pixels_drawn > 0);
    }
}
