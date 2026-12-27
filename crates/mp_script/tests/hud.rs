//! Exercise scoped Luau HUD calls through the installed sandbox namespace.

use mp_runtime::GameApp;
use mp_script::{ScriptConfig, ScriptVm, with_app_scope};

fn app() -> GameApp {
    let scene = serde_json::from_str(
        r#"{"name":"hud","canvas":{"width":320,"height":480},
        "root_entities":[{"id":7,"components":{"Transform":{}}}],
        "ui":{"root":{"type":"stack","name":"panel","children":[
            {"type":"text","name":"score","text":"0"},
            {"type":"toggle","name":"sound","label":"Sound"},
            {"type":"progress_bar","name":"hp","max":100},
            {"type":"image","name":"icon","sprite":"star"},
            {"type":"button","name":"play","label":"Play"}
        ]}}}"#,
    )
    .unwrap();
    GameApp::from_scene(scene, 42).unwrap()
}

fn eval(app: &mut GameApp, source: &str) {
    let vm = ScriptVm::new(ScriptConfig::default()).unwrap();
    with_app_scope(app, || vm.eval_chunk("hud.luau", source)).unwrap();
}

#[test]
fn bridge_returns_exact_handles_and_applies_only_supported_writes() {
    let mut app = app();
    eval(
        &mut app,
        r#"
        for _, name in ipairs({'panel', 'score', 'sound', 'icon'}) do
            assert(mp.ui_create_badge(name, 'collision') == nil)
        end
        local id = mp.ui_create_badge('count', '0')
        assert(type(id) == 'number' and id > 65535 and id <= 9007199254740991 and id % 1 == 0)
        assert(mp.ui_create_badge('count', 'again') == nil)
        assert(not mp.ui_remove(7) and not mp.ui_remove(0))
        assert(mp.ui_text('count', 'gone') and mp.ui_visible('count', false))
        assert(mp.ui_remove(id) == true and mp.ui_remove(id) == false)
        local fresh = mp.ui_create_badge('count', 'new')
        assert(fresh and fresh ~= id and not mp.ui_remove(id))
        assert(mp.ui_text('score', '42'))
        assert(mp.ui_text('sound', 'Mute'))
        assert(mp.ui_toggle('sound', true))
        assert(mp.ui_slider('hp', 120) and mp.ui_slider('hp', 75))
        assert(mp.ui_disabled('play', true))
        assert(mp.ui_color('icon', 0.25, 0, 1, 0.5))
        assert(not mp.ui_visible('play')) -- omitted argument returns false
        assert(not mp.ui_visible('sound', 0)) -- non-boolean returns false
        assert(mp.ui_visible('play', false))
        assert(mp.ui_visible('sound', true))
        assert(not mp.ui_color('play', 1, 1, 1, 1)) -- non-Image rejected & counted dropped
        assert(not mp.ui_color('unknown', 1, 1, 1, 1)) -- unknown rejected & counted dropped
        assert(mp.ui_toggle('unknown', false))
        "#,
    );
    assert!(app.entity(mp_core::StableId(7)).is_some());
    assert_eq!(app.ui_mutations().len(), 9);
    assert_eq!(app.ui_mutations().dropped(), 2);
    let mut ui = None;
    assert_eq!(app.present_ui(&mut ui), 8);
    let tree = ui.as_ref().unwrap();
    let widgets = tree.widgets();
    let slot = |name: &str| widgets.slot(tree.widget_by_name(name).unwrap()).unwrap();
    let title = tree.node_by_name("score").unwrap();
    assert_eq!(tree.widgets().text_for_node(title), Some("42"));
    assert_eq!(slot("sound").label.as_str(), "Mute");
    assert!(slot("sound").toggle.on && !tree.node_hidden(slot("sound").node));
    assert_eq!(slot("hp").slider.value, 75.);
    assert_eq!(slot("icon").image.tint, [0.25, 0., 1., 0.5]);
    assert!(slot("play").disabled && tree.node_hidden(slot("play").node));
    assert_eq!(slot("count").label.as_str(), "new");
    assert!(!tree.node_hidden(slot("count").node));
    assert_eq!(app.present_ui(&mut ui), 0);
}

