use mp_runtime::prelude::*;

fn app() -> GameApp {
    GameApp::from_scene(serde_json::from_str(r#"{"name":"motion","canvas":{"width":200,"height":100},"root_entities":[{"id":1,"components":{"Transform":{}}}]}"#).unwrap(), 42).unwrap()
}
fn spec(from: f32, to: f32, seconds: f32) -> TweenSpec {
    TweenSpec::new(
        StableId(1),
        TweenProperty::Position,
        [from; 4],
        [to; 4],
        seconds,
        Easing::Linear,
    )
    .unwrap()
}
fn x(app: &GameApp) -> f32 {
    app.world()
        .world()
        .get::<&Transform>(app.entity(StableId(1)).unwrap())
        .unwrap()
        .x
}
#[test]
fn sequence_parallel_delay_zero_and_stagger() {
    let mut app = app();
    let scale = TweenSpec::new(
        StableId(1),
        TweenProperty::Scale,
        [1.; 4],
        [2.; 4],
        0.,
        Easing::Linear,
    )
    .unwrap();
    app.timelines_mut()
        .start(
            TweenTimeline::new(7)
                .then(spec(0., 1., 0.))
                .with(scale)
                .delay(0.001)
                .then(spec(1., 10., 0.001))
                .then(spec(10., 20., 0.))
                .stagger(2, 0.001),
        )
        .unwrap();
    app.step();
    assert_eq!(x(&app), 20.);
    assert_eq!(app.completed_timeline_tags(), &[7]);
    assert_eq!(
        app.world()
            .world()
            .get::<&Transform>(app.entity(StableId(1)).unwrap())
            .unwrap()
            .scale_x,
        2.
    );
    app.set_time_scale(0.);
    app.step();
    assert!(app.completed_timeline_tags().is_empty());
}
#[test]
fn precedence_pause_fractional_clock_and_stale_handles() {
    let mut app = app();
    let first = app
        .timelines_mut()
        .start(TweenTimeline::new(1).then(spec(0., 60., 1.)))
        .unwrap();
    assert!(app.timelines_mut().cancel(first));
    let second = app
        .timelines_mut()
        .start(TweenTimeline::new(2).then(spec(0., 60., 1.)))
        .unwrap();
    assert!(!app.timelines_mut().cancel(first));
    app.tweens_mut().tween(
        StableId(1),
        TweenProperty::Position,
        [100.; 4],
        [100.; 4],
        2.,
        Easing::Linear,
    );
    app.set_time_scale(0.5);
    app.run_ticks(120);
    assert_eq!(x(&app), 60.);
    assert_eq!(app.completed_timeline_tags(), &[2]);
    assert!(!app.timelines_mut().cancel(second));
    app.timelines_mut()
        .start(TweenTimeline::new(3).then(spec(60., 0., 1.)))
        .unwrap();
    app.hitstop(3);
    app.run_ticks(3);
    assert_eq!(x(&app), 60.);
    assert!(app.despawn(StableId(1)));
    assert_eq!(app.timelines_mut().active(), 0);
}
#[test]
fn capacity_sticky_errors_atomic_start_and_completion_order() {
    let mut app = app();
    let mut invalid = TweenTimeline::new(0);
    for _ in 0..17 {
        invalid = invalid.then(spec(0., 1., 0.));
    }
    assert_eq!(
        app.timelines_mut().start(invalid),
        Err(MotionError::Capacity)
    );
    assert_eq!(app.timelines_mut().active(), 0);
    assert_eq!(
        app.timelines_mut()
            .start(TweenTimeline::new(0).delay(f32::NAN).delay(0.)),
        Err(MotionError::InvalidValue)
    );
    assert!(
        TweenSpec::new(
            StableId(1),
            TweenProperty::Alpha,
            [f32::NAN; 4],
            [0.; 4],
            1.,
            Easing::Linear
        )
        .is_err()
    );
    for tag in 0..32 {
        app.timelines_mut()
            .start(TweenTimeline::new(tag).delay((32 - tag) as f32 * 0.0001))
            .unwrap();
    }
    assert_eq!(
        app.timelines_mut().start(TweenTimeline::new(99)),
        Err(MotionError::Capacity)
    );
    assert_eq!(app.dropped_timelines(), 2);
    app.step();
    assert_eq!(
        app.completed_timeline_tags(),
        &(0..32).rev().collect::<Vec<_>>()
    );
}

#[test]
fn chained_boundary_renders_completion_before_next_from() {
    let mut app = app();
    app.timelines_mut()
        .start(
            TweenTimeline::new(1)
                .then(spec(0., 1., 1.))
                .then(spec(0.5, 0., 1.)),
        )
        .unwrap();
    app.run_ticks(60);
    assert_eq!(x(&app), 1.);
    app.step();
    assert!((x(&app) - (0.5 - 0.5 / 60.)).abs() < 1e-6);
    app.run_ticks(59);
    assert_eq!(x(&app), 0.);
}

#[test]
fn mid_chain_instant_endpoint_survives_its_scheduled_tick() {
    let mut app = app();
    app.timelines_mut()
        .start(
            TweenTimeline::new(2)
                .then(spec(0., 1., 1.))
                .then(spec(1., 5., 0.))
                .then(spec(0.5, 0., 1.)),
        )
        .unwrap();
    app.run_ticks(60);
    assert_eq!(x(&app), 5.);
    app.step();
    assert!(x(&app) < 0.5);
}

#[test]
fn concurrent_writes_follow_time_then_declaration_order() {
    for shorter_declared_last in [false, true] {
        let mut app = app();
        let short = spec(0., 1., 0.5);
        let long = spec(10., 20., 1.);
        let timeline = if shorter_declared_last {
            TweenTimeline::new(3).then(long).with(short)
        } else {
            TweenTimeline::new(3).then(short).with(long)
        };
        app.timelines_mut().start(timeline).unwrap();
        // Cross the short endpoint in one tick: the long write is later.
        app.run_ticks(29);
        app.set_time_scale(2.);
        app.step();
        assert!((x(&app) - (10. + 10. * 31. / 60.)).abs() < 1e-5);
        app.set_time_scale(1.);
        app.run_ticks(29);
        assert_eq!(x(&app), 20.);
    }
}
