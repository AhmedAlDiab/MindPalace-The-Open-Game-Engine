//! `--template 3d`: standalone Cargo project wired with `mp_render_3d` and
//! `GamePlugin::render_stage()` across Android, desktop, headless, and web.

use std::path::Path;

use crate::CliError;
use crate::manifest::DEFAULT_SCENE;
use crate::scaffold::{
    EngineDepMode, SCAFFOLD_RUST_VERSION as MSRV, SCAFFOLD_WASM_BINDGEN, app_id, engine_dep_line,
    engine_dir_for, ident_for, io_error, namespace, package_name, read_cargo_config,
};
use crate::templates;

#[path = "scaffold_3d_src.rs"]
mod src;

/// Write a standalone 3D Cargo workspace parameterized by [`EngineDepMode`].
pub fn write_3d_project_with_mode(
    root: &Path,
    name: &str,
    mode: EngineDepMode<'_>,
) -> Result<(), CliError> {
    let package = package_name(name);
    let ident = ident_for(name);
    let engine = engine_dir_for(root, mode);
    let dep = |a, p, child| engine_dep_line(a, p, &engine, mode, child);
    let (dep_rt, dep_sc) = (
        dep("mp_runtime", "mindpalace-runtime", false),
        dep("mp_schema", "mindpalace-schema", false),
    );
    let (dep_ph, dep_an) = (
        dep("mp_player_host", "mindpalace-player-host", false),
        dep("mp_android", "mindpalace-android", false),
    );
    let dep_web = dep("mp_web", "mindpalace-web", false);
    let (c_core, c_ren, c_ren3d, c_rt, c_run) = (
        dep("mp_core", "mindpalace-core", true),
        dep("mp_render", "mindpalace-render", true),
        dep("mp_render_3d", "mindpalace-render-3d", true),
        dep("mp_runtime", "mindpalace-runtime", true),
        dep("mp_runner", "mindpalace-runner", true),
    );
    let crate_ident = package.replace('-', "_");
    let core_package = format!("{package}-core");
    let core_ident = format!("{crate_ident}_core");
    let host_package = format!("{package}-host");

    for sub in ["src", ".cargo", "core/src", "host/src", "scenes"] {
        std::fs::create_dir_all(root.join(sub)).map_err(io_error)?;
    }

    let cargo = format!(
        r#"[package]
name = "{package}"
version = "0.1.0"
edition = "2024"
rust-version = "{MSRV}"

# Standalone workspace: stops Cargo from walking up to another workspace.
[workspace]
members = ["core", "host"]

[features]
default = []
monetization-admob = ["mp_android/admob"]
monetization-levelplay = ["mp_android/levelplay"]
billing-googleplay = ["mp_android/play-billing"]
play-games = ["mp_android/play-games"]

[lib]
crate-type = ["cdylib"]
path = "src/lib.rs"

[dependencies]
{core_package} = {{ path = "core" }}
{dep_rt}
{dep_sc}

[target.'cfg(target_os = "android")'.dependencies]
{dep_ph}
log = "0.4"
{dep_an}

[target.'cfg(all(target_arch = "wasm32", target_os = "unknown"))'.dependencies]
{dep_web}
wasm-bindgen = "{SCAFFOLD_WASM_BINDGEN}"

[profile.dev]
debug = "line-tables-only"
incremental = true

[profile.dev.package."*"]
opt-level = 0
debug = false

[profile.release]
opt-level = "z"
lto = "fat"
codegen-units = 1
panic = "abort"
strip = "symbols"
overflow-checks = false

[profile.release.package.glam]
opt-level = 3

[profile.release.package.mindpalace-audio]
opt-level = 3

[profile.web]
inherits = "release"
opt-level = "s"
lto = "thin"
strip = false
"#
    );
    std::fs::write(root.join("Cargo.toml"), cargo).map_err(io_error)?;

    let core_cargo = format!(
        "[package]\nname = \"{core_package}\"\nversion = \"0.1.0\"\nedition = \"2024\"\nrust-version = \"{MSRV}\"\n\n[dependencies]\n{c_core}\n{c_ren}\n{c_ren3d}\n{c_rt}\n"
    );
    std::fs::write(root.join("core/Cargo.toml"), core_cargo).map_err(io_error)?;

    let core_lib = src::core_lib_rs(&ident);
    std::fs::write(root.join("core/src/lib.rs"), core_lib).map_err(io_error)?;

    let host_cargo = format!(
        "[package]\nname = \"{host_package}\"\nversion = \"0.1.0\"\nedition = \"2024\"\nrust-version = \"{MSRV}\"\n\n[[bin]]\nname = \"{package}\"\npath = \"src/main.rs\"\n\n[dependencies]\n{core_package} = {{ path = \"../core\" }}\n\n[target.'cfg(not(all(target_arch = \"wasm32\", target_os = \"unknown\")))'.dependencies]\n{c_run}\n"
    );
    std::fs::write(root.join("host/Cargo.toml"), host_cargo).map_err(io_error)?;

    let host_main = format!(
        "#[cfg(not(all(target_arch = \"wasm32\", target_os = \"unknown\")))]\n\
         use {core_ident}::{ident};\n\n\
         #[cfg(not(all(target_arch = \"wasm32\", target_os = \"unknown\")))]\n\
         fn main() -> std::process::ExitCode {{\n\
         \x20   mp_runner::host::run::<{ident}>()\n\
         }}\n\n\
         #[cfg(all(target_arch = \"wasm32\", target_os = \"unknown\"))]\n\
         fn main() {{}}\n"
    );
    std::fs::write(root.join("host/src/main.rs"), host_main).map_err(io_error)?;
    std::fs::write(root.join(".cargo/config.toml"), read_cargo_config(mode)?).map_err(io_error)?;

    let lib = format!(
        "//! Android/Web entry points. Game logic and `RenderStage` live in `{core_package}`.\n\n\
         pub use {core_ident}::{ident};\n\n\
         #[cfg(target_os = \"android\")]\n\
         // SAFETY: GameActivity looks up the unmangled `android_main` symbol.\n\
         #[unsafe(no_mangle)]\n\
         fn android_main(app: mp_android::AndroidApp) {{\n\
         \x20   mp_android::init_logging();\n\
         \x20   let game = mp_player_host::PlayerHost::new_with_plugin(&app, std::sync::Arc::new({ident}));\n\
         \x20   mp_android::run(app, game);\n\
         }}\n\n\
         #[cfg(target_os = \"android\")]\n\
         // SAFETY: `android_on_create` is resolved with `dlsym` from the cdylib.\n\
         #[unsafe(no_mangle)]\n\
         pub fn android_on_create(state: &mp_android::OnCreateState) {{\n\
         \x20   mp_android::init_logging();\n\
         \x20   mp_android::on_create(state);\n\
         }}\n\n\
         #[cfg(all(target_arch = \"wasm32\", target_os = \"unknown\"))]\n\
         #[wasm_bindgen::prelude::wasm_bindgen(start)]\n\
         pub fn start() -> Result<(), wasm_bindgen::JsValue> {{\n\
         \x20   mp_web::start_3d({ident})\n\
         }}\n"
    );
    std::fs::write(root.join("src/lib.rs"), lib).map_err(io_error)?;

    let escaped_name =
        serde_json::to_string(name).map_err(|e| CliError::validation(e.to_string()))?;
    let scene = format!(
        "{{\n  \"version\": 1,\n  \"name\": {escaped_name},\n  \"canvas\": {{\n    \"width\": 720,\n    \"height\": 1280,\n    \"background\": [0.08, 0.10, 0.16, 1.0]\n  }},\n  \"root_entities\": []\n}}\n"
    );
    std::fs::write(root.join(DEFAULT_SCENE), scene).map_err(io_error)?;
    std::fs::write(
        root.join("mp_host.json"),
        templates::host_json(DEFAULT_SCENE, 42),
    )
    .map_err(io_error)?;
    templates::write_android_shell(root, &namespace(name), &app_id(name), name, &package)
}

