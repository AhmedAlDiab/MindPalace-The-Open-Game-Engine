//! Browser host foundation for MindPalace web builds.
//!
//! Bundle parsing/validation is portable and testable natively. Fetching and
//! platform services are compiled only for `wasm32-unknown-unknown`.
//!
//! Primary types: [`WebBackend`], [`BundleManifest`], [`WebOptions`], and
//! [`WebError`]. On `wasm32-unknown-unknown`, browser entry points
//! `start_scene`, `start_scene_with_options`, `start_2d`,
//! `start_2d_with_options`, `start_3d`, `start_3d_with_options`,
//! `start_hybrid_3d`, `start_hybrid_3d_with_options`, `start_hybrid_3d_with_setup`,
//! and (with `scripting`) `start_scripted` / `start_scripted_with_options` are
//! exported (`start_2d_with_stage_async` and `start_3d_with_stage_async` also
//! accept an explicit async render-stage factory).
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

mod backend;
mod bundle;
#[allow(dead_code)]
mod canvas_math;
mod error;
#[allow(dead_code)]
mod host_loop;
#[allow(dead_code)]
mod host_storage;
#[allow(dead_code)]
mod hybrid_plan;
#[allow(dead_code)]
mod input_core;
#[allow(dead_code)]
mod keyboard_core;
#[allow(dead_code)]
mod lifecycle_flush_core;
#[allow(dead_code)]
mod pointer_lock_core;
pub mod portal_bridge;
#[allow(dead_code)]
mod rebuild_budget;

pub use backend::WebBackend;
pub use bundle::{
    BundleManifest, DEFAULT_CANVAS_ID, DEFAULT_MANIFEST_PATH, MANIFEST_FORMAT, WebOptions,
    validate_bundle_path,
};
pub use error::WebError;

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[allow(dead_code)]
mod audio;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod backend_init;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[allow(dead_code)]
mod dom;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod fetch;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod gamepad;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod host;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod hybrid;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod hybrid_draw;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod hybrid_render;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod hybrid_resources;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod hybrid_types;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[allow(dead_code)]
mod input;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod lifecycle_flush;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub mod platform;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod platform_storage;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod pointer_lock;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[allow(dead_code)]
mod render;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[allow(dead_code)]
mod render_resources;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[allow(dead_code)]
mod render_texture;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
#[allow(dead_code)]
mod ui_draw;

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub use hybrid::{
    Hybrid3DFrame, Hybrid3DView, start_hybrid_3d, start_hybrid_3d_with_options,
    start_hybrid_3d_with_setup,
};

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
use mp_runtime::GamePlugin;

/// Start the default declarative scene with the default host options.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn start_scene() -> Result<(), wasm_bindgen::JsValue> {
    start_scene_with_options(WebOptions::default())
}

/// Start the default declarative scene with explicit host options.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn start_scene_with_options(options: WebOptions) -> Result<(), wasm_bindgen::JsValue> {
    spawn_host(None, options, None)
}

/// Start a 2D game plugin with the default host options.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn start_2d<P: GamePlugin + 'static>(plugin: P) -> Result<(), wasm_bindgen::JsValue> {
    start_2d_with_options(plugin, WebOptions::default())
}

/// Start a 2D game plugin with explicit host options.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn start_2d_with_options<P: GamePlugin + 'static>(
    plugin: P,
    options: WebOptions,
) -> Result<(), wasm_bindgen::JsValue> {
    spawn_host(Some(Box::new(plugin)), options, None)
}

/// Start a 2D game plugin with an explicit async render-stage factory.
///
/// The factory runs on startup, swapchain format changes, and device recovery,
/// receiving a live [`mp_render::WgpuBackend`] for non-blocking WGSL validation.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn start_2d_with_stage_async<P, F, Fut>(
    plugin: P,
    options: WebOptions,
    mut factory: F,
) -> Result<(), wasm_bindgen::JsValue>
where
    P: GamePlugin + 'static,
    F: FnMut(mp_render::WgpuBackend, mp_render::TextureFormat) -> Fut + 'static,
    Fut: std::future::Future<Output = Result<Option<Box<dyn mp_runtime::RenderStage>>, String>>
        + 'static,
{
    let stage_factory: render_resources::AsyncStageFactory =
        Box::new(move |backend, format| Box::pin(factory(backend, format)));
    spawn_host(Some(Box::new(plugin)), options, Some(stage_factory))
}

/// Start a 3D or hybrid game plugin with the default host options.
///
/// Uses the plugin's `GamePlugin::render_stage_async` hook (which defaults to
/// `GamePlugin::render_stage`) before the 2D/HUD pass on startup, format
/// rebuild, and device recovery.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn start_3d<P: GamePlugin + 'static>(plugin: P) -> Result<(), wasm_bindgen::JsValue> {
    start_3d_with_options(plugin, WebOptions::default())
}

/// Start a 3D or hybrid game plugin with explicit host options.
///
/// Uses the plugin's `GamePlugin::render_stage_async` hook (which defaults to
/// `GamePlugin::render_stage`) before the 2D/HUD pass on startup, format
/// rebuild, and device recovery.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn start_3d_with_options<P: GamePlugin + 'static>(
    plugin: P,
    options: WebOptions,
) -> Result<(), wasm_bindgen::JsValue> {
    spawn_host(Some(Box::new(plugin)), options, None)
}

/// Start a 3D or hybrid game plugin with an explicit async render-stage factory.
///
/// The factory runs on startup, swapchain format changes, and device recovery,
/// receiving a live [`mp_render::WgpuBackend`] for non-blocking WGSL validation.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn start_3d_with_stage_async<P, F, Fut>(
    plugin: P,
    options: WebOptions,
    mut factory: F,
) -> Result<(), wasm_bindgen::JsValue>
where
    P: GamePlugin + 'static,
    F: FnMut(mp_render::WgpuBackend, mp_render::TextureFormat) -> Fut + 'static,
    Fut: std::future::Future<Output = Result<Option<Box<dyn mp_runtime::RenderStage>>, String>>
        + 'static,
{
    let stage_factory: render_resources::AsyncStageFactory =
        Box::new(move |backend, format| Box::pin(factory(backend, format)));
    spawn_host(Some(Box::new(plugin)), options, Some(stage_factory))
}

/// Start a Luau-scripted game using `mp_web.json`'s `script_entry` and default options.
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "scripting"))]
pub fn start_scripted() -> Result<(), wasm_bindgen::JsValue> {
    start_scripted_with_options(WebOptions::default())
}

/// Start a Luau-scripted game using `mp_web.json`'s `script_entry` and explicit options.
#[cfg(all(target_arch = "wasm32", target_os = "unknown", feature = "scripting"))]
pub fn start_scripted_with_options(options: WebOptions) -> Result<(), wasm_bindgen::JsValue> {
    spawn_host(None, options, None)
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
fn spawn_host(
    plugin: Option<Box<dyn GamePlugin>>,
    options: WebOptions,
    stage_factory: Option<render_resources::AsyncStageFactory>,
) -> Result<(), wasm_bindgen::JsValue> {
    dom::install_panic_hook(&options.canvas_id);
    let window = dom::window().map_err(|error| wasm_bindgen::JsValue::from_str(error.message()))?;
    let canvas_id = options.canvas_id.clone();
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(error) = host::run(window, plugin, options, stage_factory).await {
            dom::show_error_for(&canvas_id, &error.to_string());
        }
    });
    Ok(())
}
