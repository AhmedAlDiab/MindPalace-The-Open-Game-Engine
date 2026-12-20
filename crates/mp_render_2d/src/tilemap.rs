//! Zero-allocation batched tilemap quad emission with view-bounds culling.

use mp_core::Color;
use mp_schema::Tilemap;
use mp_schema::assets::AtlasMeta;

use crate::{QuadInstance, frame_uv};

#[derive(Clone, Copy)]
enum ResolvedTile {
    Sprite {
        uv: [f32; 4],
        color_linear: [f32; 4],
        atlas_id: u32,
    },
    Solid {
        color_linear: [f32; 4],
    },
}

fn srgb_to_linear(color: [f32; 4]) -> [f32; 4] {
    Color::new(color[0], color[1], color[2], color[3]).to_linear()
}

/// Emit visible tilemap quads into `out` with zero heap allocations.
///
/// Uses a 128-entry stack ASCII lookup table so every tile resolves in O(1).
/// All sprite tiles share `(z_layer, atlas_id, QUAD_MODE_SPRITE)` for a single
/// draw range; all solid-color tiles share `(z_layer, 0, QUAD_MODE_SDF)`.
/// `view_bounds` is `[min_x, min_y, max_x, max_y]` in world space.
pub fn emit_tilemap_quads(
    tilemap: &Tilemap,
    origin: [f32; 2],
    scale: [f32; 2],
    atlas: Option<(&AtlasMeta, u32)>,
    view_bounds: Option<[f32; 4]>,
    out: &mut Vec<QuadInstance>,
) {
    if !origin[0].is_finite()
        || !origin[1].is_finite()
        || !scale[0].is_finite()
        || !scale[1].is_finite()
        || !tilemap.tile_size[0].is_finite()
        || !tilemap.tile_size[1].is_finite()
        || tilemap.tile_size[0] <= 0.0
        || tilemap.tile_size[1] <= 0.0
        || scale[0] == 0.0
        || scale[1] == 0.0
        || tilemap.rows.is_empty()
    {
        return;
    }

    let mut lut: [Option<ResolvedTile>; 128] = [None; 128];
    for (key, def) in &tilemap.legend {
        let bytes = key.as_bytes();
        if bytes.len() != 1 || bytes[0] >= 128 {
            continue;
        }
        let color = def.color.unwrap_or([1.0, 1.0, 1.0, 1.0]);
        if color[3] <= 0.0 {
            continue;
        }
        let color_linear = srgb_to_linear(color);
        if let Some(frame) = def.frame.as_deref()
            && let Some((meta, atlas_id)) = atlas
            && let Some(uv) = frame_uv(meta, frame)
        {
            lut[bytes[0] as usize] = Some(ResolvedTile::Sprite {
                uv,
                color_linear,
                atlas_id,
            });
        } else if def.frame.is_none() && def.color.is_some() {
            lut[bytes[0] as usize] = Some(ResolvedTile::Solid { color_linear });
        }
    }

    let tw = (tilemap.tile_size[0] * scale[0]).abs();
    let th = (tilemap.tile_size[1] * scale[1]).abs();
    let (half_w, half_h) = (tw * 0.5, th * 0.5);
    let row_count = tilemap.rows.len();

    let (row_start, row_end, col_min_opt, col_max_opt) = match view_bounds {
        Some([min_x, min_y, max_x, max_y])
            if min_x.is_finite() && min_y.is_finite() && max_x.is_finite() && max_y.is_finite() =>
        {
            let r0 = ((min_y - origin[1]) / th).floor().max(0.0) as usize;
            let r1 = (((max_y - origin[1]) / th).ceil().max(0.0) as usize).min(row_count);
            let c0 = ((min_x - origin[0]) / tw).floor().max(0.0) as usize;
            let c1 = ((max_x - origin[0]) / tw).ceil().max(0.0) as usize;
            (r0.min(row_count), r1, Some(c0), Some(c1))
        }
        _ => (0, row_count, None, None),
    };

    for (r, row) in tilemap
        .rows
        .iter()
        .enumerate()
        .take(row_end)
        .skip(row_start)
    {
        let bytes = row.as_bytes();
        let c0 = col_min_opt.unwrap_or(0).min(bytes.len());
        let c1 = col_max_opt.unwrap_or(bytes.len()).min(bytes.len());
        let cy = origin[1] + (r as f32 + 0.5) * th;
        for (c, &b) in bytes.iter().enumerate().take(c1).skip(c0) {
            if b >= 128 {
                continue;
            }
            let Some(resolved) = lut[b as usize] else {
                continue;
            };
            let cx = origin[0] + (c as f32 + 0.5) * tw;
            match resolved {
                ResolvedTile::Sprite {
                    uv,
                    color_linear,
                    atlas_id,
                } => out.push(QuadInstance::sprite(
                    [cx, cy],
                    [tw, th],
                    0.0,
                    uv,
                    color_linear,
                    atlas_id,
                    tilemap.z_layer,
                )),
                ResolvedTile::Solid { color_linear } => out.push(QuadInstance::sdf_with_layer(
                    [cx, cy],
                    [half_w, half_h],
                    0.0,
                    0.0,
                    color_linear,
                    color_linear,
                    0.0,
                    tilemap.z_layer,
                )),
            }
        }
    }
}
