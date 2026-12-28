//! Deterministic PRNG: Xoshiro256++ seeded with SplitMix64.
//!
//! ~50 lines, no dependencies, no allocation. Gameplay must never pull entropy
//! from the OS if the session is to be replayable by `mp sim`.

/// A deterministic, seedable pseudo-random number generator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeterministicRng {
    state: [u64; 4],
}

impl DeterministicRng {
    /// Create a generator from a single `u64` seed.
    pub fn new(seed: u64) -> Self {
        let mut sm_state = seed;
        let state = [
            splitmix64(&mut sm_state),
            splitmix64(&mut sm_state),
            splitmix64(&mut sm_state),
            splitmix64(&mut sm_state),
        ];
        Self { state }
    }

    /// Alias for [`Self::new`] for symmetry with [`Self::from_state`].
    ///
    /// Use `from_seed(u64)` to start a fresh stream from a single seed; use
    /// [`Self::from_state`] to restore an exact 256-bit Xoshiro256++ state
    /// captured from [`Self::state`].
    pub fn from_seed(seed: u64) -> Self {
        Self::new(seed)
    }

    /// Derive an order-independent stream for a specific `(seed, tick, entity_id)` tuple.
    pub fn for_entity(seed: u64, tick: u64, entity_id: u64) -> Self {
        let mut s = seed;
        let a = splitmix64(&mut s);
        s = a ^ tick.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let b = splitmix64(&mut s);
        s = b ^ entity_id.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        Self::new(splitmix64(&mut s))
    }

    /// Restore a generator from a previously saved state (e.g. a save file).
    ///
    /// An all-zero state is the one Xoshiro256++ state that can never advance
    /// (it stays zero forever), so a corrupt or hand-written save would silently
    /// disable all randomness. That case falls back to `new(0)`, which is a
    /// valid non-zero SplitMix64-derived state.
    pub fn from_state(state: [u64; 4]) -> Self {
        if state == [0; 4] {
            return Self::new(0);
        }
        Self { state }
    }

    /// Current internal state, suitable for snapshotting.
    pub fn state(&self) -> [u64; 4] {
        self.state
    }

    /// Next raw 64-bit value (Xoshiro256++).
    pub fn next_u64(&mut self) -> u64 {
        let s = &mut self.state;
        let result = s[0].wrapping_add(s[3]).rotate_left(23).wrapping_add(s[0]);

        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);

        result
    }

    /// Uniform `f32` in `[0, 1)` using the top 24 bits.
    pub fn next_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u32 << 24) as f32
    }

    /// Uniform `f64` in `[0, 1)` using the top 53 bits.
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Uniform integer in `[0, bound)`.
    ///
    /// A zero bound yields `0` instead of panicking, so a data-driven bound
    /// (an empty loot table, a zero-width spawn band) degrades to "no draw".
    pub fn next_below(&mut self, bound: u32) -> u32 {
        if bound == 0 {
            return 0;
        }
        // Lemire's multiply-shift; tiny modulo bias, irrelevant for gameplay.
        ((self.next_u64() as u128 * bound as u128) >> 64) as u32
    }

    /// Uniform integer in `[low, high]`.
    ///
    /// Inverted bounds are swapped rather than panicking, so a mis-authored
    /// range still produces a value inside the intended interval.
    ///
    /// The span is computed in `i64` so ranges such as
    /// `i32::MIN..=i32::MAX` cannot overflow before the draw.
    pub fn next_range(&mut self, low: i32, high: i32) -> i32 {
        let (low, high) = if low <= high {
            (low, high)
        } else {
            (high, low)
        };
        let span = i64::from(high) - i64::from(low) + 1;
        let offset = if span == (1i64 << 32) {
            // Full i32 range: the high 32 bits of a 64-bit draw are uniform
            // over `0..2^32` with no modulo bias.
            self.next_u64() >> 32
        } else {
            u64::from(self.next_below(span as u32))
        };
        (i64::from(low) + offset as i64) as i32
    }
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_sequence() {
        let mut a = DeterministicRng::new(1337);
        let mut b = DeterministicRng::new(1337);
        for _ in 0..1024 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
    }

    #[test]
    fn different_seeds_diverge() {
        let mut a = DeterministicRng::new(1);
        let mut b = DeterministicRng::new(2);
        assert_ne!(a.next_u64(), b.next_u64());
    }

    #[test]
    fn floats_are_in_range() {
        let mut rng = DeterministicRng::new(42);
        for _ in 0..10_000 {
            let f = rng.next_f32();
            assert!((0.0..1.0).contains(&f));
        }
    }

    #[test]
    fn snapshot_round_trip() {
        let mut rng = DeterministicRng::new(7);
        for _ in 0..10 {
            rng.next_u64();
        }
        let saved = rng.state();
        let mut restored = DeterministicRng::from_state(saved);
        assert_eq!(rng.next_u64(), restored.next_u64());
    }

    #[test]
    fn next_range_stays_within_bounds() {
        let mut rng = DeterministicRng::new(9);
        let mut seen = [false; 5];
        for _ in 0..1_000 {
            let value = rng.next_range(-2, 2);
            assert!((-2..=2).contains(&value), "out of range: {value}");
            seen[(value + 2) as usize] = true;
        }
        assert!(seen.iter().all(|hit| *hit), "not every value was drawn");
    }

    #[test]
    fn next_range_handles_full_i32_span() {
        let mut rng = DeterministicRng::new(11);
        // `high - low + 1` overflows i32 here; the draw must not.
        for _ in 0..1_000 {
            let _ = rng.next_range(i32::MIN, i32::MAX);
        }
        let low_half = rng.next_range(i32::MIN, 0);
        assert!(low_half <= 0);
        let high_half = rng.next_range(0, i32::MAX);
        assert!(high_half >= 0);
    }

    #[test]
    fn zero_state_falls_back_to_a_live_seed() {
        let mut stuck = DeterministicRng::from_state([0; 4]);
        // The all-zero state never advances; the guard must give a real stream.
        assert_ne!(stuck.next_u64(), 0);
        assert_ne!(stuck.next_u64(), 0);
        assert_ne!(stuck.state(), [0; 4]);
    }

    #[test]
    fn degenerate_ranges_do_not_panic() {
        let mut rng = DeterministicRng::new(3);
        assert_eq!(rng.next_below(0), 0);
        assert_eq!(rng.next_range(5, 5), 5);
        // Inverted bounds swap instead of panicking.
        for _ in 0..200 {
            let value = rng.next_range(4, 1);
            assert!((1..=4).contains(&value), "out of range: {value}");
        }
    }

    #[test]
    fn inverted_bounds_swap_instead_of_panicking() {
        let mut rng = DeterministicRng::new(3);
        for _ in 0..100 {
            assert!((4..=5).contains(&rng.next_range(5, 4)));
        }
    }
}
