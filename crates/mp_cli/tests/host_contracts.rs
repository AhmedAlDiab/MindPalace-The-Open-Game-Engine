fn compact_source(source: &str) -> String {
    source
        .lines()
        .map(|line| line.split_once("//").map_or(line, |(code, _)| code))
        .flat_map(str::split_whitespace)
        .collect()
}

fn source_block<'a>(source: &'a str, marker: &str) -> &'a str {
    let (_, tail) = source
        .split_once(&compact_source(marker))
        .unwrap_or_else(|| panic!("missing source marker: {marker}"));
    let (_, body) = tail
        .split_once('{')
        .unwrap_or_else(|| panic!("missing block after {marker}"));
    let mut depth = 0;
    for (index, byte) in body.bytes().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' if depth == 0 => return &body[..index],
            b'}' => depth -= 1,
            _ => {}
        }
    }
    panic!("unterminated block after {marker}");
}

#[test]
fn ensure_renderer_retries_with_bounded_logging_and_recovers() {
    let host = compact_source(include_str!("../../mp_player_host/src/android_host.rs"));
    assert!(
        !host.contains("renderer_failed"),
        "renderer failures must not permanently disable retries"
    );
    assert!(
        source_block(&host, "struct PlayerHost").contains("renderer_failures:crate::FailureLog"),
        "PlayerHost must track renderer errors with FailureLog"
    );

    let ensure = source_block(&host, "fn ensure_renderer(");
    let current = source_block(ensure, "if let Some(current) = self.renderer.as_mut()");
    let (setup, retry) = ensure
        .split_once(current)
        .expect("existing renderer branch must be inside ensure_renderer");
    assert!(
        !setup.contains("renderer_failures") && retry.starts_with("}matchbuild_renderer("),
        "a missing renderer must fall through to build_renderer regardless of prior failures"
    );

    let reset = "self.renderer_failures.reset();";
    let rebuild_error = source_block(current, "if let Err(error) = current.rebuild_for_format(");
    let creation = source_block(retry, "match build_renderer(");
    let build_error = source_block(creation, "Err(error) =>");
    for (path, failure) in [("format rebuild", rebuild_error), ("creation", build_error)] {
        assert!(
            failure.contains("ifself.renderer_failures.should_log(){log::error!(")
                && !failure.contains(reset)
                && !failure.contains("self.renderer="),
            "{path} failure must limit logging without resetting the log or replacing the renderer"
        );
    }
    assert!(
        rebuild_error.ends_with("returnfalse;") && build_error.ends_with("false"),
        "both failure paths must report the renderer as unavailable even when logging is suppressed"
    );
    let (_, rebuilt) = current
        .split_once(rebuild_error)
        .expect("format error branch must be inside the existing renderer path");
    assert!(
        rebuilt.contains(reset) && rebuilt.ends_with("returntrue;"),
        "successful format rebuild must reset failure logging"
    );
    let success = source_block(creation, "Ok((next, textures)) =>");
    assert!(
        success.contains(reset)
            && success.contains("self.renderer=Some(next);")
            && success.ends_with("true"),
        "successful creation must reset failure logging and install the renderer"
    );

    let lifecycle = source_block(&host, "fn on_lifecycle(");
    let resume = source_block(lifecycle, "if matches!(event, LifecycleEvent::Resume)");
    assert!(resume.contains(reset), "resume must reset failure logging");
    let update = source_block(&host, "fn update(");
    let revision = source_block(
        update,
        "if revision != self.app.scene_revision() || assets != self.app.asset_revision()",
    );
    let lost = source_block(&host, "fn on_device_lost(");
    for (event, recovery) in [("revision change", revision), ("device loss", lost)] {
        for action in [
            reset,
            "self.renderer=None;",
            "self.render_stage=None;",
            "self.render_stage_format=None;",
            "self.textures.clear();",
        ] {
            assert!(recovery.contains(action), "{event} must perform {action}");
        }
    }

    let build = source_block(&host, "fn build_renderer(");
    let (assets, _) = build
        .split_once("Renderer2D::new(")
        .expect("build_renderer must construct Renderer2D");
    for loader in ["Atlas::load_from_source(", "Font::load_from_source("] {
        assert!(
            assets.contains(loader),
            "{loader} must precede Renderer2D::new"
        );
    }
}

#[test]
fn ui_batches_clear_when_scene_has_no_ui() {
    let source = compact_source(include_str!("../../mp_player_host/src/ui_present.rs"));
    let draw = source_block(&source, "fn draw_ui_passes(");
    let (before_guard, _) = draw
        .split_once("letSome(tree)=uielse{return;};")
        .expect("draw_ui_passes must return early when the scene has no UI tree");
    for batch in ["ui_base", "ui_scroll", "ui_overlay"] {
        assert!(
            before_guard.contains(&format!("{batch}.clear();")),
            "draw_ui_passes must clear {batch} before the no-UI return"
        );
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

#[test]
fn desktop_preview_wires_render_stage_in_live_and_offscreen_paths() {
    let source = compact_source(include_str!("../../mp_desktop/src/lib.rs"));
    let new_fn = source_block(&source, "impl PreviewGraphics");
    assert!(new_fn.contains("plugin.and_then(|p|p.render_stage(&mutbackend,format))"));
    let redraw = source_block(&source, "fn redraw(");
    assert!(redraw.contains("graphics.render_stage.as_mut()"));
    assert!(redraw.contains("stage.prepare(app,width,height);"));
    assert!(redraw.contains("stage.draw(&mutmp_runtime::render::FrameContext{"));
    let shot = redraw
        .split_once("capture_offscreen_rgba(")
        .expect("desktop offscreen capture present")
        .1;
    assert!(shot.contains("graphics.render_stage.as_mut()"));
    assert!(shot.contains("stage.draw(&mutmp_runtime::render::FrameContext{"));
    let reconcile = source_block(&source, "fn reconcile_format(");
    assert!(reconcile.contains("plugin.render_stage(&mutbackend,format)"));
}
