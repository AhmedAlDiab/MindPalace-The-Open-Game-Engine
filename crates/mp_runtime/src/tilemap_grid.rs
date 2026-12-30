//! Zero-allocation tilemap-native A* pathfinding view.
//!
//! Uses a scene's [`Tilemap`] legend solidity rules as the single source of
//! truth so gameplay pathfinding never drifts from collision queries.

use mp_schema::{Tilemap, Transform};

use crate::grid::{GridSearchScratch, NeighborEdge, astar_path_mapped};
use crate::tilemap::{build_lut, eff_tile_size, lookup_cell};

/// Zero-allocation borrowed grid view over a [`Tilemap`] and its [`Transform`].
#[derive(Clone, Copy, Debug)]
pub struct TilemapGrid<'a> {
    tilemap: &'a Tilemap,
    origin: [f32; 2],
    tile_w: f32,
    tile_h: f32,
    cols: usize,
    rows: usize,
    lut: [(bool, u16, bool); 128],
}

impl<'a> TilemapGrid<'a> {
    /// Construct a grid view from a tilemap and its transform.
    ///
    /// Returns `None` if the tilemap is empty, rotated, has non-finite /
    /// non-positive scale, or has non-finite / zero tile size.
    pub fn from_tilemap(tilemap: &'a Tilemap, transform: &Transform) -> Option<Self> {
        if !transform.rot.is_finite()
            || transform.rot != 0.0
            || !transform.scale_x.is_finite()
            || !transform.scale_y.is_finite()
            || transform.scale_x <= 0.0
            || transform.scale_y <= 0.0
        {
            return None;
        }
        let (tile_w, tile_h) = eff_tile_size(tilemap, transform)?;
        let rows = tilemap.rows.len();
        let cols = tilemap.rows.iter().map(|r| r.len()).max().unwrap_or(0);
        if rows == 0 || cols == 0 {
            return None;
        }
        Some(Self {
            tilemap,
            origin: [transform.x, transform.y],
            tile_w,
            tile_h,
            cols,
            rows,
            lut: build_lut(tilemap),
        })
    }

    /// Maximum column count across all rows.
    pub const fn cols(&self) -> usize {
        self.cols
    }

    /// Row count of the tilemap.
    pub const fn rows(&self) -> usize {
        self.rows
    }

    /// Total cell count (`cols * rows`).
    pub const fn node_count(&self) -> usize {
        self.cols.saturating_mul(self.rows)
    }

    /// Return `true` if `(col, row)` is in bounds, mapped, and non-solid.
    pub fn is_walkable(&self, col: usize, row: usize) -> bool {
        matches!(
            lookup_cell(self.tilemap, &self.lut, col, row),
            Some((false, _))
        )
    }

    /// Map a world-space point to `(col, row)` if inside the tilemap bounds.
    pub fn world_to_cell(&self, world_pos: [f32; 2]) -> Option<(u32, u32)> {
        if !world_pos[0].is_finite() || !world_pos[1].is_finite() {
            return None;
        }
        let fc = ((world_pos[0] - self.origin[0]) / self.tile_w).floor();
        let fr = ((world_pos[1] - self.origin[1]) / self.tile_h).floor();
        if fc < 0.0 || fr < 0.0 || !fc.is_finite() || !fr.is_finite() {
            return None;
        }
        let col = fc as usize;
        let row = fr as usize;
        if col >= self.cols || row >= self.rows {
            return None;
        }
        Some((col as u32, row as u32))
    }

    /// Return the world-space center of cell `(col, row)`.
    pub fn cell_center_world(&self, col: usize, row: usize) -> [f32; 2] {
        [
            self.origin[0] + (col as f32 + 0.5) * self.tile_w,
            self.origin[1] + (row as f32 + 0.5) * self.tile_h,
        ]
    }

