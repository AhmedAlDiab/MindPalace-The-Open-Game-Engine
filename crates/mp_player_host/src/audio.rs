//! Install a game's clip bank exactly once during host construction.
use mp_runtime::prelude::{AudioHandle, ClipBank};
use mp_runtime::{GameApp, GamePlugin};
use std::sync::Arc;

/// Install audio.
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

#[cfg(any(test, target_os = "android"))]
pub(crate) fn focus_gain(focus: mp_platform::AudioFocus) -> Option<f32> {
    use mp_platform::AudioFocus::*;
    match focus {
        Gain => Some(1.),
        LossTransientCanDuck => Some(0.2),
        Loss | LossTransient | LossPermanent => None,
    }
}
#[test]
fn resume_without_audio_focus_stays_paused() {
    use mp_platform::AudioFocus::*;
    for f in [Loss, LossTransient, LossPermanent] {
        assert!(focus_gain(f).is_none());
    }
    assert_eq!(focus_gain(LossTransientCanDuck), Some(0.2));
    assert_eq!(focus_gain(Gain), Some(1.));
}
