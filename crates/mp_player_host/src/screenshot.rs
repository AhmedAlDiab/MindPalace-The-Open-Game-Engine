//! Android offscreen screenshot capture and `FileProvider` dispatch helper.

use std::sync::atomic::{AtomicU64, Ordering};

use mp_platform::UiCommand;
use mp_render::RenderManager;
use mp_runtime::{ScreenshotCapture, ScreenshotReply};

use crate::android_host::PlayerHost;

static NEXT_CAPTURE: AtomicU64 = AtomicU64::new(0);

pub(crate) fn pump_screenshot(host: &mut PlayerHost, renderer: &mut RenderManager) {
    let Some(req) = host.app.take_screenshot_request() else {
        return;
    };
    let Some(gpu) = renderer.gpu() else {
        host.app.apply_screenshot_reply(ScreenshotReply {
            ok: false,
            label: req.label,
            path: None,
            error: Some("no GPU device".to_owned()),
        });
        return;
    };
    let (width, height) = host.app.canvas_size();
    let width = width.max(1);
    let height = height.max(1);
    let canvas = (width, height);
    let clear = host.app.clear_color();
    let camera = host.app.camera_view();
    host.app.quads_into(&mut host.quads);
    host.batch.clear();
    host.batch.extend(host.quads.iter().copied());
    let Some(renderer2d) = host.renderer.as_mut() else {
        host.app.apply_screenshot_reply(ScreenshotReply {
            ok: false,
            label: req.label,
            path: None,
            error: Some("renderer unavailable".to_owned()),
        });
        return;
    };
    let stage_clears = if let Some(stage) = host.render_stage.as_mut() {
        stage.prepare(&host.app, width, height);
        stage.clears_color()
    } else {
        false
    };
    let result = mp_render::capture_offscreen_rgba(gpu, width, height, |ctx, enc, view, fmt| {
        if !stage_clears {
            mp_render::clear_color_pass(enc, view, clear);
        }
        if let Some(stage) = host.render_stage.as_mut() {
            let mut frame = mp_render::FrameContext {
                gpu: ctx,
                clear_this_pass: stage_clears,
                clear_color: clear,
                device: &ctx.device,
                queue: &ctx.queue,
                encoder: enc,
                view,
                format: fmt,
                width,
                height,
            };
            stage.draw(&mut frame);
        }
        renderer2d.render_scissored_at(
            &ctx.device,
            &ctx.queue,
            enc,
            view,
            canvas,
            camera,
            None,
            &mut host.batch,
            None,
            0,
        );
    });
    match result {
        Ok(rgba) => {
            let needs_host = req.action.wants_save() || req.action.wants_share();
            if needs_host {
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
                if let Err(err) = std::fs::write(&file, &rgba) {
                    host.app.apply_screenshot_reply(ScreenshotReply {
                        ok: false,
                        label: req.label,
                        path: None,
                        error: Some(err.to_string()),
                    });
                    return;
                }
                host.shim.dispatch(UiCommand::HandleScreenshot {
                    file: file.display().to_string(),
                    width,
                    height,
                    label: req.label.clone(),
                    action: req.action.as_str().to_owned(),
                });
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
