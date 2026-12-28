//! Android offscreen screenshot capture and `FileProvider` dispatch helper.

use std::sync::atomic::{AtomicU64, Ordering};

use mp_platform::UiCommand;
use mp_render::RenderManager;
use mp_render_2d::fit_viewport;
use mp_runtime::{ScreenshotCapture, ScreenshotReply};

use crate::android_host::PlayerHost;
use crate::ui_present::draw_ui_passes;

static NEXT_CAPTURE: AtomicU64 = AtomicU64::new(0);
const MAX_PENDING_SCREENSHOT_WRITES: usize = 4;

pub(crate) enum ScreenshotWriteDone {
    Saved {
        file: String,
        width: u32,
        height: u32,
        label: String,
        action: String,
        rgba: Vec<u8>,
    },
    Failed {
        label: String,
        error: String,
    },
}

/// Apply completed background `.rgba` writes before accepting a new request.
fn drain_screenshot_writes(host: &mut PlayerHost) {
    while let Ok(done) = host.screenshot_write_rx.try_recv() {
        host.screenshot_writes_in_flight = host.screenshot_writes_in_flight.saturating_sub(1);
        match done {
            ScreenshotWriteDone::Saved {
                file,
                width,
                height,
                label,
                action,
                rgba,
            } => {
                host.shim.dispatch(UiCommand::HandleScreenshot {
                    file,
                    width,
                    height,
                    label: label.clone(),
                    action,
                });
                host.app.push_screenshot_capture(ScreenshotCapture {
                    width,
                    height,
                    rgba,
                    label,
                });
            }
            ScreenshotWriteDone::Failed { label, error } => {
                host.app.apply_screenshot_reply(ScreenshotReply {
                    ok: false,
                    label,
                    path: None,
                    error: Some(error),
                });
            }
        }
    }
}

