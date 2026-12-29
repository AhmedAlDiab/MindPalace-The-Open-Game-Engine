//! Deterministic Square and Isometric grid coordinates and depth-sort helpers.

use serde::{Deserialize, Serialize};

/// Integer column/row cell coordinate shared by square, iso, and polyomino grids.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct GridCoord {
    /// Column.
    pub col: i32,
    /// Row.
    pub row: i32,
}

impl GridCoord {
    /// Create a new instance.
    pub const fn new(col: i32, row: i32) -> Self {
        Self { col, row }
    }
}

pub(crate) fn valid_point_origin_size(point: [f32; 2], origin: [f32; 2], size: [f32; 2]) -> bool {
    point[0].is_finite()
        && point[1].is_finite()
        && origin[0].is_finite()
        && origin[1].is_finite()
        && size[0].is_finite()
        && size[1].is_finite()
        && size[0] > 0.0
        && size[1] > 0.0
}

pub(crate) fn to_i32_checked(value: f32) -> Option<i32> {
    if !value.is_finite() || value < i32::MIN as f32 || value >= 2147483648.0_f32 {
        return None;
    }
    Some(value as i32)
}

/// Rectangular square grid with deterministic N/E/S/W and 8-way topology.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SquareGrid {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Cell size.
    pub cell_size: [f32; 2],
    /// Origin.
    pub origin: [f32; 2],
}

impl SquareGrid {
    /// Create a new instance.
    pub const fn new(width: u32, height: u32, cell_size: [f32; 2], origin: [f32; 2]) -> Self {
        Self {
            width,
            height,
            cell_size,
            origin,
        }
    }

    /// In bounds.
    pub fn in_bounds(&self, c: GridCoord) -> bool {
        c.col >= 0 && c.row >= 0 && (c.col as u32) < self.width && (c.row as u32) < self.height
    }

    /// Index.
    pub fn index(&self, c: GridCoord) -> Option<usize> {
        if !self.in_bounds(c) {
            return None;
        }
        (c.row as usize)
            .checked_mul(self.width as usize)?
            .checked_add(c.col as usize)
    }

    /// Construct from index.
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
        const DIRS: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
        let mut out = [None; 4];
        for (slot, (dc, dr)) in out.iter_mut().zip(DIRS) {
            let n = GridCoord::new(c.col.saturating_add(dc), c.row.saturating_add(dr));
            if self.in_bounds(n) {
                *slot = Some(n);
            }
        }
        out
    }

    /// Deterministic 8-way neighbors (N, NE, E, SE, S, SW, W, NW) filtered by bounds.
    pub fn neighbors8(&self, c: GridCoord) -> [Option<GridCoord>; 8] {
        const DIRS: [(i32, i32); 8] = [
            (0, -1),
            (1, -1),
            (1, 0),
            (1, 1),
            (0, 1),
            (-1, 1),
            (-1, 0),
            (-1, -1),
        ];
        let mut out = [None; 8];
        for (slot, (dc, dr)) in out.iter_mut().zip(DIRS) {
            let n = GridCoord::new(c.col.saturating_add(dc), c.row.saturating_add(dr));
            if self.in_bounds(n) {
                *slot = Some(n);
            }
        }
        out
    }

    /// Manhattan.
    pub fn manhattan(a: GridCoord, b: GridCoord) -> u32 {
        a.col.abs_diff(b.col).saturating_add(a.row.abs_diff(b.row))
    }

    /// Chebyshev.
    pub fn chebyshev(a: GridCoord, b: GridCoord) -> u32 {
        a.col.abs_diff(b.col).max(a.row.abs_diff(b.row))
    }

    /// Cell center.
    pub fn cell_center(&self, c: GridCoord) -> [f32; 2] {
        [
            self.origin[0] + (c.col as f32 + 0.5) * self.cell_size[0],
            self.origin[1] + (c.row as f32 + 0.5) * self.cell_size[1],
        ]
    }

    /// Pick cell.
    pub fn pick_cell(&self, point: [f32; 2]) -> Option<GridCoord> {
        if !valid_point_origin_size(point, self.origin, self.cell_size) {
            return None;
        }
        let col = to_i32_checked(((point[0] - self.origin[0]) / self.cell_size[0]).floor())?;
        let row = to_i32_checked(((point[1] - self.origin[1]) / self.cell_size[1]).floor())?;
        let c = GridCoord::new(col, row);
        self.in_bounds(c).then_some(c)
    }
}

