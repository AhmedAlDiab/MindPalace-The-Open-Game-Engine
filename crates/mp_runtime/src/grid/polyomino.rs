//! Polyomino occupancy and star-adjacency matrix helpers.

use super::coords::GridCoord;

/// Fixed-capacity canonicalized polyomino shape (sorted, deduplicated, min at `(0, 0)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Polyomino<const MAX_CELLS: usize> {
    cells: [GridCoord; MAX_CELLS],
    len: usize,
}

impl<const MAX_CELLS: usize> Polyomino<MAX_CELLS> {
    /// Construct a canonicalized polyomino from raw cells; returns `None` if empty or oversized.
    pub fn from_cells(input: &[GridCoord]) -> Option<Self> {
        if input.is_empty() || input.len() > MAX_CELLS {
            return None;
        }
        let mut cells = [GridCoord::new(0, 0); MAX_CELLS];
        cells[..input.len()].copy_from_slice(input);
        let len = canonicalize(&mut cells, input.len());
        (len > 0).then_some(Self { cells, len })
    }

    /// Cells.
    pub fn cells(&self) -> &[GridCoord] {
        &self.cells[..self.len]
    }

    /// Return the number of items.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Bounding `(width, height)` in cells.
    pub fn bounds(&self) -> (i32, i32) {
        if self.len == 0 {
            return (0, 0);
        }
        let (mut max_c, mut max_r) = (0i32, 0i32);
        for c in &self.cells[..self.len] {
            max_c = max_c.max(c.col);
            max_r = max_r.max(c.row);
        }
        (max_c.saturating_add(1), max_r.saturating_add(1))
    }

    /// Rotate 90° clockwise `(c, r) -> (-r, c)` and re-canonicalize.
    pub fn rotate_cw(&self) -> Self {
        let mut cells = self.cells;
        for c in &mut cells[..self.len] {
            *c = GridCoord::new(-c.row, c.col);
        }
        let len = canonicalize(&mut cells, self.len);
        Self { cells, len }
    }

    /// Mirror horizontally `(c, r) -> (-c, r)` and re-canonicalize.
    pub fn flip_x(&self) -> Self {
        let mut cells = self.cells;
        for c in &mut cells[..self.len] {
            *c = GridCoord::new(-c.col, c.row);
        }
        let len = canonicalize(&mut cells, self.len);
        Self { cells, len }
    }
}

fn canonicalize(cells: &mut [GridCoord], count: usize) -> usize {
    if count == 0 {
        return 0;
    }
    let slice = &mut cells[..count];
    slice.sort_unstable();
    let (mut min_c, mut min_r) = (i32::MAX, i32::MAX);
    let mut unique = 0usize;
    for i in 0..count {
        if unique == 0 || slice[i] != slice[unique - 1] {
            slice[unique] = slice[i];
            min_c = min_c.min(slice[unique].col);
            min_r = min_r.min(slice[unique].row);
            unique += 1;
        }
    }
    for c in &mut slice[..unique] {
        c.col = c.col.saturating_sub(min_c);
        c.row = c.row.saturating_sub(min_r);
    }
    unique
}

/// Fixed-capacity occupancy grid storing `0` for empty and `1..=u16::MAX` for piece IDs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OccupancyBoard<const MAX_CELLS: usize> {
    width: usize,
    height: usize,
    cells: [u16; MAX_CELLS],
}

impl<const MAX_CELLS: usize> OccupancyBoard<MAX_CELLS> {
    /// Create a new instance.
    pub fn new(width: usize, height: usize) -> Option<Self> {
        let total = width.checked_mul(height)?;
        if width == 0 || height == 0 || total > MAX_CELLS {
            return None;
        }
        Some(Self {
            width,
            height,
            cells: [0; MAX_CELLS],
        })
    }

