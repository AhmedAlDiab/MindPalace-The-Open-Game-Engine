//! Scaffolding helpers: the data-only player layout and the `--template rust`
//! compiled layout, plus the shared Android shell.

use std::path::Path;

use crate::CliError;
use crate::manifest::DEFAULT_SCENE;
use crate::templates;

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
    } else if needs_prefix(&trimmed) {
        format!("game-{trimmed}")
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

/// Default Rust toolchain channel written into scaffolded Cargo projects.
pub const RUST_TOOLCHAIN_TOML: &str =
    "[toolchain]\nchannel = \"1.96.0\"\ncomponents = [\"rustfmt\", \"clippy\"]\n";

/// Write `rust-toolchain.toml` into `root` so fresh clones use the tested MSRV.
pub(crate) fn write_rust_toolchain(root: &Path) -> Result<(), CliError> {
    std::fs::write(root.join("rust-toolchain.toml"), RUST_TOOLCHAIN_TOML).map_err(io_error)
}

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
    match mode {
        EngineDepMode::LocalPath(_) => {
            let prefix = if child {
                format!("../{dir}")
            } else {
                dir.to_owned()
            };
            format!(
                "{alias} = {{ package = \"{pkg}\", path = \"{prefix}/{dir_name}\" }}",
                dir_name = pkg.replace("mindpalace-", "mp_").replace('-', "_")
            )
        }
        EngineDepMode::CratesIo(ver) => {
            format!("{alias} = {{ package = \"{pkg}\", version = \"{ver}\" }}")
        }
    }
}

/// `--template rust`: a standalone Cargo project with the engine as path
/// dependencies, its own empty `[workspace]`, the 16 KB cargo config, and the
/// Android shell. Its directory is the Gradle `mpRepoRoot`.
pub fn write_rust_project(root: &Path, name: &str, engine_root: &Path) -> Result<(), CliError> {
    write_rust_project_with_mode(root, name, EngineDepMode::LocalPath(engine_root))
}

