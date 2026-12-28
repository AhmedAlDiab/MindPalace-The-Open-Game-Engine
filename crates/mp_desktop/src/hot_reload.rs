//! Scene and shader hot reload for the desktop preview.
//!
//! Editors on Windows usually save atomically: they write a temporary file and
//! rename it over the target. Watching the target *file* therefore stops
//! receiving events after the first save, so this watcher observes the parent
//! directories instead and matches the resulting paths itself.
//!
//! `notify` can report `\\?\C:\...` from one API and `C:\...` from another.
//! [`normalize_path`] strips the extended-length prefix and normalises
//! separators/case before comparison.
//!
//! Reloads are debounced for 75 ms of quiet and retried once after a short
//! delay, which is enough to survive the brief sharing violation Windows
//! reports while an editor is still closing the file.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use mp_schema::{Scene, ValidationReport, validate_scene};
use notify::{EventKind, RecursiveMode, Watcher};

/// How long the watched paths must stay quiet before a reload is attempted.
const DEBOUNCE: Duration = Duration::from_millis(75);
/// One retry delay for a file that is still being written/closed.
const RETRY_DELAY: Duration = Duration::from_millis(25);

/// A completed reload attempt.
#[derive(Debug)]
pub enum ReloadEvent {
    /// A scene parsed and validated successfully.
    Scene { path: PathBuf, scene: Box<Scene> },
    /// A shader file was read successfully.
    Shader { path: PathBuf, source: String },
    /// A baked raw texture or JSON metadata file changed.
    Asset { path: PathBuf },
    /// A `.luau` script file was read successfully for mid-play hot reload.
    Script { path: PathBuf, source: String },
    /// A watched file changed but could not be used; keep the previous state.
    Error { path: PathBuf, message: String },
}

/// Watches the scene and optional shader parents for the whole preview.
pub struct HotReload {
    _watcher: notify::RecommendedWatcher,
    events: Receiver<PathBuf>,
    scene_path: PathBuf,
    shader_path: Option<PathBuf>,
    asset_dirs: Vec<PathBuf>,
    shader_dirs: Vec<PathBuf>,
    script_dirs: Vec<PathBuf>,
    dirty: BTreeSet<PathBuf>,
    last_change: Option<Instant>,
}

impl HotReload {
    /// Start watching `scene_path` and, when present, `shader_path`.
    ///
    /// `wake` is invoked from the `notify` thread so the winit loop can
    /// `request_redraw()` immediately even while the window is unfocused.
    pub fn new(
        scene_path: &Path,
        shader_path: Option<&Path>,
        asset_dirs: &[PathBuf],
        shader_dirs: &[PathBuf],
        script_dirs: &[PathBuf],
        wake: impl Fn() + Send + 'static,
    ) -> notify::Result<Self> {
        let scene_path = canonical_target(scene_path);
        let shader_path = shader_path.map(canonical_target);
        let asset_dirs: Vec<PathBuf> = asset_dirs
            .iter()
            .map(|path| canonical_target(path))
            .collect();
        let shader_dirs: Vec<PathBuf> = shader_dirs
            .iter()
            .map(|path| canonical_target(path))
            .collect();
        let script_dirs: Vec<PathBuf> = script_dirs
            .iter()
            .map(|path| canonical_target(path))
            .collect();

        let (sender, events) = channel();
        let mut watcher =
            notify::recommended_watcher(move |event: Result<notify::Event, notify::Error>| {
                let Ok(event) = event else {
                    return;
                };
                if !matches!(
                    event.kind,
                    EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
                ) {
                    return;
                }
                for path in event.paths {
                    let _ = sender.send(path);
                }
                wake();
            })?;

        // Capture the mandatory root straight from the scene path before the
        // set exists. Deriving it from `parents.iter().next()` is wrong:
        // `assets/` sorts before `scenes/`, so a failed watch on the scene
        // directory would be ignored.
        let scene_parent = scene_path.parent().map(Path::to_path_buf);
        let mut parents = BTreeSet::new();
        if let Some(parent) = &scene_parent {
            parents.insert(parent.clone());
        }
        if let Some(parent) = shader_path.as_ref().and_then(|path| path.parent()) {
            parents.insert(parent.to_path_buf());
        }
        for directory in asset_dirs
            .iter()
            .chain(shader_dirs.iter())
            .chain(script_dirs.iter())
        {
            if directory.is_dir() {
                parents.insert(directory.clone());
            }
        }

        for parent in parents {
            let mode = if asset_dirs.contains(&parent)
                || shader_dirs.contains(&parent)
                || script_dirs.contains(&parent)
            {
                RecursiveMode::Recursive
            } else {
                RecursiveMode::NonRecursive
            };
            if let Err(error) = watcher.watch(&parent, mode) {
                // The scene directory is mandatory; a shader directory is a
                // best-effort extra so a bad `--shader` path cannot disable
                // scene hot reload.
                if Some(&parent) == scene_parent.as_ref() {
                    return Err(error);
                }
                eprintln!(
                    "[hot-reload] shader directory {} not watched: {error}",
                    parent.display()
                );
            }
        }

        Ok(Self {
            _watcher: watcher,
            events,
            scene_path,
            shader_path,
            asset_dirs,
            shader_dirs,
            script_dirs,
            dirty: BTreeSet::new(),
            last_change: None,
        })
    }

