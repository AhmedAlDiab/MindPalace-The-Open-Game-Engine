//! Portable browser host loop and script initialization helpers.

use std::path::PathBuf;
use std::sync::Arc;

use mp_platform::AssetSource;
use mp_runtime::{GameApp, GamePlugin, MemoryStorage};
use mp_schema::Scene;

use crate::bundle::{BundleManifest, WebOptions};
use crate::error::WebError;

pub(crate) const FIXED_DELTA: f64 = 1.0 / 60.0;
const MAX_FRAME_DELTA: f64 = 0.25;
const IDLE_GAP: f64 = 1.0;

pub(crate) struct FrameState {
    last_timestamp_ms: Option<f64>,
    accumulator: f64,
    warned_slow_sim: bool,
}

impl FrameState {
    pub(crate) fn new() -> Self {
        Self {
            last_timestamp_ms: None,
            accumulator: 0.0,
            warned_slow_sim: false,
        }
    }

    /// Return the clamped frame delta and clear the accumulator after idle gaps.
    pub(crate) fn begin_frame(&mut self, timestamp_ms: f64) -> f64 {
        let timestamp_ok = timestamp_ms.is_finite();
        let raw = match self.last_timestamp_ms {
            Some(previous) if timestamp_ok && timestamp_ms > previous => {
                (timestamp_ms - previous) / 1000.0
            }
            _ => 0.0,
        };
        if timestamp_ok {
            self.last_timestamp_ms = Some(timestamp_ms);
        }
        if !raw.is_finite() || raw <= 0.0 {
            return 0.0;
        }
        if raw > IDLE_GAP {
            self.accumulator = 0.0;
            return 0.0;
        }
        raw.min(MAX_FRAME_DELTA)
    }

    /// Advance fixed simulation steps capped at `max_ticks`, clamping leftover debt.
    pub(crate) fn step_fixed(
        &mut self,
        app: &mut GameApp,
        delta: f64,
        max_ticks: usize,
        mut on_tick: impl FnMut(),
    ) -> Result<usize, WebError> {
        let max_ticks = max_ticks.max(1);
        self.accumulator += delta;
        let mut steps = 0usize;
        while self.accumulator >= FIXED_DELTA && steps < max_ticks {
            app.step();
            on_tick();
            if let Some(error) = app.script_error() {
                return Err(WebError::new(format!("script runtime error: {error}")));
            }
            self.accumulator -= FIXED_DELTA;
            steps += 1;
        }
        if self.accumulator >= FIXED_DELTA {
            if !self.warned_slow_sim {
                self.warned_slow_sim = true;
                let msg = format!(
                    "mindpalace: slow simulation frame clamped at max_ticks_per_frame={max_ticks}; dropping accumulated ticks"
                );
                #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
                web_sys::console::warn_1(&wasm_bindgen::JsValue::from_str(&msg));
                #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
                eprintln!("{msg}");
            }
            self.accumulator = 0.0;
        }
        Ok(steps)
    }
}

pub(crate) fn effective_max_ticks(manifest: &BundleManifest, options: &WebOptions) -> usize {
    manifest
        .max_ticks_per_frame
        .unwrap_or(options.max_ticks_per_frame)
        .max(1) as usize
}

#[cfg(feature = "scripting")]
pub(crate) fn build_script_plugin(
    manifest: &BundleManifest,
    source: &Arc<dyn AssetSource>,
    has_custom_plugin: bool,
) -> Result<Option<Box<dyn GamePlugin>>, WebError> {
    if !manifest.scripting || has_custom_plugin {
        return Ok(None);
    }
    let entry = manifest
        .script_entry
        .as_deref()
        .ok_or_else(|| WebError::new("manifest enables scripting without script_entry"))?;
    let script_src = source
        .read_string(std::path::Path::new(entry))
        .map_err(|error| WebError::new(format!("could not read script {entry}: {error}")))?;
    if let Some(diag) = mp_script::check_script_source(entry, &script_src)
        .into_iter()
        .next()
    {
        return Err(WebError::new(format!(
            "{}:{}: {}: {}",
            diag.file, diag.line, diag.code, diag.message
        )));
    }
    let config = mp_script::ScriptConfig {
        script_source: Some(Arc::clone(source)),
        script_root_prefix: Some("scripts".to_owned()),
        seed: manifest.seed,
        ..mp_script::ScriptConfig::default()
    };
    Ok(Some(Box::new(mp_script::ScriptPlugin::from_source(
        entry, script_src, config,
    ))))
}

#[cfg(not(feature = "scripting"))]
pub(crate) fn build_script_plugin(
    manifest: &BundleManifest,
    _source: &Arc<dyn AssetSource>,
    has_custom_plugin: bool,
) -> Result<Option<Box<dyn GamePlugin>>, WebError> {
    if manifest.scripting && !has_custom_plugin {
        return Err(WebError::new(
            "manifest enables scripting, but this web binary was built without mp_web/scripting",
        ));
    }
    Ok(None)
}

pub(crate) fn build_web_app(
    scene: Scene,
    manifest: &BundleManifest,
    source: Arc<dyn AssetSource>,
    active_plugin: Option<&dyn GamePlugin>,
    initial_storage: MemoryStorage,
    persistent: bool,
) -> Result<GameApp, WebError> {
    let scene_path = PathBuf::from(&manifest.scene);
    if persistent {
        GameApp::from_scene_with_external_storage(
            scene,
            manifest.seed,
            Some(source),
            scene_path,
            active_plugin,
            initial_storage,
        )
    } else {
        GameApp::from_scene_with_initial_storage(
            scene,
            manifest.seed,
            Some(source),
            scene_path,
            active_plugin,
            initial_storage,
        )
    }
    .map_err(|error| WebError::new(format!("game initialization failed: {error}")))
}

pub(crate) fn finish_web_app_init(app: &mut GameApp) -> Result<(), WebError> {
    app.prepare_initial_frame();
    app.emit_runtime_hook_logs();
    if let Some(error) = app.script_error() {
        return Err(WebError::new(format!("script init failed: {error}")));
    }
    Ok(())
}

#[cfg(test)]
#[path = "host_loop_test_support.rs"]
pub(crate) mod test_support;

#[cfg(test)]
#[path = "host_loop_tests.rs"]
mod tests;

#[cfg(all(test, feature = "scripting"))]
#[path = "host_loop_script_tests.rs"]
mod script_tests;
