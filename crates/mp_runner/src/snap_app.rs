//! One-call headless screenshot helper for Rust game plugin tests.

use std::path::Path;

use mp_render_2d::HeadlessRenderer;
use mp_runtime::GameApp;

use crate::host::Args;
use crate::host::render::{LayerMode, render_frame};

/// Render the current frame of `app` (gameplay quads plus optional UI) offscreen
/// and write the resulting PNG to `out_path`.
pub fn snap_app(
    app: &mut GameApp,
    width: u32,
    height: u32,
    out_path: impl AsRef<Path>,
) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err("snap_app dimensions must be greater than zero".to_owned());
    }
    let out = out_path.as_ref();
    let mut renderer = HeadlessRenderer::new(width, height).map_err(|err| err.to_string())?;
    let mut stage = None;
    let args = Args::parse("snap", &[]).map_err(|err| err.message)?;
    let (rgba, _diag) = render_frame(
        app,
        &args,
        &mut renderer,
        &mut stage,
        (width, height),
        LayerMode::All,
        |app| {
            let mut ui = None;
            app.present_headless_ui(&mut ui);
            ui
        },
    )
    .map_err(|err| err.message)?;
    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("could not create {}: {err}", parent.display()))?;
    }
    mp_tools::write_png(out, width, height, &rgba)
        .map_err(|err| format!("could not write {}: {err}", out.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_app_rejects_zero_dimensions() {
        let scene = serde_json::from_str(
            r#"{"version":1,"name":"snap-app","canvas":{"width":64,"height":64},"root_entities":[]}"#,
        )
        .expect("scene");
        let mut app = GameApp::from_scene(scene, 1).expect("app");
        let err = snap_app(&mut app, 0, 64, "unused.png").expect_err("must reject zero width");
        assert!(err.contains("greater than zero"));
    }
}
