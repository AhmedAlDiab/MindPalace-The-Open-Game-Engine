#[test]
fn ensure_renderer_latches_missing_asset_without_rebuilding_each_frame() {
    let s = include_str!("../../mp_player_host/src/android_host.rs");
    assert!(
        s.find("if self.renderer_failed").unwrap() < s.find("Atlas::load_from_source").unwrap()
    );
    assert!(s.find("Font::load_from_source").unwrap() < s.find("Renderer2D::new").unwrap());
    assert_eq!(s.matches("self.renderer_failed = false").count(), 3);
}
#[test]
fn ui_batches_clear_when_scene_has_no_ui() {
    let s = include_str!("../../mp_player_host/src/ui_present.rs");
    for b in ["ui_overlay", "ui_scroll", "ui_base"] {
        assert!(s.find(&format!("{b}.clear()")).unwrap() < s.find("if let Some(tree)").unwrap());
    }
}
#[test]
fn preview_revision_rebuild_preserves_custom_shader() {
    let source = include_str!("../../mp_desktop/src/lib.rs");
    let redraw = source
        .split_once("fn redraw(")
        .unwrap()
        .1
        .split_once("fn reconcile_format(")
        .unwrap()
        .0
        .split_whitespace()
        .collect::<String>();
    let (setup, arguments) = redraw.split_once("PreviewGraphics::new(").unwrap();
    let shader = setup.rsplit_once("letshader=").unwrap().1;
    assert!(
        shader
            .split_once(';')
            .unwrap()
            .0
            .contains(".renderer2d.shader_source()")
    );
    assert!(arguments.starts_with("&state.app,&state.renderer,shader,"));
}
#[test]
fn preview_startup_failure_returns_error_and_skips_recording() {
    let s = include_str!("../../mp_desktop/src/lib.rs");
    assert!(
        s.find("if let Some(error) = app.startup_error").unwrap()
            < s.find("&& app.state.is_some()").unwrap()
    );
}
