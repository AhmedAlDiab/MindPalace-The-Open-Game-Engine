use super::*;

#[test]
fn default_probe_returns_no_pairs() {
    struct EmptyPlugin;

    impl GamePlugin for EmptyPlugin {
        fn register(&self, _app: &mut GameApp) {}
    }

    let plugin = EmptyPlugin;
    let mut app = GameApp::from_scene_with_plugin(scene(), 1, &plugin).unwrap();
    assert!(plugin.probe(&app).is_empty());
    app.step();
    assert!(plugin.probe(&app).is_empty());
}

#[test]
fn overridden_probe_reads_the_live_tick() {
    struct TickPlugin;

    impl GamePlugin for TickPlugin {
        fn register(&self, app: &mut GameApp) {
            app.add_fixed_system(FixedStage::Update, |app| app.scene.name.push('!'));
        }

        fn probe(&self, app: &GameApp) -> Vec<(String, String)> {
            vec![
                ("tick".into(), app.tick().to_string()),
                ("name".into(), app.scene.name.clone()),
            ]
        }
    }

    let plugin = TickPlugin;
    let mut app = GameApp::from_scene_with_plugin(scene(), 1, &plugin).unwrap();
    assert_eq!(
        plugin.probe(&app),
        vec![
            ("tick".to_owned(), "0".to_owned()),
            ("name".to_owned(), "test".to_owned())
        ]
    );
    app.run_ticks(3);
    assert_eq!(
        plugin.probe(&app),
        vec![
            ("tick".to_owned(), "3".to_owned()),
            ("name".to_owned(), "test!!!".to_owned())
        ]
    );
}
