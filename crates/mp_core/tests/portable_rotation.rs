use mp_core::sin_cos_rad;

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
    }
}
