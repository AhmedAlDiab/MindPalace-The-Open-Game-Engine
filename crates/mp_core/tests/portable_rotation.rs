use mp_core::{sin_cos_rad, sinf};

#[test]
fn scalar_rotation_has_portable_ieee_vectors() {
    for (angle, sin, cos) in [
        (0., 0x00000000, 0x3f800000),
        (-0., 0x80000000, 0x3f800000),
        (1., 0x3f576aa4, 0x3f0a5140),
        (-1., 0xbf576aa4, 0x3f0a5140),
        (std::f32::consts::FRAC_PI_2, 0x3f800000, 0xb33bbd2e),
    ] {
        let (s, c) = sin_cos_rad(angle);
        assert_eq!((s.to_bits(), c.to_bits()), (sin, cos));
        assert_eq!(sinf(angle).to_bits(), sin);
    }
}

#[test]
fn large_angles_and_accumulating_rotations_stay_on_unit_circle() {
    let base = 0.75_f32;
    let (bs, bc) = sin_cos_rad(base);
    for angle in [
        100.0_f32,
        -100.0,
        1_000.0,
        -1_000.0,
        10_000.0,
        64.0 * std::f32::consts::TAU + base,
    ] {
        let (s, c) = sin_cos_rad(angle);
        assert!(s.is_finite() && c.is_finite(), "angle={angle}");
        assert!(s.abs() <= 1.0 && c.abs() <= 1.0, "angle={angle}");
        let r2 = s * s + c * c;
        assert!((r2 - 1.0).abs() < 1e-5, "angle={angle} r2={r2}");
        assert_eq!(sinf(angle).to_bits(), s.to_bits(), "angle={angle}");
    }
    let (ws, wc) = sin_cos_rad(64.0 * std::f32::consts::TAU + base);
    assert!((ws - bs).abs() < 1e-4 && (wc - bc).abs() < 1e-4);

    let mut angle = 0.0_f32;
    let mut trace_a = Vec::with_capacity(100);
    for i in 0..10_000 {
        angle += 0.12345_f32;
        let (s, c) = sin_cos_rad(angle);
        assert!(s.is_finite() && c.is_finite());
        let r2 = s * s + c * c;
        assert!((r2 - 1.0).abs() < 1e-5, "step={i} angle={angle} r2={r2}");
        if i % 100 == 0 {
            trace_a.push((s.to_bits(), c.to_bits()));
        }
    }
    let mut angle_b = 0.0_f32;
    let mut trace_b = Vec::with_capacity(100);
    for i in 0..10_000 {
        angle_b += 0.12345_f32;
        let (s, c) = sin_cos_rad(angle_b);
        if i % 100 == 0 {
            trace_b.push((s.to_bits(), c.to_bits()));
        }
    }
    assert_eq!(trace_a, trace_b);
}
