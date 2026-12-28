//! `--template luau`: standalone starter game wired to opt-in `mp_script`.

use std::path::Path;

use crate::CliError;
use crate::manifest::DEFAULT_SCENE;
use crate::scaffold::{ident_for, io_error, package_name, write_rust_project};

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

/// Scaffold a `--template luau` project that passes `mp check`, `mp sim`,
/// `mp snap --dom`, `mp fuzz`, and `mp build android` out of the box.
pub fn write_luau_project(root: &Path, name: &str, engine_root: &Path) -> Result<(), CliError> {
    write_rust_project(root, name, engine_root)?;

    let package = package_name(name);
    let ident = ident_for(name);
    let engine = crate::scaffold_paths::engine_crates(root, engine_root);
    let web_path = crate::scaffold_paths::engine_crate_toml_path(&engine, "mp_web", false);
    let child_runtime_path =
        crate::scaffold_paths::engine_crate_toml_path(&engine, "mp_runtime", true);
    let child_script_path =
        crate::scaffold_paths::engine_crate_toml_path(&engine, "mp_script", true);
    let child_runner_path =
        crate::scaffold_paths::engine_crate_toml_path(&engine, "mp_runner", true);
    let core_package = format!("{package}-core");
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
    let cargo = cargo.replace(
        "play-games = [\"mp_android/play-games\"]",
        "play-games = [\"mp_android/play-games\"]\nscripting = [\"mp_player_host/scripting\"]",
    );
    let wasm_block = format!(
        "\n[target.'cfg(all(target_arch = \"wasm32\", target_os = \"unknown\"))'.dependencies]\n\
         mp_web = {{ package = \"mindpalace-web\", path = {web_path}, features = [\"scripting\"] }}\n\
         wasm-bindgen = \"=0.2.130\"\n"
    );
    let cargo = if cargo.contains("[profile.release]") {
        cargo.replace(
            "\n[profile.release]",
            &format!("{wasm_block}\n[profile.release]"),
        )
    } else {
        format!("{cargo}{wasm_block}")
    };
    std::fs::write(&cargo_path, cargo).map_err(io_error)?;

    let lib_path = root.join("android/entry.rs");
    let mut lib_src = std::fs::read_to_string(&lib_path).map_err(io_error)?;
    lib_src.push_str(
        "\n#[cfg(all(target_arch = \"wasm32\", target_os = \"unknown\"))]\n#[path = \"../src/web.rs\"]\nmod web;\n",
    );
    std::fs::write(&lib_path, lib_src).map_err(io_error)?;

    std::fs::create_dir_all(root.join("src")).map_err(io_error)?;
    let web_src = "//! Browser wasm entry point for the Luau-scripted game.\n\n\
        #[wasm_bindgen::prelude::wasm_bindgen(start)]\n\
        pub fn start() -> Result<(), wasm_bindgen::JsValue> {\n\
        \x20   mp_web::start_scripted()\n\
        }\n";
    std::fs::write(root.join("src/web.rs"), web_src).map_err(io_error)?;

    let core_cargo = format!(
        "[package]\nname = \"{core_package}\"\nversion = \"0.1.0\"\nedition = \"2024\"\nrust-version = \"{msrv}\"\n\n\
         [dependencies]\nmp_runtime = {{ package = \"mindpalace-runtime\", path = {child_runtime_path} }}\n\
         mp_script = {{ package = \"mindpalace-script\", path = {child_script_path} }}\n",
        msrv = crate::scaffold::SCAFFOLD_RUST_VERSION,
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
        "[package]\nname = \"{host_package}\"\nversion = \"0.1.0\"\nedition = \"2024\"\nrust-version = \"{msrv}\"\n\n\
         [[bin]]\nname = \"{package}\"\npath = \"src/main.rs\"\n\n\
         [dependencies]\n{core_package} = {{ path = \"../core\" }}\n\
         mp_runner = {{ package = \"mindpalace-runner\", path = {child_runner_path}, features = [\"scripting\"] }}\n",
        msrv = crate::scaffold::SCAFFOLD_RUST_VERSION,
    );
    std::fs::write(root.join("host/Cargo.toml"), host_cargo).map_err(io_error)?;

    Ok(())
}
