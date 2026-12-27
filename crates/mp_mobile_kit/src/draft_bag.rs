//! Fixed-capacity deterministic deck / weighted draft bag over `DeterministicRng`.

use mp_core::DeterministicRng;

#[derive(Clone, Copy, Debug)]
struct Entry<T: Copy> {
    item: T,
    weight: f32,
}

/// Zero-allocation draw/shuffle/weighted-draft bag.
#[derive(Clone, Copy, Debug)]
pub struct DraftBag<T: Copy, const N: usize> {
    entries: [Option<Entry<T>>; N],
    len: usize,
    cursor: usize,
}

impl<T: Copy, const N: usize> Default for DraftBag<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy, const N: usize> DraftBag<T, N> {
    /// Create a new instance.
    pub const fn new() -> Self {
        Self {
            entries: [None; N],
            len: 0,
            cursor: 0,
        }
    }

    /// Return the number of items.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Remaining.
    pub fn remaining(&self) -> usize {
        self.len.saturating_sub(self.cursor)
    }

    /// Add an item with positive finite weight. Returns `false` if invalid or full.
    pub fn push(&mut self, item: T, weight: f32) -> bool {
        if self.len >= N || !weight.is_finite() || weight <= 0.0 {
            return false;
        }
        self.entries[self.len] = Some(Entry { item, weight });
        self.len += 1;
        true
    }

    /// Return all drawn items back into the active draw pool.
    pub fn reset_discard(&mut self) {
        self.cursor = 0;
    }

    /// Fisher-Yates shuffle over the active pool (`cursor..len`).
    pub fn shuffle(&mut self, rng: &mut DeterministicRng) {
        let count = self.remaining();
        if count <= 1 {
            return;
        }
        for i in (1..count).rev() {
            let j = (rng.next_u64() % (i as u64 + 1)) as usize;
            self.entries.swap(self.cursor + i, self.cursor + j);
        }
    }

    /// Draw the next item without replacement; returns `None` when exhausted.
    pub fn draw(&mut self) -> Option<T> {
        if self.cursor >= self.len {
            return None;
        }
        let item = self.entries[self.cursor]?.item;
        self.cursor += 1;
        Some(item)
    }

    /// Weighted draw without replacement (moves chosen item to discard prefix).
    pub fn draw_weighted(&mut self, rng: &mut DeterministicRng) -> Option<T> {
        if self.cursor >= self.len {
            return None;
        }
        let mut total = 0.0f64;
        for entry in self.entries[self.cursor..self.len].iter().flatten() {
            total += f64::from(entry.weight);
        }
        if !total.is_finite() || total <= 0.0 {
            return None;
        }
        let mut target = f64::from(rng.next_f32()) * total;
        let mut chosen = self.len - 1;
        for (i, slot) in self
            .entries
            .iter()
            .enumerate()
            .take(self.len)
            .skip(self.cursor)
        {
            if let Some(entry) = slot {
                let weight = f64::from(entry.weight);
                if target <= weight {
                    chosen = i;
                    break;
                }
                target -= weight;
            }
        }
        self.entries.swap(self.cursor, chosen);
        let item = self.entries[self.cursor]?.item;
        self.cursor += 1;
        Some(item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deterministic_shuffle_and_weighted_draw_rejects_bad_weights() {
        let mut a: DraftBag<u16, 6> = DraftBag::new();
        assert!(!a.push(99, 0.0));
        assert!(!a.push(99, -1.0));
        assert!(!a.push(99, f32::NAN));
        for (i, w) in [(1, 1.0), (2, 2.0), (3, 5.0), (4, 1.0)] {
            assert!(a.push(i, w));
        }
        let mut b = a;
        let mut rng_a = DeterministicRng::new(42);
        let mut rng_b = DeterministicRng::new(42);
        a.shuffle(&mut rng_a);
        b.shuffle(&mut rng_b);
        let seq_a: Vec<u16> = core::iter::from_fn(|| a.draw()).collect();
        let seq_b: Vec<u16> = core::iter::from_fn(|| b.draw()).collect();
        assert_eq!(seq_a, seq_b);
        assert_eq!(seq_a.len(), 4);
        assert!(a.draw().is_none());

        a.reset_discard();
        assert_eq!(a.remaining(), 4);
        let w1 = a.draw_weighted(&mut rng_a);
        assert!(w1.is_some());
        assert_eq!(a.remaining(), 3);
    }

    #[test]
    fn large_finite_weights_draw_without_f32_sum_overflow() {
        let mut bag: DraftBag<u8, 4> = DraftBag::new();
        assert!(bag.push(1, f32::MAX * 0.75));
        assert!(bag.push(2, f32::MAX * 0.75));
        let mut rng = DeterministicRng::new(7);
        assert!(bag.draw_weighted(&mut rng).is_some());
        assert!(bag.draw_weighted(&mut rng).is_some());
        assert!(bag.draw_weighted(&mut rng).is_none());
    }

    #[test]
    fn shuffle_matches_portable_u64_modulo_sequence() {
        let mut bag: DraftBag<u8, 5> = DraftBag::new();
        let mut expected = [1u8, 2, 3, 4, 5];
        for item in expected {
            assert!(bag.push(item, 1.0));
        }
        let mut rng = DeterministicRng::new(12345);
        bag.shuffle(&mut rng);
        let mut ref_rng = DeterministicRng::new(12345);
        for i in (1..expected.len()).rev() {
            let j = (ref_rng.next_u64() % (i as u64 + 1)) as usize;
            expected.swap(i, j);
        }
        let actual: Vec<u8> = core::iter::from_fn(|| bag.draw()).collect();
        assert_eq!(actual, expected);
    }
}