/// Diamond isometric grid with deterministic depth-sort and extrusion helpers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IsoGrid {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// Tile size.
    pub tile_size: [f32; 2],
    /// Origin.
    pub origin: [f32; 2],
}

impl IsoGrid {
    /// Create a new instance.
    pub const fn new(width: u32, height: u32, tile_size: [f32; 2], origin: [f32; 2]) -> Self {
        Self {
            width,
            height,
            tile_size,
            origin,
        }
    }

    /// In bounds.
    pub fn in_bounds(&self, c: GridCoord) -> bool {
        c.col >= 0 && c.row >= 0 && (c.col as u32) < self.width && (c.row as u32) < self.height
    }

    /// Index.
    pub fn index(&self, c: GridCoord) -> Option<usize> {
        if !self.in_bounds(c) {
            return None;
        }
        (c.row as usize)
            .checked_mul(self.width as usize)?
            .checked_add(c.col as usize)
    }

    /// Construct from index.
    pub fn from_index(&self, idx: usize) -> Option<GridCoord> {
        let w = self.width as usize;
        let h = self.height as usize;
        if w == 0 || idx >= w.checked_mul(h)? {
            return None;
        }
        Some(GridCoord::new((idx % w) as i32, (idx / w) as i32))
    }

    /// Neighbors4.
    pub fn neighbors4(&self, c: GridCoord) -> [Option<GridCoord>; 4] {
        SquareGrid::new(self.width, self.height, self.tile_size, self.origin).neighbors4(c)
    }

    /// Cell center.
    pub fn cell_center(&self, c: GridCoord) -> [f32; 2] {
        let (half_w, half_h) = (self.tile_size[0] * 0.5, self.tile_size[1] * 0.5);
        let (col, row) = (c.col as f32, c.row as f32);
        [
            self.origin[0] + (col - row) * half_w,
            self.origin[1] + (col + row) * half_h,
        ]
    }

    /// Pick cell.
    pub fn pick_cell(&self, point: [f32; 2]) -> Option<GridCoord> {
        if !valid_point_origin_size(point, self.origin, self.tile_size) {
            return None;
        }
        let (half_w, half_h) = (self.tile_size[0] * 0.5, self.tile_size[1] * 0.5);
        let dx = (point[0] - self.origin[0]) / half_w;
        let dy = (point[1] - self.origin[1]) / half_h;
        let col = to_i32_checked(((dx + dy) * 0.5 + 0.5).floor())?;
        let row = to_i32_checked(((dy - dx) * 0.5 + 0.5).floor())?;
        let c = GridCoord::new(col, row);
        self.in_bounds(c).then_some(c)
    }
}

/// Deterministic `(row + col)` draw-order z-layer over `ShapeSdf.z_layer`.
pub fn iso_z_layer(col: i32, row: i32, base_z: f32, step: f32, sub_order: f32) -> f32 {
    base_z + (col.saturating_add(row)) as f32 * step + sub_order
}

/// Screen-space position lifted by `elevation * height_px`.
pub fn iso_extruded_pos(center: [f32; 2], elevation: f32, height_px: f32) -> [f32; 2] {
    [center[0], center[1] - elevation * height_px]
}

/// Deterministic sort key `(col + row, elevation, col)`.
pub fn iso_sort_key(col: i32, row: i32, elevation: i32) -> (i32, i32, i32) {
    (col.saturating_add(row), elevation, col)
}

#[cfg(test)]
mod tests {
    use super::to_i32_checked;

    #[test]
    fn to_i32_checked_rejects_two_to_31_and_accepts_neighbors() {
        assert_eq!(to_i32_checked(2147483648.0_f32), None);
        assert_eq!(to_i32_checked(2147483520.0_f32), Some(2147483520));
        assert_eq!(to_i32_checked(i32::MIN as f32), Some(i32::MIN));
        assert_eq!(to_i32_checked(-2147483904.0_f32), None);
    }
}
