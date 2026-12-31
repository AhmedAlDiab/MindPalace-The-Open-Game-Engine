//! `--template slice`: playable vertical-slice starter project.
//!
//! Ships a standalone Cargo workspace (`core/` + `host/` + Android/Web `cdylib`),
//! a portrait high-contrast scene passing `mp snap --matrix` with zero
//! violations, Wave A versioned best-score save, one rewarded ad hook
//! (`ads = false` by default), and an embedded day-1 `goldens/main_t0_all.png`.

use std::path::Path;

use crate::CliError;
use crate::manifest::DEFAULT_SCENE;
use crate::scaffold::{
    EngineDepMode, SCAFFOLD_RUST_VERSION as MSRV, SCAFFOLD_WASM_BINDGEN, app_id, engine_dep_line,
    engine_dep_line_no_default_features, engine_dir_for, ident_for, io_error, namespace,
    package_name, read_cargo_config,
};
use crate::templates;

mod game_src;

const GOLDEN_T0_ALL: &[u8] = include_bytes!("scaffold_slice/golden_t0_all.png");

/// Write a playable vertical-slice starter project parameterized by [`EngineDepMode`].
pub fn write_slice_project_with_mode(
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
    let (c_rt, c_sc, c_plat, c_run) = (
        dep("mp_runtime", "mindpalace-runtime", true),
        dep("mp_schema", "mindpalace-schema", true),
        dep("mp_platform", "mindpalace-platform", true),
        engine_dep_line_no_default_features(
            "mp_runner",
            "mindpalace-runner",
            &engine,
            mode,
            true,
            &[],
        ),
    );
    let crate_ident = package.replace('-', "_");
    let core_package = format!("{package}-core");
    let core_ident = format!("{crate_ident}_core");
    let host_package = format!("{package}-host");

    for sub in ["android", ".cargo", "core/src", "host/src", "goldens"] {
        std::fs::create_dir_all(root.join(sub)).map_err(io_error)?;
    }

    let cargo = format!(
        r#"[package]
name = "{package}"
version = "0.1.0"
edition = "2024"
rust-version = "{MSRV}"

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
path = "android/entry.rs"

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
        "[package]\nname = \"{core_package}\"\nversion = \"0.1.0\"\nedition = \"2024\"\nrust-version = \"{MSRV}\"\n\n[dependencies]\n{c_rt}\n{c_sc}\n\n[dev-dependencies]\n{c_plat}\nserde_json = \"1\"\n"
    );
    std::fs::write(root.join("core/Cargo.toml"), core_cargo).map_err(io_error)?;
    std::fs::write(root.join("core/src/lib.rs"), game_src::core_lib_rs(&ident))
        .map_err(io_error)?;

    let host_cargo = format!(
        "[package]\nname = \"{host_package}\"\nversion = \"0.1.0\"\nedition = \"2024\"\nrust-version = \"{MSRV}\"\n\n[features]\ndefault = [\"desktop-audio\"]\ndesktop-audio = [\"mp_runner/desktop-cpal\"]\n\n[[bin]]\nname = \"{package}\"\npath = \"src/main.rs\"\n\n[dependencies]\n{core_package} = {{ path = \"../core\" }}\n\n[target.'cfg(not(all(target_arch = \"wasm32\", target_os = \"unknown\")))'.dependencies]\n{c_run}\n"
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

    let host_build = "fn main() {\n\
        \x20   if std::env::var(\"CARGO_CFG_TARGET_ENV\").as_deref() == Ok(\"msvc\") {\n\
        \x20       println!(\"cargo:rustc-link-arg=/STACK:8388608\");\n\
        \x20   }\n\
        }\n";
    std::fs::write(root.join("host/build.rs"), host_build).map_err(io_error)?;
    std::fs::write(root.join(".cargo/config.toml"), read_cargo_config(mode)?).map_err(io_error)?;

    let entry = format!(
        "//! Generated Android/Web cdylib entry. Game logic lives in `{core_package}`.\n\n\
         pub use {core_ident}::{ident};\n\n\
         #[cfg(target_os = \"android\")]\n\
         mp_player_host::android_entry!({ident});\n\n\
         #[cfg(all(target_arch = \"wasm32\", target_os = \"unknown\"))]\n\
         #[wasm_bindgen::prelude::wasm_bindgen(start)]\n\
         pub fn start() -> Result<(), wasm_bindgen::JsValue> {{\n\
         \x20   mp_web::start_2d({ident}::default())\n\
         }}\n"
    );
    std::fs::write(root.join("android/entry.rs"), entry).map_err(io_error)?;

    std::fs::write(root.join(DEFAULT_SCENE), game_src::main_scene_json(name)).map_err(io_error)?;
    std::fs::write(root.join("goldens/main_t0_all.png"), GOLDEN_T0_ALL).map_err(io_error)?;
    std::fs::write(
        root.join("mp_host.json"),
        templates::host_json(DEFAULT_SCENE, 42),
    )
    .map_err(io_error)?;
    templates::write_android_shell(root, &namespace(name), &app_id(name), name, &package)
}

#[test]
fn slice_crates_io_mode_emits_versioned_manifests_and_wasm_entry() {
    let root = std::env::temp_dir().join(format!("mp-slice-cio-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    crate::project::scaffold(&root, "demo-slice").unwrap();
    write_slice_project_with_mode(&root, "demo-slice", EngineDepMode::CratesIo("0.21.0")).unwrap();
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
    let entry = std::fs::read_to_string(root.join("android/entry.rs")).unwrap();
    assert!(entry.contains("#[wasm_bindgen::prelude::wasm_bindgen(start)]"));
    assert!(entry.contains("mp_web::start_2d(DemoSlice::default())"));
    let host_cargo = std::fs::read_to_string(root.join("host/Cargo.toml")).unwrap();
    assert!(host_cargo.contains(
        r#"[target.'cfg(not(all(target_arch = "wasm32", target_os = "unknown")))'.dependencies]"#
    ));
    let _ = std::fs::remove_dir_all(&root);
}
