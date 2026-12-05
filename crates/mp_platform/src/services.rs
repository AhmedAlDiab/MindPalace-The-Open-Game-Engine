//! Platform services: ads, billing, Play Games and OS-level actions.
//!
//! Guard rail: every command whose implementation
//! touches a Java/Android SDK object is dispatched through the `GameActivity`
//! instance with `activity.runOnUiThread { ... }`. The native game thread never
//! calls the Android SDK directly.

use core::fmt;

/// A command that must run on the Android UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiCommand {
    OpenUrl { url: String },
    Toast { message: String },
    ShowInterstitialAd { placement: String },
    ShowRewardedAd { placement: String },
    Purchase { sku: String },
    RestorePurchases,
    SignInPlayGames,
    ShowLeaderboard { board_id: String },
    SubmitScore { board_id: String, score: i64 },
}

/// Routes [`UiCommand`]s to the platform's UI thread.
///
/// The Android implementation (`mp_android::AndroidPlatform`) wraps the
/// `AndroidApp` and uses `run_on_java_main_thread`, which is `runOnUiThread` at
/// the JNI level. Tests use [`NoopPlatform`].
pub trait UiDispatcher {
    fn dispatch(&self, command: UiCommand);
}

/// Options each backend must provide to the engine.
pub trait PlatformServices: UiDispatcher {
    /// Human-readable platform name, for diagnostics.
    fn name(&self) -> &'static str;

    /// Name of the asset directory root exposed to the engine.
    fn asset_root(&self) -> &str {
        "assets"
    }

    /// Whether the backend can present a GPU surface at all.
    fn can_present(&self) -> bool;

    /// Keep the screen awake while true.
    fn set_keep_screen_on(&self, keep_on: bool);
}

/// Central entry point used by game code. Keeps the "must be on the UI thread"
/// rule in one place instead of scattering it across features.
#[derive(Clone)]
pub struct EngineShim<P: PlatformServices> {
    platform: P,
}

impl<P: PlatformServices> EngineShim<P> {
    pub fn new(platform: P) -> Self {
        Self { platform }
    }

    pub fn platform(&self) -> &P {
        &self.platform
    }

    /// Dispatch a UI-thread command. The concrete platform decides how to hop
    /// threads; Android uses `activity.runOnUiThread { ... }`.
    pub fn dispatch(&self, command: UiCommand) {
        self.platform.dispatch(command);
    }
}

/// A platform that logs every command and has no real backend. Used by tests
/// and by the desktop preview until the desktop adapter lands.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopPlatform;

impl UiDispatcher for NoopPlatform {
    fn dispatch(&self, command: UiCommand) {
        log::info!("noop platform dispatch: {command}");
    }
}

impl PlatformServices for NoopPlatform {
    fn name(&self) -> &'static str {
        "noop"
    }

    fn can_present(&self) -> bool {
        true
    }

    fn set_keep_screen_on(&self, keep_on: bool) {
        log::debug!("noop keep_screen_on={keep_on}");
    }
}

impl fmt::Display for UiCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UiCommand::OpenUrl { url } => write!(f, "OpenUrl({url})"),
            UiCommand::Toast { message } => write!(f, "Toast({message})"),
            UiCommand::ShowInterstitialAd { placement } => {
                write!(f, "ShowInterstitialAd({placement})")
            }
            UiCommand::ShowRewardedAd { placement } => {
                write!(f, "ShowRewardedAd({placement})")
            }
            UiCommand::Purchase { sku } => write!(f, "Purchase({sku})"),
            UiCommand::RestorePurchases => f.write_str("RestorePurchases"),
            UiCommand::SignInPlayGames => f.write_str("SignInPlayGames"),
            UiCommand::ShowLeaderboard { board_id } => {
                write!(f, "ShowLeaderboard({board_id})")
            }
            UiCommand::SubmitScore { board_id, score } => {
                write!(f, "SubmitScore({board_id}={score})")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct RecordingPlatform {
        log: Arc<Mutex<Vec<UiCommand>>>,
    }

    impl UiDispatcher for RecordingPlatform {
        fn dispatch(&self, command: UiCommand) {
            self.log.lock().unwrap().push(command);
        }
    }

    impl PlatformServices for RecordingPlatform {
        fn name(&self) -> &'static str {
            "recording"
        }

        fn can_present(&self) -> bool {
            true
        }

        fn set_keep_screen_on(&self, _keep_on: bool) {}
    }

    #[test]
    fn shim_forwards_commands() {
        let platform = RecordingPlatform::default();
        let log = platform.log.clone();
        let shim = EngineShim::new(platform);
        shim.dispatch(UiCommand::OpenUrl {
            url: "https://example.com".into(),
        });
        assert_eq!(log.lock().unwrap().len(), 1);
    }
}
