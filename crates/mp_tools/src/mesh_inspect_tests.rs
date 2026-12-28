use super::*;
use crate::bake_mesh::mpm2_encode::encode_mpm2;
use crate::bake_mesh::optimize_lod::EncodedLod;

fn build_raw_mpm2(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    indices: &[u32],
) -> Vec<u8> {
    let mut vertex_bytes = Vec::with_capacity(positions.len() * MESH_VERTEX_BYTES);
    for i in 0..positions.len() {
        for f in positions[i] {
            vertex_bytes.extend_from_slice(&f.to_le_bytes());
        }
        for f in normals[i] {
            vertex_bytes.extend_from_slice(&f.to_le_bytes());
        }
        for f in uvs[i] {
            vertex_bytes.extend_from_slice(&f.to_le_bytes());
        }
        vertex_bytes.extend_from_slice(&[255, 255, 255, 255]);
    }
    let mut index_bytes = Vec::with_capacity(indices.len() * 4);
    for idx in indices {
        index_bytes.extend_from_slice(&idx.to_le_bytes());
    }
    let lod = EncodedLod {
        level: 0,
        vertex_count: positions.len() as u32,
        index_count: indices.len() as u32,
        screen_error: 0.0,
        compressed: false,
        vertex_bytes,
        index_bytes,
    };
    encode_mpm2(&[lod], None, &[], &[])
}

#[test]
fn inspects_valid_uncompressed_mpm2() {
    let bytes = build_raw_mpm2(
        &[[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
        &[[0.0, 0.0, 1.0]; 3],
        &[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        &[0, 1, 2],
    );
    let report = inspect_mpm2_bytes(&bytes).expect("valid mpm2");
    assert_eq!(report.format, "MPM2");
    assert_eq!(report.version, 2);
    assert_eq!(report.vertex_count, 3);
    assert_eq!(report.index_count, 3);
    assert_eq!(report.triangle_count, 1);
    assert_eq!(report.lod_count, 1);
    assert_eq!(report.submesh_count, 1);
    assert_eq!(report.aabb_min, [0.0, 0.0, 0.0]);
    assert_eq!(report.aabb_max, [2.0, 2.0, 0.0]);
    assert!(report.bounding_sphere_radius > 1.4 && report.bounding_sphere_radius < 1.5);
    assert!(report.has_normals);
    assert!(report.has_uvs);
    assert!(!report.has_tangents);
    assert!(!report.has_skinning);
    assert_eq!(report.degenerate_triangles, 0);
}

#[test]
fn counts_degenerate_triangles() {
    let bytes = build_raw_mpm2(
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
        &[[0.0, 0.0, 1.0]; 3],
        &[[0.0, 0.0]; 3],
        &[0, 1, 2, 0, 0, 1],
    );
    let report = inspect_mpm2_bytes(&bytes).expect("valid mpm2");
    assert_eq!(report.triangle_count, 2);
    assert_eq!(report.degenerate_triangles, 2);
}

#[test]
fn rejects_non_finite_out_of_range_and_truncated() {
    let nan = build_raw_mpm2(
        &[[f32::NAN, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        &[[0.0, 0.0, 1.0]; 3],
        &[[0.0, 0.0]; 3],
        &[0, 1, 2],
    );
    assert!(inspect_mpm2_bytes(&nan).unwrap_err().contains("non-finite"));

    let oob = build_raw_mpm2(
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        &[[0.0, 0.0, 1.0]; 3],
        &[[0.0, 0.0]; 3],
        &[0, 1, 9],
    );
    assert!(
        inspect_mpm2_bytes(&oob)
            .unwrap_err()
            .contains("out of bounds")
    );

    assert!(
        inspect_mpm2_bytes(&nan[..20])
            .unwrap_err()
            .contains("truncated")
    );
    assert!(inspect_mpm2_bytes(b"NOPE").is_err());
}
