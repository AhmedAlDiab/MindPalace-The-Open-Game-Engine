//! Deterministic zero-allocation tilemap collision queries and DDA raycasting.

use mp_core::Aabb2d;

#[path = "tilemap_ray.rs"]
mod ray;
use mp_schema::{Tilemap, Transform};
pub use ray::raycast_solid;

/// One tile returned by [`tile_at`] or [`query_aabb`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileHit {
    /// Column.
    pub col: u32,
    /// Row.
    pub row: u32,
    /// Tag.
    pub tag: u16,
    /// Whether solid is enabled.
    pub solid: bool,
    /// Cell AABB.
    pub cell_aabb: Aabb2d,
}

/// First solid tile struck by [`raycast_solid`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileRayHit {
    /// Column.
    pub col: u32,
    /// Row.
    pub row: u32,
    /// Tag.
    pub tag: u16,
    /// Distance.
    pub distance: f32,
    /// Point.
    pub point: [f32; 2],
    /// Normal.
    pub normal: [f32; 2],
}

pub(crate) fn build_lut(tm: &Tilemap) -> [(bool, u16, bool); 128] {
    // (solid, tag, present_in_legend)
    let mut lut = [(false, 0u16, false); 128];
    for (key, def) in &tm.legend {
        let bytes = key.as_bytes();
        if bytes.len() == 1 && bytes[0] < 128 {
            lut[bytes[0] as usize] = (def.solid, def.tag, true);
        }
    }
    lut
}

pub(crate) fn eff_tile_size(tm: &Tilemap, tr: &Transform) -> Option<(f32, f32)> {
    if !tr.x.is_finite()
        || !tr.y.is_finite()
        || !tr.scale_x.is_finite()
        || !tr.scale_y.is_finite()
        || !tm.tile_size[0].is_finite()
        || !tm.tile_size[1].is_finite()
    {
        return None;
    }
    let tw = tm.tile_size[0] * tr.scale_x.abs();
    let th = tm.tile_size[1] * tr.scale_y.abs();
    (tw > 0.0 && th > 0.0 && tw.is_finite() && th.is_finite()).then_some((tw, th))
}

fn cell_aabb(origin: [f32; 2], tw: f32, th: f32, col: usize, row: usize) -> Aabb2d {
    let x0 = origin[0] + col as f32 * tw;
    let y0 = origin[1] + row as f32 * th;
    Aabb2d::new([x0, y0], [x0 + tw, y0 + th])
}

pub(crate) fn lookup_cell(
    tm: &Tilemap,
    lut: &[(bool, u16, bool); 128],
    col: usize,
    row: usize,
) -> Option<(bool, u16)> {
    let bytes = tm.rows.get(row)?.as_bytes();
    let &b = bytes.get(col)?;
    if b >= 128 {
        return None;
    }
    let (solid, tag, mapped) = lut[b as usize];
    (mapped || b == b' ' || b == b'.').then_some((solid, tag))
}

/// Return the tile under `world_pos`, if within bounds.
pub fn tile_at(tm: &Tilemap, tr: &Transform, world_pos: [f32; 2]) -> Option<TileHit> {
    if !world_pos[0].is_finite() || !world_pos[1].is_finite() {
        return None;
    }
    let (tw, th) = eff_tile_size(tm, tr)?;
    let fc = ((world_pos[0] - tr.x) / tw).floor();
    let fr = ((world_pos[1] - tr.y) / th).floor();
    if fc < 0.0 || fr < 0.0 || !fc.is_finite() || !fr.is_finite() {
        return None;
    }
    let (col, row) = (fc as usize, fr as usize);
    let lut = build_lut(tm);
    let (solid, tag) = lookup_cell(tm, &lut, col, row)?;
    Some(TileHit {
        col: col as u32,
        row: row as u32,
        tag,
        solid,
        cell_aabb: cell_aabb([tr.x, tr.y], tw, th, col, row),
    })
}

/// True if `world_pos` lies inside a solid tile.
pub fn is_solid_at(tm: &Tilemap, tr: &Transform, world_pos: [f32; 2]) -> bool {
    tile_at(tm, tr, world_pos).is_some_and(|h| h.solid)
}

fn aabb_range(
    tm: &Tilemap,
    origin: [f32; 2],
    tw: f32,
    th: f32,
    aabb: Aabb2d,
) -> Option<(usize, usize, usize, usize)> {
    if !aabb.min[0].is_finite()
        || !aabb.min[1].is_finite()
        || !aabb.max[0].is_finite()
        || !aabb.max[1].is_finite()
        || aabb.max[0] < aabb.min[0]
        || aabb.max[1] < aabb.min[1]
        || tm.rows.is_empty()
    {
        return None;
    }
    let r0 = ((aabb.min[1] - origin[1]) / th).floor().max(0.0) as usize;
    let r1 = (((aabb.max[1] - origin[1]) / th).ceil().max(0.0) as usize).min(tm.rows.len());
    let c0 = ((aabb.min[0] - origin[0]) / tw).floor().max(0.0) as usize;
    let c1 = ((aabb.max[0] - origin[0]) / tw).ceil().max(0.0) as usize;
    Some((r0.min(tm.rows.len()), r1, c0, c1))
}

