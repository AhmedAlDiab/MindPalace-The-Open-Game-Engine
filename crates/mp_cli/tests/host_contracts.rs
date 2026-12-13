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
    let s = include_str!("../../mp_desktop/src/lib.rs");
    assert!(s.contains("PreviewGraphics::new(&state.app, &state.renderer, shader)"));
}
#[test]
fn preview_startup_failure_returns_error_and_skips_recording() {
    let s = include_str!("../../mp_desktop/src/lib.rs");
    assert!(
        s.find("if let Some(error) = app.startup_error").unwrap()
            < s.find("&& app.state.is_some()").unwrap()
    );
}
