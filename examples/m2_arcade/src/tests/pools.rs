use super::{app, director};
use crate::components::{Asteroid, Bullet, GameDirector, MAX_ASTEROIDS, MAX_BULLETS, Pulse};
use crate::systems::{initialize, spawn_and_fire};
use mp_core::StableId;
use mp_runtime::GameApp;

fn restore_director(app: &mut GameApp) {
    let id = app.find_named("director").unwrap();
    let json = serde_json::to_vec(&*director(app)).unwrap();
    let restored: GameDirector = serde_json::from_slice(&json).unwrap();
    assert!(restored.initialized);
    assert_eq!(
        (restored.bullet_pool_len, restored.asteroid_pool_len),
        (0, 0)
    );
    assert!(restored.pulse_id.is_none());
    app.world_mut().insert(id, restored).unwrap();
}

fn check_membership(app: &GameApp) {
    let d = director(app);
    let world = app.world();
    let ids = |matches: fn(StableId, &GameApp) -> bool| {
        world
            .ids()
            .filter(|&id| matches(id, app))
            .collect::<Vec<_>>()
    };
    assert_eq!(d.bullet_pool_len, MAX_BULLETS);
    assert_eq!(d.asteroid_pool_len, MAX_ASTEROIDS);
    assert_eq!(
        ids(|id, a| a.world().get::<&Bullet>(id).is_ok()),
        d.bullet_pool
    );
    assert_eq!(
        ids(|id, a| a.world().get::<&Asteroid>(id).is_ok()),
        d.asteroid_pool
    );
    assert_eq!(
        ids(|id, a| a.world().get::<&Pulse>(id).is_ok()),
        [d.pulse_id.unwrap()]
    );
    assert!(
        d.asteroid_pool
            .contains(&app.find_named("asteroid").unwrap())
    );
}

#[test]
fn director_restore_keeps_seed_42_no_input_hash() {
    let scene = serde_json::from_str(include_str!("../../scenes/game.scene.json")).unwrap();
    let mut game = GameApp::from_scene_with_plugin(scene, 42, &crate::StarSweeper).unwrap();
    game.run_ticks(300);
    restore_director(&mut game);
    game.run_ticks(300);
    assert_eq!(game.snapshot().state_hash, "f55156021c8928ca");
}

#[test]
fn repeated_director_json_restore_preserves_active_pools_and_continuation() {
    let mut restored = app();
    let mut control = app();
    for game in [&mut restored, &mut control] {
        game.run_ticks(50);
        let id = game.find_named("director").unwrap();
        game.world()
            .get::<&mut GameDirector>(id)
            .unwrap()
            .pulse_requested = true;
        game.step();
        let world = game.world().world();
        assert!(world.query::<&Pulse>().iter().any(|p| p.active));
        assert!(world.query::<&Bullet>().iter().any(|b| b.active));
        assert!(world.query::<&Asteroid>().iter().any(|a| a.active));
    }
    let original_ids: Vec<_> = control.world().ids().collect();
    for _ in 0..3 {
        restore_director(&mut restored);
        initialize(&mut restored);
        check_membership(&restored);
        assert_eq!(restored.world().ids().collect::<Vec<_>>(), original_ids);
        assert_eq!(restored.rng().state(), control.rng().state());
        assert_eq!(
            restored.canonical_state_string(),
            control.canonical_state_string()
        );
        restored.step();
        control.step();
    }
    restored.run_ticks(600);
    control.run_ticks(600);
    assert_eq!(restored.rng().state(), control.rng().state());
    assert_eq!(
        restored.snapshot().state_hash,
        control.snapshot().state_hash
    );
}

