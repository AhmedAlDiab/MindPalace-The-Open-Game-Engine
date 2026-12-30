//! Compiled-runner entry point and `SpatialBox` collector for `snap --query`.

use std::{collections::BTreeMap, path::Path};

use mp_render_2d::{emit_tilemap_quads, frame_uv, layout_text, nine_slice_insets};
use mp_runtime::ui::{prepare_ui, styled_ui_for};
use mp_runtime::{GameApp, GamePlugin, frame_placement};
use mp_schema::{NineSlice, ScreenSpace, ShapeSdf, SpriteRenderer, TextMsdf, Tilemap};
use mp_tools::snap_query::{SpatialBox, parse_and_eval_queries};
use serde_json::json;

use crate::host::{
    Args, RunnerError, SIM_DEFAULT_DATE, load_app, load_scene, print_json_capped, validate_ticks,
};

pub(crate) fn collect_spatial_boxes(app: &GameApp, canvas: (u32, u32)) -> Vec<SpatialBox> {
    let mut boxes = Vec::new();
    if let Some((mut tree, _theme, _font)) = styled_ui_for(app) {
        prepare_ui(&mut tree, app, canvas);
        for w in 0..tree.widgets().len() as u16 {
            let Some(slot) = tree.widgets().slot(w) else {
                continue;
            };
            let Some(name) = tree
                .widgets()
                .name_for_widget(w)
                .or_else(|| tree.widgets().name_for_node(slot.node))
            else {
                continue;
            };
            let Some(r) = tree.effective_rect(slot.node) else {
                continue;
            };
            let visible = !tree.node_hidden(slot.node)
                && !tree.inside_closed_modal(slot.node)
                && !tree.pin_state(slot.node).0;
            boxes.push(SpatialBox {
                name: name.to_owned(),
                kind: format!("{:?}", slot.kind).to_ascii_lowercase(),
                rect: [r.x, r.y, r.width, r.height],
                visible,
                text: (!slot.label.is_empty()).then(|| slot.label.as_str().to_owned()),
            });
        }
        for t in tree.widgets().texts() {
            let Some(name) = tree.widgets().name_for_node(t.node) else {
                continue;
            };
            let Some(r) = tree.effective_rect(t.node) else {
                continue;
            };
            let visible = !tree.node_hidden(t.node)
                && !tree.inside_closed_modal(t.node)
                && !tree.pin_state(t.node).0;
            boxes.push(SpatialBox {
                name: name.to_owned(),
                kind: "text".to_owned(),
                rect: [r.x, r.y, r.width, r.height],
                visible,
                text: (!t.text.is_empty()).then(|| t.text.as_str().to_owned()),
            });
        }
    }
    // The snapshot exposes the runtime's ID-to-name mapping, not just authored root names.
    let names: BTreeMap<_, _> = app
        .snapshot()
        .entities
        .into_iter()
        .filter_map(|entity| entity.name.map(|name| (entity.id, name)))
        .collect();
    for id in app.world().ids() {
        let name = names.get(&id.raw()).map(String::as_str);
        collect_entity_boxes(app, id, name, &mut boxes, canvas);
    }
    boxes
}