    /// Run deterministic 4-neighbor A* pathfinding in world coordinates with
    /// zero heap allocations.
    ///
    /// Writes cell-center waypoints (including start and goal) into `out` and
    /// returns the number of waypoints written, or `None` if start/goal are out
    /// of bounds, blocked, unreachable, or exceed `out` / `scratch` capacity.
    pub fn astar_path_world<const N: usize>(
        &self,
        start_world: [f32; 2],
        goal_world: [f32; 2],
        scratch: &mut GridSearchScratch<N>,
        out: &mut [[f32; 2]],
    ) -> Option<usize> {
        let node_count = self.node_count();
        if node_count > N || out.is_empty() {
            return None;
        }
        let (sc, sr) = self.world_to_cell(start_world)?;
        let (gc, gr) = self.world_to_cell(goal_world)?;
        let (sc, sr, gc, gr) = (sc as usize, sr as usize, gc as usize, gr as usize);
        if !self.is_walkable(sc, sr) || !self.is_walkable(gc, gr) {
            return None;
        }
        let start = sr * self.cols + sc;
        let goal = gr * self.cols + gc;
        let cols = self.cols;
        let rows = self.rows;
        let (len, _cost) = astar_path_mapped(
            scratch,
            start,
            goal,
            node_count,
            |node, emit| {
                let r = node / cols;
                let c = node % cols;
                if c > 0 && self.is_walkable(c - 1, r) {
                    emit(NeighborEdge::new(r * cols + (c - 1), 1));
                }
                if c + 1 < cols && self.is_walkable(c + 1, r) {
                    emit(NeighborEdge::new(r * cols + (c + 1), 1));
                }
                if r > 0 && self.is_walkable(c, r - 1) {
                    emit(NeighborEdge::new((r - 1) * cols + c, 1));
                }
                if r + 1 < rows && self.is_walkable(c, r + 1) {
                    emit(NeighborEdge::new((r + 1) * cols + c, 1));
                }
            },
            |node| {
                let r = node / cols;
                let c = node % cols;
                (c.abs_diff(gc) + r.abs_diff(gr)) as u32
            },
            out,
            |node| self.cell_center_world(node % cols, node / cols),
        )?;
        Some(len)
    }
}

impl crate::GameApp {
    /// Run zero-allocation 4-neighbor A* pathfinding directly over an entity's
    /// [`Tilemap`] using its legend solidity rules.
    pub fn tilemap_astar<const N: usize>(
        &self,
        entity: mp_core::StableId,
        start_world: [f32; 2],
        goal_world: [f32; 2],
        scratch: &mut GridSearchScratch<N>,
        out: &mut [[f32; 2]],
    ) -> Option<usize> {
        let tm = self.world.get::<&Tilemap>(entity).ok()?;
        let tr = self.world_transform(entity)?;
        let grid = TilemapGrid::from_tilemap(&tm, &tr)?;
        grid.astar_path_world(start_world, goal_world, scratch, out)
    }

    /// Return the legend `tag` for cell `(col, row)` regardless of solidity.
    pub fn tilemap_tag_at(&self, id: mp_core::StableId, col: i32, row: i32) -> Option<u16> {
        if col < 0 || row < 0 {
            return None;
        }
        let tm = self.world.get::<&Tilemap>(id).ok()?;
        let row_str = tm.rows.get(row as usize)?;
        let byte = *row_str.as_bytes().get(col as usize)?;
        let mut buf = [0u8; 1];
        buf[0] = byte;
        let key = std::str::from_utf8(&buf).ok()?;
        tm.legend.get(key).map(|def| def.tag)
    }

