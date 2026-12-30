//! Deterministic 2.5D isometric projection, picking, and spatial neighborhood queries.

use super::coords::{GridCoord, SquareGrid, to_i32_checked, valid_point_origin_size};

/// Isometric tile projection layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum IsoProjection {
    /// Classic 2:1 diamond isometric layout where `(col, row)` runs diagonally.
    #[default]
    Diamond,
    /// Row-staggered isometric layout where odd rows shift right by half a tile width.
    Staggered,
}

/// Isometric grid supporting diamond and staggered projection, picking, and bounds helpers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IsoGrid {
    /// Grid width in tiles (used by bounds/index helpers).
    pub width: u32,
    /// Grid height in tiles (used by bounds/index helpers).
    pub height: u32,
    /// Logical tile size `[width, height]`.
    pub tile_size: [f32; 2],
    /// World/screen origin of tile `(0, 0)`.
    pub origin: [f32; 2],
    /// Active isometric projection layout.
    pub projection: IsoProjection,
}

impl IsoGrid {
    /// Create a bounded diamond isometric grid matching the original constructor signature.
    pub const fn new(width: u32, height: u32, tile_size: [f32; 2], origin: [f32; 2]) -> Self {
        Self {
            width,
            height,
            tile_size,
            origin,
            projection: IsoProjection::Diamond,
        }
    }

    /// Create an unbounded diamond isometric grid at origin `[0.0, 0.0]`.
    pub const fn diamond(tile_width: f32, tile_height: f32) -> Self {
        Self {
            width: 0,
            height: 0,
            tile_size: [tile_width, tile_height],
            origin: [0.0, 0.0],
            projection: IsoProjection::Diamond,
        }
    }

    /// Create an unbounded staggered isometric grid at origin `[0.0, 0.0]`.
    pub const fn staggered(tile_width: f32, tile_height: f32) -> Self {
        Self {
            width: 0,
            height: 0,
            tile_size: [tile_width, tile_height],
            origin: [0.0, 0.0],
            projection: IsoProjection::Staggered,
        }
    }

    /// Return a copy of this grid with the given world/screen `origin`.
    pub const fn with_origin(mut self, origin: [f32; 2]) -> Self {
        self.origin = origin;
        self
    }

    /// Return a copy of this grid with explicit `(width, height)` bounds.
    pub const fn with_bounds(mut self, width: u32, height: u32) -> Self {
        self.width = width;
        self.height = height;
        self
    }

    /// Tile width in world/screen units.
    pub const fn tile_width(&self) -> f32 {
        self.tile_size[0]
    }

    /// Tile height in world/screen units.
    pub const fn tile_height(&self) -> f32 {
        self.tile_size[1]
    }

    /// Return `true` when `c` lies inside `0..self.width` and `0..self.height`.
    pub fn in_bounds(&self, c: GridCoord) -> bool {
        c.col >= 0 && c.row >= 0 && (c.col as u32) < self.width && (c.row as u32) < self.height
    }

    /// Row-major index of `c`, or `None` when out of bounds.
    pub fn index(&self, c: GridCoord) -> Option<usize> {
        if !self.in_bounds(c) {
            return None;
        }
        (c.row as usize)
            .checked_mul(self.width as usize)?
            .checked_add(c.col as usize)
    }

    /// Convert a row-major index back into a [`GridCoord`].
    pub fn from_index(&self, idx: usize) -> Option<GridCoord> {
        let w = self.width as usize;
        let h = self.height as usize;
        if w == 0 || idx >= w.checked_mul(h)? {
            return None;
        }
        Some(GridCoord::new((idx % w) as i32, (idx / w) as i32))
    }

    /// Deterministic N, E, S, W orthogonal neighbors filtered by bounds.
    pub fn neighbors4(&self, c: GridCoord) -> [Option<GridCoord>; 4] {
        SquareGrid::new(self.width, self.height, self.tile_size, self.origin).neighbors4(c)
    }

    /// Project tile `(col, row)` center to world/screen coordinates.
    pub fn tile_to_screen(&self, col: i32, row: i32) -> [f32; 2] {
        let half_w = self.tile_size[0] * 0.5;
        let half_h = self.tile_size[1] * 0.5;
        match self.projection {
            IsoProjection::Diamond => {
                let c = f64::from(col);
                let r = f64::from(row);
                [
                    (f64::from(self.origin[0]) + (c - r) * f64::from(half_w)) as f32,
                    (f64::from(self.origin[1]) + (c + r) * f64::from(half_h)) as f32,
                ]
            }
            IsoProjection::Staggered => {
                let odd = f64::from(row.rem_euclid(2));
                [
                    (f64::from(self.origin[0])
                        + (f64::from(col) + 0.5 * odd) * f64::from(self.tile_size[0]))
                        as f32,
                    (f64::from(self.origin[1]) + f64::from(row) * f64::from(half_h)) as f32,
                ]
            }
        }
    }

