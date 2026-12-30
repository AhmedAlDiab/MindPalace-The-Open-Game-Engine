//! Embedded and compiled-runner frame capture for `mp verify`.

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use mp_platform::FsAssetSource;
use mp_render_2d::{HeadlessRenderer, fit_viewport};
use mp_runtime::InputScript;
use mp_tools::png_ops::{PngImage, read_png};
use serde_json::Value;

use crate::{CliError, EXIT_TOOLCHAIN, absolute_path, project, upload_headless_assets};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayerMode {
    All,
    GameplayOnly,
    UiOnly,
}

impl LayerMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::GameplayOnly => "gameplay_only",
            Self::UiOnly => "ui_only",
        }
    }
}

pub(crate) struct CaptureRequest<'a> {
    pub scene_path: &'a Path,
    pub tick: u64,
    pub seed: u64,
    pub date: mp_runtime::calendar::UtcDate,
    pub input_path: Option<&'a Path>,
    pub script: Option<InputScript>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub layer_mode: LayerMode,
}

pub(crate) struct CapturedFrame {
    pub image: PngImage,
    pub state_hash: String,
    pub audio_hash: String,
    pub audio_peak: f32,
    pub audio_clipped: bool,
    pub non_background_pixels: u64,
    pub logs: Vec<String>,
}

pub(crate) fn capture_frame(req: &CaptureRequest<'_>) -> Result<CapturedFrame, CliError> {
    if let Some((root, package)) = project::compiled_runner(req.scene_path) {
        capture_compiled(&root, &package, req)
    } else {
        capture_embedded(req)
    }
}

fn clean_cli_path(path: &Path) -> String {
    let raw = path.display().to_string();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_owned()
}

fn capture_compiled(
    root: &Path,
    package: &str,
    req: &CaptureRequest<'_>,
) -> Result<CapturedFrame, CliError> {
    let run_dir = crate::headless_env::HeadlessRunDir::create()?;
    let temp_png = run_dir.path().join(format!("verify-t{}.png", req.tick));
    let mut cmd = Command::new("cargo");
    cmd.current_dir(root)
        .args(["run", "--quiet", "--package", package, "--", "snap"]);
    crate::toolchain_preflight::apply_cargo_cache_env(&mut cmd, root);
    run_dir.apply_env(&mut cmd);
    cmd.args([
        "--scene",
        &clean_cli_path(&absolute_path(req.scene_path)?),
        "--tick",
        &req.tick.to_string(),
        "--seed",
        &req.seed.to_string(),
        "--date",
        &format!("{:04}-{:02}-{:02}", req.date.0, req.date.1, req.date.2),
        "--out",
        &clean_cli_path(&temp_png),
        "--json",
        "--verbose",
    ]);
    if let Some(w) = req.width {
        cmd.args(["--width", &w.to_string()]);
    }
    if let Some(h) = req.height {
        cmd.args(["--height", &h.to_string()]);
    }
    if let Some(input) = req.input_path {
        cmd.args(["--input", &clean_cli_path(&absolute_path(input)?)]);
    }
    match req.layer_mode {
        LayerMode::All => {}
        LayerMode::GameplayOnly => {
            cmd.arg("--hide-ui");
        }
        LayerMode::UiOnly => {
            cmd.arg("--hide-gameplay");
        }
    }

    let output = cmd
        .output()
        .map_err(|e| CliError::toolchain(format!("could not launch cargo: {e}")))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut logs: Vec<String> = stderr
        .lines()
        .map(|l| l.trim().to_owned())
        .filter(|l| !l.is_empty())
        .collect();

    if !output.status.success() {
        let code = match output.status.code() {
            Some(c @ 0..=5) => c as u8,
            _ => EXIT_TOOLCHAIN,
        };
        let msg = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .or_else(|| stdout.lines().rev().find(|l| !l.trim().is_empty()))
            .unwrap_or("compiled runner snap failed")
            .trim()
            .to_owned();
        return Err(CliError {
            code,
            message: msg,
            report: None,
            json_emitted: false,
        });
    }

    let parsed: Value = serde_json::from_str(stdout.trim()).map_err(|e| {
        CliError::toolchain(format!("compiled runner did not emit valid JSON: {e}"))
    })?;
    let state_hash = parsed["state_hash"]
        .as_str()
        .ok_or_else(|| CliError::toolchain("compiled runner JSON missing state_hash"))?
        .to_owned();
    let non_bg = parsed["non_background_pixels"].as_u64().unwrap_or(0);
    if let Some(warnings) = parsed["ui"]["warnings"].as_array() {
        for w in warnings.iter().filter_map(Value::as_str) {
            logs.push(w.to_owned());
        }
    }
    let image =
        read_png(&temp_png).map_err(|e| CliError::asset(format!("runner PNG unreadable: {e}")))?;
    let frames =
        (req.tick.max(1) as usize).saturating_mul(mp_runtime::audio_trace::AUDIO_FRAMES_PER_TICK);
    let project_root = mp_platform::assets::project_root(req.scene_path);
    let fallback_bank = super::audio_bank::load_project_clip_bank(&project_root);
    let fallback_audio = mp_runtime::audio_trace::render_offline_hash(fallback_bank, &[], frames);
    let audio_hash = parsed["audio_hash"]
        .as_str()
        .map(str::to_owned)
        .unwrap_or(fallback_audio.audio_hash);
    let audio_peak = parsed["audio_peak"]
        .as_f64()
        .map(|v| v as f32)
        .unwrap_or(fallback_audio.audio_peak);
    let audio_clipped = parsed["audio_clipped"]
        .as_bool()
        .unwrap_or(fallback_audio.audio_clipped);
    Ok(CapturedFrame {
        image,
        state_hash,
        audio_hash,
        audio_peak,
        audio_clipped,
        non_background_pixels: non_bg,
        logs,
    })
}

