//! Unit tests for isometric projection, picking, depth keys, and spatial neighborhoods.

use super::*;

#[test]
fn diamond_round_trips_positive_and_negative_coords_and_origin() {
    let grid = IsoGrid::diamond(64.0, 32.0).with_origin([120.0, -40.0]);
    assert_eq!(grid.tile_width(), 64.0);
    assert_eq!(grid.tile_height(), 32.0);
    for row in -5..=5 {
        for col in -5..=5 {
            let p = grid.tile_to_screen(col, row);
            assert_eq!(
                grid.screen_to_tile(p[0], p[1]),
                [col, row],
                "({col}, {row})"
            );
            // Off-center interior offsets inside the diamond should pick the same tile.
            assert_eq!(grid.screen_to_tile(p[0] + 6.0, p[1] + 2.0), [col, row]);
            assert_eq!(grid.screen_to_tile(p[0] - 6.0, p[1] - 2.0), [col, row]);
        }
    }
}

#[test]
fn staggered_round_trips_even_odd_and_negative_coords() {
    let grid = IsoGrid::staggered(64.0, 32.0).with_origin([80.0, 24.0]);
    for row in -6..=6 {
        for col in -6..=6 {
            let p = grid.tile_to_screen(col, row);
            assert_eq!(
                grid.screen_to_tile(p[0], p[1]),
                [col, row],
                "staggered ({col}, {row}) -> {p:?}"
            );
            assert_eq!(grid.screen_to_tile(p[0] + 4.0, p[1] + 2.0), [col, row]);
        }
    }
}

#[test]
fn non_finite_and_invalid_tile_size_return_origin_safely() {
    let grid = IsoGrid::diamond(64.0, 32.0);
    assert_eq!(grid.screen_to_tile(f32::NAN, 0.0), [0, 0]);
    assert_eq!(grid.screen_to_tile(0.0, f32::INFINITY), [0, 0]);
    assert_eq!(grid.screen_to_tile(f32::NEG_INFINITY, 1.0), [0, 0]);

    let zero_w = IsoGrid::diamond(0.0, 32.0);
    assert_eq!(zero_w.screen_to_tile(10.0, 10.0), [0, 0]);
    assert_eq!(zero_w.pick_cell([10.0, 10.0]), None);

    let neg_h = IsoGrid::staggered(64.0, -32.0);
    assert_eq!(neg_h.screen_to_tile(10.0, 10.0), [0, 0]);
    assert_eq!(neg_h.pick_cell([10.0, 10.0]), None);
}

#[test]
fn iso_depth_key_orders_back_to_front_and_tie_breaks_by_col() {
    assert!(iso_depth_key(0, 0) < iso_depth_key(1, 0));
    assert!(iso_depth_key(0, 0) < iso_depth_key(0, 1));
    assert_eq!(iso_depth_key(2, 1), IsoGrid::depth_key(2, 1));
    assert_eq!(iso_depth_key(2, 1), (1 + 2) * 1024 + 2);
    // Same diagonal (row + col == 3) tie-breaks deterministically by col.
    assert!(iso_depth_key(0, 3) < iso_depth_key(1, 2));
    assert!(iso_depth_key(1, 2) < iso_depth_key(2, 1));
    assert!(iso_depth_key(2, 1) < iso_depth_key(3, 0));
}

#[test]
fn for_each_in_square_visits_bounded_row_major_neighborhood() {
    let mut visited = Vec::new();
    for_each_in_square(2, 2, 1, 5, 5, |c, r| visited.push((c, r)));
    assert_eq!(
        visited,
        vec![
            (1, 1),
            (2, 1),
            (3, 1),
            (1, 2),
            (2, 2),
            (3, 2),
            (1, 3),
            (2, 3),
            (3, 3),
        ]
    );

    // Clamped corner.
    visited.clear();
    for_each_in_square(0, 0, 1, 3, 3, |c, r| visited.push((c, r)));
    assert_eq!(visited, vec![(0, 0), (1, 0), (0, 1), (1, 1)]);

    // Negative extent or empty grid visits nothing.
    visited.clear();
    for_each_in_square(1, 1, -1, 5, 5, |c, r| visited.push((c, r)));
    for_each_in_square(1, 1, 1, 0, 5, |c, r| visited.push((c, r)));
    for_each_in_square(1, 1, 1, 5, 0, |c, r| visited.push((c, r)));
    assert!(visited.is_empty());
}

#[test]
fn for_each_in_radius_visits_euclidean_disc_row_major() {
    let mut visited = Vec::new();
    for_each_in_radius(2, 2, 1, 5, 5, |c, r| visited.push((c, r)));
    assert_eq!(visited, vec![(2, 1), (1, 2), (2, 2), (3, 2), (2, 3)]);

    visited.clear();
    for_each_in_radius(0, 0, 2, 5, 5, |c, r| visited.push((c, r)));
    assert_eq!(
        visited,
        vec![(0, 0), (1, 0), (2, 0), (0, 1), (1, 1), (0, 2)]
    );

    visited.clear();
    for_each_in_radius(2, 2, -2, 5, 5, |c, r| visited.push((c, r)));
    assert!(visited.is_empty());
}
