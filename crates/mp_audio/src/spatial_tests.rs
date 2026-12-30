use super::*;

#[test]
fn linear_inverse_and_exponential_rolloff_and_clamping() {
    let cfg = SpatialAudioConfig {
        model: AttenuationModel::Linear,
        min_distance: 2.0,
        max_distance: 10.0,
        rolloff: 1.0,
        max_pan_distance: 5.0,
    };
    let near = compute_spatial_2d([0.0, 0.0], [1.0, 0.0], 1.0, &cfg);
    assert!((near.gain - 1.0).abs() < 1e-5);
    let mid = compute_spatial_2d([0.0, 0.0], [6.0, 0.0], 1.0, &cfg);
    assert!((mid.gain - 0.5).abs() < 1e-5);
    let far = compute_spatial_2d([0.0, 0.0], [20.0, 0.0], 1.0, &cfg);
    assert_eq!(far.gain, 0.0);

    let inv = SpatialAudioConfig {
        model: AttenuationModel::Inverse,
        ..cfg
    };
    let inv_mid = compute_spatial_2d([0.0, 0.0], [4.0, 0.0], 1.0, &inv);
    assert!((inv_mid.gain - 0.5).abs() < 1e-5);

    let exp = SpatialAudioConfig {
        model: AttenuationModel::Exponential,
        ..cfg
    };
    let exp_mid = compute_spatial_2d([0.0, 0.0], [4.0, 0.0], 1.0, &exp);
    assert!((exp_mid.gain - 0.5).abs() < 1e-5);
}

#[test]
fn panning_3d_and_non_finite_safety() {
    let cfg = SpatialAudioConfig::default();
    let left = compute_spatial_3d(
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [-10.0, 0.0, 0.0],
        1.0,
        &cfg,
    );
    assert_eq!(left.pan, -1.0);
    assert!(left.left_gain > 0.0 && left.right_gain == 0.0);

    let right = compute_spatial_3d(
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [10.0, 0.0, 0.0],
        1.0,
        &cfg,
    );
    assert_eq!(right.pan, 1.0);
    assert!(right.right_gain > 0.0 && right.left_gain == 0.0);

    let center = compute_spatial_2d([0.0, 0.0], [0.0, 0.0], 1.0, &cfg);
    assert_eq!(center.pan, 0.0);
    assert!((center.left_gain - center.right_gain).abs() < 1e-6);

    assert_eq!(
        compute_spatial_2d([f32::NAN, 0.0], [1.0, 0.0], 1.0, &cfg),
        SpatialMix::default()
    );
}
