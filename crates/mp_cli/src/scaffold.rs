//! Scaffolding helpers: the data-only player layout and the `--template rust`
//! compiled layout, plus the shared Android shell.

use std::path::{Path, PathBuf};

use crate::CliError;
use crate::manifest::DEFAULT_SCENE;
use crate::templates;

/// Engine workspace root, derived from this crate's location.
pub fn engine_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// `com.mindpalace.my_game` style application id.
///
/// Android rejects a `namespace` whose segments are not valid Java
/// identifiers, so hyphens become underscores here (the Cargo package name
/// keeps them).
pub fn app_id(name: &str) -> String {
    let segment: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let segment = segment.trim_matches('_').to_owned();
    let segment = if segment.is_empty() {
        "game".to_owned()
    } else {
        segment
    };
    let segment = if segment.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
        format!("g{segment}")
    } else {
        segment
    };
    format!("com.mindpalace.{segment}")
}

/// Lower-case, hyphen-separated Cargo/package name.
pub fn package_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-').to_owned();
    if trimmed.is_empty() {
        "game".to_owned()
    } else {
        trimmed
    }
}

/// Directory-name form of the package (used for the `namespace`).
pub fn namespace(name: &str) -> String {
    app_id(name)
}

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

/// `--template rust`: a standalone Cargo project with the engine as path
/// dependencies, its own empty `[workspace]`, the 16 KB cargo config, and the
/// Android shell. Its directory is the Gradle `mpRepoRoot`.
pub fn write_rust_project(root: &Path, name: &str) -> Result<(), CliError> {
    let package = package_name(name);
    let ident = ident_for(name);
    let engine = format!(
        "{}/crates",
        engine_root().to_string_lossy().replace('\\', "/")
    );
    let crate_ident = package.replace('-', "_");

    std::fs::create_dir_all(root.join("src")).map_err(io_error)?;
    std::fs::create_dir_all(root.join(".cargo")).map_err(io_error)?;

    let cargo = format!(
        r#"[package]
name = "{package}"
version = "0.1.0"
edition = "2024"

# Standalone project: the empty table stops Cargo from walking up to
# another workspace, so this directory is the Gradle `mpRepoRoot`.
[workspace]

# cdylib for Android, rlib so the host binary can run the same plugin.
[lib]
crate-type = ["cdylib", "rlib"]
path = "src/lib.rs"

[[bin]]
name = "{package}"
path = "src/main.rs"

[dependencies]
mp_player_host = {{ path = "{engine}/mp_player_host" }}
mp_runtime = {{ path = "{engine}/mp_runtime" }}
mp_schema = {{ path = "{engine}/mp_schema" }}

[target.'cfg(not(target_os = "android"))'.dependencies]
mp_runner = {{ path = "{engine}/mp_runner" }}

[target.'cfg(target_os = "android")'.dependencies]
log = "0.4"
mp_android = {{ path = "{engine}/mp_android" }}

# Same size profile as the engine: without it the base APK misses the
# < 5,000,000 B ceiling (no LTO, symbols kept, opt-level 3).
[profile.release]
opt-level = "z"
lto = "fat"
codegen-units = 1
panic = "abort"
strip = "symbols"
overflow-checks = false

[profile.release.package.glam]
opt-level = 3

[profile.release.package.mp_audio]
opt-level = 3
"#
    );
    std::fs::write(root.join("Cargo.toml"), cargo).map_err(io_error)?;

    // 16 KB page-size link flags for both shipped ABIs.
    let config =
        std::fs::read_to_string(engine_root().join(".cargo/config.toml")).map_err(|error| {
            CliError::asset(format!("could not read engine .cargo/config.toml: {error}"))
        })?;
    std::fs::write(root.join(".cargo/config.toml"), config).map_err(io_error)?;

    let lib = format!(
        "//! Game library: the deterministic simulation plus the Android entry points.\n\
         //!\n\
         //! `mp_player_host::PlayerHost` provides presentation; register custom\n\
         //! systems and components in [`{ident}`].\n\n\
         use mp_runtime::{{GameApp, GamePlugin}};\n\n\
         #[derive(Default)]\n\
         pub struct {ident};\n\n\
         impl GamePlugin for {ident} {{\n\
         \x20   fn register(&self, _app: &mut GameApp) {{\n\
         \x20       // Register custom components and FixedStage systems here.\n\
         \x20   }}\n\
         }}\n\n\
         #[cfg(target_os = \"android\")]\n\
         // SAFETY: GameActivity looks up the unmangled `android_main` symbol.\n\
         #[unsafe(no_mangle)]\n\
         fn android_main(app: mp_android::AndroidApp) {{\n\
         \x20   mp_android::init_logging();\n\
         \x20   let game = mp_player_host::PlayerHost::new(&app);\n\
         \x20   mp_android::run(app, game);\n\
         }}\n\n\
         #[cfg(target_os = \"android\")]\n\
         // SAFETY: `android_on_create` is resolved with `dlsym` from the cdylib.\n\
         #[unsafe(no_mangle)]\n\
         pub fn android_on_create(state: &mp_android::OnCreateState) {{\n\
         \x20   mp_android::init_logging();\n\
         \x20   mp_android::on_create(state);\n\
         }}\n"
    );
    std::fs::write(root.join("src/lib.rs"), lib).map_err(io_error)?;

    let main = format!(
        "use {crate_ident}::{ident};\n\n\
         fn main() -> std::process::ExitCode {{\n\
         \x20   mp_runner::host::run::<{ident}>()\n\
         }}\n"
    );
    std::fs::write(root.join("src/main.rs"), main).map_err(io_error)?;

    std::fs::write(
        root.join("mp_host.json"),
        templates::host_json(DEFAULT_SCENE, 42),
    )
    .map_err(io_error)?;
    templates::write_android_shell(root, &namespace(name), &app_id(name), name, &package)
}

fn ident_for(name: &str) -> String {
    let ident: String = name
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect();
    if ident.is_empty() {
        "Game".to_owned()
    } else {
        ident
    }
}

fn io_error(error: std::io::Error) -> CliError {
    CliError::asset(format!("I/O failed: {error}"))
}