fn collect_entity_boxes(
    app: &GameApp,
    id: mp_core::StableId,
    name: Option<&str>,
    out: &mut Vec<SpatialBox>,
    canvas: (u32, u32),
) {
    let Some(e) = app.entity(id) else {
        return;
    };
    let transform = app.world_transform(id);
    let has_transform = transform.is_some();
    let tr = transform.unwrap_or_default();
    let world = app.world().world();
    let canvas = [canvas.0 as f32, canvas.1 as f32];
    let camera = world
        .get::<&ScreenSpace>(e)
        .is_err()
        .then(|| app.camera_view());
    let (sin, cos) = mp_core::sin_cos_rad(tr.rot);
    let origin = [tr.x, tr.y];
    let rotate_about = |[cx, cy]: [f32; 2], [x, y]: [f32; 2]| -> [f32; 2] {
        [cx + cos * x - sin * y, cy + sin * x + cos * y]
    };
    let mut min = [f32::INFINITY; 2];
    let mut max = [f32::NEG_INFINITY; 2];
    let mut hidden = None;
    let mut visible = false;
    let mut add_corners = |points: [[f32; 2]; 4], emitted: bool| {
        let mut lo = [f32::INFINITY; 2];
        let mut hi = [f32::NEG_INFINITY; 2];
        for p in points {
            let [x, y] = camera.map_or(p, |view| view.world_to_screen(p, canvas));
            if !x.is_finite() || !y.is_finite() {
                return;
            }
            lo = [lo[0].min(x), lo[1].min(y)];
            hi = [hi[0].max(x), hi[1].max(y)];
        }
        if !emitted {
            // Keep the first hidden target's placement only as a fallback.
            hidden.get_or_insert((lo, hi));
            return;
        }
        min = [min[0].min(lo[0]), min[1].min(lo[1])];
        max = [max[0].max(hi[0]), max[1].max(hi[1])];
        // Empty space between disjoint quads does not make the entity visible.
        visible |= lo[0].max(0.) < hi[0].min(canvas[0]) && lo[1].max(0.) < hi[1].min(canvas[1]);
    };
    let scale_visible =
        tr.scale_x.is_finite() && tr.scale_y.is_finite() && tr.scale_x != 0.0 && tr.scale_y != 0.0;
    let component_visible = !world.get::<&mp_schema::Visible>(e).is_ok_and(|v| !v.0);
    let mut add_quad = |center, [hw, hh]: [f32; 2], emitted| {
        if !(scale_visible && hw.is_finite() && hh.is_finite() && hw > 0. && hh > 0.) {
            return;
        }
        let corners = [[-hw, -hh], [hw, -hh], [hw, hh], [-hw, hh]];
        add_corners(
            corners.map(|p| rotate_about(center, p)),
            emitted && has_transform && component_visible,
        );
    };
    let [sx, sy] = [tr.scale_x.abs(), tr.scale_y.abs()];
    let atlas = |reference: &str| app.atlas_assets().find(|a| a.reference == reference);
    // Component order determines the label, not which geometry contributes.
    let mut kind = None;
    if let Ok(v) = world.get::<&ShapeSdf>(e) {
        kind.get_or_insert("shape");
        add_quad(
            origin,
            [v.size[0] * sx * 0.5, v.size[1] * sy * 0.5],
            v.fill[3] > 0. || (v.border_width > 0. && v.border[3] > 0.),
        );
    }
    if let Ok(v) = world.get::<&SpriteRenderer>(e) {
        kind.get_or_insert("sprite");
        if let Some(a) = atlas(&v.atlas)
            && frame_uv(&a.meta, &v.frame).is_some()
            && let Some(frame) = a.meta.frames.get(&v.frame)
        {
            let (center, size) = frame_placement(frame, &tr);
            add_quad(center, size.map(|v| v * 0.5), v.color[3] > 0.);
        }
    }
    if let Ok(v) = world.get::<&NineSlice>(e) {
        kind.get_or_insert("nine_slice");
        if let Some(a) = atlas(&v.atlas)
            && frame_uv(&a.meta, &v.frame).is_some()
            && nine_slice_insets(&a.meta, &v.frame, v.border).is_some()
            && let Some(frame) = a.meta.frames.get(&v.frame)
        {
            add_quad(
                origin,
                [frame.w as f32 * sx * 0.5, frame.h as f32 * sy * 0.5],
                v.color[3] > 0.,
            );
        }
    }
    if let Ok(v) = world.get::<&TextMsdf>(e) {
        kind.get_or_insert("text");
        if has_transform
            && scale_visible
            && component_visible
            && v.color[3] > 0.
            && !v.text.is_empty()
            && let Some(font) = app.font_asset(&v.font)
        {
            for glyph in layout_text(
                &font.meta,
                font.texture_slot_id,
                &v.text,
                origin,
                v.size,
                v.color,
                v.z_layer,
                v.max_width,
                v.align,
            ) {
                // Layout emits axis-aligned glyphs. Signed scale moves each center;
                // reflecting its centered corners only permutes the four points.
                let m = glyph.model_matrix;
                let offset = [(m[12] - tr.x) * tr.scale_x, (m[13] - tr.y) * tr.scale_y];
                let center =
                    if tr.rot == 0. && sx == 1. && sy == 1. && tr.scale_x > 0. && tr.scale_y > 0. {
                        [m[12], m[13]]
                    } else {
                        rotate_about(origin, offset)
                    };
                add_quad(center, [m[0] * sx, m[5] * sy], true);
            }
        }
    }
    if let Ok(tm) = world.get::<&Tilemap>(e) {
        kind.get_or_insert("tilemap");
        if has_transform && scale_visible && component_visible {
            let atlas_pair = tm
                .atlas
                .as_deref()
                .and_then(atlas)
                .map(|a| (&a.meta, a.texture_slot_id));
            let (w, h) = app.canvas_size();
            let bounds = match camera {
                None => Some([0., 0., w as f32, h as f32]),
                Some(cam) if cam.rotation_rad == 0. && cam.zoom.is_finite() && cam.zoom > 0. => {
                    let hw = (w as f32 * 0.5) / cam.zoom;
                    let hh = (h as f32 * 0.5) / cam.zoom;
                    Some([cam.x - hw, cam.y - hh, cam.x + hw, cam.y + hh])
                }
                Some(_) => None,
            };
            let mut quads = Vec::new();
            emit_tilemap_quads(
                &tm,
                origin,
                [tr.scale_x, tr.scale_y],
                atlas_pair,
                bounds,
                &mut quads,
            );
            for quad in quads {
                // The emitter has already placed and scaled each axis-aligned cell.
                let m = quad.model_matrix;
                if m[0] > 0. && m[5] > 0. {
                    let corners = [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]];
                    add_corners(
                        corners.map(|[x, y]| {
                            [m[12] + x * m[0] + y * m[4], m[13] + x * m[1] + y * m[5]]
                        }),
                        true,
                    );
                }
            }
        }
    }
    let Some(kind) = kind else {
        return;
    };
    if !min[0].is_finite()
        && let Some(fallback) = hidden
    {
        (min, max) = fallback;
    }
    let rect = [min[0], min[1], max[0] - min[0], max[1] - min[1]];
    let finite = rect.iter().all(|v| v.is_finite());
    let text = world
        .get::<&TextMsdf>(e)
        .ok()
        .filter(|t| !t.text.is_empty())
        .map(|t| t.text.clone());
    out.push(SpatialBox {
        name: name.map_or_else(|| format!("#{}", id.raw()), str::to_owned),
        kind: kind.to_owned(),
        rect: if finite { rect } else { [0.; 4] },
        visible: finite && visible,
        text,
    });
}

