//! Containment, size-cap, virtual-namespace, and determinism tests for `GameApp::load_data_bytes`.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use mp_platform::{AssetSource, FsAssetSource};
use mp_runtime::{GameApp, GamePlugin, MAX_DATA_BYTES};
use mp_schema::{Canvas, Scene};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mp-data-bytes-{tag}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn empty_scene(name: &str) -> Scene {
    Scene {
        version: 1,
        name: name.into(),
        demo_motion: false,
        canvas: Canvas {
            width: 64,
            height: 64,
            background: [0.0; 4],
        },
        root_entities: Vec::new(),
        ui: None,
        tweens: Vec::new(),
        transitions: Vec::new(),
        particle_emitters: Vec::new(),
        flipbooks: Vec::new(),
        prefabs: Default::default(),
        instances: Vec::new(),
    }
}

struct VirtualAssets {
    files: BTreeMap<String, Vec<u8>>,
}

impl AssetSource for VirtualAssets {
    fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>> {
        let key = path.to_string_lossy().replace('\\', "/");
        self.files
            .get(&key)
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, key))
    }
}

#[test]
fn fs_source_round_trips_binary_and_json_and_enforces_containment() {
    let root = temp_dir("fs");
    let scene_dir = root.join("scenes");
    let data_dir = root.join("data");
    std::fs::create_dir_all(&scene_dir).unwrap();
    std::fs::create_dir_all(&data_dir).unwrap();

    let bin = vec![0x00, 0x01, 0x7F, 0x80, 0xFE, 0xFF];
    std::fs::write(data_dir.join("table.bin"), &bin).unwrap();
    let json = br#"{"wave":1,"hp":42}"#;
    std::fs::write(data_dir.join("wave.json"), json).unwrap();

    let source: Arc<dyn AssetSource> = Arc::new(FsAssetSource::new(&root));
    let app = GameApp::from_scene_with_source(
        empty_scene("data_test"),
        42,
        source,
        scene_dir.join("main.scene.json"),
    )
    .unwrap();

    assert_eq!(app.load_data_bytes("../data/table.bin").unwrap(), bin);
    assert_eq!(app.load_data_bytes("../data/wave.json").unwrap(), json);
    assert!(app.load_data_bytes("").is_err());
    assert!(app.load_data_bytes("../data/missing.bin").is_err());
    assert!(app.load_data_bytes("../../etc/passwd").is_err());
    assert!(app.load_data_bytes("..\\..\\etc\\passwd").is_err());
    assert!(app.load_data_bytes("/etc/passwd").is_err());
    assert!(app.load_data_bytes_capped("../data/table.bin", 4).is_err());
    assert_eq!(
        app.load_data_bytes_capped("../data/table.bin", bin.len())
            .unwrap(),
        bin
    );

    #[cfg(unix)]
    {
        let outside = temp_dir("outside");
        let secret = outside.join("secret.bin");
        std::fs::write(&secret, b"nope").unwrap();
        std::os::unix::fs::symlink(&secret, data_dir.join("escape.bin")).unwrap();
        assert!(app.load_data_bytes("../data/escape.bin").is_err());
        let _ = std::fs::remove_dir_all(&outside);
    }

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn virtual_android_namespace_and_missing_source_behave_cleanly() {
    let mut files = BTreeMap::new();
    files.insert("data/levels.bin".to_owned(), vec![9, 8, 7, 6]);
    let source: Arc<dyn AssetSource> = Arc::new(VirtualAssets { files });
    let app = GameApp::from_scene_with_source(
        empty_scene("virt"),
        7,
        source,
        PathBuf::from("scenes/level.scene.json"),
    )
    .unwrap();

    assert_eq!(
        app.load_data_bytes("../data/levels.bin").unwrap(),
        vec![9, 8, 7, 6]
    );
    assert!(app.load_data_bytes("../../secret.bin").is_err());
    assert!(app.load_data_bytes("/abs/path.bin").is_err());
    assert!(app.load_data_bytes_capped("../data/levels.bin", 3).is_err());
    assert_eq!(MAX_DATA_BYTES, 4 * 1024 * 1024);

    let no_source = GameApp::from_scene(empty_scene("none"), 7).unwrap();
    assert!(no_source.load_data_bytes("data/levels.bin").is_err());
}

struct DataLoaderPlugin;

impl GamePlugin for DataLoaderPlugin {
    fn register(&self, app: &mut GameApp) {
        let bytes = app
            .load_data_bytes("../data/seed_bonus.bin")
            .expect("data bytes load");
        let bonus = u64::from(bytes[0]);
        let (id, _entity) = app.spawn();
        let _ = app.world_mut().insert(
            id,
            mp_schema::Transform {
                x: bonus as f32,
                y: 0.0,
                rot: 0.0,
                scale_x: 1.0,
                scale_y: 1.0,
            },
        );
    }
}

#[test]
fn plugin_data_loading_is_deterministic_across_runs() {
    let mut files = BTreeMap::new();
    files.insert("data/seed_bonus.bin".to_owned(), vec![17]);
    let source: Arc<dyn AssetSource> = Arc::new(VirtualAssets { files });
    let a = GameApp::from_scene_with_source_and_plugin(
        empty_scene("det"),
        42,
        source.clone(),
        PathBuf::from("scenes/main.scene.json"),
        &DataLoaderPlugin,
    )
    .unwrap();
    let b = GameApp::from_scene_with_source_and_plugin(
        empty_scene("det"),
        42,
        source,
        PathBuf::from("scenes/main.scene.json"),
        &DataLoaderPlugin,
    )
    .unwrap();
    assert_eq!(a.snapshot().state_hash, b.snapshot().state_hash);
}
