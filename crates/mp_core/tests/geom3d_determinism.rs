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

fn bruteforce_raycast(ray: &Ray3, items: &[(u32, Aabb3)]) -> Option<(u32, mp_core::RayHit3)> {
    let mut best: Option<(u32, mp_core::RayHit3)> = None;
    for &(id, bounds) in items {
        let Some(hit) = ray_aabb(ray, &bounds) else {
            continue;
        };
        let is_better = match best {
            None => true,
            Some((best_id, best_hit)) => match hit.t.total_cmp(&best_hit.t) {
                core::cmp::Ordering::Less => true,
                core::cmp::Ordering::Equal => id < best_id,
                core::cmp::Ordering::Greater => false,
            },
        };
        if is_better {
            best = Some((id, hit));
        }
    }
    best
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

    // Differential test Bvh3::raycast against brute-force closest-hit.
    for ray in [
        Ray3::new([3.0, 3.0, -5.0], [0.0, 0.0, 1.0], 50.0),
        Ray3::new([-1.0, 0.5, 0.5], [1.0, 0.0, 0.0], 50.0),
        Ray3::new([0.5, 0.5, 0.5], [0.0, 1.0, 0.0], 20.0),
        Ray3::new([100.0, 100.0, 100.0], [1.0, 0.0, 0.0], 50.0),
        Ray3::new([0.2, 0.2, -3.0], [0.7, 0.5, 0.5], 50.0),
    ] {
        let brute = bruteforce_raycast(&ray, &items);
        let hit_a = bvh_a.raycast(&ray, &items);
        let hit_b = bvh_b.raycast(&ray, &reversed);
        assert_eq!(hit_a, brute, "bvh_a diverged for ray {ray:?}");
        assert_eq!(hit_b, brute, "bvh_b diverged for ray {ray:?}");
    }

    // Tie-break: identical boxes always pick the lowest id regardless of input order.
    let shared = Aabb3::new([0.0, 0.0, 0.0], [2.0, 2.0, 2.0]);
    for order in [[10u32, 3, 7], [7, 10, 3], [3, 7, 10]] {
        let tied: Vec<(u32, Aabb3)> = order.into_iter().map(|id| (id, shared)).collect();
        let mut bvh = Bvh3::new();
        bvh.rebuild(&tied);
        let ray = Ray3::new([1.0, 1.0, -5.0], [0.0, 0.0, 1.0], 20.0);
        let brute = bruteforce_raycast(&ray, &tied).expect("tied hit");
        let got = bvh.raycast(&ray, &tied).expect("bvh tied hit");
        assert_eq!(got, brute);
        assert_eq!(got.0, 3);
    }

    // max_distance clamp: stop before near face misses; extending hits and matches brute-force.
    let near_miss = Ray3::new([1.0, 1.0, -5.0], [0.0, 0.0, 1.0], 4.99);
    let single = [(5u32, shared)];
    let mut bvh_single = Bvh3::new();
    bvh_single.rebuild(&single);
    assert_eq!(bruteforce_raycast(&near_miss, &single), None);
    assert_eq!(bvh_single.raycast(&near_miss, &single), None);
    let just_hit = Ray3::new([1.0, 1.0, -5.0], [0.0, 0.0, 1.0], 5.01);
    let expected_hit = bruteforce_raycast(&just_hit, &single).expect("just hit");
    assert_eq!(bvh_single.raycast(&just_hit, &single), Some(expected_hit));
    assert!((expected_hit.1.t - 5.0).abs() < 1e-5);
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
    for p in &pts {
        let ab = [c1.b[0] - c1.a[0], c1.b[1] - c1.a[1], c1.b[2] - c1.a[2]];
        let ap = [p[0] - c1.a[0], p[1] - c1.a[1], p[2] - c1.a[2]];
        let len_sq = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
        let t = if len_sq > 0.0 {
            ((ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / len_sq).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let d = [ap[0] - ab[0] * t, ap[1] - ab[1] * t, ap[2] - ab[2] * t];
        let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        assert!(dist <= c1.radius + 1e-5, "vertex {p:?} outside capsule");
    }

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

    // Near-edge ray just outside the unpadded slab, inside triangle tolerance.
    let edge = Ray3::new([1.0 + 5e-8, 0.0, 5.0], [0.0, 0.0, -1.0], 20.0);
    let brute_edge = pick_mesh_triangles(&edge, &positions, &indices);
    let accel_edge = picker.pick(&edge, &positions, &indices);
    assert_eq!(
        brute_edge.map(|h| h.triangle_index),
        accel_edge.map(|h| h.triangle_index)
    );
    if let (Some(b), Some(a)) = (brute_edge, accel_edge) {
        assert!((b.hit.t - a.hit.t).abs() < 1e-5);
    }

    let tri_hit = ray_triangle(
        &ray,
        positions[indices[accel.triangle_index as usize * 3] as usize],
        positions[indices[accel.triangle_index as usize * 3 + 1] as usize],
        positions[indices[accel.triangle_index as usize * 3 + 2] as usize],
    )
    .unwrap();
    assert!((tri_hit.t - 4.0).abs() < 1e-5);
}
