//! Browser wasm entry point for the hybrid 3D scene and HUD.

use crate::scene;

/// Start the browser hybrid 3D host.
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() -> Result<(), wasm_bindgen::JsValue> {
    let mut angle = 0.0_f32;
    mp_web::start_hybrid_3d(scene::FONT_PATH, move |view, hud| {
        angle = (angle + view.delta_seconds * 0.9).rem_euclid(std::f32::consts::TAU);
        scene::build_hud(view.font, view.font_slot, view.width, view.height, hud);
        let aspect = view.width as f32 / view.height.max(1) as f32;
        mp_web::Hybrid3DFrame {
            scene: scene::scene_uniform(aspect),
            object: scene::object_uniform(angle),
            clear_color: scene::CLEAR,
        }
    })
}
