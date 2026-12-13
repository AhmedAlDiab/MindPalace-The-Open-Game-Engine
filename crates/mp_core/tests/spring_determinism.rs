use mp_core::{Spring1d, Spring2d, SpringConfig};

#[test]
fn trace_and_atomic_validation() {
    let mut spring = Spring1d::new(0., SpringConfig::bouncy()).unwrap();
    spring.set_target(1.);
    let mut bytes = Vec::new();
    for _ in 0..8 {
        bytes.extend(spring.step(1. / 60.).to_bits().to_le_bytes());
    }
    // Literal IEEE-754 vectors are shared by host and Android test runs.
    let expected = [
        0x3d4c735du32,
        0x3e278b94,
        0x3ea383e2,
        0x3efe3a75,
        0x3f2d51bc,
        0x3f589ba6,
        0x3f7e342e,
        0x3f8e2ad3,
    ];
    assert_eq!(
        bytes,
        expected
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect::<Vec<_>>()
    );
    let before = spring;
    assert!(!spring.set_target(f32::NAN));
    spring.step(f32::INFINITY);
    assert_eq!(spring, before);
    let mut pair = Spring2d::new([0., 1.], SpringConfig::snappy()).unwrap();
    let before = pair;
    assert!(!pair.impulse([10., f32::INFINITY]));
    assert_eq!(pair, before);
    pair.snap([-0., f32::from_bits(1)]);
    assert_eq!(pair.position().map(f32::to_bits), [0, 0]);
}

#[test]
fn damping_energy_and_settling() {
    for config in [
        SpringConfig::snappy(),
        SpringConfig::bouncy(),
        SpringConfig::critically_damped(),
    ] {
        let mut spring = Spring1d::new(1., config).unwrap();
        spring.set_target(0.);
        let mut energy = f64::INFINITY;
        let mut overshot = false;
        for _ in 0..600 {
            let p = f64::from(spring.step(1. / 60.));
            let v = f64::from(spring.velocity());
            let next = v * v + f64::from(config.angular_frequency).powi(2) * p * p;
            assert!(next <= energy * (1. + 1e-6));
            energy = next;
            overshot |= p < 0.;
        }
        assert!(spring.is_settled(1e-5, 1e-5));
        assert_eq!(overshot, config.damping_ratio < 1.);
    }
}
