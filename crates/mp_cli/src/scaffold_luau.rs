//! `--template luau`: standalone starter game wired to opt-in `mp_script`.

use std::path::Path;

use crate::CliError;
use crate::manifest::DEFAULT_SCENE;
use crate::scaffold::{
    EngineDepMode, SCAFFOLD_RUST_VERSION, engine_dep_line, engine_dep_line_no_default_features,
    engine_dep_line_with_features, engine_dir_for, ident_for, io_error, package_name,
    write_rust_project_with_mode,
};

pub(crate) const STARTER_LUAU: &str = r#"--!strict
local M = {}

function M.on_init(state: any)
    state.ticks = 0
    state.taps = 0
    state.player = mp.entity("player")
end

function M.on_gesture(state: any, kind: string, _x: number, _y: number, _dx: number, _dy: number)
    if kind == "tap" then
        state.taps += 1
    end
end

function M.on_tick(state: any, _dt: number)
    state.ticks += 1
    local id = state.player
    if id then
        local t = state.ticks * 0.04
        mp.set_pos(id, 540 + mp.cos(t) * 160, 1200 + mp.sin(t) * 160)
    end
end

return M
"#;

/// Scaffold a `--template luau` project parameterized by [`EngineDepMode`].
pub fn write_luau_project_with_mode(
    root: &Path,
    name: &str,
    mode: EngineDepMode<'_>,
) -> Result<(), CliError> {
    write_rust_project_with_mode(root, name, mode)?;

    let package = package_name(name);
    let ident = ident_for(name);
    let engine = engine_dir_for(root, mode);
    let plain_web = engine_dep_line("mp_web", "mindpalace-web", &engine, mode, false);
    let scripted_web = engine_dep_line_with_features(
        "mp_web",
        "mindpalace-web",
        &engine,
        mode,
        false,
        &["scripting"],
    );
    let child_runtime = engine_dep_line("mp_runtime", "mindpalace-runtime", &engine, mode, true);
    let child_script = engine_dep_line("mp_script", "mindpalace-script", &engine, mode, true);
    let child_runner = engine_dep_line_no_default_features(
        "mp_runner",
        "mindpalace-runner",
        &engine,
        mode,
        true,
        &["scripting"],
    );
    let core_package = format!("{package}-core");
    let core_ident = format!("{}_core", package.replace('-', "_"));
    let host_package = format!("{package}-host");

    std::fs::create_dir_all(root.join("scripts")).map_err(io_error)?;
    std::fs::write(root.join("scripts/main.luau"), STARTER_LUAU).map_err(io_error)?;

    let manifest_path = root.join("mindpalace.toml");
    let mut manifest = std::fs::read_to_string(&manifest_path).map_err(io_error)?;
    if manifest.contains("[features]") {
        manifest = manifest.replace("[features]", "[features]\nscripting = true");
    } else {
        manifest.push_str("\n[features]\nscripting = true\n");
    }
    manifest.push_str("\n[scripting]\nentry = \"scripts/main.luau\"\n");
    std::fs::write(&manifest_path, manifest).map_err(io_error)?;

    let host_json = format!(
        "{{\n  \"scene\": \"{DEFAULT_SCENE}\",\n  \"seed\": 42,\n  \"script\": \"scripts/main.luau\"\n}}\n"
    );
    std::fs::write(root.join("mp_host.json"), host_json).map_err(io_error)?;

    let cargo_path = root.join("Cargo.toml");
    let cargo = std::fs::read_to_string(&cargo_path).map_err(io_error)?;
    let cargo = cargo
        .replace(
            "play-games = [\"mp_android/play-games\"]",
            "play-games = [\"mp_android/play-games\"]\nscripting = [\"mp_player_host/scripting\"]",
        )
        .replace(&plain_web, &scripted_web);
    std::fs::write(&cargo_path, cargo).map_err(io_error)?;

    let entry = format!(
        "//! Generated Android/Web cdylib entry. Game logic lives in `{core_package}`.\n\n\
         pub use {core_ident}::{ident};\n\n\
         #[cfg(target_os = \"android\")]\n\
         mp_player_host::android_entry!({ident});\n\n\
         #[cfg(all(target_arch = \"wasm32\", target_os = \"unknown\"))]\n\
         #[path = \"../src/web.rs\"]\n\
         mod web;\n"
    );
    std::fs::write(root.join("android/entry.rs"), entry).map_err(io_error)?;

    std::fs::create_dir_all(root.join("src")).map_err(io_error)?;
    let web_src = "//! Browser wasm entry point for the Luau-scripted game.\n\n\
        #[wasm_bindgen::prelude::wasm_bindgen(start)]\n\
        pub fn start() -> Result<(), wasm_bindgen::JsValue> {\n\
        \x20   mp_web::start_scripted()\n\
        }\n";
    std::fs::write(root.join("src/web.rs"), web_src).map_err(io_error)?;

    let core_cargo = format!(
        "[package]\nname = \"{core_package}\"\nversion = \"0.1.0\"\nedition = \"2024\"\nrust-version = \"{SCAFFOLD_RUST_VERSION}\"\n\n\
         [dependencies]\n{child_runtime}\n{child_script}\n"
    );
    std::fs::write(root.join("core/Cargo.toml"), core_cargo).map_err(io_error)?;

    let core_lib = format!(
        "//! Luau-scripted game plugin wired to `scripts/main.luau`.\n\n\
         use mp_runtime::prelude::*;\n\
         use mp_script::{{ScriptConfig, ScriptPlugin}};\n\n\
         #[derive(Default)]\n\
         pub struct {ident};\n\n\
         impl GamePlugin for {ident} {{\n\
         \x20   fn register(&self, app: &mut GameApp) {{\n\
         \x20       let source = include_str!(\"../../scripts/main.luau\");\n\
         \x20       ScriptPlugin::from_source(\"scripts/main.luau\", source, ScriptConfig::default())\n\
         \x20           .register(app);\n\
         \x20   }}\n\
         }}\n"
    );
    std::fs::write(root.join("core/src/lib.rs"), core_lib).map_err(io_error)?;

    let host_cargo = format!(
        "[package]\nname = \"{host_package}\"\nversion = \"0.1.0\"\nedition = \"2024\"\nrust-version = \"{SCAFFOLD_RUST_VERSION}\"\n\n\
         [features]\ndefault = [\"desktop-audio\"]\ndesktop-audio = [\"mp_runner/desktop-cpal\"]\n\n\
         [[bin]]\nname = \"{package}\"\npath = \"src/main.rs\"\n\n\
         [dependencies]\n{core_package} = {{ path = \"../core\" }}\n\n\
         [target.'cfg(not(all(target_arch = \"wasm32\", target_os = \"unknown\")))'.dependencies]\n{child_runner}\n"
    );
    std::fs::write(root.join("host/Cargo.toml"), host_cargo).map_err(io_error)?;

    Ok(())
}