fn capture_embedded(req: &CaptureRequest<'_>) -> Result<CapturedFrame, CliError> {
    let scene = project::load_scene(req.scene_path)?;
    let (canvas_w, canvas_h) = (scene.canvas.width.max(1), scene.canvas.height.max(1));
    let width = req.width.unwrap_or(canvas_w);
    let height = req.height.unwrap_or(canvas_h);

    let source: Arc<dyn mp_platform::AssetSource> = Arc::new(FsAssetSource::new(
        mp_platform::assets::project_root(req.scene_path),
    ));
    let project_root = mp_platform::assets::project_root(req.scene_path);
    let bank = super::audio_bank::load_project_clip_bank(&project_root);
    let mut app = mp_runtime::GameApp::from_scene_with_source(
        scene,
        req.seed,
        source,
        req.scene_path.to_path_buf(),
    )
    .map_err(|e| CliError::validation(e.to_string()))?;
    app.set_utc_date_override(Some(req.date));
    app.set_audio(mp_runtime::audio::AudioHandle::null(Arc::clone(&bank)));
    app.enable_audio_trace(true);
    let live_ui = if let Some(script) = req.script.clone() {
        Some(mp_runtime::replay::run_replay_with_ui(
            &mut app,
            Some(script),
            req.tick,
        ))
    } else if req.tick == 0 {
        app.prepare_initial_frame();
        None
    } else {
        app.run_ticks(req.tick);
        None
    };

    let mut renderer =
        HeadlessRenderer::new(width, height).map_err(|e| CliError::toolchain(e.to_string()))?;
    let _textures = upload_headless_assets(&app, &mut renderer)?;
    let viewport = Some(fit_viewport(
        width,
        height,
        canvas_w as f32 / canvas_h as f32,
    ));

    if req.layer_mode == LayerMode::UiOnly {
        renderer.render(
            app.clear_color(),
            &[],
            (canvas_w, canvas_h),
            app.camera_view(),
            viewport,
        );
    } else {
        renderer.render(
            app.clear_color(),
            &app.quads(),
            (canvas_w, canvas_h),
            app.camera_view(),
            viewport,
        );
    }

    let mut logs = Vec::new();
    app.emit_runtime_hook_logs_to(|msg| logs.push(msg.to_owned()));
    if req.layer_mode != LayerMode::GameplayOnly {
        let mut fallback_ui = None;
        let tree_ref = match &live_ui {
            Some(opt) => opt.as_ref(),
            None => {
                app.present_headless_ui(&mut fallback_ui);
                fallback_ui.as_ref()
            }
        };
        if let Some(tree) = tree_ref {
            let (theme, font) = mp_runtime::ui::ui_style_for(&app);
            let diagnostics = mp_runtime::ui::ui_diagnostics_for(
                tree,
                &theme,
                font,
                [canvas_w as f32, canvas_h as f32],
            );
            logs.extend(diagnostics.warnings);
            mp_runtime::ui::render_headless_ui(
                &mut renderer,
                tree,
                &theme,
                font,
                (canvas_w, canvas_h),
                app.camera_view(),
                viewport,
                app.safe_area(),
            );
        }
    }

    let rgba = renderer
        .read_rgba()
        .map_err(|e| CliError::toolchain(e.to_string()))?;
    let stats = mp_tools::pixel_stats_within(&rgba, app.background_srgb8(), 1);
    let snapshot = app.snapshot();
    let frames =
        (req.tick.max(1) as usize).saturating_mul(mp_runtime::audio_trace::AUDIO_FRAMES_PER_TICK);
    let commands: Vec<(u64, mp_runtime::audio_trace::AudioCommand)> =
        app.audio_trace().commands().copied().collect();
    let audio = mp_runtime::audio_trace::render_offline_hash(bank, &commands, frames);
    Ok(CapturedFrame {
        image: PngImage {
            width,
            height,
            rgba,
        },
        state_hash: snapshot.state_hash,
        audio_hash: audio.audio_hash,
        audio_peak: audio.audio_peak,
        audio_clipped: audio.audio_clipped,
        non_background_pixels: stats.non_background,
        logs,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn offline_audio_hash_reports_nonzero_peak_for_non_silent_clip() {
        let mut bank = mp_runtime::audio_trace::ClipBank::new();
        let samples: Box<[f32]> = vec![0.5_f32; 960].into_boxed_slice();
        let clip_id = bank.add_samples(samples).expect("add clip");
        let bank = bank.into_shared();
        let silent = mp_runtime::audio_trace::render_offline_hash(bank.clone(), &[], 1600);
        assert_eq!(silent.audio_peak, 0.0);

        let cmd = mp_runtime::audio_trace::AudioCommand::Play {
            clip: clip_id,
            gain: 1.0,
        };
        let active = mp_runtime::audio_trace::render_offline_hash(bank, &[(0, cmd)], 1600);
        assert!(
            active.audio_peak > 0.1,
            "expected nonzero peak, got {}",
            active.audio_peak
        );
    }
}
