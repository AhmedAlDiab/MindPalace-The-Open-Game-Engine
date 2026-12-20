//! CLI wrapper and shared `SpatialBox` collector for `mp snap --query`.

use std::path::Path;

use mp_runtime::GameApp;
use mp_runtime::ui::{prepare_ui, styled_ui_for};
use mp_schema::ShapeSdf;
use mp_tools::snap_query::{SpatialBox, parse_and_eval_queries};
use serde_json::json;

use crate::{CliError, EXIT_VALIDATION, print_json, print_json_verbose};

/// Collect named UI widgets, UI texts, and scene entities with canvas rects.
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

/// Entry point for `mp snap --scene FILE --query EXPR...`.
pub fn run_queries(
    scene_path: &Path,
    tick: u64,
    seed: Option<u64>,
    date: Option<&str>,
    queries: &[String],
    verbose: bool,
    json_output: bool,
) -> Result<u8, CliError> {
    let resolved;
    let scene_path = if scene_path.is_dir() {
        resolved = crate::project::resolve_scene(scene_path)?;
        resolved.as_path()
    } else {
        scene_path
    };
    if let Some((root, package)) = crate::project::compiled_runner(scene_path) {
        let mut args = vec![
            "--scene".to_owned(),
            crate::absolute_path(scene_path)?.display().to_string(),
            "--tick".to_owned(),
            tick.to_string(),
        ];
        if let Some(seed) = seed {
            args.extend(["--seed".to_owned(), seed.to_string()]);
        }
        if let Some(date) = date {
            args.extend(["--date".to_owned(), date.to_owned()]);
        }
        for q in queries {
            args.extend(["--query".to_owned(), q.clone()]);
        }
        if json_output {
            args.push("--json".to_owned());
        }
        if verbose {
            args.push("--verbose".to_owned());
        }
        return crate::run_compiled(&root, &package, "snap", args);
    }

    let app = crate::load_snap_app(scene_path, tick, seed, date)?;
    let canvas = (
        app.scene().canvas.width.max(1),
        app.scene().canvas.height.max(1),
    );
    let boxes = collect_spatial_boxes(&app, canvas);
    let results = parse_and_eval_queries(queries, &boxes, [canvas.0 as f32, canvas.1 as f32])
        .map_err(CliError::validation)?;
    let failed = results.iter().filter(|r| !r.passed).count();
    let ok = failed == 0;
    if json_output {
        let value = json!({
            "ok": ok,
            "scene": scene_path.display().to_string(),
            "tick": app.tick(),
            "query_count": results.len(),
            "failed_count": failed,
            "results": results,
        });
        if verbose {
            print_json_verbose(&value);
        } else {
            print_json(&value);
        }
    } else {
        for r in &results {
            let tag = if r.passed { "PASS" } else { "FAIL" };
            println!("[{tag}] {} ({})", r.query, r.detail);
        }
    }
    Ok(if ok { 0 } else { EXIT_VALIDATION })
}