/// Append all overlapping tiles (optionally solid-only) in deterministic row-major order.
pub fn query_aabb(
    tm: &Tilemap,
    tr: &Transform,
    aabb: Aabb2d,
    solid_only: bool,
    out: &mut Vec<TileHit>,
) -> usize {
    let Some((tw, th)) = eff_tile_size(tm, tr) else {
        return 0;
    };
    let Some((r0, r1, c0, c1)) = aabb_range(tm, [tr.x, tr.y], tw, th, aabb) else {
        return 0;
    };
    let lut = build_lut(tm);
    let mut found = 0usize;
    for r in r0..r1 {
        let row_len = tm.rows[r].len();
        for c in c0.min(row_len)..c1.min(row_len) {
            let Some((solid, tag)) = lookup_cell(tm, &lut, c, r) else {
                continue;
            };
            if solid_only && !solid {
                continue;
            }
            let box_cell = cell_aabb([tr.x, tr.y], tw, th, c, r);
            if aabb.min[0] < box_cell.max[0]
                && aabb.max[0] > box_cell.min[0]
                && aabb.min[1] < box_cell.max[1]
                && aabb.max[1] > box_cell.min[1]
            {
                out.push(TileHit {
                    col: c as u32,
                    row: r as u32,
                    tag,
                    solid,
                    cell_aabb: box_cell,
                });
                found += 1;
            }
        }
    }
    found
}

/// Deterministic X-then-Y axis-separated slide against solid tiles.
/// Returns `(resolved_delta, [hit_x, hit_y])` with zero heap allocations.
pub fn resolve_aabb_move(
    tm: &Tilemap,
    tr: &Transform,
    aabb: Aabb2d,
    delta: [f32; 2],
) -> ([f32; 2], [bool; 2]) {
    let Some((tw, th)) = eff_tile_size(tm, tr) else {
        return ([0.0, 0.0], [false, false]);
    };
    if !delta[0].is_finite() || !delta[1].is_finite() {
        return ([0.0, 0.0], [false, false]);
    }
    let lut = build_lut(tm);
    let mut dx = delta[0];
    let mut hit_x = false;
    if dx != 0.0 {
        let moved_x = Aabb2d::new(
            [aabb.min[0] + dx, aabb.min[1]],
            [aabb.max[0] + dx, aabb.max[1]],
        );
        if let Some((r0, r1, c0, c1)) = aabb_range(tm, [tr.x, tr.y], tw, th, moved_x) {
            for r in r0..r1 {
                let len = tm.rows[r].len();
                for c in c0.min(len)..c1.min(len) {
                    if lookup_cell(tm, &lut, c, r).is_some_and(|(s, _)| s) {
                        let tile = cell_aabb([tr.x, tr.y], tw, th, c, r);
                        if moved_x.min[1] < tile.max[1]
                            && moved_x.max[1] > tile.min[1]
                            && moved_x.min[0] < tile.max[0]
                            && moved_x.max[0] > tile.min[0]
                        {
                            if dx > 0.0 {
                                dx = dx.min(tile.min[0] - aabb.max[0]);
                            } else if dx < 0.0 {
                                dx = dx.max(tile.max[0] - aabb.min[0]);
                            }
                            hit_x = true;
                        }
                    }
                }
            }
        }
    }
    let mut dy = delta[1];
    let mut hit_y = false;
    if dy != 0.0 {
        let moved_y = Aabb2d::new(
            [aabb.min[0] + dx, aabb.min[1] + dy],
            [aabb.max[0] + dx, aabb.max[1] + dy],
        );
        if let Some((r0, r1, c0, c1)) = aabb_range(tm, [tr.x, tr.y], tw, th, moved_y) {
            for r in r0..r1 {
                let len = tm.rows[r].len();
                for c in c0.min(len)..c1.min(len) {
                    if lookup_cell(tm, &lut, c, r).is_some_and(|(s, _)| s) {
                        let tile = cell_aabb([tr.x, tr.y], tw, th, c, r);
                        if moved_y.min[0] < tile.max[0]
                            && moved_y.max[0] > tile.min[0]
                            && moved_y.min[1] < tile.max[1]
                            && moved_y.max[1] > tile.min[1]
                        {
                            if dy > 0.0 {
                                dy = dy.min(tile.min[1] - aabb.max[1]);
                            } else if dy < 0.0 {
                                dy = dy.max(tile.max[1] - aabb.min[1]);
                            }
                            hit_y = true;
                        }
                    }
                }
            }
        }
    }
    ([dx, dy], [hit_x, hit_y])
}
