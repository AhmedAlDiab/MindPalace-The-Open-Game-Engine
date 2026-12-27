//! Regression test ensuring `m2_arcade` and `ParticlePool` fit in a 1 MiB debug stack.

use std::path::Path;
use std::process::Command;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

#[test]
fn particle_pool_and_game_app_fit_on_1mib_stack() {
    let handle = std::thread::Builder::new()
        .name("mp-1mib-stack".to_owned())
        .stack_size(1024 * 1024)
        .spawn(|| {
            let mut pool = mp_runtime::particles::ParticlePool::new(7);
            pool.update(1.0 / 60.0);
            let scene_path = repo_root().join("examples/m2_arcade/scenes/game.scene.json");
            let text = std::fs::read_to_string(&scene_path)
                .expect("read m2_arcade scene")
                .replace("\r\n", "\n");
            let scene: mp_schema::Scene = serde_json::from_str(&text).expect("parse scene");
            let mut app = mp_runtime::GameApp::from_scene(scene, 42).expect("GameApp::from_scene");
            app.run_ticks(600);
            assert_eq!(app.tick(), 600);
        })
        .expect("spawn 1 MiB thread");
    handle
        .join()
        .expect("1 MiB thread panicked or overflowed stack");
}

#[test]
fn m2_arcade_verify_passes_on_t0_golden() {
    let scene_path = repo_root().join("examples/m2_arcade/scenes/game.scene.json");
    let golden_path = repo_root().join("crates/mp_cli/tests/goldens/corpus/m2_arcade_t0_all.png");
    let out = Command::new(env!("CARGO_BIN_EXE_mp"))
        .args([
            "verify",
            scene_path.to_str().unwrap(),
            "--tick",
            "0",
            "--golden",
            golden_path.to_str().unwrap(),
            "--width",
            "270",
            "--height",
            "480",
            "--tolerance",
            "1.0",
            "--json",
        ])
        .output()
        .expect("run mp verify on m2_arcade");
    assert_eq!(
        out.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
        String::from_utf8_lossy(&out.stderr).replace("\r\n", "\n")
    );
}
