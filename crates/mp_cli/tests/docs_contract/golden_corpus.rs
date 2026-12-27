//! Contract tests for the locked golden-image corpus.
//!
//! Reads the single shared constants (`CORPUS_DIR`, `CORPUS_COUNT`,
//! `CORPUS_ENTRIES`, `CORPUS_TOLERANCE_PCT`) from `mp_tools::golden_corpus`.
//! Live-renders every corpus scene in-process (`GameApp` + `HeadlessRenderer`)
//! and fails closed if any golden PNG drifts beyond `CORPUS_TOLERANCE_PCT`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use mp_platform::FsAssetSource;
use mp_render_2d::{HeadlessRenderer, fit_viewport};
use mp_tools::golden_corpus::{CORPUS_COUNT, CORPUS_DIR, CORPUS_ENTRIES, CORPUS_TOLERANCE_PCT};
use mp_tools::png_ops::{PngImage, diff_rgba, read_png};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn normalize_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    raw.strip_prefix("//?/").unwrap_or(&raw).to_owned()
}

fn resolve_scene_for_entry(name: &str, temp_root: &Path) -> PathBuf {
    let root = repo_root();
    let scaffold = |dir_name: &str, flag: &str, val: &str| -> PathBuf {
        let proj_dir = temp_root.join(dir_name);
        let _ = std::fs::remove_dir_all(&proj_dir);
        let out = Command::new(env!("CARGO_BIN_EXE_mp"))
            .args(["new", &normalize_path(&proj_dir), flag, val])
            .output()
            .expect("scaffold starter project with mp new");
        assert!(
            out.status.success(),
            "mp new {dir_name} {flag} {val} failed: {}",
            String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n")
        );
        proj_dir.join("scenes/main.scene.json")
    };
    match name {
        "m0_surface" => scaffold("m0_surface", "--template", "luau"),
        "m2_arcade" => root.join("examples/m2_arcade/scenes/game.scene.json"),
        "luau" => scaffold("luau", "--template", "luau"),
        "slice" => scaffold("slice", "--template", "slice"),
        "genre_arcade" => scaffold("genre_arcade", "--genre", "arcade"),
        "genre_puzzle" => scaffold("genre_puzzle", "--genre", "puzzle"),
        "genre_grid" => scaffold("genre_grid", "--genre", "grid"),
        "genre_card" => scaffold("genre_card", "--genre", "card"),
        other => panic!("unhandled corpus entry `{other}`"),
    }
}

