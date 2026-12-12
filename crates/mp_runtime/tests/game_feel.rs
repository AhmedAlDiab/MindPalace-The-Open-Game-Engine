use mp_runtime::prelude::*;

fn app() -> GameApp {
    let scene = serde_json::from_str(r#"{"name":"time","canvas":{"width":128,"height":128},"root_entities":[{"id":1,"components":{"Transform":{}}}],"particle_emitters":[{"entity":1,"burst":1,"rate":0,"speed":[0,0],"gravity":[0,0],"lifetime":10,"start_size":2,"end_size":2}],"transitions":[{"kind":"fade","out_seconds":0.01,"in_seconds":0.01}]}"#).unwrap();
    GameApp::from_scene(scene, 42).unwrap()
}

fn move_world(app: &mut GameApp) {
    let dt = app.world_dt();
    app.world_mut()
        .get::<&mut Transform>(StableId(1))
        .unwrap()
        .x += dt * 60.;
}
fn count_unscaled(app: &mut GameApp) {
    assert_eq!(app.unscaled_dt(), 1. / 60.);
    app.world_mut()
        .get::<&mut Transform>(StableId(1))
        .unwrap()
        .y += 1.;
}

#[test]
fn hitstop_keeps_unscaled_callbacks_camera_and_transition_alive_without_consuming_burst() {
    let mut app = app();
    app.add_fixed_system(FixedStage::Update, move_world);
    app.add_unscaled_system(count_unscaled);
    app.camera_rig_mut()
        .set_follow(Some(CameraFollow::Point([20., 30.])));
    app.hitstop(2);
    app.hitstop(1);
    app.step();
    assert_eq!(app.world_dt(), 0.);
    assert_eq!(app.time_control().hitstop_remaining(), 1);
    assert_eq!(app.world_transform(StableId(1)).unwrap().x, 0.);
    assert_eq!(app.world_transform(StableId(1)).unwrap().y, 1.);
    assert_eq!((app.camera_view().x, app.camera_view().y), (20., 30.));
    assert!(
        app.quads().is_empty(),
        "frozen burst must remain pending; transition should finish"
    );
    app.step();
    assert!(app.quads().is_empty());
    app.set_time_scale(0.5);
    app.step();
    assert_eq!(app.world_transform(StableId(1)).unwrap().x, 0.5);
    assert_eq!(app.world_transform(StableId(1)).unwrap().y, 3.);
    assert_eq!(
        app.quads().len(),
        1,
        "pending burst emits on first positive dt"
    );
    assert_eq!(app.tick(), 3);
}

fn request_freeze(app: &mut GameApp) {
    assert!(
        app.world_dt() > 0.,
        "request must not change this tick's latched dt"
    );
    app.hitstop(2);
    app.set_time_scale(0.25);
}

#[test]
fn settings_latch_at_tick_entry_and_world_stages_still_finish() {
    let mut app = app();
    app.add_fixed_system(FixedStage::PreUpdate, request_freeze);
    app.add_fixed_system(FixedStage::PostUpdate, move_world);
    app.step();
    assert_eq!(app.world_transform(StableId(1)).unwrap().x, 1.);
    app.run_ticks(2);
    assert_eq!(app.world_transform(StableId(1)).unwrap().x, 1.);
    assert_eq!(app.world_dt(), 0.);
}

#[test]
fn scale_zero_four_and_invalid_values_are_bounded() {
    let mut app = app();
    app.add_fixed_system(FixedStage::Update, move_world);
    app.set_time_scale(-1.);
    app.step();
    assert_eq!(app.world_dt(), 0.);
    app.set_time_scale(9.);
    app.step();
    assert_eq!(app.world_transform(StableId(1)).unwrap().x, 4.);
    app.set_time_scale(f32::NAN);
    app.step();
    assert_eq!(app.time_control().time_scale(), 4.);
    assert_eq!(app.world_transform(StableId(1)).unwrap().x, 8.);
}
