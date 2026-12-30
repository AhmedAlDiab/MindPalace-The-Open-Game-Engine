//! Exhaustive unit tests for 47-tile blob auto-tiling and seeded 2D noise / fBm.

use super::*;

#[test]
fn blob47_maps_all_256_inputs_to_exact_47_indices() {
    let mut seen = [false; BLOB47_COUNT];
    for bits in 0u16..256 {
        let neighbors = [
            bits & (1 << 0) != 0,
            bits & (1 << 1) != 0,
            bits & (1 << 2) != 0,
            bits & (1 << 3) != 0,
            bits & (1 << 4) != 0,
            bits & (1 << 5) != 0,
            bits & (1 << 6) != 0,
            bits & (1 << 7) != 0,
        ];
        let idx = blob47_tile_index(neighbors) as usize;
        assert!(idx < BLOB47_COUNT, "index {idx} out of range for {bits}");
        seen[idx] = true;
    }
    assert!(
        seen.iter().all(|&s| s),
        "all 47 blob indices must be reachable"
    );
    assert_eq!(blob47_tile_index([false; 8]), 0);
    assert_eq!(blob47_tile_index([true; 8]), 46);
    // Isolated corner without adjacent cardinals collapses to 0.
    assert_eq!(
        blob47_mask([false, true, false, false, false, false, false, false]),
        0
    );
}

#[test]
fn seeded_noise_and_fbm_are_deterministic_bounded_and_finite_guarded() {
    let h1 = hash_grid_2d(42, 3, -7);
    let h2 = hash_grid_2d(42, 3, -7);
    assert_eq!(h1, h2);
    assert!((0.0..=1.0).contains(&h1));

    let n = value_noise_2d(42, 1.35, -2.75);
    assert_eq!(n, value_noise_2d(42, 1.35, -2.75));
    assert!((0.0..=1.0).contains(&n));
    assert_eq!(value_noise_2d(42, f32::NAN, 1.0), 0.0);

    let f = fbm_2d(99, 4.2, 1.8, 5, 2.0, 0.5);
    assert_eq!(f, fbm_2d(99, 4.2, 1.8, 5, 2.0, 0.5));
    assert!((0.0..=1.0).contains(&f));
    assert_eq!(fbm_2d(99, f32::INFINITY, 1.0, 4, 2.0, 0.5), 0.0);
}
