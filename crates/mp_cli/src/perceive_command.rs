//! `mp perceive`: compact, KV-cache-stable semantic scene perception (`<= 32,768 B`).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use mp_platform::FsAssetSource;
use mp_tools::perceive::{
    Affordance, MAX_PERCEIVE_JSON_BYTES, PerceiveInput, PerceivedEntity, build_perceive_json,
};
use mp_tools::snap_perception::build_dom;
use serde_json::{Value, json};

use crate::{
    CliError, EXIT_TOOLCHAIN, absolute_path, manifest, print_json_with, project, sim_date,
};

pub(crate) struct PerceiveOptions {
    pub path: PathBuf,
    pub tick: u64,
    pub seed: Option<u64>,
    pub input: Option<PathBuf>,
    pub date: Option<String>,
    pub json: bool,
    pub verbose: bool,
}

pub(crate) fn run(opts: PerceiveOptions) -> Result<u8, CliError> {
    if opts.tick > mp_runtime::MAX_SIM_TICKS {
        return Err(CliError::validation(format!(
            "--tick {} exceeds maximum of {} ticks",
            opts.tick,
            mp_runtime::MAX_SIM_TICKS
        )));
    }
    let scene_path = project::resolve_scene(&opts.path)?;
    let root = mp_platform::assets::project_root(&scene_path);
    let settings = manifest::Manifest::for_input(&scene_path)?;
    let seed = mp_tools::launch_defaults::effective_seed(opts.seed, settings.sim.as_ref());
    let script = opts
        .input
        .as_deref()
        .map(crate::diagnostic::read_input_script)
        .transpose()?;
    let date = sim_date(
        opts.date.as_deref(),
        script.as_ref().and_then(|s| s.date.as_deref()),
        settings
            .sim
            .as_ref()
            .and_then(|s| s.default_date.as_deref()),
    )?;
    let scene_display = display_rel(&root, &scene_path);

    let report = if let Some((pkg_root, package)) = project::compiled_runner(&scene_path) {
        run_compiled(
            &pkg_root,
            &package,
            &scene_path,
            &scene_display,
            seed,
            &opts,
            date,
        )?
    } else {
        run_embedded(&scene_path, &scene_display, seed, date, script, opts.tick)?
    };

    if opts.json {
        print_json_with(&report, opts.verbose);
    } else {
        let ent_count = report["entities"].as_array().map_or(0, Vec::len);
        let rel_count = report["relations"].as_array().map_or(0, Vec::len);
        println!(
            "perceive ok: {scene_display} (tick={}, entities={ent_count}, relations={rel_count})",
            opts.tick
        );
    }
    Ok(0)
}

fn run_compiled(
    root: &Path,
    package: &str,
    scene_path: &Path,
    scene_display: &str,
    seed: u64,
    opts: &PerceiveOptions,
    date: mp_runtime::calendar::UtcDate,
) -> Result<Value, CliError> {
    let run_dir = crate::headless_env::HeadlessRunDir::create()?;
    let mut cmd = Command::new("cargo");
    cmd.current_dir(root)
        .args(["run", "--quiet", "--package", package, "--", "snap"]);
    crate::toolchain_preflight::apply_cargo_cache_env(&mut cmd, root);
    run_dir.apply_env(&mut cmd);
    cmd.args([
        "--scene",
        &absolute_path(scene_path)?.display().to_string(),
        "--tick",
        &opts.tick.to_string(),
        "--seed",
        &seed.to_string(),
        "--date",
        &format!("{:04}-{:02}-{:02}", date.0, date.1, date.2),
        "--dom",
        "--json",
    ]);
    if let Some(input) = opts.input.as_deref() {
        cmd.args(["--input", &absolute_path(input)?.display().to_string()]);
    }
    let output = cmd
        .output()
        .map_err(|e| CliError::toolchain(format!("could not launch cargo: {e}")))?;
    if !output.status.success() {
        let code = match output.status.code() {
            Some(c @ 0..=5) => c as u8,
            _ => EXIT_TOOLCHAIN,
        };
        let stderr = String::from_utf8_lossy(&output.stderr);
        let msg = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("compiled runner perceive failed")
            .trim()
            .to_owned();
        return Err(CliError {
            code,
            message: msg,
            report: None,
            json_emitted: false,
        });
    }
    let parsed: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| CliError::toolchain(format!("compiled runner emitted invalid JSON: {e}")))?;
    let canvas_arr = parsed["canvas"].as_array();
    let canvas = [
        canvas_arr
            .and_then(|a| a.first())
            .and_then(Value::as_u64)
            .unwrap_or(1080) as u32,
        canvas_arr
            .and_then(|a| a.get(1))
            .and_then(Value::as_u64)
            .unwrap_or(2400) as u32,
    ];
    let mut entities = Vec::new();
    let mut affordances = Vec::new();
    let mut ui_tree = Vec::new();
    if let Some(nodes) = parsed["dom"].as_array() {
        for (idx, node) in nodes.iter().enumerate() {
            let name = node["name"].as_str().unwrap_or("unnamed").to_owned();
            let rect = node["rect"].as_array();
            let bounds = [
                rect.and_then(|r| r.first())
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0) as f32,
                rect.and_then(|r| r.get(1))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0) as f32,
                rect.and_then(|r| r.get(2))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0) as f32,
                rect.and_then(|r| r.get(3))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0) as f32,
            ];
            let visible = node["visible"].as_bool().unwrap_or(true);
            let kind = node["kind"]
                .as_str()
                .or_else(|| node["category"].as_str())
                .unwrap_or("entity");
            if kind == "ui" {
                ui_tree.push(node.clone());
                affordances.push(Affordance {
                    target: name.clone(),
                    kind: "ui".to_owned(),
                    action: "tap".to_owned(),
                    bounds,
                });
            }
            entities.push(PerceivedEntity {
                id: idx as u64 + 1,
                name,
                bounds,
                visible,
                occluded_by: Vec::new(),
            });
        }
    }
    compute_occluded_by(&mut entities);
    let out = build_perceive_json(PerceiveInput {
        scene: scene_display.to_owned(),
        tick: opts.tick,
        seed,
        canvas,
        entities,
        affordances,
        ui_tree,
        audio_cues: Vec::new(),
        physics_contacts: Vec::new(),
    });
    debug_assert!(serde_json::to_vec(&out).unwrap_or_default().len() <= MAX_PERCEIVE_JSON_BYTES);
    Ok(out)
}