/// `--template rust` parameterized by [`EngineDepMode`].
pub fn write_rust_project_with_mode(
    root: &Path,
    name: &str,
    mode: EngineDepMode<'_>,
) -> Result<(), CliError> {
    let package = package_name(name);
    let ident = ident_for(name);
    let engine = match mode {
        EngineDepMode::LocalPath(p) => crate::scaffold_paths::engine_crates(root, p),
        EngineDepMode::CratesIo(_) => String::new(),
    };
    let crate_ident = package.replace('-', "_");
    let core_package = format!("{package}-core");
    let core_ident = format!("{crate_ident}_core");
    let host_package = format!("{package}-host");

    std::fs::create_dir_all(root.join("android")).map_err(io_error)?;
    std::fs::create_dir_all(root.join(".cargo")).map_err(io_error)?;
    std::fs::create_dir_all(root.join("core/src")).map_err(io_error)?;
    std::fs::create_dir_all(root.join("host/src")).map_err(io_error)?;
    write_rust_toolchain(root)?;

    let dep_runtime = engine_dep_line("mp_runtime", "mindpalace-runtime", &engine, mode, false);
    let dep_schema = engine_dep_line("mp_schema", "mindpalace-schema", &engine, mode, false);
    let dep_player_host = engine_dep_line(
        "mp_player_host",
        "mindpalace-player-host",
        &engine,
        mode,
        false,
    );
    let dep_android = engine_dep_line("mp_android", "mindpalace-android", &engine, mode, false);
    let child_runtime = engine_dep_line("mp_runtime", "mindpalace-runtime", &engine, mode, true);
    let child_runner = engine_dep_line("mp_runner", "mindpalace-runner", &engine, mode, true);

    let cargo = format!(
        r#"[package]
name = "{package}"
version = "0.1.0"
edition = "2024"

# Standalone workspace: stops Cargo from walking up to another workspace, so
# this directory is the Gradle `mpRepoRoot`.
[workspace]
members = ["core", "host"]

# Feature names match `mindpalace.toml` and `mp_cli::manifest::cargo_features`.
# They forward to `mp_android`, so an SDK is linked only when asked for.
[features]
default = []
monetization-admob = ["mp_android/admob"]
monetization-levelplay = ["mp_android/levelplay"]
billing-googleplay = ["mp_android/play-billing"]
play-games = ["mp_android/play-games"]

# cdylib ONLY: an `rlib` sibling disables the workspace `lto = "fat"` profile
# for the Android library and costs about 750 KB in the release APK. The host
# binary lives in `host/` and links the `core/` rlib instead.
[lib]
crate-type = ["cdylib"]
path = "android/entry.rs"

[dependencies]
{core_package} = {{ path = "core" }}
{dep_runtime}
{dep_schema}

[target.'cfg(target_os = "android")'.dependencies]
{dep_player_host}
log = "0.4"
{dep_android}

[profile.dev]
debug = "line-tables-only"
incremental = true

[profile.dev.package."*"]
opt-level = 0
debug = false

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

[dependencies]
{child_runtime}
"#
    );
    std::fs::write(root.join("core/Cargo.toml"), core_cargo).map_err(io_error)?;

    let core_lib = format!(
        "//! Game logic: components, fixed systems and plugin registration.\n\
         //!\n\
         //! This crate is an `rlib` so both the Android `cdylib` and the host\n\
         //! binary link the same code without disabling Fat LTO.\n\n\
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
        r#"[package]
name = "{host_package}"
version = "0.1.0"
edition = "2024"

[[bin]]
name = "{package}"
path = "src/main.rs"

[dependencies]
{core_package} = {{ path = "../core" }}
{child_runner}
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

    // 16 KB page-size link flags for both shipped ABIs.
    let config = match mode {
        EngineDepMode::LocalPath(engine_root) => {
            std::fs::read_to_string(engine_root.join(".cargo/config.toml")).map_err(|error| {
                CliError::asset(format!("could not read engine .cargo/config.toml: {error}"))
            })?
        }
        EngineDepMode::CratesIo(_) => DEFAULT_CARGO_CONFIG_TOML.to_owned(),
    };
    std::fs::write(root.join(".cargo/config.toml"), config).map_err(io_error)?;

    let entry = format!(
        "//! Generated Android cdylib entry. Game logic lives in `{core_package}`.\n\n\
         pub use {core_ident}::{ident};\n\n\
         #[cfg(target_os = \"android\")]\n\
         mp_player_host::android_entry!({ident});\n"
    );
    std::fs::write(root.join("android/entry.rs"), entry).map_err(io_error)?;

    std::fs::write(
        root.join("mp_host.json"),
        templates::host_json(DEFAULT_SCENE, 42),
    )
    .map_err(io_error)?;
    templates::write_android_shell(root, &namespace(name), &app_id(name), name, &package)
}

pub(crate) fn ident_for(name: &str) -> String {
    let mut ident = String::new();
    let mut upper = true;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            if upper {
                ident.push(ch.to_ascii_uppercase());
                upper = false;
            } else {
                ident.push(ch);
            }
        } else {
            upper = true;
        }
    }
    if ident.is_empty() {
        "Game".to_owned()
    } else if needs_prefix(&ident) {
        format!("Game{ident}")
    } else {
        ident
    }
}

fn needs_prefix(s: &str) -> bool {
    s.as_bytes()[0].is_ascii_digit()||"as break const continue crate else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while async await dyn abstract become box do final macro override priv typeof unsized virtual yield try gen test build deps examples incremental".split_ascii_whitespace().any(|k|k==s)
}
#[test]
fn scaffold_names_are_valid_for_java_and_rust() {
    for n in ["123 game", "match", "Self", "---"] {
        assert!(crate::manifest::validate_game_id(&app_id(n)).is_ok());
        assert!(!needs_prefix(&package_name(n)));
        assert!(!needs_prefix(&ident_for(n)));
    }
}

#[test]
fn crates_io_mode_emits_versioned_deps_and_toolchain_file() {
    let root = std::env::temp_dir().join(format!("mp-crates-io-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    crate::project::scaffold(&root, "demo").unwrap();
    write_rust_project_with_mode(&root, "demo", EngineDepMode::CratesIo("0.20.0")).unwrap();
    let cargo = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    assert!(cargo.contains(r#"package = "mindpalace-runtime", version = "0.20.0""#));
    let tc = std::fs::read_to_string(root.join("rust-toolchain.toml")).unwrap();
    assert!(tc.contains("channel = \"1.96.0\""));
    let _ = std::fs::remove_dir_all(&root);
}
pub(crate) fn io_error(error: std::io::Error) -> CliError {
    CliError::asset(format!("I/O failed: {error}"))
}