    /// Return a cloned [`mp_schema::TileDef`] for cell `(col, row)` regardless of solidity.
    pub fn tilemap_def_at(
        &self,
        id: mp_core::StableId,
        col: i32,
        row: i32,
    ) -> Option<mp_schema::TileDef> {
        if col < 0 || row < 0 {
            return None;
        }
        let tm = self.world.get::<&Tilemap>(id).ok()?;
        let row_str = tm.rows.get(row as usize)?;
        let byte = *row_str.as_bytes().get(col as usize)?;
        let mut buf = [0u8; 1];
        buf[0] = byte;
        let key = std::str::from_utf8(&buf).ok()?;
        tm.legend.get(key).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mp_schema::TileDef;
    use std::collections::BTreeMap;

    fn make_map(rows: &[&str]) -> Tilemap {
        let mut legend = BTreeMap::new();
        legend.insert(
            "#".to_owned(),
            TileDef {
                solid: true,
                ..TileDef::default()
            },
        );
        legend.insert(".".to_owned(), TileDef::default());
        Tilemap {
            atlas: None,
            tile_size: [10.0, 10.0],
            rows: rows.iter().map(|s| (*s).to_owned()).collect(),
            legend,
            z_layer: 0.0,
        }
    }

    #[test]
    fn finds_path_around_obstacle_and_rejects_unreachable_or_oob() {
        let tm = make_map(&[".....", ".###.", "...#.", ".###.", "....."]);
        let tr = Transform::default();
        let grid = TilemapGrid::from_tilemap(&tm, &tr).expect("valid tilemap");
        let mut scratch = GridSearchScratch::<64>::new();
        let mut out = [[0.0f32; 2]; 32];

        // Reachable path going around the wall.
        let len = grid
            .astar_path_world([5.0, 5.0], [45.0, 45.0], &mut scratch, &mut out)
            .expect("path should exist");
        assert!(len >= 5);
        assert_eq!(out[0], [5.0, 5.0]);
        assert_eq!(out[len - 1], [45.0, 45.0]);

        // Out-of-bounds world coordinates.
        assert_eq!(
            grid.astar_path_world([-5.0, 5.0], [45.0, 45.0], &mut scratch, &mut out),
            None
        );
        assert_eq!(
            grid.astar_path_world([5.0, 5.0], [55.0, 45.0], &mut scratch, &mut out),
            None
        );

        // Sealed-off unreachable goal.
        let blocked = make_map(&[".#.", ".#.", ".#."]);
        let bgrid = TilemapGrid::from_tilemap(&blocked, &tr).expect("valid blocked map");
        assert_eq!(
            bgrid.astar_path_world([5.0, 5.0], [25.0, 5.0], &mut scratch, &mut out),
            None
        );
    }

    #[test]
    fn rejects_rotated_or_non_positive_scale_and_uses_parent_world_transform() {
        let tm = make_map(&["...", "...", "..."]);
        for bad in [
            Transform {
                rot: 0.25,
                ..Transform::default()
            },
            Transform {
                scale_x: 0.0,
                ..Transform::default()
            },
            Transform {
                scale_y: -1.0,
                ..Transform::default()
            },
        ] {
            assert!(TilemapGrid::from_tilemap(&tm, &bad).is_none());
        }

        let scene = serde_json::from_value(serde_json::json!({
            "version": 1,
            "name": "parented_tilemap",
            "canvas": { "width": 200, "height": 200 },
            "root_entities": [
                { "id": 1, "components": { "Transform": { "x": 100.0, "y": 50.0 } } },
                { "id": 2, "components": {
                    "Parent": { "entity": 1 },
                    "Transform": { "x": 10.0, "y": 20.0 },
                    "Tilemap": {
                        "tile_size": [10.0, 10.0],
                        "rows": ["...", ".#.", "..."],
                        "legend": { "#": { "solid": true }, ".": {} }
                    }
                }}
            ]
        }))
        .unwrap();
        let app = crate::GameApp::from_scene(scene, 7).unwrap();
        let mut scratch = GridSearchScratch::<16>::new();
        let mut out = [[0.0f32; 2]; 16];
        let len = app
            .tilemap_astar(
                mp_core::StableId(2),
                [115.0, 75.0],
                [135.0, 95.0],
                &mut scratch,
                &mut out,
            )
            .expect("parented world-space path");
        assert_eq!(out[0], [115.0, 75.0]);
        assert_eq!(out[len - 1], [135.0, 95.0]);
    }
}
