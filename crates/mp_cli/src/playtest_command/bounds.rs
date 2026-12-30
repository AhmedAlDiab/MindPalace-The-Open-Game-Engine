//! Camera-aware and scrolling-tilemap bounds checks for `mp playtest`.

use mp_render_2d::CameraView;
use mp_runtime::GameApp;

/// Return `true` only when `pos` is outside the active canvas view AND not
/// contained inside any authored scrolling tilemap whose bounds exceed the canvas.
pub(super) fn is_out_of_bounds(app: &GameApp, pos: [f64; 2], canvas_w: u32, canvas_h: u32) -> bool {
    let screen = world_to_canvas(pos, app.camera_view(), canvas_w, canvas_h);
    let in_canvas = screen[0] >= 0.0
        && screen[1] >= 0.0
        && screen[0] <= canvas_w as f64
        && screen[1] <= canvas_h as f64;
    if in_canvas {
        return false;
    }
    if let Some([min_x, min_y, max_x, max_y]) = scrolling_tilemap_bounds(app, canvas_w, canvas_h)
        && pos[0] >= min_x
        && pos[1] >= min_y
        && pos[0] <= max_x
        && pos[1] <= max_y
    {
        return false;
    }
    true
}

/// Project a world-space 2D coordinate through `camera` into logical canvas space.
pub(super) fn world_to_canvas(
    pos: [f64; 2],
    camera: CameraView,
    canvas_w: u32,
    canvas_h: u32,
) -> [f64; 2] {
    let zoom = if camera.zoom.is_finite() && camera.zoom > 0.0 {
        f64::from(camera.zoom)
    } else {
        1.0
    };
    let dx = pos[0] - f64::from(camera.x);
    let dy = pos[1] - f64::from(camera.y);
    let rot = -f64::from(camera.rotation_rad);
    let (sin, cos) = rot.sin_cos();
    let rx = dx * cos - dy * sin;
    let ry = dx * sin + dy * cos;
    [
        rx * zoom + f64::from(canvas_w) * 0.5,
        ry * zoom + f64::from(canvas_h) * 0.5,
    ]
}

fn scrolling_tilemap_bounds(app: &GameApp, canvas_w: u32, canvas_h: u32) -> Option<[f64; 4]> {
    let mut union: Option<[f64; 4]> = None;
    for entity in &app.scene().root_entities {
        let Some(map) = entity.components.tilemap.as_ref() else {
            continue;
        };
        let scale = entity
            .components
            .transform
            .as_ref()
            .map_or([1.0_f64, 1.0_f64], |t| {
                [f64::from(t.scale_x), f64::from(t.scale_y)]
            });
        let origin = entity
            .components
            .transform
            .as_ref()
            .map_or([0.0_f64, 0.0_f64], |t| [f64::from(t.x), f64::from(t.y)]);
        let cols = map.rows.iter().map(String::len).max().unwrap_or(0);
        let rows = map.rows.len();
        let w = (cols as f64) * f64::from(map.tile_size[0]) * scale[0].abs();
        let h = (rows as f64) * f64::from(map.tile_size[1]) * scale[1].abs();
        if w <= f64::from(canvas_w) && h <= f64::from(canvas_h) {
            continue;
        }
        let b = [origin[0], origin[1], origin[0] + w, origin[1] + h];
        union = Some(match union {
            None => b,
            Some(u) => [
                u[0].min(b[0]),
                u[1].min(b[1]),
                u[2].max(b[2]),
                u[3].max(b[3]),
            ],
        });
    }
    union
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_to_canvas_tracks_scrolling_camera() {
        let cam = CameraView {
            x: 800.0,
            y: 240.0,
            zoom: 1.0,
            rotation_rad: 0.0,
        };
        assert_eq!(
            world_to_canvas([800.0, 240.0], cam, 540, 960),
            [270.0, 480.0]
        );
        let off = world_to_canvas([2000.0, 240.0], cam, 540, 960);
        assert!(off[0] > 540.0);
    }

    #[test]
    fn scrolling_tilemap_prevents_false_out_of_bounds_while_static_scene_flags_it() {
        let scrolling = serde_json::json!({
            "version": 1,
            "name": "scroll",
            "canvas": { "width": 320, "height": 240 },
            "root_entities": [
                {
                    "id": 1,
                    "components": {
                        "Transform": { "x": 0.0, "y": 0.0 },
                        "Tilemap": {
                            "tile_size": [16.0, 16.0],
                            "legend": {},
                            "rows": vec![".".repeat(40); 20]
                        }
                    }
                }
            ]
        });
        let scene: mp_schema::Scene = serde_json::from_value(scrolling).expect("scene parses");
        let app = GameApp::from_scene(scene, 1).expect("app");
        assert!(
            !is_out_of_bounds(&app, [500.0, 120.0], 320, 240),
            "inside large scrolling tilemap must not be marked out of bounds"
        );
        assert!(
            is_out_of_bounds(&app, [900.0, 120.0], 320, 240),
            "beyond tilemap bounds must still be marked out of bounds"
        );

        let static_scene: mp_schema::Scene = serde_json::from_value(serde_json::json!({
            "version": 1,
            "name": "static",
            "canvas": { "width": 320, "height": 240 },
            "root_entities": []
        }))
        .unwrap();
        let static_app = GameApp::from_scene(static_scene, 1).unwrap();
        assert!(is_out_of_bounds(&static_app, [500.0, 120.0], 320, 240));
    }
}