pub(crate) fn pump_screenshot(host: &mut PlayerHost, renderer: &mut RenderManager) {
    drain_screenshot_writes(host);
    let Some(req) = host.app.take_screenshot_request() else {
        return;
    };
    let Some(mut backend) = renderer.backend() else {
        host.app.apply_screenshot_reply(ScreenshotReply {
            ok: false,
            label: req.label,
            path: None,
            error: Some("no GPU backend".to_owned()),
        });
        return;
    };
    let (width, height) = host.app.canvas_size();
    let width = width.max(1);
    let height = height.max(1);
    let canvas = (width, height);
    let clear = host.app.clear_color();
    let camera = host.app.camera_view();
    let insets = host.app.safe_area();
    let viewport = Some(fit_viewport(
        width,
        height,
        canvas.0 as f32 / canvas.1.max(1) as f32,
    ));
    host.app.quads_into(&mut host.quads);
    host.batch.clear();
    host.batch.extend(host.quads.iter().copied());
    if host.renderer.is_none() {
        host.app.apply_screenshot_reply(ScreenshotReply {
            ok: false,
            label: req.label,
            path: None,
            error: Some("renderer unavailable".to_owned()),
        });
        return;
    }
    let stage_clears = if let Some(stage) = host.render_stage.as_mut() {
        stage.prepare(&host.app, width, height);
        stage.clears_color()
    } else {
        false
    };
    let hide_ui = req.hide_ui;
    let result = {
        let PlayerHost {
            app,
            ui,
            ui_base,
            ui_scroll,
            ui_overlay,
            batch,
            renderer: renderer2d,
            render_stage,
            ..
        } = host;
        let renderer2d = renderer2d.as_mut().expect("renderer checked");
        let live_format = renderer.surface_texture_format();
        let target_format = live_format
            .filter(|f| f.bytes_per_pixel().is_some())
            .unwrap_or(mp_render::TextureFormat::Rgba8UnormSrgb);
        use mp_render::GpuBackend;
        let rt_result = backend.create_render_target(&mp_render::RenderTargetDesc {
            label: "mp-player-screenshot",
            width,
            height,
            color_format: target_format,
            depth_format: None,
            sample_count: 1,
            readable_by_shader: false,
            copy_src: true,
        });
        match rt_result {
            Err(err) => Err(err),
            Ok(rt) => {
                let target = mp_render::RenderTargetRef::Offscreen(rt.id);
                let prev_format = renderer2d.format();
                if prev_format != target_format {
                    let _ = renderer2d.rebuild_for_format(&mut backend, target_format);
                }
                let mut cmd = mp_render::CommandList::new();
                renderer2d.begin_frame();
                if !stage_clears {
                    cmd.clear_color(target, clear);
                }
                if let Some(stage) = render_stage.as_mut() {
                    let mut frame = mp_render::FrameContext {
                        backend: &mut backend,
                        cmd: &mut cmd,
                        target,
                        format: target_format,
                        width,
                        height,
                        clear_this_pass: stage_clears,
                        clear_color: clear,
                    };
                    stage.draw(&mut frame);
                }
                renderer2d.record(
                    &mut backend,
                    &mut cmd,
                    target,
                    canvas,
                    camera,
                    viewport,
                    batch,
                );
                if hide_ui {
                    ui_base.clear();
                    ui_scroll.clear();
                    ui_overlay.clear();
                } else {
                    let first_instance = batch.len() as u32;
                    draw_ui_passes(
                        app,
                        ui.as_ref(),
                        canvas,
                        (width, height),
                        camera,
                        viewport,
                        insets,
                        &mut backend,
                        &mut cmd,
                        target,
                        renderer2d,
                        first_instance,
                        ui_base,
                        ui_scroll,
                        ui_overlay,
                    );
                }
                let readback = backend
                    .submit(&cmd)
                    .and_then(|()| backend.read_render_target_rgba(rt.id));
                backend.destroy_render_target(rt.id);
                if renderer2d.format() != prev_format {
                    let _ = renderer2d.rebuild_for_format(&mut backend, prev_format);
                }
                readback
            }
        }
    };
    match result {
        Ok(rgba) => {
            let needs_host = req.action.wants_save() || req.action.wants_share();
            if needs_host {
                if host.screenshot_writes_in_flight >= MAX_PENDING_SCREENSHOT_WRITES {
                    host.app.apply_screenshot_reply(ScreenshotReply {
                        ok: false,
                        label: req.label,
                        path: None,
                        error: Some("screenshot save queue full".to_owned()),
                    });
                    return;
                }
                let Some(dir) = host.shim.storage().internal_data_dir() else {
                    host.app.apply_screenshot_reply(ScreenshotReply {
                        ok: false,
                        label: req.label,
                        path: None,
                        error: Some("internal data dir unavailable".to_owned()),
                    });
                    return;
                };
                let seq = NEXT_CAPTURE.fetch_add(1, Ordering::Relaxed);
                let file = dir.join(format!("mp_capture_{seq}.rgba"));
                let file_display = file.display().to_string();
                let action = req.action.as_str().to_owned();
                let label_for_thread = req.label.clone();
                let tx = host.screenshot_write_tx.clone();
                host.screenshot_writes_in_flight += 1;
                let spawned = std::thread::Builder::new()
                    .name("mp-screenshot-write".into())
                    .spawn(move || {
                        if let Err(error) = std::fs::write(&file, &rgba) {
                            let _ = std::fs::remove_file(&file);
                            let _ = tx.send(ScreenshotWriteDone::Failed {
                                label: label_for_thread,
                                error: error.to_string(),
                            });
                        } else {
                            let _ = tx.send(ScreenshotWriteDone::Saved {
                                file: file_display,
                                width,
                                height,
                                label: label_for_thread,
                                action,
                                rgba,
                            });
                        }
                    });
                if let Err(error) = spawned {
                    host.screenshot_writes_in_flight =
                        host.screenshot_writes_in_flight.saturating_sub(1);
                    host.app.apply_screenshot_reply(ScreenshotReply {
                        ok: false,
                        label: req.label,
                        path: None,
                        error: Some(error.to_string()),
                    });
                }
                return;
            }
            host.app.push_screenshot_capture(ScreenshotCapture {
                width,
                height,
                rgba,
                label: req.label,
            });
        }
        Err(err) => {
            host.app.apply_screenshot_reply(ScreenshotReply {
                ok: false,
                label: req.label,
                path: None,
                error: Some(err.to_string()),
            });
        }
    }
}
