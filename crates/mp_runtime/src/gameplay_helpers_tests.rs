use super::*;

#[test]
fn path_follower_carries_remainder_across_multiple_segments() {
    let mut path: PathFollower<4> = PathFollower::new(10.0);
    assert!(path.push([1.0, 0.0]));
    assert!(path.push([1.0, 2.0]));
    assert!(path.push([4.0, 2.0]));
    assert!(!path.push([f32::NAN, 0.0]));

    // Travel 5 units in one step: 1 along +X, 2 along +Y, 2 along +X -> [3, 2].
    let (pos, arrived) = path.step([0.0, 0.0], 0.5);
    assert!(arrived);
    assert!((pos[0] - 3.0).abs() < 1e-4);
    assert!((pos[1] - 2.0).abs() < 1e-4);
    assert!(!path.is_finished());

    // Finish remaining 1 unit to [4, 2].
    let (pos2, arrived2) = path.step(pos, 0.5);
    assert!(arrived2);
    assert!((pos2[0] - 4.0).abs() < 1e-4);
    assert!((pos2[1] - 2.0).abs() < 1e-4);
    assert!(path.is_finished());

    // Reset replays from waypoint 0.
    path.reset();
    assert!(!path.is_finished());
    assert_eq!(path.cursor(), 0);
}

#[test]
fn path_follower_loops_and_guards_non_finite_dt() {
    let mut path: PathFollower<2> = PathFollower::new(10.0).with_looping(true);
    assert!(path.push([0.0, 0.0]));
    assert!(path.push([2.0, 0.0]));
    let (pos, arrived) = path.step([0.0, 0.0], f32::NAN);
    assert!(!arrived);
    assert_eq!(pos, [0.0, 0.0]);
    let (pos, arrived) = path.step([0.0, 0.0], 0.3);
    assert!(arrived);
    assert!(!path.is_finished());
    assert!((pos[0] - 1.0).abs() < 1e-4);
}

#[test]
fn cooldown_timer_tracks_expiry_and_fraction_deterministically() {
    let mut timer = CooldownTimer::ready(4);
    assert!(timer.is_ready());
    assert_eq!(timer.fraction_remaining(), 0.0);
    assert!(!timer.tick());
    assert!(timer.trigger());
    assert!(!timer.trigger());
    assert_eq!(timer.remaining_ticks(), 4);
    assert!((timer.fraction_remaining() - 1.0).abs() < 1e-6);

    assert!(!timer.tick());
    assert!(!timer.tick());
    assert!((timer.fraction_remaining() - 0.5).abs() < 1e-6);
    assert!(!timer.tick());
    assert!(timer.tick(), "must return true on exact expiry tick");
    assert!(timer.is_ready());
    assert!(!timer.tick());

    assert!(timer.trigger());
    timer.reset();
    assert!(timer.is_ready());
}