#[test]
fn template_3d_crates_io_mode_emits_versioned_manifests_and_wasm_entry() {
    let root = std::env::temp_dir().join(format!("mp-3d-cio-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    crate::project::scaffold(&root, "demo-3d").unwrap();
    write_3d_project_with_mode(&root, "demo-3d", EngineDepMode::CratesIo("0.21.0")).unwrap();
    assert!(!root.join("rust-toolchain.toml").exists());
    assert!(root.join(".cargo/config.toml").is_file());
    for rel in ["Cargo.toml", "core/Cargo.toml", "host/Cargo.toml"] {
        let text = std::fs::read_to_string(root.join(rel)).unwrap();
        let parsed: toml::Value =
            toml::from_str(&text).unwrap_or_else(|e| panic!("invalid TOML in {rel}: {e}\n{text}"));
        assert_eq!(parsed["package"]["rust-version"].as_str(), Some("1.96.0"));
    }
    let cargo = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    assert!(cargo.contains(r#"package = "mindpalace-web", version = "0.21.0""#));
    assert!(cargo.contains(r#"wasm-bindgen = "=0.2.130""#));
    let lib = std::fs::read_to_string(root.join("src/lib.rs")).unwrap();
    assert!(lib.contains("#[wasm_bindgen::prelude::wasm_bindgen(start)]"));
    assert!(lib.contains("mp_web::start_3d(Demo3d)"));
    let host_cargo = std::fs::read_to_string(root.join("host/Cargo.toml")).unwrap();
    assert!(host_cargo.contains(
        r#"[target.'cfg(not(all(target_arch = "wasm32", target_os = "unknown")))'.dependencies]"#
    ));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn template_3d_escapes_special_chars_in_scene_name() {
    let root = std::env::temp_dir().join(format!("mp-3d-esc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let special = "demo \"3d\"\\game";
    crate::project::scaffold(&root, "demo-3d").unwrap();
    write_3d_project_with_mode(&root, special, EngineDepMode::CratesIo("0.21.0")).unwrap();
    let scene_text = std::fs::read_to_string(root.join(DEFAULT_SCENE)).unwrap();
    let scene = mp_schema::validate_scene("main.scene.json", &scene_text)
        .expect("escaped 3d scene JSON must validate");
    assert_eq!(scene.name, special);
    let _ = std::fs::remove_dir_all(&root);
}
