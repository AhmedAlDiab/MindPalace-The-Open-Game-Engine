use mp_core::Color;
use mp_render_2d::HeadlessRenderer;
use mp_runtime::ui::{UiTheme, UiTree, render_headless_ui};
#[test]
fn empty_scroll_hides_visible_child() {
    let mut h = HeadlessRenderer::new(64, 64).unwrap();
    let mut frame = |width, top, child| {
        let children = if child {
            r#"{"type":"button","width":40,"height":40,"label":"OK"}"#
        } else {
            ""
        };
        let mut tree=UiTree::from_doc(&serde_json::from_str(&format!(r#"{{"root":{{"type":"stack","padding":[0,{top},0,0],"children":[{{"type":"scroll","width":{width},"height":60,"max_offset":100,"children":[{children}]}}]}}}}"#)).unwrap());
        tree.update([128.; 2], Default::default());
        tree.widgets_mut().slot_mut(0).unwrap().scroll.offset = top as f32;
        tree.rebuild_hit();
        h.render_pass(
            Some(Color::BLACK),
            &[],
            (64, 64),
            Default::default(),
            None,
            None,
        );
        render_headless_ui(
            &mut h,
            &tree,
            &UiTheme::DARK,
            None,
            (64, 64),
            Default::default(),
            None,
            Default::default(),
        );
        h.read_rgba().unwrap()
    };
    for (w, y) in [(0, 0), (60, 70)] {
        assert!(frame(w, y, true) == frame(w, y, false));
    }
    assert!(frame(60, 0, true) != frame(60, 0, false));
}
