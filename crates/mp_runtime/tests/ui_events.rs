//! Hosts queue widget input before fixed systems; a tick consumes it once.
use mp_runtime::prelude::*;
use mp_schema::{Scene, UiDoc};

fn click_counter(app: &mut GameApp) {
    let clicks = app
        .ui_events()
        .iter()
        .filter(|event| matches!(event, WidgetEvent::Click { .. }))
        .count();
    // Register a game-owned component to record observations without global state.
    let entity = app.entity(StableId(1)).unwrap();
    app.world().world().get::<&mut Clicks>(entity).unwrap().0 += clicks;
}

#[derive(Default)]
struct Clicks(usize);

#[test]
fn button_events_survive_until_update_and_clear_at_tick_end() {
    let scene: Scene = serde_json::from_str(
        r#"{"version":1,"name":"ui-events",
        "canvas":{"width":200,"height":200},"root_entities":[{"id":1}]}"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene, 42).unwrap();
    let entity = app.entity(StableId(1)).unwrap();
    app.world_mut()
        .world_mut()
        .insert_one(entity, Clicks::default())
        .unwrap();
    app.add_fixed_system(FixedStage::Update, click_counter);
    let doc: UiDoc =
        serde_json::from_str(r#"{"root":{"type":"button","label":"OK","width":100,"height":50}}"#)
            .unwrap();
    let mut tree = UiTree::from_doc(&doc);
    tree.update([200.0; 2], SafeAreaInsets::ZERO);
    for phase in [TouchPhase::Down, TouchPhase::Up] {
        tree.apply_touch(
            TouchEvent {
                pointer_id: 0,
                x: 20.0,
                y: 20.0,
                phase,
                timestamp_us: 0,
            },
            app.ui_events_mut(),
        );
    }
    assert_eq!(app.ui_events(), &[WidgetEvent::Click { widget: 0 }]);
    // A render/layout without a tick must not consume input.
    tree.update([200.0; 2], SafeAreaInsets::ZERO);
    app.step();
    assert_eq!(app.world().world().get::<&Clicks>(entity).unwrap().0, 1);
    assert!(app.ui_events().is_empty());
    app.step();
    assert_eq!(app.world().world().get::<&Clicks>(entity).unwrap().0, 1);
}

#[derive(Default)]
struct FrozenInputSeen(u32);

fn observe_frozen_input(app: &mut GameApp) {
    let count = u32::from(app.back_pressed())
        + app
            .ui_events()
            .iter()
            .filter(|event| matches!(event, WidgetEvent::Click { .. }))
            .count() as u32;
    let entity = app.entity(StableId(1)).unwrap();
    app.world()
        .world()
        .get::<&mut FrozenInputSeen>(entity)
        .unwrap()
        .0 += count;
}

#[test]
fn ui_events_and_back_survive_hitstop_until_the_next_moving_tick() {
    let scene: Scene = serde_json::from_str(
        r#"{"version":1,"name":"hitstop-ui","canvas":{"width":200,"height":200},"root_entities":[{"id":1}]}"#,
    ).unwrap();
    let mut app = GameApp::from_scene(scene, 1).unwrap();
    let entity = app.entity(StableId(1)).unwrap();
    app.world_mut()
        .world_mut()
        .insert_one(entity, FrozenInputSeen::default())
        .unwrap();
    app.add_fixed_system(FixedStage::Update, observe_frozen_input);
    app.ui_events_mut().push(WidgetEvent::Click { widget: 0 });
    app.push_back_press();
    app.hitstop(1);
    app.step();
    assert_eq!(app.ui_events(), &[WidgetEvent::Click { widget: 0 }]);
    assert!(app.back_pressed());
    app.step();
    assert_eq!(
        app.world()
            .world()
            .get::<&FrozenInputSeen>(entity)
            .unwrap()
            .0,
        2
    );
    assert!(app.ui_events().is_empty());
    assert!(!app.back_pressed());
}

#[test]
fn unscaled_systems_see_click_once_during_multi_tick_hitstop() {
    #[derive(Default)]
    struct UnscaledClicks(u32);
    fn observe_unscaled(app: &mut GameApp) {
        let clicks = app
            .ui_events()
            .iter()
            .filter(|event| matches!(event, WidgetEvent::Click { .. }))
            .count() as u32;
        let entity = app.entity(StableId(1)).unwrap();
        app.world()
            .world()
            .get::<&mut UnscaledClicks>(entity)
            .unwrap()
            .0 += clicks;
    }
    let scene: Scene = serde_json::from_str(
        r#"{"version":1,"name":"hitstop-unscaled-ui","canvas":{"width":200,"height":200},"root_entities":[{"id":1}]}"#,
    )
    .unwrap();
    let mut app = GameApp::from_scene(scene, 1).unwrap();
    let entity = app.entity(StableId(1)).unwrap();
    app.world_mut()
        .world_mut()
        .insert_one(entity, UnscaledClicks::default())
        .unwrap();
    app.world_mut()
        .world_mut()
        .insert_one(entity, Clicks::default())
        .unwrap();
    app.add_unscaled_system(observe_unscaled);
    app.add_fixed_system(FixedStage::Update, click_counter);
    app.ui_events_mut().push(WidgetEvent::Click { widget: 0 });
    app.hitstop(2);
    app.step();
    app.step();
    app.step();
    assert_eq!(
        app.world()
            .world()
            .get::<&UnscaledClicks>(entity)
            .unwrap()
            .0,
        1
    );
    assert_eq!(app.world().world().get::<&Clicks>(entity).unwrap().0, 1);
}
