//! Install a game's clip bank exactly once during host construction.
use mp_runtime::prelude::{AudioHandle, ClipBank};
use mp_runtime::{GameApp, GamePlugin};
use std::sync::Arc;

pub fn install_audio(
    app: &mut GameApp,
    plugin: &dyn GamePlugin,
    open: impl FnOnce(Arc<ClipBank>) -> Result<AudioHandle, String>,
) -> Result<(), String> {
    if let Some(bank) = plugin.audio_bank() {
        app.set_audio(open(bank)?);
    }
    Ok(())
}