    /// Screen-space center of `c` under the active projection.
    pub fn cell_center(&self, c: GridCoord) -> [f32; 2] {
        self.tile_to_screen(c.col, c.row)
    }

    /// Inverse-project screen coordinate `(x, y)` to the containing tile `[col, row]`.
    ///
    /// Returns `[0, 0]` when any input or grid parameter is non-finite, tile size is
    /// non-positive, or the result overflows `i32`.
    pub fn screen_to_tile(&self, x: f32, y: f32) -> [i32; 2] {
        if !valid_point_origin_size([x, y], self.origin, self.tile_size) {
            return [0, 0];
        }
        let half_w = self.tile_size[0] * 0.5;
        let half_h = self.tile_size[1] * 0.5;
        let dx = (x - self.origin[0]) / half_w;
        let dy = (y - self.origin[1]) / half_h;
        let (Some(u), Some(v)) = (
            to_i32_checked(((dx + dy) * 0.5 + 0.5).floor()),
            to_i32_checked(((dy - dx) * 0.5 + 0.5).floor()),
        ) else {
            return [0, 0];
        };
        match self.projection {
            IsoProjection::Diamond => [u, v],
            IsoProjection::Staggered => {
                let cx = u.saturating_sub(v);
                let cy = u.saturating_add(v);
                let row = cy;
                let col = (cx.saturating_sub(cy.rem_euclid(2))).div_euclid(2);
                [col, row]
            }
        }
    }

    /// Pick the bounded cell under `point`, returning `None` for invalid inputs or out-of-bounds hits.
    pub fn pick_cell(&self, point: [f32; 2]) -> Option<GridCoord> {
        if !valid_point_origin_size(point, self.origin, self.tile_size) {
            return None;
        }
        let [col, row] = self.screen_to_tile(point[0], point[1]);
        let c = GridCoord::new(col, row);
        self.in_bounds(c).then_some(c)
    }

    /// Deterministic integer depth-sort key `(row + col) * 1024 + col` (tie-break by `col`).
    pub const fn depth_key(col: i32, row: i32) -> i32 {
        iso_depth_key(col, row)
    }
}

/// Deterministic integer isometric sort key `(row + col) * 1024 + col`.
pub const fn iso_depth_key(col: i32, row: i32) -> i32 {
    (row.saturating_add(col))
        .saturating_mul(1024)
        .saturating_add(col)
}

/// Visit every bounded cell inside the inclusive square `[center - half_extent, center + half_extent]`
/// in deterministic row-major order without allocating.
pub fn for_each_in_square(
    center_col: i32,
    center_row: i32,
    half_extent: i32,
    cols: i32,
    rows: i32,
    mut f: impl FnMut(i32, i32),
) {
    if half_extent < 0 || cols <= 0 || rows <= 0 {
        return;
    }
    let min_col = center_col.saturating_sub(half_extent).max(0);
    let max_col = center_col.saturating_add(half_extent).min(cols - 1);
    let min_row = center_row.saturating_sub(half_extent).max(0);
    let max_row = center_row.saturating_add(half_extent).min(rows - 1);
    if min_col > max_col || min_row > max_row {
        return;
    }
    for row in min_row..=max_row {
        for col in min_col..=max_col {
            f(col, row);
        }
    }
}

/// Visit every bounded cell within Euclidean `radius` of `(center_col, center_row)`
/// in deterministic row-major order without allocating.
pub fn for_each_in_radius(
    center_col: i32,
    center_row: i32,
    radius: i32,
    cols: i32,
    rows: i32,
    mut f: impl FnMut(i32, i32),
) {
    if radius < 0 || cols <= 0 || rows <= 0 {
        return;
    }
    let r_sq = i64::from(radius) * i64::from(radius);
    let min_col = center_col.saturating_sub(radius).max(0);
    let max_col = center_col.saturating_add(radius).min(cols - 1);
    let min_row = center_row.saturating_sub(radius).max(0);
    let max_row = center_row.saturating_add(radius).min(rows - 1);
    if min_col > max_col || min_row > max_row {
        return;
    }
    for row in min_row..=max_row {
        let dy = i64::from(row) - i64::from(center_row);
        let dy_sq = dy * dy;
        for col in min_col..=max_col {
            let dx = i64::from(col) - i64::from(center_col);
            if dx * dx + dy_sq <= r_sq {
                f(col, row);
            }
        }
    }
}

#[cfg(test)]
#[path = "iso_tests.rs"]
mod iso_tests;