#[test]
fn repair_spawns_only_missing_slots_in_order_and_fires_lowest_inactive() {
    let mut game = app();
    game.step();
    let original = (*director(&game)).clone();
    let (other, _) = game.spawn();
    let count = game.world().len();
    let rng = game.rng().state();
    let missing = [
        original.bullet_pool[1],
        original.asteroid_pool[2],
        original.pulse_id.unwrap(),
    ];
    for id in missing {
        assert!(game.despawn(id));
    }
    initialize(&mut game);
    check_membership(&game);
    assert_eq!(game.world().len(), count);
    assert!(game.entity(other).is_some());
    assert_eq!(game.rng().state(), rng);
    {
        let repaired = director(&game);
        for id in original
            .bullet_pool
            .into_iter()
            .chain(original.asteroid_pool)
        {
            if !missing.contains(&id) {
                assert!(game.entity(id).is_some());
            }
        }
        let bullet = repaired.bullet_pool[MAX_BULLETS - 1];
        let asteroid = repaired.asteroid_pool[MAX_ASTEROIDS - 1];
        assert!(other < bullet && bullet < asteroid && asteroid < repaired.pulse_id.unwrap());
    }
    let id = game.find_named("director").unwrap();
    {
        let mut d = game.world().get::<&mut GameDirector>(id).unwrap();
        d.fire_countdown = 0;
        d.spawn_countdown = 0;
    }
    spawn_and_fire(&mut game);
    assert!(
        game.world()
            .get::<&Bullet>(original.bullet_pool[2])
            .unwrap()
            .active
    );
    assert!(
        game.world()
            .get::<&Asteroid>(original.asteroid_pool[1])
            .unwrap()
            .active
    );
}

#[test]
fn authored_asteroid_reload_reconciles_the_temporary_pool_slot() {
    let mut game = app();
    game.step();
    let scene = game.scene().clone();
    let mut removed = scene.clone();
    removed
        .root_entities
        .retain(|e| e.name.as_deref() != Some("asteroid"));
    let authored = game.find_named("asteroid").unwrap();
    let (other, _) = game.spawn();
    let count = game.world().len();
    for active_count in [0, 1, MAX_ASTEROIDS] {
        game.reload_scene(removed.clone()).unwrap();
        game.step();
        assert_eq!(game.world().len(), count);
        let pool = director(&game).asteroid_pool;
        let replacement = pool[MAX_ASTEROIDS - 1];
        assert!(replacement > other);
        for (i, id) in pool.into_iter().rev().enumerate() {
            let mut rock = game.world().get::<&mut Asteroid>(id).unwrap();
            rock.active = i < active_count;
            rock.hp = 7;
        }
        game.world()
            .get::<&mut mp_schema::Transform>(replacement)
            .unwrap()
            .x = 321.0;
        let rng = game.rng().state();
        game.reload_scene(scene.clone()).unwrap();
        restore_director(&mut game);
        initialize(&mut game);
        check_membership(&game);
        assert_eq!(game.world().len(), count);
        assert_eq!(game.rng().state(), rng);
        assert!(game.entity(other).is_some());
        assert_eq!(game.entity(replacement).is_some(), active_count == 1);
        if active_count > 0 {
            let id = if active_count == 1 {
                replacement
            } else {
                authored
            };
            let rock = game.world().get::<&Asteroid>(id).unwrap();
            assert!(rock.active);
            assert_eq!(rock.hp, 7);
            assert_eq!(
                game.world().get::<&mp_schema::Transform>(id).unwrap().x,
                321.0
            );
        }
    }
}

#[test]
fn malformed_cache_rediscovery_checks_types_and_preserves_unrelated_entities() {
    let mut game = app();
    game.step();
    let (other, _) = game.spawn();
    let id = game.find_named("director").unwrap();
    let count = game.world().len();
    for issue in 0..3 {
        {
            let mut d = game.world().get::<&mut GameDirector>(id).unwrap();
            match issue {
                0 => d.bullet_pool[MAX_BULLETS - 1] = other,
                1 => d.asteroid_pool_len = usize::MAX,
                _ => d.pulse_id = Some(other),
            }
        }
        initialize(&mut game);
        check_membership(&game);
        assert_eq!(game.world().len(), count);
        assert!(game.entity(other).is_some());
    }
}
