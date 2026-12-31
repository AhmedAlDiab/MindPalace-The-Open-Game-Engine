use super::*;

#[test]
fn self_registering_fixed_system_runs_once_per_tick() {
    fn add(a: &mut GameApp) {
        if a.fixed_systems[&FixedStage::Update].len() < 5 {
            a.add_fixed_system(FixedStage::Update, add);
        }
    }
    let mut a = GameApp::from_scene(scene(), 1).unwrap();
    a.add_fixed_system(FixedStage::Update, add);
    a.step();
    assert_eq!(a.fixed_systems[&FixedStage::Update].len(), 2);
}
#[test]
fn later_stage_registration_waits_until_next_tick() {
    let mut a = GameApp::from_scene(scene(), 1).unwrap();
    a.add_fixed_system(FixedStage::PreUpdate, |a| {
        a.add_fixed_system(FixedStage::PostUpdate, |a| a.scene.name = "ran".into())
    });
    a.step();
    assert_ne!(a.scene.name, "ran");
    a.step();
    assert_eq!(a.scene.name, "ran");
}

#[test]
fn boxed_only_system_keeps_state_and_reuses_stage_storage() {
    let mut app = GameApp::from_scene(scene(), 1).unwrap();
    assert!(!app.has_fixed_systems());
    app.scene.name.clear();
    let mut marker = b'a';
    app.add_fixed_system_boxed(
        FixedStage::Update,
        Box::new(move |app| {
            assert!(app.has_fixed_systems());
            app.scene.name.push(char::from(marker));
            marker += 1;
        }),
    );
    assert!(app.has_fixed_systems());
    let storage = app.fixed_systems_boxed[&FixedStage::Update].as_ptr();
    for expected in ["a", "ab", "abc"] {
        app.step();
        assert_eq!(app.scene.name, expected);
        assert_eq!(
            app.fixed_systems_boxed[&FixedStage::Update].as_ptr(),
            storage
        );
    }
}

#[test]
fn boxed_systems_follow_pointers_in_each_stage() {
    use FixedStage::{PostUpdate, PreUpdate, Update};

    let mut app = GameApp::from_scene(scene(), 1).unwrap();
    app.scene.name.clear();
    for (stage, marker) in [(PostUpdate, 'f'), (Update, 'd'), (PreUpdate, 'b')] {
        app.add_fixed_system_boxed(stage, Box::new(move |app| app.scene.name.push(marker)));
    }
    app.add_fixed_system_boxed(Update, Box::new(|app| app.scene.name.push('D')));
    app.add_fixed_system(Update, |app| app.scene.name.push('c'));
    app.add_fixed_system(PostUpdate, |app| app.scene.name.push('e'));
    app.add_fixed_system(PreUpdate, |app| app.scene.name.push('a'));
    app.run_ticks(2);
    assert_eq!(app.scene.name, "abcdDefabcdDef");
}

#[test]
fn boxed_registrations_wait_one_tick_and_keep_insertion_order() {
    use FixedStage::{PostUpdate, PreUpdate, Update};

    let mut app = GameApp::from_scene(scene(), 1).unwrap();
    app.scene.name.clear();
    app.add_fixed_system(PreUpdate, |app| {
        if app.tick() == 1 {
            app.add_fixed_system_boxed(Update, Box::new(|app| app.scene.name.push('b')));
        }
    });
    app.add_fixed_system(Update, |app| {
        if app.tick() == 1 {
            app.add_fixed_system_boxed(Update, Box::new(|app| app.scene.name.push('c')));
        }
    });
    app.add_fixed_system_boxed(
        Update,
        Box::new(|app| {
            app.scene.name.push('a');
            if app.tick() == 1 {
                app.add_fixed_system_boxed(Update, Box::new(|app| app.scene.name.push('d')));
                app.add_fixed_system_boxed(PostUpdate, Box::new(|app| app.scene.name.push('e')));
            }
        }),
    );
    app.step();
    assert_eq!(app.scene.name, "a");
    app.run_ticks(2);
    assert_eq!(app.scene.name, "aabcdeabcde");
}