    /// Width.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Height.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.cells[..self.width * self.height].fill(0);
    }

    fn index(&self, c: GridCoord) -> Option<usize> {
        if c.col < 0 || c.row < 0 {
            return None;
        }
        let (col, row) = (c.col as usize, c.row as usize);
        (col < self.width && row < self.height).then_some(row * self.width + col)
    }

    /// Get.
    pub fn get(&self, c: GridCoord) -> Option<u16> {
        self.index(c).map(|i| self.cells[i])
    }

    /// Set.
    pub fn set(&mut self, c: GridCoord, piece_id: u16) -> bool {
        if let Some(i) = self.index(c) {
            self.cells[i] = piece_id;
            true
        } else {
            false
        }
    }

    /// Can place.
    pub fn can_place<const P: usize>(&self, piece: &Polyomino<P>, origin: GridCoord) -> bool {
        piece.cells().iter().all(|cell| {
            let target = GridCoord::new(
                origin.col.saturating_add(cell.col),
                origin.row.saturating_add(cell.row),
            );
            self.get(target) == Some(0)
        })
    }

    /// Place `piece` at `origin` with non-zero `piece_id`.
    pub fn place<const P: usize>(
        &mut self,
        piece: &Polyomino<P>,
        origin: GridCoord,
        piece_id: u16,
    ) -> bool {
        if piece_id == 0 || !self.can_place(piece, origin) {
            return false;
        }
        for cell in piece.cells() {
            let target = GridCoord::new(
                origin.col.saturating_add(cell.col),
                origin.row.saturating_add(cell.row),
            );
            let _ = self.set(target, piece_id);
        }
        true
    }

    /// Remove all cells owned by `piece_id`; returns count cleared.
    pub fn remove(&mut self, piece_id: u16) -> usize {
        let mut removed = 0usize;
        for slot in &mut self.cells[..self.width * self.height] {
            if *slot == piece_id {
                *slot = 0;
                removed += 1;
            }
        }
        removed
    }

    /// True if any orthogonal (or 8-way when `include_diagonals`) neighbor is occupied.
    pub fn star_conflicts(&self, coord: GridCoord, include_diagonals: bool) -> bool {
        const ORTHO: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
        const DIAG: [(i32, i32); 4] = [(1, -1), (1, 1), (-1, 1), (-1, -1)];
        let check = |(dc, dr): (i32, i32)| {
            let n = GridCoord::new(coord.col.saturating_add(dc), coord.row.saturating_add(dr));
            self.get(n).is_some_and(|v| v != 0)
        };
        ORTHO.into_iter().any(check) || (include_diagonals && DIAG.into_iter().any(check))
    }

    /// Row count.
    pub fn row_count(&self, row: usize) -> usize {
        if row >= self.height {
            return 0;
        }
        let start = row * self.width;
        self.cells[start..start + self.width]
            .iter()
            .filter(|&&v| v != 0)
            .count()
    }

    /// Column count.
    pub fn col_count(&self, col: usize) -> usize {
        if col >= self.width {
            return 0;
        }
        (0..self.height)
            .filter(|&r| self.cells[r * self.width + col] != 0)
            .count()
    }

    /// Accumulate occupied cell counts per region id into `out_counts`.
    pub fn region_counts(&self, regions: &[u16], out_counts: &mut [u16]) {
        out_counts.fill(0);
        let len = (self.width * self.height).min(regions.len());
        for (&occ, &region) in self.cells[..len].iter().zip(&regions[..len]) {
            if occ != 0 && (region as usize) < out_counts.len() {
                let slot = &mut out_counts[region as usize];
                *slot = slot.saturating_add(1);
            }
        }
    }

    /// Bitmask of orthogonal neighboring piece IDs `1..=64` mapped to bit `id - 1`.
    pub fn piece_adjacency_mask(&self, piece_id: u16) -> u64 {
        if piece_id == 0 {
            return 0;
        }
        const ORTHO: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
        let mut mask = 0u64;
        for row in 0..self.height {
            for col in 0..self.width {
                if self.cells[row * self.width + col] != piece_id {
                    continue;
                }
                for (dc, dr) in ORTHO {
                    let n = GridCoord::new((col as i32) + dc, (row as i32) + dr);
                    if let Some(other) = self.get(n)
                        && other != 0
                        && other != piece_id
                        && other <= 64
                    {
                        mask |= 1u64 << (other - 1);
                    }
                }
            }
        }
        mask
    }
}
