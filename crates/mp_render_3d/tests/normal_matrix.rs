//! Verifies that [`normal_matrix_from_model`] matches `(M^-1)^T` and the
//! shader's column application convention.

use mp_core::Color;
use mp_render_2d::HeadlessRenderer;
use mp_render_3d::camera::IDENTITY;
use mp_render_3d::{ObjectUniform, Renderer3D, mat_mul, normal_matrix_from_model, rotation_y};

type Mat4 = [[f32; 4]; 4];
type NormalMat = [[f32; 4]; 3];

const IDENTITY_COLS: NormalMat = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
];

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn scale(s: [f32; 3]) -> Mat4 {
    [
        [s[0], 0.0, 0.0, 0.0],
        [0.0, s[1], 0.0, 0.0],
        [0.0, 0.0, s[2], 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

fn rotation_z(angle: f32) -> Mat4 {
    let (sin, cos) = angle.sin_cos();
    [
        [cos, sin, 0.0, 0.0],
        [-sin, cos, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// `m * v` with `v.w = 0` (direction), as the vertex shader computes it.
fn transform_dir(m: &Mat4, v: [f32; 3]) -> [f32; 3] {
    let weights = [v[0], v[1], v[2], 0.0];
    let mut out = [0.0_f32; 3];
    for (row, value) in out.iter_mut().enumerate() {
        for (col, column) in m.iter().enumerate() {
            *value += column[row] * weights[col];
        }
    }
    out
}

/// `N * v` applied the way `vs_main` applies the three stored columns.
fn apply_normal(n: &NormalMat, v: [f32; 3]) -> [f32; 3] {
    let weights = [v[0], v[1], v[2], 0.0];
    let mut out = [0.0_f32; 3];
    for (row, value) in out.iter_mut().enumerate() {
        for (col, column) in n.iter().enumerate() {
            *value += column[row] * weights[col];
        }
    }
    out
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let len = dot(v, v).sqrt();
    if len > 1e-12 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        v
    }
}

/// For a point `p` on the original surface (`dot(p, n0) == 0`) and a tangent
/// direction (`dot(t0, n0) == 0`), the transformed normal must stay
/// orthogonal to the transformed surface: `dot(N * n0, M * t0) ~ 0`.
fn assert_tangent_orthogonality(m: &Mat4) {
    let n_mat = normal_matrix_from_model(*m);
    let samples = [
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
        ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([1.0, 1.0, 1.0], [1.0, -1.0, 0.0]),
    ];
    for (n0, t0) in samples {
        let world_n = apply_normal(&n_mat, n0);
        let world_t = transform_dir(m, t0);
        assert!(world_n.iter().all(|v| v.is_finite()), "{world_n:?}");
        let d = dot(world_n, world_t);
        assert!(
            d.abs() < 1e-3,
            "normal {world_n:?} not perpendicular to tangent {world_t:?} (dot {d}) for {m:?}"
        );
    }
}

#[test]
fn identity_and_translation_leave_normals_unchanged() {
    assert_eq!(normal_matrix_from_model(IDENTITY), IDENTITY_COLS);
    let mut translated = IDENTITY;
    translated[3] = [5.0, -2.0, 9.0, 1.0];
    assert_eq!(normal_matrix_from_model(translated), IDENTITY_COLS);
    let n = normal_matrix_from_model(translated);
    for v in [[0.0, 1.0, 0.0], [0.6, -0.8, 0.0], [0.0, 0.0, 1.0]] {
        assert_eq!(apply_normal(&n, v), v);
    }
}

#[test]
fn rigid_rotation_preserves_normal_length_and_orthogonality() {
    let m = mat_mul(&rotation_y(0.7), &rotation_z(0.3));
    let n = normal_matrix_from_model(m);
    for v in [
        [0.0, 1.0, 0.0],
        normalize([1.0, 2.0, 3.0]),
        normalize([-2.0, 0.5, 1.0]),
    ] {
        let out = apply_normal(&n, v);
        assert!((dot(out, out).sqrt() - 1.0).abs() < 1e-5, "{out:?}");
        let rotated = transform_dir(&m, v);
        for (a, b) in out.iter().zip(rotated.iter()) {
            assert!((a - b).abs() < 1e-5, "{out:?} vs {rotated:?}");
        }
    }
    assert_tangent_orthogonality(&m);
}

#[test]
fn axis_aligned_non_uniform_scale_uses_inverse_scale() {
    let m = scale([4.0, 0.5, 1.0]);
    let n = normal_matrix_from_model(m);
    let up = apply_normal(&n, [0.0, 1.0, 0.0]);
    assert!(
        up[0].abs() < 1e-6 && (up[1] - 2.0).abs() < 1e-6 && up[2].abs() < 1e-6,
        "inverse of 0.5 is 2.0: {up:?}"
    );
    let x = apply_normal(&n, [1.0, 0.0, 0.0]);
    assert!(
        (x[0] - 0.25).abs() < 1e-6 && x[1].abs() < 1e-6 && x[2].abs() < 1e-6,
        "inverse of 4.0 is 0.25: {x:?}"
    );
    assert_tangent_orthogonality(&m);
}

#[test]
fn combined_rotation_and_non_uniform_scale() {
    let angle = 37.0_f32.to_radians();
    let (sin, cos) = angle.sin_cos();
    let s = [4.0, 0.5, 1.0];
    let inv_s = [1.0 / 4.0, 1.0 / 0.5, 1.0];
    let r = rotation_z(angle);
    // M = R*S => (M^-1)^T = R*S^-1. M = S*R => (M^-1)^T = S^-1*R.
    let rs = mat_mul(&r, &scale(s));
    let sr = mat_mul(&scale(s), &r);
    for (m, expected) in [
        (rs, mat_mul(&r, &scale(inv_s))),
        (sr, mat_mul(&scale(inv_s), &r)),
    ] {
        let n = normal_matrix_from_model(m);
        for v in [
            [0.0, 1.0, 0.0],
            normalize([1.0, 2.0, 3.0]),
            normalize([-0.5, 0.75, 1.0]),
        ] {
            let got = apply_normal(&n, v);
            let want = transform_dir(&expected, v);
            for (a, b) in got.iter().zip(want.iter()) {
                assert!(
                    (a - b).abs() < 1e-3,
                    "got {got:?} want {want:?} for {v:?} with {m:?}"
                );
            }
        }
        assert_tangent_orthogonality(&m);
    }
    // Hand-computed orientation: (R*S)^-1^T e_y = [-2 sin, 2 cos, 0] and
    // (S*R)^-1^T e_y = [-sin / 4, cos / 0.5, 0].
    for (m, want) in [
        (rs, [-2.0 * sin, 2.0 * cos, 0.0]),
        (sr, [-sin / 4.0, cos / 0.5, 0.0]),
    ] {
        let got = apply_normal(&normal_matrix_from_model(m), [0.0, 1.0, 0.0]);
        for (a, b) in got.iter().zip(want.iter()) {
            assert!((a - b).abs() < 1e-4, "got {got:?} want {want:?}");
        }
    }
}

#[test]
fn mirrored_scale_flips_normal_to_match_geometry() {
    let m = scale([-1.0, 1.0, 1.0]);
    let n = normal_matrix_from_model(m);
    let out = apply_normal(&n, [1.0, 0.0, 0.0]);
    assert!(
        (out[0] + 1.0).abs() < 1e-6 && out[1].abs() < 1e-6 && out[2].abs() < 1e-6,
        "mirrored x normal points along -x: {out:?}"
    );
    let y = apply_normal(&n, [0.0, 1.0, 0.0]);
    assert!((y[1] - 1.0).abs() < 1e-6 && y[0].abs() < 1e-6 && y[2].abs() < 1e-6);
    assert_tangent_orthogonality(&m);
}

#[test]
fn degenerate_scale_falls_back_without_nan() {
    // Rank 2: squeezing x to zero flattens onto the x = 0 plane, whose world
    // normal is +x; the cofactor fallback keeps that axis.
    let rank2 = normal_matrix_from_model(scale([0.0, 1.0, 1.0]));
    assert!(rank2.iter().flatten().all(|v| v.is_finite()));
    let plane = apply_normal(&rank2, [1.0, 0.0, 0.0]);
    assert!(
        (plane[0] - 1.0).abs() < 1e-6 && plane[1].abs() < 1e-6 && plane[2].abs() < 1e-6,
        "plane normal survives: {plane:?}"
    );
    let collapsed = apply_normal(&rank2, [0.0, 1.0, 0.0]);
    assert!(collapsed.iter().all(|v| *v == 0.0), "{collapsed:?}");

    // Rotating the flattened model rotates the surviving plane normal.
    let rotated_flat = mat_mul(&rotation_y(0.6), &scale([0.0, 1.0, 1.0]));
    let rn = normal_matrix_from_model(rotated_flat);
    let got = apply_normal(&rn, [1.0, 0.0, 0.0]);
    let want = transform_dir(&rotation_y(0.6), [1.0, 0.0, 0.0]);
    for (a, b) in got.iter().zip(want.iter()) {
        assert!((a - b).abs() < 1e-5, "got {got:?} want {want:?}");
    }
    let flat_y = normal_matrix_from_model(scale([1.0, 0.0, 1.0]));
    let out = apply_normal(&flat_y, [0.0, 1.0, 0.0]);
    assert!((out[1] - 1.0).abs() < 1e-6 && out[0].abs() < 1e-6 && out[2].abs() < 1e-6);

    // Rank 0 and non-finite input fall back to the identity columns.
    assert_eq!(
        normal_matrix_from_model(scale([0.0, 0.0, 0.0])),
        IDENTITY_COLS
    );
    let mut nan_model = scale([1.0, 1.0, 1.0]);
    nan_model[1][1] = f32::NAN;
    assert_eq!(normal_matrix_from_model(nan_model), IDENTITY_COLS);
}

#[test]
fn uniform_size_is_144() {
    assert_eq!(core::mem::size_of::<ObjectUniform>(), 144);
    assert_eq!(core::mem::align_of::<ObjectUniform>(), 16);
    let model = mat_mul(&rotation_z(0.5), &scale([2.0, 0.5, 1.5]));
    let uniform = ObjectUniform::new(model, [1.0, 1.0, 1.0, 1.0], 32.0, 0.5);
    assert_eq!(uniform.model, model);
    assert_eq!(uniform.normal_matrix, normal_matrix_from_model(model));
    let mut updated = uniform;
    let other = scale([1.0, 3.0, 1.0]);
    updated.set_model(other);
    assert_eq!(updated.model, other);
    assert_eq!(updated.normal_matrix, normal_matrix_from_model(other));
    assert_ne!(updated.normal_matrix, uniform.normal_matrix);
    assert_eq!(updated.base_color, uniform.base_color);
    assert_eq!(updated.params, uniform.params);
}

#[test]
fn gpu_render_under_non_uniform_and_degenerate_scale_has_no_validation_errors() {
    let _ = mp_render::take_gpu_error();
    let mut h = HeadlessRenderer::new(64, 64).unwrap();
    let mut r = Renderer3D::new(h.backend_mut(), mp_render::TextureFormat::Rgba8UnormSrgb).unwrap();
    for (case, scale_values) in [
        ("non-uniform", [4.0, 0.5, 1.0]),
        ("rank-2", [0.0, 1.0, 1.0]),
        ("rank-0", [0.0, 0.0, 0.0]),
    ] {
        let mut object = *r.object_uniform();
        object.set_model(mat_mul(&rotation_y(0.4), &scale(scale_values)));
        object.base_color = [1.0, 0.6, 0.2, 1.0];
        assert_eq!(object.normal_matrix, normal_matrix_from_model(object.model));
        r.set_object_uniform(object);
        h.render_with(Color::BLACK, |backend, cmd, target, _, _| {
            r.begin_frame();
            r.draw_frame(
                backend,
                cmd,
                target,
                64,
                64,
                mp_render::LoadOp::Clear(Color::BLACK),
            );
        });
        let gpu_err = mp_render::take_gpu_error();
        assert!(
            gpu_err.is_none(),
            "wgpu validation error for {case} scale {scale_values:?}: {gpu_err:?}"
        );
        let pixels = h.read_rgba().expect("headless readback");
        assert_eq!(pixels.len(), 64 * 64 * 4);
        let opaque = pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
        assert!(opaque, "opaque target for {case}");
        let lit = pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| **p != [0, 0, 0, 255])
            .count();
        if scale_values.iter().all(|v| *v > 0.0) {
            assert!(lit > 0, "scaled cube must light visible pixels ({case})");
        }
    }
    r.destroy(h.backend_mut());
}
