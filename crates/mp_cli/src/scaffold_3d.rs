//! `--template 3d`: standalone Cargo project wired with `mp_render_3d` and
//! `GamePlugin::render_stage()` across Android (`PlayerHost`), desktop preview
//! (`mp_desktop`), and headless snapshots (`mp_runner` / `mp snap`).

use std::path::Path;

use crate::CliError;
use crate::manifest::DEFAULT_SCENE;
use crate::scaffold::{app_id, ident_for, namespace, package_name};
use crate::templates;

fn io_error(error: std::io::Error) -> CliError {
    CliError::asset(error.to_string())
}

/// Write a standalone 3D Cargo workspace with a `RenderStage` plugin.
pub fn write_3d_project(root: &Path, name: &str, engine_root: &Path) -> Result<(), CliError> {
    let package = package_name(name);
    let ident = ident_for(name);
    let engine = crate::scaffold_paths::engine_crates(root, engine_root);
    let dep =
        |dir: &str, child: bool| crate::scaffold_paths::engine_crate_toml_path(&engine, dir, child);
    let runtime_path = dep("mp_runtime", false);
    let schema_path = dep("mp_schema", false);
    let player_host_path = dep("mp_player_host", false);
    let android_path = dep("mp_android", false);
    let child_core_path = dep("mp_core", true);
    let child_render_path = dep("mp_render", true);
    let child_render_3d_path = dep("mp_render_3d", true);
    let child_runtime_path = dep("mp_runtime", true);
    let child_runner_path = dep("mp_runner", true);
    let crate_ident = package.replace('-', "_");
    let core_package = format!("{package}-core");
    let core_ident = format!("{crate_ident}_core");
    let host_package = format!("{package}-host");

    std::fs::create_dir_all(root.join("src")).map_err(io_error)?;
    std::fs::create_dir_all(root.join(".cargo")).map_err(io_error)?;
    std::fs::create_dir_all(root.join("core/src")).map_err(io_error)?;
    std::fs::create_dir_all(root.join("host/src")).map_err(io_error)?;
    std::fs::create_dir_all(root.join("scenes")).map_err(io_error)?;
    let msrv = crate::scaffold::SCAFFOLD_RUST_VERSION;

    let cargo = format!(
        r#"[package]
name = "{package}"
version = "0.1.0"
edition = "2024"
rust-version = "{msrv}"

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
mp_core = {{ package = "mindpalace-core", path = {child_core_path} }}
mp_render = {{ package = "mindpalace-render", path = {child_render_path} }}
mp_render_3d = {{ package = "mindpalace-render-3d", path = {child_render_3d_path} }}
mp_runtime = {{ package = "mindpalace-runtime", path = {child_runtime_path} }}
"#
    );
    std::fs::write(root.join("core/Cargo.toml"), core_cargo).map_err(io_error)?;

    let core_lib = format!(
        r#"//! 3D game logic and `RenderStage` shared by Android, desktop, and `mp snap`.

use mp_render::{{Color, GpuBackend, LoadOp, TextureFormat}};
use mp_render_3d::{{
    Camera3D, DepthOps3D, DirectionalLight, DrawItem3D, DrawList3D, MaterialId, ObjectUniform,
    Renderer3D, rotation_y,
}};
use mp_runtime::prelude::*;
use mp_runtime::render::FrameContext;
use mp_runtime::RenderStage;

#[derive(Default)]
pub struct {ident};

impl GamePlugin for {ident} {{
    fn register(&self, _app: &mut GameApp) {{}}

    fn render_stage(
        &self,
        backend: &mut dyn GpuBackend,
        format: TextureFormat,
    ) -> Option<Box<dyn RenderStage>> {{
        let mut renderer = Renderer3D::new(backend, format).ok()?;
        let material = renderer.default_material_id(backend).ok()?;
        Some(Box::new(Stage3d {{
            renderer,
            material,
            draw_list: DrawList3D::with_capacity(4, 0, 0),
            camera: Camera3D::default(),
            light: DirectionalLight::default(),
            angle: 0.0,
        }}))
    }}
}}

struct Stage3d {{
    renderer: Renderer3D,
    material: MaterialId,
    draw_list: DrawList3D,
    camera: Camera3D,
    light: DirectionalLight,
    angle: f32,
}}

impl RenderStage for Stage3d {{
    fn name(&self) -> &'static str {{
        "stage_3d"
    }}

    fn clears_color(&self) -> bool {{
        true
    }}

    fn prepare(&mut self, app: &GameApp, _width: u32, _height: u32) {{
        self.angle = app.tick() as f32 * 0.04;
        self.draw_list.clear();
        let model = rotation_y(self.angle);
        let mesh = self.renderer.mesh().slice();
        self.draw_list.push(DrawItem3D {{
            mesh,
            material: self.material,
            object: ObjectUniform::new(model, [0.35, 0.72, 0.96, 1.0], 32.0, 0.5),
            cast_shadows: true,
            depth_override: None,
        }});
    }}

    fn draw(&mut self, frame: &mut FrameContext<'_>) {{
        self.renderer.begin_frame();
        self.renderer.draw_list(
            frame.backend,
            frame.cmd,
            frame.target,
            frame.width,
            frame.height,
            &self.camera,
            &self.light,
            &mut self.draw_list,
            LoadOp::Clear(Color::rgb(0.08, 0.10, 0.16)),
            DepthOps3D::CLEAR_DISCARD,
        );
    }}
}}
"#
    );
    std::fs::write(root.join("core/src/lib.rs"), core_lib).map_err(io_error)?;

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

    let config =
        std::fs::read_to_string(engine_root.join(".cargo/config.toml")).map_err(|error| {
            CliError::asset(format!("could not read engine .cargo/config.toml: {error}"))
        })?;
    std::fs::write(root.join(".cargo/config.toml"), config).map_err(io_error)?;

    let lib = format!(
        "//! Android entry points. Game logic and `RenderStage` live in `{core_package}`.\n\n\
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
         }}\n"
    );
    std::fs::write(root.join("src/lib.rs"), lib).map_err(io_error)?;

    let scene = format!(
        r#"{{
  "version": 1,
  "name": "{name}",
  "canvas": {{
    "width": 720,
    "height": 1280,
    "background": [0.08, 0.10, 0.16, 1.0]
  }},
  "root_entities": []
}}
"#
    );
    std::fs::write(root.join(DEFAULT_SCENE), scene).map_err(io_error)?;

    std::fs::write(
        root.join("mp_host.json"),
        templates::host_json(DEFAULT_SCENE, 42),
    )
    .map_err(io_error)?;
    templates::write_android_shell(root, &namespace(name), &app_id(name), name, &package)
}
