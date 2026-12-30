//! Scaffolding helpers: the data-only player layout and the `--template rust`
//! compiled layout, plus the shared Android shell.

use std::path::Path;

use crate::CliError;
use crate::manifest::DEFAULT_SCENE;
use crate::templates;

#[path = "scaffold_names.rs"]
mod names;

pub(crate) use names::ident_for;
pub use names::{app_id, namespace, package_name};

/// Data-only project: scene + assets + `android/` shell + `mp_host.json`.
pub fn write_data_project(root: &Path, name: &str) -> Result<(), CliError> {
    std::fs::write(
        root.join("mp_host.json"),
        templates::host_json(DEFAULT_SCENE, 42),
    )
    .map_err(io_error)?;
    templates::write_android_shell(
        root,
        &namespace(name),
        &app_id(name),
        name,
        &package_name(name),
    )
}

/// Minimum supported Rust version emitted in scaffolded `Cargo.toml` manifests.
pub const SCAFFOLD_RUST_VERSION: &str = "1.96.0";

/// Pinned `wasm-bindgen` version emitted in scaffolded `wasm32` targets.
pub const SCAFFOLD_WASM_BINDGEN: &str = "=0.2.130";

/// Embedded fallback `.cargo/config.toml` for standalone `crates.io` scaffolds.
pub const DEFAULT_CARGO_CONFIG_TOML: &str = "\
[target.aarch64-linux-android]\n\
rustflags = [\"-C\", \"link-arg=-Wl,-z,max-page-size=16384\"]\n\
\n\
[target.x86_64-linux-android]\n\
rustflags = [\"-C\", \"link-arg=-Wl,-z,max-page-size=16384\"]\n";