pub(crate) fn run_queries<G: GamePlugin + Default>(
    args: &Args,
    queries: &[String],
) -> Result<(), RunnerError> {
    let scene_path = args
        .value("--scene")
        .map(Path::new)
        .or_else(|| args.positional.as_deref().map(Path::new))
        .ok_or_else(|| RunnerError::validation("snap --query requires --scene FILE"))?;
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
    let mut app = load_app::<G>(scene_path, seed)?;
    let date = resolve_query_date(
        args.value("--date")
            .or_else(|| script.as_ref().and_then(|s| s.date.as_deref())),
        defaults
            .sim
            .as_ref()
            .and_then(|sim| sim.default_date.as_deref()),
    )?;
    app.set_utc_date_override(Some(date));
    if let Some(script) = script {
        mp_runtime::replay::run_replay(&mut app, Some(script), tick);
    } else if tick == 0 {
        app.prepare_initial_frame();
    } else {
        app.run_ticks(tick);
    }

    let boxes = collect_spatial_boxes(&app, canvas);
    let results = parse_and_eval_queries(queries, &boxes, [canvas.0 as f32, canvas.1 as f32])
        .map_err(RunnerError::validation)?;
    let failed = results.iter().filter(|r| !r.passed).count();
    let ok = failed == 0;
    if args.flag("--json") {
        let value = json!({
            "ok": ok,
            "scene": scene_path.display().to_string(),
            "tick": app.tick(),
            "query_count": results.len(),
            "failed_count": failed,
            "results": results,
        });
        print_json_capped(&value, args.flag("--verbose"));
    } else {
        for r in &results {
            let tag = if r.passed { "PASS" } else { "FAIL" };
            println!("[{tag}] {} ({})", r.query, r.detail);
        }
    }
    if ok {
        Ok(())
    } else {
        Err(RunnerError::validation(format!(
            "{failed} spatial query assertion(s) failed"
        )))
    }
}

