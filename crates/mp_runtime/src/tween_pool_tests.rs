use mp_core::Easing;

use super::{Tween, TweenLoop, TweenPool};

#[test]
fn tween_once_samples_exact_endpoints_and_finishes() {
    let mut tw = Tween::new(10.0, 20.0, 1.0, Easing::Linear, TweenLoop::Once);
    assert_eq!(tw.sample(), 10.0);
    assert!(!tw.finished);
    let mid = tw.step(0.5);
    assert!((mid - 15.0).abs() < 1e-5);
    let end = tw.step(0.75);
    assert_eq!(end, 20.0);
    assert!(tw.finished);
    tw.reset();
    assert!(!tw.finished);
    assert_eq!(tw.sample(), 10.0);
}

#[test]
fn tween_loop_and_ping_pong_wrap_and_mirror() {
    let mut looping = Tween::new(0.0, 100.0, 2.0, Easing::Linear, TweenLoop::Loop);
    let v = looping.step(2.5);
    assert!((v - 25.0).abs() < 1e-4);
    assert!(!looping.finished);

    let mut pp = Tween::new(0.0, 100.0, 1.0, Easing::Linear, TweenLoop::PingPong);
    assert!((pp.step(0.5) - 50.0).abs() < 1e-4);
    assert!((pp.step(1.0) - 50.0).abs() < 1e-4);
    assert!(!pp.finished);
}

#[test]
fn tween_guards_non_finite_inputs() {
    let mut tw = Tween::new(5.0, 10.0, f32::NAN, Easing::Linear, TweenLoop::Once);
    assert_eq!(tw.sample(), 10.0);
    assert_eq!(tw.step(f32::INFINITY), 10.0);
}

#[test]
fn tween_pool_manages_capacity_replace_and_cancel() {
    let mut pool: TweenPool<2> = TweenPool::new();
    assert_eq!(pool.active_count(), 0);
    assert!(pool.start(
        1,
        Tween::new(0.0, 10.0, 1.0, Easing::Linear, TweenLoop::Once)
    ));
    assert!(pool.start(
        2,
        Tween::new(10.0, 20.0, 1.0, Easing::Linear, TweenLoop::Once)
    ));
    assert!(!pool.start(
        3,
        Tween::new(0.0, 1.0, 1.0, Easing::Linear, TweenLoop::Once)
    ));
    assert_eq!(pool.active_count(), 2);

    // Replacing existing tag succeeds even when full.
    assert!(pool.start(
        1,
        Tween::new(2.0, 12.0, 2.0, Easing::Linear, TweenLoop::Once)
    ));
    pool.step_all(1.0);
    assert!((pool.value(1).unwrap() - 7.0).abs() < 1e-4);
    assert_eq!(pool.value(2).unwrap(), 20.0);

    assert!(pool.cancel(2));
    assert!(!pool.cancel(2));
    assert_eq!(pool.active_count(), 1);
    pool.clear();
    assert_eq!(pool.active_count(), 0);
}
