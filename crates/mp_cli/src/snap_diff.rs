//! Image delta reporting and optional scene-entity intersection (`mp snap --diff A B`).

use std::path::Path;

use mp_runtime::viewport::canvas_rect_to_physical;
use mp_tools::png_ops::{diff_rgba, read_png};
use serde_json::json;

use crate::{CliError, print_json, print_json_verbose};

pub struct DiffOptions<'a> {
    pub a_path: &'a Path,
    pub b_path: &'a Path,
    pub scene_path: Option<&'a Path>,
    pub tick: u64,
    pub seed: Option<u64>,
    pub date: Option<&'a str>,
    pub verbose: bool,
    pub json_output: bool,
}

/// Compare two PNG files and optionally list visible entities/widgets overlapping `dirty_bbox`.
pub fn run_diff(opts: DiffOptions<'_>) -> Result<u8, CliError> {
    let a = read_png(opts.a_path).map_err(CliError::validation)?;
    let b = read_png(opts.b_path).map_err(CliError::validation)?;
    let diff = diff_rgba(&a, &b, 1).map_err(CliError::validation)?;

    let mut affected_entities = Vec::new();
    if let (Some(dirty), Some(scene)) = (diff.dirty_bbox, opts.scene_path) {
        let app = crate::load_snap_app(scene, opts.tick, opts.seed, opts.date)?;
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

    if opts.json_output {
        let value = json!({
            "ok": true,
            "width": diff.width,
            "height": diff.height,
            "changed_pixels": diff.changed_pixels,
            "changed_pct": diff.changed_pct,
            "dirty_bbox": diff.dirty_bbox,
            "affected_entities": affected_entities,
        });
        if opts.verbose {
            print_json_verbose(&value);
        } else {
            print_json(&value);
        }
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
    Ok(0)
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
