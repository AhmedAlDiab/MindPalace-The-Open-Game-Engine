//! Uniform-grid insertion and candidate walks.
//!
//! Buckets are a fixed table indexed by `hash(cx, cy) & (GRID_TABLE_SIZE - 1)`,
//! so the table can never fill up and bucket collisions are filtered later by
//! the exact bounds overlap test.

use super::{
    BITSET_WORDS, CELL_SIZE, CollisionWorld, GRID_TABLE_SIZE, MAX_CELL_ENTRIES,
    MAX_CELLS_PER_COLLIDER, MAX_OVERFLOW,
};

/// Cell coordinates covering `bounds`, clamped so no cast can overflow.
pub(super) fn cell_range(bounds: &mp_core::Aabb2d) -> (i32, i32, i32, i32) {
    (
        cell_index(bounds.min[0]),
        cell_index(bounds.min[1]),
        cell_index(bounds.max[0]),
        cell_index(bounds.max[1]),
    )
}

fn cell_index(value: f32) -> i32 {
    let scaled = (value / CELL_SIZE).floor();
    if !scaled.is_finite() {
        return 0;
    }
    scaled.clamp(-1_000_000.0, 1_000_000.0) as i32
}

/// Stable multiplicative hash of a cell coordinate pair.
pub(super) fn cell_hash(cx: i32, cy: i32) -> usize {
    let mut key = (cx as u32).wrapping_mul(0x9E37_79B1) ^ (cy as u32).wrapping_mul(0x85EB_CA77);
    key ^= key >> 15;
    key = key.wrapping_mul(0x2545_F491);
    key ^= key >> 13;
    (key as usize) & (GRID_TABLE_SIZE - 1)
}

impl CollisionWorld {
    /// Insert `index` into its cells, or the overflow list.
    ///
    /// Returns `false` when no capacity is left, so the caller can count it.
    pub(super) fn insert(&mut self, index: usize) -> bool {
        let entry = self.entries[index];
        let (cx0, cy0, cx1, cy1) = cell_range(&entry.bounds);
        let span_x = (cx1 as i64 - cx0 as i64 + 1).max(1) as u64;
        let span_y = (cy1 as i64 - cy0 as i64 + 1).max(1) as u64;
        let cells = span_x * span_y;
        if cells > u64::from(MAX_CELLS_PER_COLLIDER)
            || cells > MAX_CELL_ENTRIES.saturating_sub(self.nodes_used) as u64
        {
            return self.push_overflow(index);
        }
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                let bucket = cell_hash(cx, cy);
                let node = self.nodes_used;
                self.node_entry[node] = index as u32;
                self.node_next[node] = self.heads[bucket];
                self.heads[bucket] = node as i32;
                self.nodes_used += 1;
            }
        }
        true
    }

    fn push_overflow(&mut self, index: usize) -> bool {
        if self.overflow_len >= MAX_OVERFLOW {
            return false;
        }
        self.entries[index].overflow = true;
        self.overflow[self.overflow_len] = index as u32;
        self.overflow_len += 1;
        true
    }

    /// Visit every entry whose bucket the walk reaches, at most once.
    pub(super) fn visit_cell(
        &self,
        cx: i32,
        cy: i32,
        seen: &mut [u64; BITSET_WORDS],
        mut visit: impl FnMut(usize),
    ) {
        let mut node = self.heads[cell_hash(cx, cy)];
        while node >= 0 {
            let index = self.node_entry[node as usize] as usize;
            if mark(seen, index) {
                visit(index);
            }
            node = self.node_next[node as usize];
        }
    }

    /// Visit every entry overlapping `bounds`, cells first, then overflow.
    pub(super) fn visit_aabb(
        &self,
        bounds: &mp_core::Aabb2d,
        seen: &mut [u64; BITSET_WORDS],
        mut visit: impl FnMut(usize),
    ) {
        let (cx0, cy0, cx1, cy1) = cell_range(bounds);
        let span = (cx1 as i64 - cx0 as i64 + 1).max(1) * (cy1 as i64 - cy0 as i64 + 1).max(1);
        if span > MAX_CELLS_PER_COLLIDER as i64 {
            for index in 0..self.len {
                if mark(seen, index) {
                    visit(index);
                }
            }
        } else {
            for cy in cy0..=cy1 {
                for cx in cx0..=cx1 {
                    self.visit_cell(cx, cy, seen, &mut visit);
                }
            }
        }
        for slot in &self.overflow[..self.overflow_len] {
            let index = *slot as usize;
            if mark(seen, index) {
                visit(index);
            }
        }
    }

    /// Visit every entry in the overflow list.
    pub(super) fn visit_overflow(
        &self,
        seen: &mut [u64; BITSET_WORDS],
        mut visit: impl FnMut(usize),
    ) {
        for slot in &self.overflow[..self.overflow_len] {
            let index = *slot as usize;
            if mark(seen, index) {
                visit(index);
            }
        }
    }
}

/// Mark `index` as visited; `true` the first time only.
pub(super) fn mark(seen: &mut [u64; BITSET_WORDS], index: usize) -> bool {
    let word = index / 64;
    let bit = 1u64 << (index % 64);
    if seen[word] & bit != 0 {
        return false;
    }
    seen[word] |= bit;
    true
}
