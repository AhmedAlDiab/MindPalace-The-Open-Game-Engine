use super::*;

fn add(pool: &mut TweenPool, prop: TweenProperty, to: [f32; 4], easing: Easing) -> u16 {
    pool.tween(StableId(1), prop, [0.0; 4], to, 1.0, easing)
        .unwrap()
}

#[test]
fn invalid_tween_values_do_not_consume_capacity() {
    let mut pool = TweenPool::new();
    for (a, b, t) in [
        (f32::NAN, 1., 1.),
        (0., f32::INFINITY, 1.),
        (0., 1., -1.),
        (0., 1., f32::NAN),
    ] {
        assert!(
            pool.tween(
                StableId(1),
                TweenProperty::Alpha,
                [a; 4],
                [b; 4],
                t,
                Easing::Linear
            )
            .is_none()
        );
    }
    assert_eq!(pool.dropped_tweens(), 4);
    assert_eq!(pool.active(), 0);
    assert!(
        pool.tween(
            StableId(1),
            TweenProperty::Alpha,
            [0.; 4],
            [1.; 4],
            0.,
            Easing::Linear
        )
        .is_some()
    );
    assert_eq!(pool.update(0.1), 1);
}
#[test]
fn values_are_clamped_to_the_endpoints() {
    let mut pool = TweenPool::new();
    add(&mut pool, TweenProperty::Alpha, [1.0; 4], Easing::Linear);
    pool.update(0.5);
    assert_eq!(pool.slots[0].value[0], 0.5);
    pool.update(1.0);
    assert_eq!(pool.slots[0].value[0], 1.0);
    assert_eq!(pool.active(), 0);
}

#[test]
fn every_easing_curve_is_available() {
    for easing in [
        Easing::Linear,
        Easing::EaseInQuad,
        Easing::EaseOutQuad,
        Easing::EaseInOutQuad,
        Easing::EaseOutCubic,
        Easing::EaseOutBack,
    ] {
        let mut pool = TweenPool::new();
        add(&mut pool, TweenProperty::Position, [10.0; 4], easing);
        pool.update(1.0);
        assert_eq!(pool.slots[0].value[0], 10.0, "{easing:?}");
    }
}

#[test]
fn full_pool_returns_none_and_clear_resets() {
    let mut pool = TweenPool::new();
    for _ in 0..MAX_TWEENS {
        add(&mut pool, TweenProperty::Scale, [1.0; 4], Easing::Linear);
    }
    assert_eq!(pool.active(), MAX_TWEENS);
    assert!(
        pool.tween(
            StableId(1),
            TweenProperty::Scale,
            [0.0; 4],
            [1.0; 4],
            1.0,
            Easing::Linear
        )
        .is_none()
    );
    pool.clear();
    assert_eq!(pool.active(), 0);
}

#[test]
fn apply_into_reports_writes_and_moves_transforms() {
    let mut world = MpWorld::new();
    let id = StableId(7);
    let entity = world.spawn_with_id(id).unwrap();
    world
        .world_mut()
        .insert_one(entity, Transform::default())
        .unwrap();
    let mut pool = TweenPool::new();
    pool.tween(
        id,
        TweenProperty::Position,
        [0.0; 4],
        [100.0; 4],
        1.0,
        Easing::Linear,
    )
    .unwrap();
    pool.update(0.5);
    let mut out = [TweenWrite {
        id: StableId(0),
        property: TweenProperty::Color,
        value: [0.0; 4],
    }; MAX_TWEENS];
    assert_eq!(pool.apply_into(&mut world, &mut out), 1);
    let transform = world.world_mut().get::<&Transform>(entity).unwrap();
    assert_eq!((transform.x, transform.y), (50.0, 50.0));
}

