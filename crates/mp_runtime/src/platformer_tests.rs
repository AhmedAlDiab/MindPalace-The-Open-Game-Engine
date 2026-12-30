use super::*;

#[test]
fn moving_platform_ping_pongs_pauses_and_carries_rider() {
    let mut plat = MovingPlatform::new([0.0, 100.0], [10.0, 100.0], 10.0, 2);
    let d1 = plat.step(0.5);
    assert!((d1[0] - 5.0).abs() < 1e-4);
    assert!((plat.current_pos()[0] - 5.0).abs() < 1e-4);

    // Carry rider standing on top edge (y = 100 - 10 = 90; rider bottom = 80 + 10 = 90).
    let carried = MovingPlatform::carry_rider(
        [5.0, 80.0],
        [8.0, 10.0],
        [5.0, 100.0],
        [20.0, 10.0],
        d1,
        1.0,
    );
    assert_eq!(carried, Some([10.0, 80.0]));

    // Rider too high is not carried.
    assert_eq!(
        MovingPlatform::carry_rider(
            [5.0, 50.0],
            [8.0, 10.0],
            [5.0, 100.0],
            [20.0, 10.0],
            d1,
            1.0
        ),
        None
    );

    // Reach end, pause for 2 ticks, then reverse.
    let d2 = plat.step(0.6);
    assert!((d2[0] - 5.0).abs() < 1e-4);
    assert_eq!(plat.step(0.5), [0.0, 0.0]);
    assert_eq!(plat.step(0.5), [0.0, 0.0]);
    let d_back = plat.step(0.5);
    assert!((d_back[0] + 5.0).abs() < 1e-4);
}

#[test]
fn platformer_feel_handles_coyote_buffer_and_jump_cut() {
    let mut feel = PlatformerFeel::new(4, 3, 0.5);
    assert!(!feel.update(true, false));
    // Leave ledge and press jump 2 ticks later (inside coyote window).
    assert!(!feel.update(false, false));
    assert!(feel.update(false, true));
    // Consumed: pressing again in mid-air does not double-jump.
    assert!(!feel.update(false, true));

    // Buffer before landing fires when grounded next tick.
    assert!(!feel.update(false, true));
    assert!(feel.update(true, false));

    // Jump cut scales ascending velocity (vy < 0) when released early.
    assert_eq!(feel.apply_jump_cut(-200.0, false), -100.0);
    assert_eq!(feel.apply_jump_cut(-200.0, true), -200.0);
    assert_eq!(feel.apply_jump_cut(150.0, false), 150.0);
    assert_eq!(feel.apply_jump_cut(f32::NAN, false), 0.0);
}