#[test]
fn malformed_arguments_never_coerce_or_replace_good_entries() {
    let mut app = app();
    eval(
        &mut app,
        r#"
        local id = mp.ui_create_badge('live', 'keep')
        assert(id and mp.ui_text('live', 'current'))
        assert(mp.ui_color('icon', 1, 0, 0, 1))
        local bad = string.char(255)
        for _, name in ipairs({'', bad, string.rep('a', 33), 7, {}, false}) do
            assert(mp.ui_create_badge(name, 'x') == nil)
            assert(not mp.ui_text(name, 'x') and not mp.ui_visible(name, true))
            assert(not mp.ui_toggle(name, true) and not mp.ui_disabled(name, false))
            assert(not mp.ui_color(name, 1, 1, 1, 1) and not mp.ui_slider(name, 0))
        end
        assert(mp.ui_create_badge() == nil and mp.ui_create_badge('bad', bad) == nil)
        assert(mp.ui_create_badge('bad', 1) == nil and not mp.ui_text('live', bad))
        assert(not mp.ui_toggle('sound') and not mp.ui_disabled('play', nil))
        for _, flag in ipairs({0, 1, 'true', {}}) do
            assert(not mp.ui_toggle('sound', flag) and not mp.ui_disabled('play', flag))
        end
        for _, n in ipairs({0/0, 1/0, -1/0, 1e100, '1', true, {}}) do
            assert(not mp.ui_slider('hp', n) and not mp.ui_color('icon', 1, 0, 0, n))
        end
        assert(not mp.ui_color('icon', -1e-100, 0, 1, 1))
        assert(not mp.ui_color('icon', 0, 1.0000000001, 1, 1))
        assert(not mp.ui_color('icon', 0, 0, 1))
        for _, h in ipairs({-1, id + 0.25, tostring(id), 9007199254740992, 0/0, 1/0, {}, true}) do
            assert(mp.ui_remove(h) == false)
        end
        assert(mp.ui_remove() == false and mp.ui_create_badge('live', 'dup') == nil)
        "#,
    );
    assert_eq!(app.ui_mutations().len(), 2);
    let mut ui = None;
    assert_eq!(app.present_ui(&mut ui), 2);
    let tree = ui.as_ref().unwrap();
    let live = tree.widget_by_name("live").unwrap();
    assert_eq!(tree.widgets().slot(live).unwrap().label.as_str(), "current");
    let icon = tree.widget_by_name("icon").unwrap();
    assert_eq!(
        tree.widgets().slot(icon).unwrap().image.tint,
        [1., 0., 0., 1.]
    );
    assert_eq!(tree.widgets().len(), 5);
}

#[test]
fn length_delimited_names_and_labels_survive_vm_teardown() {
    let mut app = app();
    eval(
        &mut app,
        r#"
        local name = string.rep('é', 16)
        local label = string.rep('界', 32)
        assert(mp.ui_create_badge(name .. 'a', 'bad') == nil)
        assert(mp.ui_create_badge(name, label .. 'a') == nil)
        assert(mp.ui_create_badge(name, label))
        local nul = string.char(0)
        assert(mp.ui_create_badge('play' .. nul .. 'x', 'initial'))
        assert(mp.ui_text('play' .. nul .. 'x', 'a' .. nul .. 'b'))
        assert(not mp.ui_text('score', string.rep('x', 95) .. 'é'))
        assert(mp.ui_text('score', string.rep('x', 95)))
        "#,
    );
    let mut ui = None;
    app.present_headless_ui(&mut ui);
    let tree = ui.as_ref().unwrap();
    let widgets = tree.widgets();
    let label = |name: &str| {
        widgets
            .slot(tree.widget_by_name(name).unwrap())
            .unwrap()
            .label
    };
    assert_eq!(label(&"é".repeat(16)).as_str(), "界".repeat(32));
    assert_eq!(label("play\0x").as_str(), "a\0b");
    assert_eq!(label("play").as_str(), "Play");
    let text = tree
        .widgets()
        .text_for_node(tree.node_by_name("score").unwrap());
    assert_eq!(text.unwrap(), "x".repeat(95));
}
