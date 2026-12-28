//! `--template slice`: playable vertical-slice starter project.
//!
//! Ships a standalone Cargo workspace (`core/` + `host/` + Android `cdylib`),
//! a portrait high-contrast scene passing `mp snap --matrix` with zero
//! violations, Wave A versioned best-score save, one rewarded ad hook
//! (`ads = false` by default), and an embedded day-1 `goldens/main_t0_all.png`.

use std::path::Path;

use crate::CliError;
use crate::manifest::DEFAULT_SCENE;
use crate::scaffold::{app_id, ident_for, io_error, namespace, package_name};
use crate::templates;

mod game_src;

const GOLDEN_T0_ALL: &[u8] = include_bytes!("scaffold_slice/golden_t0_all.png");

/// Write a playable vertical-slice starter project into `root`.
pub fn write_slice_project(root: &Path, name: &str, engine_root: &Path) -> Result<(), CliError> {
    let package = package_name(name);
    let ident = ident_for(name);
    let engine = crate::scaffold_paths::engine_crates(root, engine_root);
    let dep =
        |dir: &str, child: bool| crate::scaffold_paths::engine_crate_toml_path(&engine, dir, child);
    let runtime_path = dep("mp_runtime", false);
    let schema_path = dep("mp_schema", false);
    let player_host_path = dep("mp_player_host", false);
    let android_path = dep("mp_android", false);
    let child_runtime_path = dep("mp_runtime", true);
    let child_schema_path = dep("mp_schema", true);
    let child_platform_path = dep("mp_platform", true);
    let child_runner_path = dep("mp_runner", true);
    let crate_ident = package.replace('-', "_");
    let core_package = format!("{package}-core");
    let core_ident = format!("{crate_ident}_core");
    let host_package = format!("{package}-host");

    std::fs::create_dir_all(root.join("android")).map_err(io_error)?;
    std::fs::create_dir_all(root.join(".cargo")).map_err(io_error)?;
    std::fs::create_dir_all(root.join("core/src")).map_err(io_error)?;
    std::fs::create_dir_all(root.join("host/src")).map_err(io_error)?;
    std::fs::create_dir_all(root.join("goldens")).map_err(io_error)?;
    let msrv = crate::scaffold::SCAFFOLD_RUST_VERSION;

    let cargo = format!(
        r#"[package]
name = "{package}"
version = "0.1.0"
edition = "2024"
rust-version = "{msrv}"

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
mp_runtime = {{ package = "mindpalace-runtime", path = {runtime_path} }}
mp_schema = {{ package = "mindpalace-schema", path = {schema_path} }}

[target.'cfg(target_os = "android")'.dependencies]
mp_player_host = {{ package = "mindpalace-player-host", path = {player_host_path} }}
log = "0.4"
mp_android = {{ package = "mindpalace-android", path = {android_path} }}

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
        r#"[package]
name = "{core_package}"
version = "0.1.0"
edition = "2024"
rust-version = "{msrv}"

[dependencies]
mp_runtime = {{ package = "mindpalace-runtime", path = {child_runtime_path} }}
mp_schema = {{ package = "mindpalace-schema", path = {child_schema_path} }}

[dev-dependencies]
mp_platform = {{ package = "mindpalace-platform", path = {child_platform_path} }}
serde_json = "1"
"#
    );
    std::fs::write(root.join("core/Cargo.toml"), core_cargo).map_err(io_error)?;
    std::fs::write(root.join("core/src/lib.rs"), game_src::core_lib_rs(&ident))
        .map_err(io_error)?;

    let host_cargo = format!(
        r#"[package]
name = "{host_package}"
version = "0.1.0"
edition = "2024"
rust-version = "{msrv}"

[[bin]]
name = "{package}"
path = "src/main.rs"

[dependencies]
{core_package} = {{ path = "../core" }}
mp_runner = {{ package = "mindpalace-runner", path = {child_runner_path} }}
"#
    );
    std::fs::write(root.join("host/Cargo.toml"), host_cargo).map_err(io_error)?;

    let host_main = format!(
        "use {core_ident}::{ident};\n\n\
         fn main() -> std::process::ExitCode {{\n\
         \x20   mp_runner::host::run::<{ident}>()\n\
         }}\n"
    );
    std::fs::write(root.join("host/src/main.rs"), host_main).map_err(io_error)?;

    let host_build = "fn main() {\n\
        \x20   if std::env::var(\"CARGO_CFG_TARGET_ENV\").as_deref() == Ok(\"msvc\") {\n\
        \x20       println!(\"cargo:rustc-link-arg=/STACK:8388608\");\n\
        \x20   }\n\
        }\n";
    std::fs::write(root.join("host/build.rs"), host_build).map_err(io_error)?;

    let config =
        std::fs::read_to_string(engine_root.join(".cargo/config.toml")).map_err(|error| {
            CliError::asset(format!("could not read engine .cargo/config.toml: {error}"))
        })?;
    std::fs::write(root.join(".cargo/config.toml"), config).map_err(io_error)?;

    let entry = format!(
        "//! Generated Android cdylib entry. Game logic lives in `{core_package}`.\n\n\
         pub use {core_ident}::{ident};\n\n\
         #[cfg(target_os = \"android\")]\n\
         mp_player_host::android_entry!({ident});\n"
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
