//! Tests for `mp_core::geom` computational geometry primitives.

use mp_core::Aabb2d;
use mp_core::geom::*;

#[test]
fn segment_intersection_handles_cross_parallel_and_non_finite() {
    let hit = segment_intersection([0.0, 0.0], [10.0, 10.0], [0.0, 10.0], [10.0, 0.0]).unwrap();
    assert!((hit.t - 0.5).abs() < 1e-5);
    assert!((hit.point[0] - 5.0).abs() < 1e-5);
    assert!((hit.point[1] - 5.0).abs() < 1e-5);

    assert_eq!(
        segment_intersection([0.0, 0.0], [10.0, 0.0], [0.0, 2.0], [10.0, 2.0]),
        None
    );
    assert_eq!(
        segment_intersection([0.0, 0.0], [10.0, 0.0], [f32::NAN, 0.0], [5.0, 5.0]),
        None
    );
}

#[test]
fn winding_area_centroid_and_weighted_centroid() {
    // Concave L-shape (CCW).
    let l_shape = [
        [0.0, 0.0],
        [4.0, 0.0],
        [4.0, 2.0],
        [2.0, 2.0],
        [2.0, 4.0],
        [0.0, 4.0],
    ];
    assert!(point_in_polygon([1.0, 1.0], &l_shape));
    assert!(point_in_polygon([1.0, 3.0], &l_shape));
    assert!(!point_in_polygon([3.0, 3.0], &l_shape)); // concave notch
    assert!(!point_in_polygon([f32::NAN, 1.0], &l_shape));
    assert!((signed_area(&l_shape) - 12.0).abs() < 1e-4);

    let c = polygon_centroid(&l_shape).unwrap();
    assert!((c[0] - 1.6667).abs() < 0.01);
    assert!((c[1] - 1.6667).abs() < 0.01);

    let sq = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
    let weighted = density_weighted_centroid(&sq, &[1.0, 10.0, 10.0, 1.0]).unwrap();
    assert!(
        weighted[0] > 2.15,
        "expected centroid shifted right: {weighted:?}"
    );
    assert_eq!(density_weighted_centroid(&sq, &[0.0, 0.0, 0.0, 0.0]), None);
    assert_eq!(polygon_centroid(&[[0.0, 0.0], [1.0, 0.0]]), None);
}

#[test]
fn halfplane_slice_clipping_and_overlap_checks() {
    let sq = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
    let mut left = [[0.0; 2]; 8];
    let mut right = [[0.0; 2]; 8];
    let nl = slice_polygon_halfplane(&sq, [4.0, 0.0], [-1.0, 0.0], &mut left);
    let nr = slice_polygon_halfplane(&sq, [4.0, 0.0], [1.0, 0.0], &mut right);
    assert!(nl >= 3 && nr >= 3);
    assert!((signed_area(&left[..nl]) - 40.0).abs() < 1e-3);
    assert!((signed_area(&right[..nr]) - 60.0).abs() < 1e-3);

    // Insufficient output slice returns 0 cleanly without panicking.
    let mut tiny = [[0.0; 2]; 2];
    assert_eq!(
        slice_polygon_halfplane(&sq, [5.0, 0.0], [1.0, 0.0], &mut tiny),
        0
    );

    let clip = [[2.0, 2.0], [8.0, 2.0], [8.0, 8.0], [2.0, 8.0]];
    let (mut sa, mut sb) = ([[0.0; 2]; 16], [[0.0; 2]; 16]);
    let nc = clip_polygon_sutherland_hodgman(&sq, &clip, &mut sa, &mut sb);
    assert!((signed_area(&sa[..nc]) - 36.0).abs() < 1e-3);

    let l_shape = [
        [0.0, 0.0],
        [4.0, 0.0],
        [4.0, 2.0],
        [2.0, 2.0],
        [2.0, 4.0],
        [0.0, 4.0],
    ];
    assert!(!rect_polygon_overlaps(
        &Aabb2d::new([2.5, 2.5], [3.5, 3.5]),
        &l_shape
    ));
    assert!(rect_polygon_overlaps(
        &Aabb2d::new([1.5, 1.5], [3.0, 3.0]),
        &l_shape
    ));
}

#[test]
fn ear_clipping_and_arc_length_splines() {
    let l_shape = [
        [0.0, 0.0],
        [4.0, 0.0],
        [4.0, 2.0],
        [2.0, 2.0],
        [2.0, 4.0],
        [0.0, 4.0],
    ];
    let mut work = [0usize; 6];
    let mut tris = [[0usize; 3]; 4];
    let count = triangulate_ear_clip(&l_shape, &mut work, &mut tris);
    assert_eq!(count, 4);
    let area_sum: f32 = tris[..count]
        .iter()
        .map(|&[i0, i1, i2]| signed_area(&[l_shape[i0], l_shape[i1], l_shape[i2]]))
        .sum();
    assert!((area_sum - 12.0).abs() < 1e-3);

    // Self-intersecting bowtie terminates cleanly under iteration bound and is deterministic.
    let bowtie = [[0.0, 0.0], [2.0, 2.0], [2.0, 0.0], [0.0, 2.0]];
    let mut bw = [0usize; 4];
    let mut bt = [[0usize; 3]; 2];
    let bc = triangulate_ear_clip(&bowtie, &mut bw, &mut bt);
    assert!(bc <= bt.len(), "triangle count {bc} exceeded output cap");
    for &[i0, i1, i2] in &bt[..bc] {
        assert!(i0 < bowtie.len() && i1 < bowtie.len() && i2 < bowtie.len());
    }
    let mut bw2 = [0usize; 4];
    let mut bt2 = [[0usize; 3]; 2];
    let bc2 = triangulate_ear_clip(&bowtie, &mut bw2, &mut bt2);
    assert_eq!(bc2, bc);
    assert_eq!(&bt2[..bc2], &bt[..bc]);

    // Non-uniform cubic Bezier sampled uniformly by arc length.
    let bez = ArcLengthTable::<65>::build_cubic_bezier(
        [0.0, 0.0],
        [1.0, 40.0],
        [99.0, 40.0],
        [100.0, 0.0],
    );
    let total = bez.total_length();
    assert!(total > 100.0);
    let mut prev = bez.sample_distance(0.0).unwrap();
    let step = total / 10.0;
    for k in 1..=10 {
        let cur = bez.sample_distance(step * k as f32).unwrap();
        let d = ((cur[0] - prev[0]).powi(2) + (cur[1] - prev[1]).powi(2)).sqrt();
        assert!(d <= step * 1.05 && d >= step * 0.85, "step={step} d={d}");
        prev = cur;
    }

    let cr = ArcLengthTable::<33>::build_catmull_rom(&[[0.0, 0.0], [10.0, 5.0], [20.0, 0.0]]);
    assert!(cr.total_length() > 20.0);
    assert_eq!(cr.sample_distance(f32::NAN), None);
}
