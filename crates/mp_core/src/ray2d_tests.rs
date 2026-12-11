//! Raycast edge cases: axis alignment, parallel slabs, inside origins.

use super::*;

fn box_unit() -> Aabb2d {
    Aabb2d::new([-1.0, -1.0], [1.0, 1.0])
}

#[test]
fn an_axis_aligned_ray_hits_the_near_face() {
    let ray = Ray2d::new([-5.0, 0.0], [1.0, 0.0], 100.0);
    let hit = raycast_aabb(&ray, &box_unit()).expect("ray crosses the box");
    assert_eq!(hit.t, 4.0);
    assert_eq!(hit.point, [-1.0, 0.0]);
    assert_eq!(hit.normal, [-1.0, 0.0]);
}

#[test]
fn a_distance_normalizes_so_t_is_in_world_units() {
    let scaled = Ray2d::new([-5.0, 0.0], [10.0, 0.0], 100.0);
    assert_eq!(raycast_aabb(&scaled, &box_unit()).unwrap().t, 4.0);
}

#[test]
fn a_ray_pointing_away_misses() {
    let ray = Ray2d::new([-5.0, 0.0], [-1.0, 0.0], 100.0);
    assert!(raycast_aabb(&ray, &box_unit()).is_none());
    assert!(raycast_circle(&ray, &Circle2d::new([0.0, 0.0], 1.0)).is_none());
}

#[test]
fn an_origin_inside_returns_zero_and_faces_back() {
    let ray = Ray2d::new([0.0, 0.0], [1.0, 0.0], 100.0);
    let hit = raycast_aabb(&ray, &box_unit()).expect("inside");
    assert_eq!(hit.t, 0.0);
    assert_eq!(hit.normal, [-1.0, 0.0]);

    let circle = Circle2d::new([0.0, 0.0], 2.0);
    let hit = raycast_circle(&ray, &circle).expect("inside");
    assert_eq!(hit.t, 0.0);
}

#[test]
fn a_parallel_ray_outside_the_slab_misses_and_inside_hits() {
    let outside = Ray2d::new([-5.0, 5.0], [1.0, 0.0], 100.0);
    assert!(raycast_aabb(&outside, &box_unit()).is_none());
    let inside = Ray2d::new([-5.0, 1.0], [1.0, 0.0], 100.0);
    // Exactly on the edge counts as a hit, not a miss.
    assert!(raycast_aabb(&inside, &box_unit()).is_some());
}

#[test]
fn the_max_distance_caps_the_hit() {
    let ray = Ray2d::new([-5.0, 0.0], [1.0, 0.0], 3.5);
    assert!(raycast_aabb(&ray, &box_unit()).is_none());
    assert!(raycast_circle(&ray, &Circle2d::new([0.0, 0.0], 1.0)).is_none());
}

#[test]
fn a_malformed_ray_never_hits() {
    let zero = Ray2d::new([-5.0, 0.0], [0.0, 0.0], 100.0);
    assert!(raycast_aabb(&zero, &box_unit()).is_none());
    let tinydir = Ray2d::new([-5.0, 0.0], [1e-12, 0.0], 100.0);
    assert!(raycast_aabb(&tinydir, &box_unit()).is_none());
    let negative = Ray2d::new([-5.0, 0.0], [1.0, 0.0], -1.0);
    assert!(raycast_aabb(&negative, &box_unit()).is_none());
    let infinite = Ray2d::new([-5.0, 0.0], [f32::INFINITY, 0.0], 100.0);
    assert!(raycast_aabb(&infinite, &box_unit()).is_none());
    let nan_origin = Ray2d::new([f32::NAN, 0.0], [1.0, 0.0], 100.0);
    assert!(raycast_aabb(&nan_origin, &box_unit()).is_none());
}

#[test]
fn circle_hits_report_the_outward_normal() {
    let ray = Ray2d::new([-5.0, 0.0], [1.0, 0.0], 100.0);
    let hit = raycast_circle(&ray, &Circle2d::new([0.0, 0.0], 2.0)).expect("crosses");
    assert_eq!(hit.t, 3.0);
    assert_eq!(hit.point, [-2.0, 0.0]);
    assert_eq!(hit.normal, [-1.0, 0.0]);
}

#[test]
fn a_tangent_ray_touches_the_circle() {
    let ray = Ray2d::new([-5.0, 1.0], [1.0, 0.0], 100.0);
    let hit = raycast_circle(&ray, &Circle2d::new([0.0, 0.0], 1.0)).expect("tangent");
    assert!((hit.t - 5.0).abs() < 1e-5, "t = {}", hit.t);
}

#[test]
fn a_diagonal_ray_picks_the_corner_it_reaches_first() {
    let ray = Ray2d::new([-3.0, -3.0], [1.0, 1.0], 100.0);
    let hit = raycast_aabb(&ray, &box_unit()).expect("diagonal crosses");
    assert!((hit.point[0] + 1.0).abs() < 1e-5, "point {:?}", hit.point);
    assert!((hit.point[1] + 1.0).abs() < 1e-5, "point {:?}", hit.point);
    // Both slabs tie: the first axis wins deterministically.
    assert_eq!(hit.normal, [-1.0, 0.0]);
}
