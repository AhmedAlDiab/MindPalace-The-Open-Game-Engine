//! Image delta reporting and optional scene-entity intersection (`mp snap --diff A B`).

use std::path::Path;

use mp_runtime::viewport::canvas_rect_to_physical;
use mp_tools::png_ops::{diff_rgba, read_png};
use serde_json::json;

use crate::{CliError, EXIT_DIVERGENCE, failure_fields, print_json_with};

pub struct DiffOptions<'a> {
    pub a_path: &'a Path,
    pub b_path: &'a Path,
    pub fail_on_change: bool,
    pub scene_path: Option<&'a Path>,
    pub tick: u64,
    pub seed: Option<u64>,
    pub date: Option<&'a str>,
    pub verbose: bool,
    pub json_output: bool,
}

/// Compare two PNG files and optionally list visible entities/widgets overlapping `dirty_bbox`.
pub fn run_diff(opts: DiffOptions<'_>) -> Result<u8, CliError> {
    let read = |path: &Path| {
        read_png(path).map_err(|error| match path.try_exists() {
            Ok(false) => CliError::asset(error),
            _ => CliError::validation(error),
        })
    };
    let a = read(opts.a_path)?;
    let b = read(opts.b_path)?;
    let diff = diff_rgba(&a, &b, 1).map_err(CliError::validation)?;

    let mut affected_entities = Vec::new();
    if let Some(scene) = opts.scene_path {
        let app = crate::load_snap_app(scene, opts.tick, opts.seed, opts.date)?;
        if let Some(dirty) = diff.dirty_bbox {
            let canvas = (
                app.scene().canvas.width.max(1),
                app.scene().canvas.height.max(1),
            );
            let canvas_f = [canvas.0 as f32, canvas.1 as f32];
            let boxes = crate::snap_query::collect_spatial_boxes(&app, canvas);
            let surface = [a.width, a.height];
            for entry in boxes.into_iter().filter(|entry| entry.visible) {
                let proj = canvas_rect_to_physical(entry.rect, surface, canvas_f);
                if rects_intersect(proj, dirty) {
                    affected_entities.push(entry.name);
                }
            }
        }
    }

    let failed = opts.fail_on_change && diff.changed_pixels > 0;
    if opts.json_output {
        let mut value = json!({
            "ok": !failed,
            "width": diff.width,
            "height": diff.height,
            "changed_pixels": diff.changed_pixels,
            "changed_pct": diff.changed_pct,
            "dirty_bbox": diff.dirty_bbox,
            "scene_compared": opts.scene_path.is_some(),
            "affected_entities": opts.scene_path.map(|_| affected_entities),
        });
        if failed {
            failure_fields(&mut value, EXIT_DIVERGENCE, "snapshot pixels differ");
        }
        print_json_with(&value, opts.verbose);
    } else {
        println!(
            "diff {}x{}: {} px ({:.4}%), bbox={:?}, affected={:?}",
            diff.width,
            diff.height,
            diff.changed_pixels,
            diff.changed_pct,
            diff.dirty_bbox,
            affected_entities
        );
    }
    Ok(if failed { EXIT_DIVERGENCE } else { 0 })
}

fn rects_intersect(a: [i32; 4], b: [u32; 4]) -> bool {
    let ax0 = a[0] as i64;
    let ay0 = a[1] as i64;
    let ax1 = ax0 + a[2] as i64;
    let ay1 = ay0 + a[3] as i64;
    let bx0 = b[0] as i64;
    let by0 = b[1] as i64;
    let bx1 = bx0 + b[2] as i64;
    let by1 = by0 + b[3] as i64;
    ax0 < bx1 && ax1 > bx0 && ay0 < by1 && ay1 > by0
}