fn render_scene_t0(scene_path: &Path, width: u32, height: u32) -> PngImage {
    let text = std::fs::read_to_string(scene_path)
        .unwrap_or_else(|e| panic!("read {}: {e}", normalize_path(scene_path)))
        .replace("\r\n", "\n");
    let scene: mp_schema::Scene = serde_json::from_str(&text)
        .unwrap_or_else(|e| panic!("parse {}: {e}", normalize_path(scene_path)));
    let (canvas_w, canvas_h) = (scene.canvas.width.max(1), scene.canvas.height.max(1));
    let root = mp_platform::assets::project_root(scene_path);
    let source: Arc<dyn mp_platform::AssetSource> = Arc::new(FsAssetSource::new(root));
    let mut app =
        mp_runtime::GameApp::from_scene_with_source(scene, 42, source, scene_path.to_path_buf())
            .unwrap_or_else(|e| panic!("build GameApp for {}: {e}", normalize_path(scene_path)));
    app.prepare_initial_frame();

    let mut renderer = HeadlessRenderer::new(width, height).expect("headless renderer init");
    let viewport = Some(fit_viewport(
        width,
        height,
        canvas_w as f32 / canvas_h as f32,
    ));
    renderer.render(
        app.clear_color(),
        &app.quads(),
        (canvas_w, canvas_h),
        app.camera_view(),
        viewport,
    );
    let mut fallback_ui = None;
    app.present_headless_ui(&mut fallback_ui);
    if let Some(tree) = fallback_ui.as_ref() {
        let (theme, font) = mp_runtime::ui::ui_style_for(&app);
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
    let rgba = renderer.read_rgba().expect("read headless rgba");
    PngImage {
        width,
        height,
        rgba,
    }
}

#[test]
fn golden_corpus_matches_shared_constant_and_contains_valid_pngs() {
    assert_eq!(CORPUS_ENTRIES.len(), CORPUS_COUNT);
    const { assert!(CORPUS_TOLERANCE_PCT > 0.0 && CORPUS_TOLERANCE_PCT <= 1.0) };

    let corpus_dir = repo_root().join(CORPUS_DIR);
    assert!(
        corpus_dir.is_dir(),
        "missing golden corpus directory: {}",
        normalize_path(&corpus_dir)
    );

    let temp_root =
        std::env::temp_dir().join(format!("mp-golden-corpus-live-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_root);
    std::fs::create_dir_all(&temp_root).expect("create temp corpus dir");

    let mut expected: BTreeSet<&str> = BTreeSet::new();
    let mut failures: Vec<String> = Vec::new();
    for entry in CORPUS_ENTRIES {
        assert!(
            expected.insert(entry.file),
            "duplicate corpus entry: {}",
            entry.file
        );
        let path = corpus_dir.join(entry.file);
        assert!(
            path.is_file(),
            "missing golden corpus PNG `{}` ({})",
            entry.name,
            normalize_path(&path)
        );
        let golden = read_png(&path)
            .unwrap_or_else(|e| panic!("invalid PNG {}: {e}", normalize_path(&path)));
        assert!(
            golden.width > 0 && golden.height > 0,
            "zero-size PNG: {}",
            normalize_path(&path)
        );
        let first = &golden.rgba[..4];
        let non_uniform = golden.rgba.as_chunks::<4>().0.iter().any(|px| px != first);
        assert!(
            non_uniform,
            "golden corpus PNG appears completely blank/uniform: {}",
            normalize_path(&path)
        );

        let scene_path = resolve_scene_for_entry(entry.name, &temp_root);
        let (diff_pct, changed_pixels) = if entry.name == "m2_arcade" {
            let out = Command::new(env!("CARGO_BIN_EXE_mp"))
                .args([
                    "verify",
                    &normalize_path(&scene_path),
                    "--tick",
                    "0",
                    "--golden",
                    &normalize_path(&path),
                    "--width",
                    &golden.width.to_string(),
                    "--height",
                    &golden.height.to_string(),
                    "--tolerance",
                    &CORPUS_TOLERANCE_PCT.to_string(),
                    "--json",
                ])
                .output()
                .expect("run mp verify for m2_arcade corpus");
            let parsed: serde_json::Value =
                serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
                    panic!(
                        "mp verify JSON parse failed for m2_arcade ({e})\nstatus={:?}\nstdout={}\nstderr={}",
                        out.status.code(),
                        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
                        String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n"),
                    )
                });
            assert!(
                out.status.success() && parsed["ok"] == true,
                "mp verify failed for m2_arcade (status={:?}):\nstdout={}\nstderr={}",
                out.status.code(),
                String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
                String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n"),
            );
            (
                parsed["diff_pct"].as_f64().unwrap_or(100.0),
                parsed["changed_pixels"].as_u64().unwrap_or(u64::MAX),
            )
        } else {
            let actual = render_scene_t0(&scene_path, golden.width, golden.height);
            let diff = diff_rgba(&actual, &golden, 1).expect("diff rgba");
            (diff.changed_pct, diff.changed_pixels)
        };
        eprintln!(
            "corpus `{}`: diff={:.4}% ({} changed px)",
            entry.name, diff_pct, changed_pixels
        );
        if diff_pct > CORPUS_TOLERANCE_PCT {
            failures.push(format!(
                "`{}`: {:.4}% > {:.4}% ({} changed px)",
                entry.name, diff_pct, CORPUS_TOLERANCE_PCT, changed_pixels
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "golden corpus drift:\n{}",
        failures.join("\n")
    );

    let _ = std::fs::remove_dir_all(&temp_root);

    let mut actual_files: BTreeSet<String> = BTreeSet::new();
    for entry in std::fs::read_dir(&corpus_dir).expect("read corpus dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) == Some("png") {
            actual_files.insert(
                path.file_name()
                    .and_then(|n| n.to_str())
                    .expect("utf8 png name")
                    .to_owned(),
            );
        }
    }
    let expected_owned: BTreeSet<String> = expected.into_iter().map(str::to_owned).collect();
    assert_eq!(
        actual_files, expected_owned,
        "corpus PNG set must match CORPUS_ENTRIES exactly"
    );
}
