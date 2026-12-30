use super::{Aabb3, move_and_slide_3d};

#[test]
fn stops_on_floor_and_slides_along_wall() {
    let floor = Aabb3::new([-10.0, -1.0, -10.0], [10.0, 0.0, 10.0]);
    let wall = Aabb3::new([2.0, 0.0, -5.0], [3.0, 5.0, 5.0]);
    let solids = [floor, wall];

    let res = move_and_slide_3d([1.0, 0.5, 0.0], [0.5, 0.5, 0.5], [2.0, -1.0, 1.5], &solids);
    assert_eq!(res.hit_x, 1);
    assert_eq!(res.hit_y, -1);
    assert_eq!(res.hit_z, 0);
    assert!(res.grounded);
    assert!((res.pos[0] - 1.5).abs() < 1e-5);
    assert!((res.pos[1] - 0.5).abs() < 1e-5);
    assert!((res.pos[2] - 1.5).abs() < 1e-5);
}

#[test]
fn guards_non_finite_and_negative_extents() {
    let origin = [1.0, 2.0, 3.0];
    let r1 = move_and_slide_3d(origin, [0.5, 0.5, 0.5], [f32::NAN, 0.0, 0.0], &[]);
    assert_eq!(r1.pos, origin);
    assert!(!r1.grounded);

    let r2 = move_and_slide_3d(origin, [-0.5, 0.5, 0.5], [1.0, 0.0, 0.0], &[]);
    assert_eq!(r2.pos, origin);
}
