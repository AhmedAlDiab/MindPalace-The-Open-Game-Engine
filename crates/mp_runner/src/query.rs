//! Compiled-runner entry point and `SpatialBox` collector for `snap --query`.

use std::path::Path;

use mp_runtime::ui::{prepare_ui, styled_ui_for};
use mp_runtime::{GameApp, GamePlugin};
use mp_schema::ShapeSdf;
use mp_tools::snap_query::{SpatialBox, parse_and_eval_queries};
use serde_json::json;

use crate::host::{Args, RunnerError, load_app, load_scene, print_json_capped, validate_ticks};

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
            });
        }
    }
    for def in &app.scene().root_entities {
        collect_entity_boxes(app, def, &mut boxes);
    }
    boxes
}

fn collect_entity_boxes(app: &GameApp, def: &mp_schema::EntityDef, out: &mut Vec<SpatialBox>) {
    if let Some(name) = def.name.as_deref()
        && let Some(entity) = app.find_named(name)
        && let Some(tr) = app.world_transform(entity)
    {
        let (w, h) = if let Ok(shape) = app.world().get::<&ShapeSdf>(entity) {
            (shape.size[0], shape.size[1])
        } else {
            (0.0, 0.0)
        };
        let sw = (w * tr.scale_x.abs()).max(0.0);
        let sh = (h * tr.scale_y.abs()).max(0.0);
        out.push(SpatialBox {
            name: name.to_owned(),
            kind: "entity".to_owned(),
            rect: [tr.x - sw * 0.5, tr.y - sh * 0.5, sw, sh],
            visible: true,
        });
    }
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
    let seed = args.number(
        "--seed",
        mp_tools::launch_defaults::effective_seed(None, defaults.sim.as_ref()),
    )?;
    let mut app = load_app::<G>(scene_path, seed)?;
    if let Some(text) = args.value("--date").or_else(|| {
        defaults
            .sim
            .as_ref()
            .and_then(|sim| sim.default_date.as_deref())
    }) {
        let date = mp_runtime::calendar::parse_utc_date(text)
            .ok_or_else(|| RunnerError::validation(format!("invalid --date value: {text}")))?;
        app.set_utc_date_override(Some(date));
    }
    app.run_ticks(tick);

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