    /// Drain filesystem events and, once they have been quiet for [`DEBOUNCE`],
    /// return every completed reload attempt.
    pub fn poll(&mut self, now: Instant) -> Vec<ReloadEvent> {
        while let Ok(path) = self.events.try_recv() {
            if self.matches(&path) {
                self.dirty.insert(path);
                self.last_change = Some(now);
            }
        }

        let Some(last_change) = self.last_change else {
            return Vec::new();
        };
        if now.saturating_duration_since(last_change) < DEBOUNCE {
            return Vec::new();
        }

        self.last_change = None;
        let paths = std::mem::take(&mut self.dirty);
        paths
            .into_iter()
            .filter_map(|path| self.load(&path))
            .collect()
    }

    fn matches(&self, path: &Path) -> bool {
        if same_file(path, &self.scene_path)
            || self
                .shader_path
                .as_ref()
                .is_some_and(|shader| same_file(path, shader))
        {
            return true;
        }
        if self.shader_dirs.iter().any(|dir| in_directory(path, dir)) {
            return path.extension().is_some_and(|ext| ext == "wgsl");
        }
        if self.script_dirs.iter().any(|dir| in_directory(path, dir)) {
            return path.extension().is_some_and(|ext| ext == "luau");
        }
        if self.asset_dirs.iter().any(|dir| in_directory(path, dir)) {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            return name.ends_with(".rgba")
                || name.ends_with(".atlas.json")
                || name.ends_with(".msdf.json");
        }
        false
    }

    fn load(&self, path: &Path) -> Option<ReloadEvent> {
        if same_file(path, &self.scene_path) {
            return Some(scene_event(path));
        }
        if self
            .shader_path
            .as_ref()
            .is_some_and(|shader| same_file(path, shader))
            || self.shader_dirs.iter().any(|dir| in_directory(path, dir))
        {
            return Some(shader_event(path));
        }
        if self.script_dirs.iter().any(|dir| in_directory(path, dir)) {
            return Some(script_event(path));
        }
        if self.asset_dirs.iter().any(|dir| in_directory(path, dir)) {
            return Some(ReloadEvent::Asset {
                path: path.to_path_buf(),
            });
        }
        None
    }
}

fn scene_event(path: &Path) -> ReloadEvent {
    match read_text_retry(path) {
        Ok(text) => match validate_scene(&path.display().to_string(), &text) {
            Ok(scene) => ReloadEvent::Scene {
                path: path.to_path_buf(),
                scene: Box::new(scene),
            },
            Err(report) => ReloadEvent::Error {
                path: path.to_path_buf(),
                message: describe_validation(&report),
            },
        },
        Err(message) => ReloadEvent::Error {
            path: path.to_path_buf(),
            message,
        },
    }
}

fn shader_event(path: &Path) -> ReloadEvent {
    match read_text_retry(path) {
        Ok(source) => ReloadEvent::Shader {
            path: path.to_path_buf(),
            source,
        },
        Err(message) => ReloadEvent::Error {
            path: path.to_path_buf(),
            message,
        },
    }
}

fn script_event(path: &Path) -> ReloadEvent {
    match read_text_retry(path) {
        Ok(source) => ReloadEvent::Script {
            path: path.to_path_buf(),
            source,
        },
        Err(message) => ReloadEvent::Error {
            path: path.to_path_buf(),
            message,
        },
    }
}

