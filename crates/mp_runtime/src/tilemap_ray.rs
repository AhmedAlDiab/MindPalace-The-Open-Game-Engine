//! Bounded Amanatides-Woo DDA raycast against solid tilemap cells.

use mp_core::Ray2d;
use mp_schema::{Tilemap, Transform};

use super::{TileRayHit, build_lut, eff_tile_size, lookup_cell};

/// Amanatides-Woo DDA raycast against solid tiles with strict step and NaN guards.
pub fn raycast_solid(
    tm: &Tilemap,
    tr: &Transform,
    ray: Ray2d,
    max_distance: f32,
) -> Option<TileRayHit> {
    if !max_distance.is_finite()
        || max_distance < 0.0
        || !ray.origin[0].is_finite()
        || !ray.origin[1].is_finite()
        || !ray.dir[0].is_finite()
        || !ray.dir[1].is_finite()
    {
        return None;
    }
    let len_sq = ray.dir[0] * ray.dir[0] + ray.dir[1] * ray.dir[1];
    if len_sq <= 1e-12 || !len_sq.is_finite() {
        return None;
    }
    let inv_len = len_sq.sqrt().recip();
    let (dx, dy) = (ray.dir[0] * inv_len, ray.dir[1] * inv_len);
    let (tw, th) = eff_tile_size(tm, tr)?;
    let max_cols = tm.rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let max_rows = tm.rows.len();
    if max_cols == 0 || max_rows == 0 {
        return None;
    }
    let lut = build_lut(tm);

    let start_col = ((ray.origin[0] - tr.x) / tw).floor();
    let start_row = ((ray.origin[1] - tr.y) / th).floor();
    if start_col >= 0.0
        && start_row >= 0.0
        && let Some((true, tag)) = lookup_cell(tm, &lut, start_col as usize, start_row as usize)
    {
        return Some(TileRayHit {
            col: start_col as u32,
            row: start_row as u32,
            tag,
            distance: 0.0,
            point: ray.origin,
            normal: [0.0, 0.0],
        });
    }

    let (bx0, by0) = (tr.x, tr.y);
    let (bx1, by1) = (bx0 + max_cols as f32 * tw, by0 + max_rows as f32 * th);
    let (mut t_min, mut t_max) = (0.0_f32, max_distance);
    let mut enter_normal = [0.0_f32, 0.0_f32];
    for (axis, (orig, dir, lo, hi)) in
        [(ray.origin[0], dx, bx0, bx1), (ray.origin[1], dy, by0, by1)]
            .into_iter()
            .enumerate()
    {
        if dir.abs() <= 1e-8 {
            if orig < lo || orig > hi {
                return None;
            }
        } else {
            let (t1, t2) = ((lo - orig) / dir, (hi - orig) / dir);
            let (near, far, n) = if t1 <= t2 {
                (t1, t2, -1.0)
            } else {
                (t2, t1, 1.0)
            };
            if near > t_min {
                t_min = near;
                enter_normal = if axis == 0 { [n, 0.0] } else { [0.0, n] };
            }
            t_max = t_max.min(far);
            if t_min > t_max {
                return None;
            }
        }
    }

    let eps = 1e-5_f32;
    let entry = [
        ray.origin[0] + dx * (t_min + eps),
        ray.origin[1] + dy * (t_min + eps),
    ];
    let mut col = (((entry[0] - bx0) / tw).floor() as i32).clamp(0, max_cols as i32 - 1);
    let mut row = (((entry[1] - by0) / th).floor() as i32).clamp(0, max_rows as i32 - 1);
    let (step_x, step_y) = (if dx > 0.0 { 1 } else { -1 }, if dy > 0.0 { 1 } else { -1 });
    let t_delta_x = if dx.abs() > 1e-8 {
        (tw / dx).abs()
    } else {
        f32::INFINITY
    };
    let t_delta_y = if dy.abs() > 1e-8 {
        (th / dy).abs()
    } else {
        f32::INFINITY
    };
    let next_x = bx0 + (col + i32::from(step_x > 0)) as f32 * tw;
    let next_y = by0 + (row + i32::from(step_y > 0)) as f32 * th;
    let mut t_max_x = if dx.abs() > 1e-8 {
        (next_x - ray.origin[0]) / dx
    } else {
        f32::INFINITY
    };
    let mut t_max_y = if dy.abs() > 1e-8 {
        (next_y - ray.origin[1]) / dy
    } else {
        f32::INFINITY
    };
    let (mut t, mut normal) = (t_min, enter_normal);
    let max_steps = max_cols.saturating_add(max_rows).saturating_add(4);
    for _ in 0..max_steps {
        if t > max_distance
            || col < 0
            || row < 0
            || col >= max_cols as i32
            || row >= max_rows as i32
        {
            break;
        }
        if let Some((true, tag)) = lookup_cell(tm, &lut, col as usize, row as usize) {
            let d = t.clamp(0.0, max_distance);
            return Some(TileRayHit {
                col: col as u32,
                row: row as u32,
                tag,
                distance: d,
                point: [ray.origin[0] + dx * d, ray.origin[1] + dy * d],
                normal,
            });
        }
        if t_max_x < t_max_y {
            t = t_max_x;
            t_max_x += t_delta_x;
            col += step_x;
            normal = [-(step_x as f32), 0.0];
        } else {
            t = t_max_y;
            t_max_y += t_delta_y;
            row += step_y;
            normal = [0.0, -(step_y as f32)];
        }
    }
    None
}