fn run_embedded(
    scene_path: &Path,
    scene_display: &str,
    seed: u64,
    date: mp_runtime::calendar::UtcDate,
    script: Option<mp_runtime::InputScript>,
    tick: u64,
) -> Result<Value, CliError> {
    let scene = project::load_scene(scene_path)?;
    let canvas = (scene.canvas.width.max(1), scene.canvas.height.max(1));
    let source: Arc<dyn mp_platform::AssetSource> = Arc::new(FsAssetSource::new(
        mp_platform::assets::project_root(scene_path),
    ));
    let mut app =
        mp_runtime::GameApp::from_scene_with_source(scene, seed, source, scene_path.to_path_buf())
            .map_err(|e| CliError::validation(e.to_string()))?;
    app.set_utc_date_override(Some(date));
    app.enable_audio_trace(true);
    if let Some(script) = script {
        let _ = mp_runtime::replay::run_replay_with_ui(&mut app, Some(script), tick);
    } else if tick == 0 {
        app.prepare_initial_frame();
    } else {
        app.run_ticks(tick);
    }

    let boxes = crate::snap_query::collect_spatial_boxes(&app, canvas);
    let dom = build_dom(&boxes);
    let mut entities = Vec::new();
    let mut affordances = Vec::new();
    let mut ui_tree = Vec::new();
    for (idx, node) in dom.iter().enumerate() {
        let bounds = node.rect;
        if node.kind == "ui" {
            ui_tree.push(json!({
                "name": node.name,
                "rect": bounds,
                "visible": node.visible,
                "kind": node.kind,
            }));
            affordances.push(Affordance {
                target: node.name.clone(),
                kind: "ui".to_owned(),
                action: "tap".to_owned(),
                bounds,
            });
        }
        entities.push(PerceivedEntity {
            id: idx as u64 + 1,
            name: node.name.clone(),
            bounds,
            visible: node.visible,
            occluded_by: Vec::new(),
        });
    }
    compute_occluded_by(&mut entities);
    let audio_cues = app
        .audio_trace()
        .iter()
        .map(|ev| mp_tools::perceive::PerceivedAudioCue {
            tick: ev.tick,
            clip_id: ev.clip_id,
            gain: ev.gain,
            pitch: ev.pitch,
            looping: ev.looping,
        })
        .collect();
    let out = build_perceive_json(PerceiveInput {
        scene: scene_display.to_owned(),
        tick: app.tick(),
        seed,
        canvas: [canvas.0, canvas.1],
        entities,
        affordances,
        ui_tree,
        audio_cues,
        physics_contacts: Vec::new(),
    });
    debug_assert!(serde_json::to_vec(&out).unwrap_or_default().len() <= MAX_PERCEIVE_JSON_BYTES);
    Ok(out)
}

fn overlap_area(a: [f32; 4], b: [f32; 4]) -> f32 {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = (a[0] + a[2]).min(b[0] + b[2]);
    let y1 = (a[1] + a[3]).min(b[1] + b[3]);
    (x1 - x0).max(0.0) * (y1 - y0).max(0.0)
}

fn compute_occluded_by(entities: &mut [PerceivedEntity]) {
    let snapshot: Vec<(String, [f32; 4], bool)> = entities
        .iter()
        .map(|e| (e.name.clone(), e.bounds, e.visible))
        .collect();
    for i in 0..entities.len() {
        let (_, a, vis_a) = &snapshot[i];
        let area_a = a[2].max(0.0) * a[3].max(0.0);
        if !*vis_a || area_a <= 0.0 {
            continue;
        }
        let mut occluders = Vec::new();
        for (name_b, b, vis_b) in snapshot.iter().skip(i + 1) {
            if !*vis_b {
                continue;
            }
            if overlap_area(*a, *b) / area_a >= 0.5 {
                occluders.push(name_b.clone());
            }
        }
        occluders.sort();
        occluders.dedup();
        entities[i].occluded_by = occluders;
    }
}

fn display_rel(root: &Path, path: &Path) -> String {
    let shown = path.strip_prefix(root).unwrap_or(path);
    let raw = shown.to_string_lossy().replace('\\', "/");
    raw.strip_prefix("//?/").unwrap_or(&raw).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_occluded_by_detects_later_overlapping_entity() {
        let mut entities = vec![
            PerceivedEntity {
                id: 1,
                name: "back".to_owned(),
                bounds: [0.0, 0.0, 100.0, 100.0],
                visible: true,
                occluded_by: Vec::new(),
            },
            PerceivedEntity {
                id: 2,
                name: "front".to_owned(),
                bounds: [10.0, 10.0, 100.0, 100.0],
                visible: true,
                occluded_by: Vec::new(),
            },
        ];
        compute_occluded_by(&mut entities);
        assert_eq!(entities[0].occluded_by, vec!["front".to_owned()]);
        assert!(entities[1].occluded_by.is_empty());
    }
}