fn describe_validation(report: &ValidationReport) -> String {
    let Some(first) = report.errors.first() else {
        return "invalid scene".to_owned();
    };
    let extra = report.errors.len().saturating_sub(1);
    if extra == 0 {
        format!("{} at {}", first.message, first.path)
    } else {
        format!("{} at {} (+{extra} more)", first.message, first.path)
    }
}

/// Read a file, retrying once after a short pause so a save that is still
/// releasing the file does not fail the reload.
fn read_text_retry(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(first) => {
            std::thread::sleep(RETRY_DELAY);
            std::fs::read_to_string(path).map_err(|second| {
                format!("could not read file after retry: {second} (first error: {first})")
            })
        }
    }
}

fn canonical_target(path: &Path) -> PathBuf {
    if let Ok(canonical) = path.canonicalize() {
        return canonical;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name())
        && let Ok(parent) = parent.canonicalize()
    {
        return parent.join(name);
    }
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

/// Compare paths after removing Windows' `\\?\` prefix, unifying separators
/// and folding case.
pub(crate) fn normalize_path(path: &Path) -> String {
    let mut text = path.to_string_lossy().replace('\\', "/");
    if let Some(rest) = text.strip_prefix("//?/UNC/") {
        text = format!("//{rest}");
    } else if let Some(rest) = text.strip_prefix("//?/") {
        text = rest.to_owned();
    }
    text.trim_end_matches('/').to_ascii_lowercase()
}

fn same_file(a: &Path, b: &Path) -> bool {
    normalize_path(a) == normalize_path(b)
}

fn in_directory(path: &Path, directory: &Path) -> bool {
    let path = normalize_path(path);
    let directory = normalize_path(directory);
    path.strip_prefix(&directory)
        .is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mp_core::Color;
    use mp_runtime::GameApp;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(tag: &str) -> PathBuf {
        let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "mp-hot-reload-{tag}-{}-{counter}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn scene_json(fill: &str) -> String {
        format!(
            r#"{{
  "version": 1,
  "name": "hot",
  "canvas": {{ "width": 100, "height": 100 }},
  "root_entities": [
    {{
      "id": 1,
      "name": "player",
      "components": {{
        "Transform": {{ "x": 50.0, "y": 50.0 }},
        "ShapeSdf": {{
          "shape": "rounded_rect",
          "size": [40.0, 40.0],
          "corner_radius": 8.0,
          "fill": [{fill}],
          "border": [1.0, 1.0, 1.0, 1.0],
          "border_width": 0.0
        }}
      }}
    }}
  ]
}}"#
        )
    }

    fn load_app(path: &Path, seed: u64) -> GameApp {
        let text = std::fs::read_to_string(path).unwrap();
        let scene = validate_scene(&path.display().to_string(), &text).unwrap();
        GameApp::from_scene(scene, seed).unwrap()
    }

    #[test]
    fn windows_prefix_and_case_are_normalized() {
        assert_eq!(
            normalize_path(Path::new(r"\\?\C:\Games\Scenes\Main.Scene.json")),
            "c:/games/scenes/main.scene.json"
        );
        assert_eq!(
            normalize_path(Path::new(r"C:\Games\Scenes\Main.Scene.json")),
            "c:/games/scenes/main.scene.json"
        );
        assert_eq!(
            normalize_path(Path::new(r"\\?\UNC\server\share\scene.json")),
            "//server/share/scene.json"
        );
    }

    #[test]
    fn invalid_scene_returns_an_error_and_does_not_panic() {
        let dir = temp_dir("invalid");
        let path = dir.join("main.scene.json");
        std::fs::write(&path, r#"{ "version": 1, "typo": true }"#).unwrap();

        match scene_event(&path) {
            ReloadEvent::Error { message, .. } => {
                assert!(!message.is_empty(), "error message must be readable");
            }
            other => panic!("expected an error, got {other:?}"),
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn scene_directory_stays_mandatory_even_when_assets_sort_first() {
        let dir = temp_dir("scene-root");
        let assets = dir.join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        let scenes = dir.join("scenes-missing");
        let path = scenes.join("main.scene.json");
        assert!(assets < scenes, "assets must sort before the scene dir");
        // The scene directory is mandatory: a failed watch there returns an
        // error even though a valid `assets/` is in the same parent set.
        assert!(HotReload::new(&path, None, &[assets], &[], &[], || {}).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn watcher_edits_reach_rendered_quad_colours() {
        let dir = temp_dir("scene");
        let scenes = dir.join("scenes");
        std::fs::create_dir_all(&scenes).unwrap();
        let path = scenes.join("main.scene.json");
        std::fs::write(&path, scene_json("0.9, 0.1, 0.1, 1.0")).unwrap();

        let mut app = load_app(&path, 1);
        let old_fill = Color::new(0.9, 0.1, 0.1, 1.0).to_linear();
        assert!(app.quads().iter().any(|quad| quad.color_rgba == old_fill));

        let mut hot_reload = HotReload::new(&path, None, &[], &[], &[], || {}).unwrap();
        // Give the backend a moment to arm before changing the file.
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(&path, scene_json("0.1, 0.8, 0.2, 1.0")).unwrap();

        let expected = Color::new(0.1, 0.8, 0.2, 1.0).to_linear();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            for event in hot_reload.poll(Instant::now()) {
                if let ReloadEvent::Scene { scene, .. } = event {
                    app.reload_scene(*scene).unwrap();
                }
            }
            if app.quads().iter().any(|quad| quad.color_rgba == expected) {
                let _ = std::fs::remove_dir_all(dir);
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        let _ = std::fs::remove_dir_all(dir);
        panic!("scene hot reload did not update the quad colour within 5s");
    }

    #[test]
    fn watcher_emits_shader_event_for_material_wgsl() {
        let dir = temp_dir("material_shader");
        let shaders = dir.join("shaders");
        std::fs::create_dir_all(&shaders).unwrap();
        let scene = dir.join("main.scene.json");
        std::fs::write(&scene, scene_json("0.5, 0.5, 0.5, 1.0")).unwrap();
        let wgsl = shaders.join("tint.wgsl");
        let body =
            "fn fs_material(in: MaterialInput, u: MaterialUniform) -> vec4<f32> { return u.p0; }";
        std::fs::write(&wgsl, body).unwrap();

        let mut hot_reload = HotReload::new(
            &scene,
            None,
            &[],
            std::slice::from_ref(&shaders),
            &[],
            || {},
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(&wgsl, format!("{body}\n")).unwrap();

        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            for event in hot_reload.poll(Instant::now()) {
                if let ReloadEvent::Shader { path, source } = event
                    && path.file_name().and_then(|n| n.to_str()) == Some("tint.wgsl")
                    && source.contains("fn fs_material")
                {
                    let _ = std::fs::remove_dir_all(dir);
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        let _ = std::fs::remove_dir_all(dir);
        panic!("material WGSL hot reload did not emit ReloadEvent::Shader within 5s");
    }

    #[test]
    fn watcher_detects_nested_asset_and_shader_subdirectories() {
        let dir = temp_dir("nested_watch");
        let assets = dir.join("assets");
        let assets_sub = assets.join("ui/sub");
        let shaders = dir.join("shaders");
        let shaders_sub = shaders.join("fx");
        std::fs::create_dir_all(&assets_sub).unwrap();
        std::fs::create_dir_all(&shaders_sub).unwrap();
        let scene = dir.join("main.scene.json");
        std::fs::write(&scene, scene_json("0.5, 0.5, 0.5, 1.0")).unwrap();
        let nested_asset = assets_sub.join("hero.atlas.json");
        let nested_shader = shaders_sub.join("tint.wgsl");
        std::fs::write(&nested_asset, "{}").unwrap();
        std::fs::write(&nested_shader, "fn fs_material() {}").unwrap();

        let mut hot_reload = HotReload::new(
            &scene,
            None,
            std::slice::from_ref(&assets),
            std::slice::from_ref(&shaders),
            &[],
            || {},
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(&nested_asset, r#"{"width":1}"#).unwrap();
        std::fs::write(&nested_shader, "fn fs_material() { /* updated */ }").unwrap();

        let mut saw_asset = false;
        let mut saw_shader = false;
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && !(saw_asset && saw_shader) {
            for event in hot_reload.poll(Instant::now()) {
                match event {
                    ReloadEvent::Asset { path } if path.ends_with("hero.atlas.json") => {
                        saw_asset = true;
                    }
                    ReloadEvent::Shader { path, .. } if path.ends_with("tint.wgsl") => {
                        saw_shader = true;
                    }
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = std::fs::remove_dir_all(dir);
        assert!(saw_asset, "expected nested asset reload event");
        assert!(saw_shader, "expected nested shader reload event");
    }
}
