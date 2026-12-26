use mp_core::{
    Aabb3, Bvh3, MeshBvh3, Ray3, fit_aabb3, fit_capsule3, fit_convex_hull3, fit_sphere3,
    pick_mesh_triangles, ray_aabb, ray_triangle,
};

fn cube_mesh() -> (Vec<[f32; 3]>, Vec<u32>) {
    let positions = vec![
        [-1.0, -1.0, -1.0],
        [1.0, -1.0, -1.0],
        [1.0, 1.0, -1.0],
        [-1.0, 1.0, -1.0],
        [-1.0, -1.0, 1.0],
        [1.0, -1.0, 1.0],
        [1.0, 1.0, 1.0],
        [-1.0, 1.0, 1.0],
    ];
    let indices = vec![
        0, 2, 1, 0, 3, 2, // back
        4, 5, 6, 4, 6, 7, // front
        0, 1, 5, 0, 5, 4, // bottom
        2, 3, 7, 2, 7, 6, // top
        0, 4, 7, 0, 7, 3, // left
        1, 2, 6, 1, 6, 5, // right
    ];
    (positions, indices)
}

#[test]
fn ray_aabb_edge_cases() {
    let box3 = Aabb3::new([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
    let hit = ray_aabb(&Ray3::new([0.0, 0.0, 5.0], [0.0, 0.0, -1.0], 20.0), &box3).unwrap();
    assert!((hit.t - 4.0).abs() < 1e-5);
    assert_eq!(hit.normal, [0.0, 0.0, 1.0]);

    // Origin inside returns t = 0 and normal = -unit_dir.
    let inside = ray_aabb(&Ray3::new([0.0, 0.0, 0.0], [0.0, 1.0, 0.0], 5.0), &box3).unwrap();
    assert_eq!(inside.t, 0.0);
    assert_eq!(inside.normal, [0.0, -1.0, 0.0]);

    // Malformed rays never hit.
    assert!(ray_aabb(&Ray3::new([0.0, 0.0, 5.0], [0.0, 0.0, 0.0], 10.0), &box3).is_none());
    assert!(
        ray_aabb(
            &Ray3::new([f32::NAN, 0.0, 5.0], [0.0, 0.0, -1.0], 10.0),
            &box3
        )
        .is_none()
    );
    assert!(ray_aabb(&Ray3::new([0.0, 0.0, 5.0], [0.0, 0.0, -1.0], -1.0), &box3).is_none());
}

#[test]
fn bvh3_matches_bruteforce_and_is_permutation_invariant() {
    let mut items = Vec::new();
    for i in 0..32u32 {
        let x = (i % 8) as f32 * 2.5;
        let y = ((i / 8) % 4) as f32 * 2.5;
        let z = (i % 3) as f32 * 1.5;
        items.push((i, Aabb3::new([x, y, z], [x + 1.0, y + 1.0, z + 1.0])));
    }
    let mut reversed = items.clone();
    reversed.reverse();

    let mut bvh_a = Bvh3::new();
    let mut bvh_b = Bvh3::new();
    bvh_a.rebuild(&items);
    bvh_b.rebuild(&reversed);

    assert_eq!(bvh_a.node_count(), bvh_b.node_count());
    assert_eq!(bvh_a.root_bounds(), bvh_b.root_bounds());

    let query = Aabb3::new([2.0, 0.0, 0.0], [8.0, 5.0, 4.0]);
    let mut out_a = Vec::new();
    let mut out_b = Vec::new();
    bvh_a.query_aabb(&query, &items, &mut out_a);
    bvh_b.query_aabb(&query, &reversed, &mut out_b);
    let mut expected: Vec<u32> = items
        .iter()
        .filter(|(_, b)| b.intersects(&query))
        .map(|(id, _)| *id)
        .collect();
    expected.sort_unstable();
    assert_eq!(out_a, expected);
    assert_eq!(out_b, expected);

    let ray = Ray3::new([3.0, 3.0, -5.0], [0.0, 0.0, 1.0], 50.0);
    assert_eq!(bvh_a.raycast(&ray, &items), bvh_b.raycast(&ray, &reversed));
}

#[test]
fn hull_fitters_are_deterministic_under_reordering() {
    let (mut pts, _) = cube_mesh();
    pts.push([0.0, 2.2, 0.0]);
    pts.push([0.0, -1.8, 0.2]);
    let mut rev = pts.clone();
    rev.reverse();

    assert_eq!(fit_aabb3(&pts), fit_aabb3(&rev));
    let s1 = fit_sphere3(&pts).unwrap();
    let s2 = fit_sphere3(&rev).unwrap();
    assert!(s1.radius >= 1.5);
    assert!((s1.radius - s2.radius).abs() < 1e-4);

    let c1 = fit_capsule3(&pts).unwrap();
    let c2 = fit_capsule3(&rev).unwrap();
    assert_eq!(c1, c2);

    let h1 = fit_convex_hull3(&pts, 12).unwrap();
    let h2 = fit_convex_hull3(&rev, 12).unwrap();
    assert_eq!(h1, h2);
    assert!(h1.vertices.len() >= 4 && h1.vertices.len() <= 12);
    assert!(h1.triangles.len() >= 4);
}

#[test]
fn mesh_bvh3_pick_matches_bruteforce() {
    let (positions, indices) = cube_mesh();
    let mut picker = MeshBvh3::new();
    picker.rebuild(&positions, &indices);

    let ray = Ray3::new([0.2, 0.1, 5.0], [0.0, 0.0, -1.0], 20.0);
    let brute = pick_mesh_triangles(&ray, &positions, &indices).unwrap();
    let accel = picker.pick(&ray, &positions, &indices).unwrap();
    assert_eq!(brute.triangle_index, accel.triangle_index);
    assert!((brute.hit.t - accel.hit.t).abs() < 1e-5);
    assert!((accel.hit.t - 4.0).abs() < 1e-5);

    let tri_hit = ray_triangle(
        &ray,
        positions[indices[accel.triangle_index as usize * 3] as usize],
        positions[indices[accel.triangle_index as usize * 3 + 1] as usize],
        positions[indices[accel.triangle_index as usize * 3 + 2] as usize],
    )
    .unwrap();
    assert!((tri_hit.t - 4.0).abs() < 1e-5);
}