fn visual_world() -> (MpWorld, mp_ecs::Entity, StableId) {
    let mut world = MpWorld::new();
    let id = StableId(9);
    let entity = world.spawn_with_id(id).unwrap();
    world
        .world_mut()
        .insert_one(entity, Transform::default())
        .unwrap();
    world
        .world_mut()
        .insert_one(
            entity,
            ShapeSdf {
                z_layer: 0.0,
                shape: mp_schema::ShapeKind::RoundedRect,
                size: [32.0, 32.0],
                corner_radius: 0.0,
                fill: [1.0, 1.0, 1.0, 1.0],
                border: [1.0, 0.0, 0.0, 1.0],
                border_width: 2.0,
                shadow_feather: 0.0,
                shadow_offset: [0.0, 0.0],
                shadow_strength: 0.0,
                clip_rect: None,
            },
        )
        .unwrap();
    world
        .world_mut()
        .insert_one(
            entity,
            SpriteRenderer {
                atlas: "a.atlas.json".into(),
                frame: "f".into(),
                color: [1.0, 1.0, 1.0, 1.0],
                z_layer: 0.0,
            },
        )
        .unwrap();
    world
        .world_mut()
        .insert_one(
            entity,
            NineSlice {
                atlas: "a.atlas.json".into(),
                frame: "f".into(),
                border: [2.0; 4],
                color: [1.0, 1.0, 1.0, 1.0],
                z_layer: 0.0,
            },
        )
        .unwrap();
    (world, entity, id)
}

fn empty_writes() -> [TweenWrite; MAX_TWEENS] {
    [TweenWrite {
        id: StableId(0),
        property: TweenProperty::Color,
        value: [0.0; 4],
    }; MAX_TWEENS]
}

fn assert_color(actual: [f32; 4], expected: [f32; 4]) {
    for axis in 0..4 {
        assert!(
            (actual[axis] - expected[axis]).abs() < 1e-5,
            "channel {axis}: {actual:?} != {expected:?}"
        );
    }
}

#[test]
fn color_tween_writes_shape_sprite_and_nine_slice() {
    let (mut world, _entity, id) = visual_world();
    let mut pool = TweenPool::new();
    pool.tween(
        id,
        TweenProperty::Color,
        [1.0; 4],
        [0.2, 0.4, 0.6, 0.8],
        1.0,
        Easing::Linear,
    )
    .unwrap();
    pool.update(1.0);
    let mut out = empty_writes();
    assert_eq!(pool.apply_into(&mut world, &mut out), 1);

    let entity_ref = world.entity(id).unwrap();
    let shape = world.world().get::<&ShapeSdf>(entity_ref).unwrap();
    assert_color(shape.fill, [0.2, 0.4, 0.6, 0.8]);
    assert_color(shape.border, [0.2, 0.4, 0.6, 0.8]);
    assert_color(
        world
            .world()
            .get::<&SpriteRenderer>(entity_ref)
            .unwrap()
            .color,
        [0.2, 0.4, 0.6, 0.8],
    );
    assert_color(
        world.world().get::<&NineSlice>(entity_ref).unwrap().color,
        [0.2, 0.4, 0.6, 0.8],
    );
    // The transform is untouched by a colour tween.
    assert_eq!(world.world().get::<&Transform>(entity_ref).unwrap().x, 0.0);
}

#[test]
fn alpha_tween_only_changes_the_alpha_channel() {
    let (mut world, _entity, id) = visual_world();
    let mut pool = TweenPool::new();
    pool.tween(
        id,
        TweenProperty::Alpha,
        [1.0, 0.0, 0.0, 0.0],
        [0.25, 0.0, 0.0, 0.0],
        1.0,
        Easing::Linear,
    )
    .unwrap();
    pool.update(1.0);
    let mut out = empty_writes();
    pool.apply_into(&mut world, &mut out);

    let entity_ref = world.entity(id).unwrap();
    let shape = world.world().get::<&ShapeSdf>(entity_ref).unwrap();
    assert_color(shape.fill, [1.0, 1.0, 1.0, 0.25]);
    assert_color(shape.border, [1.0, 0.0, 0.0, 0.25]);
    assert_color(
        world
            .world()
            .get::<&SpriteRenderer>(entity_ref)
            .unwrap()
            .color,
        [1.0, 1.0, 1.0, 0.25],
    );
    assert_color(
        world.world().get::<&NineSlice>(entity_ref).unwrap().color,
        [1.0, 1.0, 1.0, 0.25],
    );
}
