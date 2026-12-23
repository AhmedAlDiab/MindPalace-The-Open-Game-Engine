//! Script time is independent of native f32 easing and output rounding.

use super::{StableId, TweenPool, TweenProperty};
use crate::GameApp;
use mp_core::{Easing, FIXED_TIMESTEP_SECS};
use mp_schema::Transform;

const ID: StableId = StableId(1);
const DT: f32 = FIXED_TIMESTEP_SECS as f32;

#[test]
fn zero_duration_waits_for_a_positive_scaled_tick() {
    let scene = serde_json::from_str(
        r#"{"name":"clock","canvas":{"width":64,"height":64},
        "root_entities":[{"id":1,"components":{"Transform":{}}}]}"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    assert!(app.tween_script_position(ID, 7., -3., 0.));
    assert_eq!(app.tweens_mut().update(0.), 0);
    app.set_time_scale(0.);
    app.step();
    assert_eq!(app.tweens_mut().active(), 1);
    app.set_time_scale(1e-6);
    app.step();
    assert!(app.world_dt() > 0. && app.world_dt() < f32::EPSILON);
    assert_eq!(app.tweens_mut().active(), 0);
    assert!(!app.stop_script_tween(ID));
    let entity = app.entity(ID).unwrap();
    let tr = app.world().world().get::<&Transform>(entity).unwrap();
    assert_eq!((tr.x, tr.y), (7., -3.));
}

#[test]
fn tiny_positive_duration_is_not_zero_or_native_epsilon() {
    let mut pool = TweenPool::new();
    let step = f32::EPSILON / 8.;
    assert!(pool.replace_script_position(ID, [0.; 2], [8.; 2], 2. * step));
    assert_eq!(pool.update(step), 0);
    assert_eq!(pool.slots[0].value[0], 4.);
    assert_eq!(pool.update(step), 1);
    assert_eq!(pool.slots[0].value[0], 8.);
}

#[test]
fn script_second_finishes_on_tick_sixty_without_changing_native_time() {
    let mut pool = TweenPool::new();
    assert!(pool.replace_script_position(ID, [0.; 2], [9.; 2], 1.));
    pool.tween(
        ID,
        TweenProperty::Position,
        [0.; 4],
        [9.; 4],
        1.,
        Easing::Linear,
    )
    .unwrap();
    for _ in 0..59 {
        assert_eq!(pool.update(DT), 0);
    }
    assert_eq!(pool.update(DT), 1);
    assert!(!pool.slots[0].active);
    assert_eq!(pool.slots[0].value, [9., 9., 0., 0.]);
    assert!(pool.slots[1].active);
    assert_eq!(pool.update(DT), 1);
    assert_eq!(pool.active(), 0);
}

#[test]
fn long_tween_advances_past_f32_stall_and_finishes_by_clock() {
    let mut pool = TweenPool::new();
    assert!(pool.replace_script_position(ID, [0.; 2], [1.; 2], 600_000.));
    // Skip to the last second, where f32 elapsed + DT would never advance.
    assert_eq!(pool.update(599_999.), 0);
    let before = pool.slots[0].value[0];
    for _ in 0..59 {
        assert_eq!(pool.update(DT), 0);
    }
    assert!(pool.slots[0].value[0] > before);
    // The displayed value already rounds to the target; the clock must not.
    assert_eq!(pool.slots[0].value[0], 1.);
    assert_eq!(pool.active(), 1);
    assert_eq!(pool.update(DT), 1);
    assert_eq!(pool.active(), 0);
}

#[test]
fn scaled_sub_ulp_steps_accumulate_and_retarget_resets_clock() {
    let mut pool = TweenPool::new();
    assert!(pool.replace_script_position(ID, [0.; 2], [1.; 2], 2e12));
    pool.update(1e12);
    let before = pool.slots[0].script_elapsed;
    for _ in 0..128 {
        pool.update(1e-6);
    }
    assert!(pool.slots[0].script_elapsed > before);
    assert!(pool.replace_script_position(ID, [1.; 2], [3.; 2], 1.));
    assert_eq!(pool.update(0.5), 0);
    assert_eq!(pool.slots[0].value[0], 2.);
    assert_eq!(pool.update(0.5), 1);
}