/// Dependency mode used when scaffolding Cargo manifests.
#[derive(Clone, Copy, Debug)]
pub enum EngineDepMode<'a> {
    /// Local engine checkout path dependencies (default inside the workspace or with `--engine-path`).
    LocalPath(&'a Path),
    /// Standalone versioned `crates.io` dependencies (default when no engine checkout is resolved).
    CratesIo(&'a str),
}

/// Format a dependency line for an engine crate in either local-path or crates.io mode.
pub(crate) fn engine_dep_line(
    alias: &str,
    pkg: &str,
    dir: &str,
    mode: EngineDepMode<'_>,
    child: bool,
) -> String {
    engine_dep_line_with_features(alias, pkg, dir, mode, child, &[])
}

/// Format an engine dependency line with optional Cargo feature flags.
pub(crate) fn engine_dep_line_with_features(
    alias: &str,
    pkg: &str,
    dir: &str,
    mode: EngineDepMode<'_>,
    child: bool,
    features: &[&str],
) -> String {
    let feat = if features.is_empty() {
        String::new()
    } else {
        let items = features
            .iter()
            .map(|f| format!("\"{f}\""))
            .collect::<Vec<_>>()
            .join(", ");
        format!(", features = [{items}]")
    };
    match mode {
        EngineDepMode::LocalPath(_) => {
            let dir_name = pkg.replace("mindpalace-", "mp_").replace('-', "_");
            let path_lit = crate::scaffold_paths::engine_crate_toml_path(dir, &dir_name, child);
            format!("{alias} = {{ package = \"{pkg}\", path = {path_lit}{feat} }}")
        }
        EngineDepMode::CratesIo(ver) => {
            format!("{alias} = {{ package = \"{pkg}\", version = \"{ver}\"{feat} }}")
        }
    }
}

/// Compute normalized engine `crates/` prefix for `mode`.
pub(crate) fn engine_dir_for(root: &Path, mode: EngineDepMode<'_>) -> String {
    match mode {
        EngineDepMode::LocalPath(p) => crate::scaffold_paths::engine_crates(root, p),
        EngineDepMode::CratesIo(_) => String::new(),
    }
}

/// Read `.cargo/config.toml` from a local checkout or return the embedded 16 KB config.
pub(crate) fn read_cargo_config(mode: EngineDepMode<'_>) -> Result<String, CliError> {
    match mode {
        EngineDepMode::LocalPath(engine_root) => {
            std::fs::read_to_string(engine_root.join(".cargo/config.toml")).map_err(|error| {
                CliError::asset(format!("could not read engine .cargo/config.toml: {error}"))
            })
        }
        EngineDepMode::CratesIo(_) => Ok(DEFAULT_CARGO_CONFIG_TOML.to_owned()),
    }
}

/// `--template rust` parameterized by [`EngineDepMode`].
pub fn write_rust_project_with_mode(
    root: &Path,
    name: &str,
    mode: EngineDepMode<'_>,
) -> Result<(), CliError> {
    let package = package_name(name);
    let ident = ident_for(name);
    let engine = engine_dir_for(root, mode);
    let crate_ident = package.replace('-', "_");
    let core_package = format!("{package}-core");
    let core_ident = format!("{crate_ident}_core");
    let host_package = format!("{package}-host");

    std::fs::create_dir_all(root.join("android")).map_err(io_error)?;
    std::fs::create_dir_all(root.join(".cargo")).map_err(io_error)?;
    std::fs::create_dir_all(root.join("core/src")).map_err(io_error)?;
    std::fs::create_dir_all(root.join("host/src")).map_err(io_error)?;

    let dep_runtime = engine_dep_line("mp_runtime", "mindpalace-runtime", &engine, mode, false);
    let dep_schema = engine_dep_line("mp_schema", "mindpalace-schema", &engine, mode, false);
    let dep_ph = engine_dep_line(
        "mp_player_host",
        "mindpalace-player-host",
        &engine,
        mode,
        false,
    );
    let dep_android = engine_dep_line("mp_android", "mindpalace-android", &engine, mode, false);
    let dep_web = engine_dep_line("mp_web", "mindpalace-web", &engine, mode, false);
    let child_runtime = engine_dep_line("mp_runtime", "mindpalace-runtime", &engine, mode, true);
    let child_runner = engine_dep_line("mp_runner", "mindpalace-runner", &engine, mode, true);

    let cargo = format!(
        r#"[package]
name = "{package}"
version = "0.1.0"
edition = "2024"
rust-version = "{SCAFFOLD_RUST_VERSION}"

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
{dep_runtime}
{dep_schema}

[target.'cfg(target_os = "android")'.dependencies]
{dep_ph}
log = "0.4"
{dep_android}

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
        "[package]\nname = \"{core_package}\"\nversion = \"0.1.0\"\nedition = \"2024\"\nrust-version = \"{SCAFFOLD_RUST_VERSION}\"\n\n[dependencies]\n{child_runtime}\n"
    );
    std::fs::write(root.join("core/Cargo.toml"), core_cargo).map_err(io_error)?;

    let core_lib = format!(
        "//! Game logic: components, fixed systems and plugin registration.\n\n\
         use mp_runtime::prelude::*;\n\n\
         #[derive(Default)]\n\
         pub struct {ident};\n\n\
         impl GamePlugin for {ident} {{\n\
         \x20   fn register(&self, _app: &mut GameApp) {{\n\
         \x20       // Register custom components and FixedStage systems here.\n\
         \x20   }}\n\
         }}\n"
    );
    std::fs::write(root.join("core/src/lib.rs"), core_lib).map_err(io_error)?;

    let host_cargo = format!(
        "[package]\nname = \"{host_package}\"\nversion = \"0.1.0\"\nedition = \"2024\"\nrust-version = \"{SCAFFOLD_RUST_VERSION}\"\n\n[[bin]]\nname = \"{package}\"\npath = \"src/main.rs\"\n\n[dependencies]\n{core_package} = {{ path = \"../core\" }}\n\n[target.'cfg(not(all(target_arch = \"wasm32\", target_os = \"unknown\")))'.dependencies]\n{child_runner}\n"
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

    let entry = format!(
        "//! Generated Android/Web cdylib entry. Game logic lives in `{core_package}`.\n\n\
         pub use {core_ident}::{ident};\n\n\
         #[cfg(target_os = \"android\")]\n\
         mp_player_host::android_entry!({ident});\n\n\
         #[cfg(all(target_arch = \"wasm32\", target_os = \"unknown\"))]\n\
         #[wasm_bindgen::prelude::wasm_bindgen(start)]\n\
         pub fn start() -> Result<(), wasm_bindgen::JsValue> {{\n\
         \x20   mp_web::start_2d({ident})\n\
         }}\n"
    );
    std::fs::write(root.join("android/entry.rs"), entry).map_err(io_error)?;

    std::fs::write(
        root.join("mp_host.json"),
        templates::host_json(DEFAULT_SCENE, 42),
    )
    .map_err(io_error)?;
    templates::write_android_shell(root, &namespace(name), &app_id(name), name, &package)
}

#[test]
fn crates_io_mode_emits_versioned_deps_and_msrv() {
    let root = std::env::temp_dir().join(format!("mp-crates-io-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    crate::project::scaffold(&root, "demo").unwrap();
    write_rust_project_with_mode(&root, "demo", EngineDepMode::CratesIo("0.21.0")).unwrap();
    assert!(!root.join("rust-toolchain.toml").exists());
    for rel in ["Cargo.toml", "core/Cargo.toml", "host/Cargo.toml"] {
        let text = std::fs::read_to_string(root.join(rel)).unwrap();
        let parsed: toml::Value =
            toml::from_str(&text).unwrap_or_else(|e| panic!("invalid TOML in {rel}: {e}\n{text}"));
        assert_eq!(parsed["package"]["rust-version"].as_str(), Some("1.96.0"));
    }
    let cargo = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    assert!(cargo.contains(r#"package = "mindpalace-runtime", version = "0.21.0""#));
    assert!(cargo.contains(r#"package = "mindpalace-web", version = "0.21.0""#));
    let host_cargo = std::fs::read_to_string(root.join("host/Cargo.toml")).unwrap();
    assert!(host_cargo.contains(
        r#"[target.'cfg(not(all(target_arch = "wasm32", target_os = "unknown")))'.dependencies]"#
    ));
    let _ = std::fs::remove_dir_all(&root);
}

pub(crate) fn io_error(error: std::io::Error) -> CliError {
    CliError::asset(format!("I/O failed: {error}"))
}
