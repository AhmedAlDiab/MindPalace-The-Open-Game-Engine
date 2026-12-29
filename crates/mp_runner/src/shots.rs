//! Batch store screenshot runner for compiled games (`<runner> snap --shots`).

use std::path::{Path, PathBuf};

use mp_render_2d::HeadlessRenderer;
use mp_runtime::GamePlugin;
use mp_runtime::replay::run_replay_with_ui;
use mp_tools::shots::load_shots_spec;
use serde_json::{Value, json};

use crate::host::render::{LayerMode, new_stage, render_frame};
use crate::host::{
    Args, EXIT_VALIDATION, RunnerError, SIM_DEFAULT_DATE, create_output_parent,
    load_app_with_plugin, load_scene, print_json_capped, read_input_script,
};

fn project_root_for_spec(spec_path: &Path, scene_hint: Option<&Path>) -> PathBuf {
    if let Some(hint) = scene_hint {
        return if hint.is_dir() {
            hint.to_path_buf()
        } else {
            mp_platform::assets::project_root(hint)
        };
    }
    let abs = if spec_path.is_absolute() {
        spec_path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(spec_path)
    };
    let mut cursor = abs.parent();
    while let Some(dir) = cursor {
        if dir.join("mindpalace.toml").is_file() || dir.join("Cargo.toml").is_file() {
            return dir.to_path_buf();
        }
        cursor = dir.parent();
    }
    if let Ok(cwd) = std::env::current_dir()
        && cwd.join("mindpalace.toml").is_file()
    {
        return cwd;
    }
    abs.parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub(crate) fn run_shots<G: GamePlugin + Default>(
    args: &Args,
    spec_path: &Path,
) -> Result<(), RunnerError> {
    let root = project_root_for_spec(spec_path, args.value("--scene").map(Path::new));
    let shots = load_shots_spec(spec_path, &root).map_err(RunnerError::validation)?;
    let cli_seed = match args.value("--seed") {
        Some(v) => Some(
            v.parse::<u64>()
                .map_err(|_| RunnerError::validation(format!("invalid --seed `{v}`")))?,
        ),
        None => None,
    };
    let cli_date = args.value("--date");

    let mut renderer: Option<(u32, u32, HeadlessRenderer)> = None;
    let mut stage: Option<Box<dyn mp_runtime::RenderStage>> = None;
    let mut stage_scene = None;
    let plugin = G::default();
    let mut entries = Vec::with_capacity(shots.len());
    let mut any_blank = false;

    for shot in &shots {
        let defaults = mp_tools::launch_defaults::LaunchDefaults::load(&shot.scene)
            .map_err(RunnerError::validation)?;
        let seed = cli_seed.or(shot.seed).unwrap_or_else(|| {
            mp_tools::launch_defaults::effective_seed(None, defaults.sim.as_ref())
        });
        let script = shot
            .input
            .as_deref()
            .map(|p| read_input_script(&p.display().to_string()))
            .transpose()?;
        let date_str = cli_date
            .or(shot.date.as_deref())
            .or_else(|| script.as_ref().and_then(|s| s.date.as_deref()))
            .or_else(|| {
                defaults
                    .sim
                    .as_ref()
                    .and_then(|s| s.default_date.as_deref())
            });
        let date = match date_str {
            Some(text) => mp_runtime::calendar::parse_utc_date(text).ok_or_else(|| {
                RunnerError::validation(format!("invalid date {text}: expected YYYY-MM-DD"))
            })?,
            None => SIM_DEFAULT_DATE,
        };

        let scene = load_scene(&shot.scene)?;
        let mut app = load_app_with_plugin(shot.scene.clone(), scene, seed, &plugin)?;
        app.set_utc_date_override(Some(date));
        if let Some(insets) = shot.safe_area {
            app.set_safe_area(mp_platform::SafeAreaInsets {
                left: insets[0].round().max(0.0) as u32,
                top: insets[1].round().max(0.0) as u32,
                right: insets[2].round().max(0.0) as u32,
                bottom: insets[3].round().max(0.0) as u32,
            });
        }
        let ui = run_replay_with_ui(&mut app, script, shot.tick);
        let (canvas_w, canvas_h) = app.canvas_size();
        let shot_w = shot.width.unwrap_or(canvas_w);
        let shot_h = shot.height.unwrap_or(canvas_h);

        let needs_new = !matches!(renderer, Some((w, h, _)) if w == shot_w && h == shot_h);
        if needs_new {
            let created = HeadlessRenderer::new(shot_w, shot_h)
                .map_err(|e| RunnerError::toolchain(e.to_string()))?;
            renderer = Some((shot_w, shot_h, created));
        }
        let (_, _, r) = renderer.as_mut().expect("renderer initialized");
        if needs_new || stage_scene != Some(shot.scene.as_path()) {
            stage = new_stage(&plugin, r);
            stage_scene = Some(shot.scene.as_path());
        }
        let layer_mode = if shot.hide_ui {
            LayerMode::GameplayOnly
        } else {
            LayerMode::All
        };
        let (rgba, ui_diag) = render_frame(
            &mut app,
            args,
            r,
            &mut stage,
            (shot_w, shot_h),
            layer_mode,
            |_| ui,
        )?;
        let stats = mp_tools::pixel_stats_within(&rgba, app.background_srgb8(), 1);
        create_output_parent(&shot.out_path)?;
        mp_tools::write_png(&shot.out_path, shot_w, shot_h, &rgba).map_err(|e| {
            RunnerError::asset(format!("could not write {}: {e}", shot.out_path.display()))
        })?;
        let blank = stats.non_background == 0;
        if blank {
            any_blank = true;
        }
        let snapshot = app.snapshot();
        let mut entry = json!({
            "name": shot.name,
            "scene": shot.scene.display().to_string(),
            "out": shot.out_path.display().to_string(),
            "width": shot_w,
            "height": shot_h,
            "tick": shot.tick,
            "hide_ui": shot.hide_ui,
            "non_background_pixels": stats.non_background,
            "distinct_colours": stats.distinct_colours,
            "blank": blank,
            "state_hash": snapshot.state_hash,
        });
        if let Some(diag) = &ui_diag {
            entry["ui"] = if args.flag("--verbose") {
                serde_json::to_value(diag).expect("ui diagnostics serialise")
            } else {
                serde_json::to_value(diag.summary()).expect("ui summary serialises")
            };
        }
        entries.push(entry);
    }

    emit_shots_report(args, spec_path, entries, !any_blank, print_json_capped);
    if any_blank {
        return Err(RunnerError::validation("one or more shots rendered blank"));
    }
    Ok(())
}

fn emit_shots_report(
    args: &Args,
    spec_path: &Path,
    entries: Vec<Value>,
    ok: bool,
    emit: impl FnOnce(&Value, bool),
) {
    if args.flag("--json") {
        let mut envelope = json!({
            "ok": ok,
            "spec": spec_path.display().to_string(),
            "count": entries.len(),
            "shots": entries,
        });
        if !ok {
            envelope["exit_code"] = json!(EXIT_VALIDATION);
            envelope["error"] = json!("one or more shots rendered blank");
        }
        emit(&envelope, args.flag("--verbose"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::serialize_json_capped;
    use mp_runtime::json_budget::STDOUT_JSON_CAP_BYTES;

    #[test]
    fn oversized_shots_report_is_capped_unless_verbose() {
        let spec = "shots.json";
        let entries: Vec<_> = (0..160)
            .map(|index| {
                json!({
                    "name": format!("frame_{index:03}"),
                    "scene": "scenes/main.scene.json",
                    "out": format!("shots/frame_{index:03}.png"),
                    "width": 64,
                    "height": 64,
                    "tick": index,
                    "hide_ui": false,
                    "non_background_pixels": 256,
                    "distinct_colours": 2,
                    "blank": false,
                    "state_hash": "ed1947465865795a",
                })
            })
            .collect();
        let serialize_report = |raw: &[String]| {
            let args = Args::parse("snap", raw).unwrap();
            let mut output = None;
            emit_shots_report(
                &args,
                Path::new(spec),
                entries.clone(),
                true,
                |value, verbose| output = Some(serialize_json_capped(value, verbose)),
            );
            output.expect("expected a shots JSON report")
        };

        let mut raw = ["--shots", spec, "--json"].map(str::to_owned).to_vec();
        let capped_text = serialize_report(&raw);
        raw.push("--verbose".to_owned());
        let full_text = serialize_report(&raw);

        assert!(capped_text.len() <= STDOUT_JSON_CAP_BYTES);
        let capped: Value = serde_json::from_str(&capped_text).unwrap();
        assert_eq!(capped["ok"], json!(true));
        assert_eq!(capped["spec"], json!(spec));
        assert_eq!(capped["count"], json!(entries.len()));
        assert_eq!(capped["payload_truncated"], json!(true));
        assert!(capped["omitted_bytes"].as_u64().unwrap() > 0);
        assert!(capped.get("shots").is_none());

        assert!(full_text.len() > STDOUT_JSON_CAP_BYTES);
        let full: Value = serde_json::from_str(&full_text).unwrap();
        assert_eq!(
            full,
            json!({"ok": true, "spec": spec, "count": entries.len(), "shots": entries})
        );
    }
}
