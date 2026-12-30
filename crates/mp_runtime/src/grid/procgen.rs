//! Deterministic, zero-allocation 47-tile blob auto-tiling and seeded 2D value noise / fBm.
//!
//! Uses pure integer and `f32` arithmetic with zero `HashMap` or `libm` calls so
//! outputs are bit-identical across Linux, Windows, macOS, Android, and wasm32.

/// Total distinct canonical bitmask states for 47-tile blob auto-tiling.
pub const BLOB47_COUNT: usize = 47;

/// Compute the canonical 8-neighbor bitmask for 47-tile blob auto-tiling.
///
/// Neighbor order: `[N, NE, E, SE, S, SW, W, NW]`. Each diagonal bit is kept
/// only when BOTH adjacent cardinal neighbors are solid.
pub const fn blob47_mask(neighbors: [bool; 8]) -> u8 {
    let n = neighbors[0];
    let e = neighbors[2];
    let s = neighbors[4];
    let w = neighbors[6];
    let ne = neighbors[1] && n && e;
    let se = neighbors[3] && e && s;
    let sw = neighbors[5] && s && w;
    let nw = neighbors[7] && w && n;
    (n as u8)
        | ((ne as u8) << 1)
        | ((e as u8) << 2)
        | ((se as u8) << 3)
        | ((s as u8) << 4)
        | ((sw as u8) << 5)
        | ((w as u8) << 6)
        | ((nw as u8) << 7)
}

/// Sorted canonical bitmasks forming the bijection `0..47` for 47-tile blob auto-tiling.
const BLOB47_MASKS: [u8; BLOB47_COUNT] = [
    0, 1, 4, 5, 7, 16, 17, 20, 21, 23, 28, 29, 31, 64, 65, 68, 69, 71, 80, 81, 84, 85, 87, 92, 93,
    95, 112, 113, 116, 117, 119, 124, 125, 127, 193, 197, 199, 209, 213, 215, 221, 223, 241, 245,
    247, 253, 255,
];

/// Map any 8-neighbor occupancy pattern to its deterministic tile index in `0..47`.
pub fn blob47_tile_index(neighbors: [bool; 8]) -> u8 {
    let mask = blob47_mask(neighbors);
    match BLOB47_MASKS.binary_search(&mask) {
        Ok(idx) => idx as u8,
        Err(_) => 0,
    }
}

/// Deterministic integer hash mapped uniformly into `[0.0, 1.0]`.
pub fn hash_grid_2d(seed: u64, x: i32, y: i32) -> f32 {
    let mut h = seed;
    h ^= (x as i64 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    h ^= (y as i64 as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    // Use top 24 bits for exact IEEE-754 f32 precision in [0.0, 1.0].
    ((h >> 40) as f32) / 16_777_215.0
}

/// Smoothstep-interpolated 2D value noise in `[0.0, 1.0]`, finite-guarded.
pub fn value_noise_2d(seed: u64, x: f32, y: f32) -> f32 {
    if !x.is_finite() || !y.is_finite() {
        return 0.0;
    }
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let fx = (x - x.floor()).clamp(0.0, 1.0);
    let fy = (y - y.floor()).clamp(0.0, 1.0);
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);

    let a = hash_grid_2d(seed, xi, yi);
    let b = hash_grid_2d(seed, xi.wrapping_add(1), yi);
    let c = hash_grid_2d(seed, xi, yi.wrapping_add(1));
    let d = hash_grid_2d(seed, xi.wrapping_add(1), yi.wrapping_add(1));

    let ab = a + (b - a) * ux;
    let cd = c + (d - c) * ux;
    (ab + (cd - ab) * uy).clamp(0.0, 1.0)
}

/// Multi-octave fractional Brownian motion (fBm) noise normalized to `[0.0, 1.0]`.
///
/// `octaves` is clamped to `1..=8`; non-finite inputs safely yield `0.0`.
pub fn fbm_2d(seed: u64, x: f32, y: f32, octaves: u8, lacunarity: f32, gain: f32) -> f32 {
    if !x.is_finite() || !y.is_finite() || !lacunarity.is_finite() || !gain.is_finite() {
        return 0.0;
    }
    let octs = octaves.clamp(1, 8);
    let lac = lacunarity.max(0.01);
    let g = gain.clamp(0.0, 1.0);
    let mut sum = 0.0f32;
    let mut amp = 1.0f32;
    let mut freq = 1.0f32;
    let mut norm = 0.0f32;
    for i in 0..octs {
        let oct_seed = seed.wrapping_add((i as u64).wrapping_mul(0x517c_c1b7_2722_0a95));
        sum += value_noise_2d(oct_seed, x * freq, y * freq) * amp;
        norm += amp;
        freq *= lac;
        amp *= g;
    }
    if norm > 0.0 {
        (sum / norm).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
#[path = "procgen_tests.rs"]
mod procgen_tests;