fn resolve_query_date(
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
    fn projects_world_corners_but_leaves_screen_space_unchanged() {
        let scene = serde_json::from_value(json!({
            "name": "query_camera",
            "canvas": {"width": 100, "height": 100},
            "root_entities": [
                {"id": 41, "components": {
                    "Transform": {"x": 50, "y": 50, "scale_x": -1},
                    "ShapeSdf": {"shape": "rounded_rect", "size": [20, 8]}
                }},
                {"name": "hud", "components": {
                    "Transform": {"x": 50, "y": 50}, "ScreenSpace": {},
                    "ShapeSdf": {"shape": "rounded_rect", "size": [20, 8]}
                }},
                {"name": "transparent", "components": {
                    "Transform": {"x": 50, "y": 50},
                    "ShapeSdf": {"shape": "rounded_rect", "size": [20, 8],
                                 "fill": [1, 1, 1, 0], "border": [1, 1, 1, 1],
                                 "border_width": 0}
                }},
                {"name": "edge_only", "components": {
                    "Transform": {"x": -10, "y": 50}, "ScreenSpace": {},
                    "ShapeSdf": {"shape": "rounded_rect", "size": [20, 8]}
                }}
            ]
        }))
        .unwrap();
        let mut app = GameApp::from_scene(scene, 42).unwrap();
        let rig = app.camera_rig_mut();
        rig.set_zoom(3.);
        rig.set_shake_config(mp_runtime::CameraShakeConfig {
            max_offset_px: [0.; 2],
            max_rotation_rad: 0.35,
            decay_per_sec: 0.,
        });
        rig.add_trauma(1.);
        app.run_ticks(1);
        let camera = app.camera_view();
        assert_ne!(camera.rotation_rad, 0.);
        // Move the projected center to (-14, 50): only the zoomed box reaches the canvas.
        let position = camera.screen_to_world([114., 50.], [100.; 2]);
        app.camera_rig_mut().set_position(position);

        let boxes = collect_spatial_boxes(&app, (100, 100));
        let get = |name| boxes.iter().find(|b| b.name == name).unwrap();
        let (s, c) = mp_core::sin_cos_rad(camera.rotation_rad);
        let ex = 3. * (10. * c.abs() + 4. * s.abs());
        let ey = 3. * (10. * s.abs() + 4. * c.abs());
        let world = get("#41");
        let expected = [-14. - ex, 50. - ey, 2. * ex, 2. * ey];
        for (actual, expected) in world.rect.into_iter().zip(expected) {
            assert!((actual - expected).abs() < 0.001, "{actual} != {expected}");
        }
        assert!(world.visible);
        assert_eq!(get("hud").rect, [40., 46., 20., 8.]);
        assert!(get("hud").visible);
        assert!(!get("transparent").visible);
        assert!(!get("edge_only").visible);
    }

    #[test]
    fn transparent_fill_with_zero_width_opaque_border_is_hidden() {
        let scene = serde_json::from_value(json!({
            "name": "zero_border_query",
            "canvas": {"width": 100, "height": 100},
            "root_entities": [{"name": "zero_border", "components": {
                "Transform": {"x": 50, "y": 50}, "ScreenSpace": {},
                "ShapeSdf": {"shape": "rounded_rect", "size": [20, 8],
                             "fill": [1, 1, 1, 0], "border": [1, 1, 1, 1],
                             "border_width": 0}
            }}]
        }))
        .unwrap();
        let app = GameApp::from_scene(scene, 42).unwrap();
        let boxes = collect_spatial_boxes(&app, (100, 100));
        let target = boxes.iter().find(|b| b.name == "zero_border").unwrap();
        assert!(!target.visible);
        assert_eq!(target.rect, [40., 46., 20., 8.]);
    }

    #[test]
    fn offset_sprite_and_aligned_text_use_emitted_geometry() {
        struct Assets;
        impl mp_platform::AssetSource for Assets {
            fn read_bytes(&self, path: &std::path::Path) -> std::io::Result<Vec<u8>> {
                let path = path.to_string_lossy();
                let json = if path.ends_with("ui.atlas.json") {
                    r#"{"version":1,"image":"ui.rgba","width":64,"height":64,"frames":{"trim":{"x":0,"y":0,"w":10,"h":8,"source_w":20,"source_h":16,"trim_x":6,"trim_y":2}}}"#
                } else if path.ends_with("font.msdf.json") {
                    r#"{"version":1,"image":"font.msdf.rgba","width":64,"height":64,"size":10.0,"px_range":4.0,"line_height":12.0,"glyphs":{"A":{"x":0,"y":0,"w":4,"h":6,"advance":8.0,"offset_x":1.0,"offset_y":-6.0}}}"#
                } else {
                    return Err(std::io::ErrorKind::NotFound.into());
                };
                Ok(json.as_bytes().to_vec())
            }
        }
        let scene = serde_json::from_value(json!({
            "name":"query_geometry", "canvas":{"width":100,"height":100},
            "root_entities":[
                {"name":"trimmed","components":{"Transform":{"x":50,"y":50},"ScreenSpace":{},"SpriteRenderer":{"atlas":"ui.atlas.json","frame":"trim"}}},
                {"name":"mixed","components":{
                    "Transform":{"x":50,"y":50}, "ScreenSpace":{},
                    "ShapeSdf":{"shape":"rounded_rect","size":[20,8]},
                    "SpriteRenderer":{"atlas":"ui.atlas.json","frame":"trim"}
                }},
                {"name":"sprite_only_visible","components":{
                    "Transform":{"x":50,"y":50}, "ScreenSpace":{},
                    "ShapeSdf":{"shape":"rounded_rect","size":[80,80],"fill":[1,1,1,0],"border_width":0},
                    "SpriteRenderer":{"atlas":"ui.atlas.json","frame":"trim"}
                }},
                {"name":"aligned","components":{"Transform":{"x":50,"y":70},"ScreenSpace":{},"TextMsdf":{"font":"font.msdf.json","text":"A","size":10,"align":"right"}}}
            ]
        })).unwrap();
        let app = GameApp::from_scene_with_source(
            scene,
            42,
            std::sync::Arc::new(Assets),
            "scenes/main.scene.json",
        )
        .unwrap();
        let boxes = collect_spatial_boxes(&app, (100, 100));
        let sprite = boxes.iter().find(|b| b.name == "trimmed").unwrap();
        assert_eq!(sprite.rect, [46., 44., 10., 8.]);
        assert!(sprite.visible);
        let mut mixed = boxes.iter().filter(|b| b.name == "mixed");
        let union = mixed.next().unwrap();
        assert!(mixed.next().is_none());
        assert_eq!(union.kind, "shape");
        assert_eq!(union.rect, [40., 44., 20., 10.]);
        assert!(union.visible);
        let later = boxes
            .iter()
            .find(|b| b.name == "sprite_only_visible")
            .unwrap();
        assert_eq!(later.rect, sprite.rect);
        assert!(later.visible);
        let text = boxes.iter().find(|b| b.name == "aligned").unwrap();
        assert_eq!(text.rect, [43., 64., 4., 6.]);
        assert!(text.visible);
    }

    #[test]
    fn tilemap_bounds_use_only_emitted_cells_in_camera_or_screen_space() {
        let tiles = |row: &str| {
            json!({
                "tile_size": [5, 8], "rows": [".......", row],
                "legend": {"A": {"color": [1, 0, 0, 1]}, "X": {"color": [1, 0, 0, 0]}}
            })
        };
        let tr = json!({"x": 40, "y": 40, "scale_x": -2, "rot": 0.5});
        let scene = serde_json::from_value(json!({
            "name": "query_tiles", "canvas": {"width": 100, "height": 100},
            "root_entities": [
                {"name": "screen", "components": {
                    "Transform": tr, "ScreenSpace": {}, "Tilemap": tiles(".AX.A.A")
                }},
                {"name": "world", "components": {"Transform": tr, "Tilemap": tiles(".AX.A.A")}},
                {"name": "hidden", "components": {"Transform": tr, "Tilemap": tiles("..X...A")}}
            ]
        }))
        .unwrap();
        let mut app = GameApp::from_scene(scene, 42).unwrap();
        app.camera_rig_mut().set_position([50., 50.]);
        app.camera_rig_mut().set_zoom(2.);
        let boxes = collect_spatial_boxes(&app, (100, 100));
        assert_eq!(boxes.len(), 3);
        let get = |name| boxes.iter().find(|b| b.name == name).unwrap();
        assert_eq!(get("screen").kind, "tilemap");
        assert_eq!(get("screen").rect, [50., 48., 40., 8.]);
        assert!(get("screen").visible);
        assert_eq!(get("world").rect, [50., 46., 20., 16.]);
        assert!(get("world").visible);
        assert_eq!(get("hidden").rect, [0.; 4]);
        assert!(!get("hidden").visible);
    }

    #[test]
    fn queries_resolve_unnamed_authored_and_runtime_drawables_by_live_id() {
        let scene = serde_json::from_value(json!({
            "name": "query_live_ids",
            "canvas": {"width": 100, "height": 100},
            "root_entities": [{"components": {
                "Transform": {"x": 25, "y": 50}, "ScreenSpace": {},
                "ShapeSdf": {"shape": "rounded_rect", "size": [10, 8]}
            }}]
        }))
        .unwrap();
        let mut app = GameApp::from_scene(scene, 42).unwrap();
        let authored = app.world().ids().next().unwrap();
        let (spawned, _) = app.spawn();
        let world = app.world_mut();
        world
            .insert(
                spawned,
                mp_schema::Transform {
                    x: 75.,
                    y: 50.,
                    ..Default::default()
                },
            )
            .unwrap();
        world
            .insert(
                spawned,
                serde_json::from_value::<ScreenSpace>(json!({})).unwrap(),
            )
            .unwrap();
        let shape: ShapeSdf = serde_json::from_value(json!({
            "shape": "rounded_rect", "size": [10, 8]
        }))
        .unwrap();
        world.insert(spawned, shape).unwrap();

        let [a, b] = [authored, spawned].map(|id| format!("#{}", id.raw()));
        let queries = [
            format!("{a} visible"),
            format!("{b} visible"),
            format!("{a} left_of {b}"),
        ];
        let boxes = collect_spatial_boxes(&app, (100, 100));
        let results = parse_and_eval_queries(&queries, &boxes, [100.; 2]).unwrap();
        assert!(results.iter().all(|result| result.passed), "{results:?}");
    }

    #[test]
    fn query_pins_sim_default_date_when_unspecified() {
        assert_eq!(resolve_query_date(None, None).unwrap(), SIM_DEFAULT_DATE);
    }

    #[test]
    fn transformless_drawable_emits_hidden_local_box_at_origin() {
        let scene: mp_schema::Scene = serde_json::from_value(json!({
            "name": "transformless",
            "canvas": {"width": 100, "height": 100},
            "root_entities": []
        }))
        .unwrap();
        let mut app = GameApp::from_scene(scene, 1).unwrap();
        let world = app.world_mut();
        let (bare_id, _) = world.try_spawn().unwrap();
        world
            .insert(
                bare_id,
                serde_json::from_value::<ScreenSpace>(json!({})).unwrap(),
            )
            .unwrap();
        let shape: ShapeSdf = serde_json::from_value(json!({
            "shape": "rounded_rect", "size": [20, 10], "fill": [1, 1, 1, 1]
        }))
        .unwrap();
        world.insert(bare_id, shape).unwrap();

        let boxes = collect_spatial_boxes(&app, (100, 100));
        let label = format!("#{}", bare_id.raw());
        let bare = boxes.iter().find(|b| b.name == label).expect("bare box");
        assert!(!bare.visible);
        assert_eq!(bare.rect, [-10.0, -5.0, 20.0, 10.0]);
    }

    #[test]
    fn visible_false_component_is_hidden() {
        let scene = serde_json::from_value(json!({
            "name": "visible_component_query",
            "canvas": {"width": 100, "height": 100},
            "root_entities": [
                {"name": "hidden", "components": {
                    "Transform": {"x": 50, "y": 50},
                    "ScreenSpace": {},
                    "Visible": false,
                    "ShapeSdf": {"shape": "rounded_rect", "size": [20, 10]}
                }},
                {"name": "shown", "components": {
                    "Transform": {"x": 50, "y": 50},
                    "ScreenSpace": {},
                    "Visible": true,
                    "ShapeSdf": {"shape": "rounded_rect", "size": [20, 10]}
                }}
            ]
        }))
        .unwrap();
        let app = GameApp::from_scene(scene, 42).unwrap();
        let boxes = collect_spatial_boxes(&app, (100, 100));
        let hidden = boxes.iter().find(|b| b.name == "hidden").unwrap();
        let shown = boxes.iter().find(|b| b.name == "shown").unwrap();
        assert!(!hidden.visible);
        assert!(shown.visible);
        assert_eq!(hidden.rect, [40.0, 45.0, 20.0, 10.0]);
    }
}
