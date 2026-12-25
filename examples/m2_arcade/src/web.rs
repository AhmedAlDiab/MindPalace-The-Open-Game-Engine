//! Browser wasm entry point for the shared Star Sweeper plugin.

use crate::StarSweeper;

/// Start the browser host with the Star Sweeper plugin and default options.
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() -> Result<(), wasm_bindgen::JsValue> {
    mp_web::start_2d(StarSweeper)
}