#[test]
fn luau_crates_io_mode_emits_valid_versioned_manifests_and_wasm_entry() {
    let root = std::env::temp_dir().join(format!("mp-luau-cio-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    crate::project::scaffold(&root, "luau-cio").unwrap();
    write_luau_project_with_mode(&root, "luau-cio", EngineDepMode::CratesIo("0.22.0")).unwrap();
    assert!(!root.join("rust-toolchain.toml").exists());
    assert!(root.join(".cargo/config.toml").is_file());
    for rel in ["Cargo.toml", "core/Cargo.toml", "host/Cargo.toml"] {
        let text = std::fs::read_to_string(root.join(rel)).unwrap();
        let parsed: toml::Value =
            toml::from_str(&text).unwrap_or_else(|e| panic!("invalid TOML in {rel}: {e}\n{text}"));
        assert_eq!(parsed["package"]["rust-version"].as_str(), Some("1.96.0"));
    }
    let cargo = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    assert!(
        cargo.contains(
            r#"package = "mindpalace-web", version = "0.22.0", features = ["scripting"]"#
        )
    );
    assert!(cargo.contains(r#"wasm-bindgen = "=0.2.130""#));
    assert_eq!(
        cargo
            .matches(
                r#"[target.'cfg(all(target_arch = "wasm32", target_os = "unknown"))'.dependencies]"#
            )
            .count(),
        1
    );
    let entry = std::fs::read_to_string(root.join("android/entry.rs")).unwrap();
    assert!(entry.contains("mod web;"));
    assert!(!entry.contains("pub fn start("));
    let host_cargo = std::fs::read_to_string(root.join("host/Cargo.toml")).unwrap();
    assert!(host_cargo.contains(
        r#"[target.'cfg(not(all(target_arch = "wasm32", target_os = "unknown")))'.dependencies]"#
    ));
    let _ = std::fs::remove_dir_all(&root);
}
