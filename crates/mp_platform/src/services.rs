//! Platform services: haptics, storage, ads, billing, Play Games and OS-level
//! actions.
//!
//! Guard rail: every command whose implementation touches a Java/Android SDK
//! object is dispatched through the `GameActivity` instance with
//! `activity.runOnUiThread { ... }`. The native game thread never calls the
//! Android SDK directly.
//!
//! Message IDs are the wire contract shared with the Java `EngineShim` and are
//! locked to the ranges in the engine design notes §D.3.

use core::fmt;
use std::path::PathBuf;

/// JNI message IDs. Keep in sync with `EventIds.java` and
/// the engine design notes §D.3.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MessageId(pub u16);

impl MessageId {
    // Core: 0x0001-0x000F
    /// Haptic constant.
    pub const HAPTIC: Self = Self(0x0001);
    /// Audio focus constant.
    pub const AUDIO_FOCUS: Self = Self(0x0002);
    /// Insets constant.
    pub const INSETS: Self = Self(0x0003);
    /// Open url constant.
    pub const OPEN_URL: Self = Self(0x0004);
    /// Toast constant.
    pub const TOAST: Self = Self(0x0005);
    /// System back gesture/button, JVM → engine.
    pub const BACK_PRESS: Self = Self(0x0006);
    /// Encrypted storage result, JVM → engine.
    pub const STORAGE_EVENT: Self = Self(0x0007);
    /// Engine → JVM: move the activity to the background.
    pub const EXIT_TO_HOME: Self = Self(0x0008);
    /// Encrypted storage commands, engine → JVM.
    pub const STORAGE_READ: Self = Self(0x0009);
    /// Storage write constant.
    pub const STORAGE_WRITE: Self = Self(0x000A);
    /// Storage delete constant.
    pub const STORAGE_DELETE: Self = Self(0x000B);
    /// Storage list constant.
    pub const STORAGE_LIST: Self = Self(0x000C);
    /// Engine → JVM: close the activity. Only sent on an explicit game request.
    pub const FINISH_ACTIVITY: Self = Self(0x000D);
    /// Flush every pending storage write, engine → JVM.
    pub const STORAGE_FLUSH: Self = Self(0x000E);
    /// Tactile hardware primitive, engine → JVM. Payload is
    /// `[HapticPrimitive, intensity]`, two bytes.
    pub const HAPTIC_PRIMITIVE: Self = Self(0x000F);

    // Ads: 0x0010-0x001F
    /// Ad load interstitial constant.
    pub const AD_LOAD_INTERSTITIAL: Self = Self(0x0010);
    /// Ad show interstitial constant.
    pub const AD_SHOW_INTERSTITIAL: Self = Self(0x0011);
    /// Ad show rewarded constant.
    pub const AD_SHOW_REWARDED: Self = Self(0x0012);
    /// Ad load rewarded constant.
    pub const AD_LOAD_REWARDED: Self = Self(0x0013);
    /// User Messaging Platform consent commands, engine → JVM, and their
    /// single result event.
    pub const CONSENT_REQUEST: Self = Self(0x0014);
    /// Consent status constant.
    pub const CONSENT_STATUS: Self = Self(0x0015);
    /// Consent privacy options constant.
    pub const CONSENT_PRIVACY_OPTIONS: Self = Self(0x0016);
    /// Consent event constant.
    pub const CONSENT_EVENT: Self = Self(0x0017);
    /// Banner commands (engine → JVM) and their result event (JVM → engine).
    pub const AD_LOAD_BANNER: Self = Self(0x0018);
    /// Ad show banner constant.
    pub const AD_SHOW_BANNER: Self = Self(0x0019);
    /// Ad hide banner constant.
    pub const AD_HIDE_BANNER: Self = Self(0x001A);
    /// Ad destroy banner constant.
    pub const AD_DESTROY_BANNER: Self = Self(0x001B);
    /// Banner result. Payload is UTF-8 JSON:
    /// `{"event":"loaded","placement":"<id>","height_px":<int>}` or
    /// `{"event":"load_error","placement":"<id>","detail":"..."}`.
    pub const BANNER_EVENT: Self = Self(0x001C);
    /// Ad event constant.
    pub const AD_EVENT: Self = Self(0x001F);

    // Extended ads: 0x0040-0x0046. Existing wire IDs never move.
    /// Ad load app open constant.
    pub const AD_LOAD_APP_OPEN: Self = Self(0x0040);
    /// Ad show app open constant.
    pub const AD_SHOW_APP_OPEN: Self = Self(0x0041);
    /// Ad load rewarded interstitial constant.
    pub const AD_LOAD_REWARDED_INTERSTITIAL: Self = Self(0x0042);
    /// Ad show rewarded interstitial constant.
    pub const AD_SHOW_REWARDED_INTERSTITIAL: Self = Self(0x0043);
    /// Ad load native constant.
    pub const AD_LOAD_NATIVE: Self = Self(0x0044);
    /// Ad show native constant.
    pub const AD_SHOW_NATIVE: Self = Self(0x0045);
    /// Ad hide native constant.
    pub const AD_HIDE_NATIVE: Self = Self(0x0046);
    /// Engine -> JVM: encode, save, and/or share a captured RGBA screenshot.
    pub const SCREENSHOT_HANDLE: Self = Self(0x0048);
    /// JVM -> engine: UTF-8 JSON screenshot save/share result.
    pub const SCREENSHOT_RESULT: Self = Self(0x0049);
    /// Engine -> JVM: opt-in foreground clipboard read.
    pub const CLIPBOARD_READ: Self = Self(0x004A);
    /// JVM -> engine: UTF-8 JSON clipboard read reply.
    pub const CLIPBOARD_RESULT: Self = Self(0x004B);
    /// Engine -> JVM: show single-line soft keyboard input.
    pub const IME_SHOW: Self = Self(0x004C);
    /// Engine -> JVM: hide single-line soft keyboard input.
    pub const IME_HIDE: Self = Self(0x004D);
    /// JVM -> engine: UTF-8 JSON single-line IME event (`text`/`submit`/`cancel`).
    pub const IME_EVENT: Self = Self(0x004E);

    // Billing: 0x0020-0x002F
    /// Billing query products constant.
    pub const BILLING_QUERY_PRODUCTS: Self = Self(0x0020);
    /// Billing purchase constant.
    pub const BILLING_PURCHASE: Self = Self(0x0021);
    /// Billing restore constant.
    pub const BILLING_RESTORE: Self = Self(0x0022);
    /// Billing acknowledge constant.
    pub const BILLING_ACKNOWLEDGE: Self = Self(0x0023);
    /// Billing consume constant.
    pub const BILLING_CONSUME: Self = Self(0x0024);
    /// Billing result constant.
    pub const BILLING_RESULT: Self = Self(0x002F);

    // Play Games Services v2: 0x0030-0x003F
    /// Gpgs sign in constant.
    pub const GPGS_SIGN_IN: Self = Self(0x0030);
    /// Gpgs auth result constant.
    pub const GPGS_AUTH_RESULT: Self = Self(0x0031);
    /// Gpgs unlock achievement constant.
    pub const GPGS_UNLOCK_ACHIEVEMENT: Self = Self(0x0032);
    /// Gpgs increment achievement constant.
    pub const GPGS_INCREMENT_ACHIEVEMENT: Self = Self(0x0033);
    /// Gpgs show achievements constant.
    pub const GPGS_SHOW_ACHIEVEMENTS: Self = Self(0x0034);
    /// Gpgs submit score constant.
    pub const GPGS_SUBMIT_SCORE: Self = Self(0x0035);
    /// Gpgs show leaderboard constant.
    pub const GPGS_SHOW_LEADERBOARD: Self = Self(0x0036);
    /// Gpgs submit event constant.
    pub const GPGS_SUBMIT_EVENT: Self = Self(0x0037);
    /// Saved-game snapshot commands. Every result returns on
    /// [`MessageId::GPGS_OP_RESULT`]; there is no per-command result id.
    pub const GPGS_SNAPSHOT_OPEN: Self = Self(0x0038);
    /// Gpgs snapshot read constant.
    pub const GPGS_SNAPSHOT_READ: Self = Self(0x0039);
    /// Gpgs snapshot commit constant.
    pub const GPGS_SNAPSHOT_COMMIT: Self = Self(0x003A);
    /// Gpgs op result constant.
    pub const GPGS_OP_RESULT: Self = Self(0x003F);

    /// Raw JNI `int` value.
    pub const fn raw(self) -> u16 {
        self.0
    }

    /// Decode a raw JNI value, returning `None` for unassigned IDs.
    pub const fn from_raw(raw: u16) -> Option<Self> {
        match raw {
            0x0001..=0x001C
            | 0x001F..=0x0024
            | 0x002F..=0x003A
            | 0x003F..=0x0046
            | 0x0048..=0x004E => Some(Self(raw)),
            _ => None,
        }
    }
}

/// Haptic feedback strength. Encoded as one byte on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HapticKind {
    /// Light variant.
    Light = 0,
    /// Medium variant.
    Medium = 1,
    /// Heavy variant.
    Heavy = 2,
    /// Selection variant.
    Selection = 3,
}

impl HapticKind {
    /// Convert to byte.
    pub const fn to_byte(self) -> u8 {
        self as u8
    }

    /// Construct from byte.
    pub const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Light),
            1 => Some(Self::Medium),
            2 => Some(Self::Heavy),
            3 => Some(Self::Selection),
            _ => None,
        }
    }
}

/// Crisp tactile hardware primitive. Encoded as one byte on the wire.
///
/// [`HapticKind`] is a coarse strength hint that Android renders with the
/// legacy `performHapticFeedback` constants. A primitive names the shape of
/// the pulse instead, so a game can put a tick on a radial dial snap and a thud
/// on a landing. Intensity is separate (`0.0..=1.0`) and travels beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HapticPrimitive {
    /// Tick variant.
    Tick = 0,
    /// Click variant.
    Click = 1,
    /// Low tick variant.
    LowTick = 2,
    /// Thud variant.
    Thud = 3,
    /// Heavy impact variant.
    HeavyImpact = 4,
}

impl HapticPrimitive {
    /// Convert to byte.
    pub const fn to_byte(self) -> u8 {
        self as u8
    }

    /// Construct from byte.
    pub const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Tick),
            1 => Some(Self::Click),
            2 => Some(Self::LowTick),
            3 => Some(Self::Thud),
            4 => Some(Self::HeavyImpact),
            _ => None,
        }
    }
}

/// Android audio focus state. Encoded as one byte on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioFocus {
    /// Gain variant.
    Gain = 0,
    /// Loss variant.
    Loss = 1,
    /// Loss transient variant.
    LossTransient = 2,
    /// Loss transient can duck variant.
    LossTransientCanDuck = 3,
    /// Loss permanent variant.
    LossPermanent = 4,
}

impl AudioFocus {
    /// Convert to byte.
    pub const fn to_byte(self) -> u8 {
        self as u8
    }

    /// Construct from byte.
    pub const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Gain),
            1 => Some(Self::Loss),
            2 => Some(Self::LossTransient),
            3 => Some(Self::LossTransientCanDuck),
            4 => Some(Self::LossPermanent),
            _ => None,
        }
    }
}

/// An event delivered from the JVM into the engine. Core events are typed so
/// the game loop can consume them without allocation; SDK result events carry
/// their JSON payload bytes.
#[derive(Clone, Debug, PartialEq)]
pub enum PlatformEvent {
    /// Audio focus variant.
    AudioFocus(AudioFocus),
    /// Insets variant.
    Insets([f32; 4]),
    /// Ad event variant.
    AdEvent(Vec<u8>),
    /// Purchase result variant.
    PurchaseResult(Vec<u8>),
    /// Auth result variant.
    AuthResult(Vec<u8>),
    /// Op result variant.
    OpResult(Vec<u8>),
    /// UMP consent result. Payload is UTF-8 JSON:
    /// `{"canRequestAds":true,"privacyOptionsRequired":false}` or
    /// `{"error":"...","code":3}`.
    ConsentEvent(Vec<u8>),
    /// Banner lifecycle result. Decode with `crate::decode_banner_reply`:
    /// carries the rendered banner height in physical px on load.
    BannerEvent(Vec<u8>),
    /// The user pressed back. The game decides what to do.
    BackPress,
    /// A storage command finished. Payload is UTF-8 JSON:
    /// `{"key":"<key>","error":"corrupted"}` on failure, `{"key":"<key>"}`
    /// on success.
    StorageEvent(Vec<u8>),
    /// A screenshot save/share command finished. Payload is UTF-8 JSON:
    /// `{"ok":true,"label":"...","path":"..."}` or `{"ok":false,"label":"...","error":"..."}`.
    ScreenshotResult(Vec<u8>),
    /// Clipboard read reply. Payload is UTF-8 JSON:
    /// `{"ok":true,"text":"..."}` or `{"ok":false,"error":"..."}`.
    ClipboardResult(Vec<u8>),
    /// Single-line IME event. Payload is UTF-8 JSON:
    /// `{"kind":"text"|"submit"|"cancel","text":"..."}`.
    ImeEvent(Vec<u8>),
    /// Unknown variant.
    Unknown {
        /// Identifier.
        id: u16,
        /// Payload.
        payload: Vec<u8>,
    },
}

impl PlatformEvent {
    /// Decode a wire `(id, payload)` pair delivered by `nativeOnEvent`.
    pub fn from_wire(id: u16, payload: &[u8]) -> Self {
        match MessageId::from_raw(id) {
            Some(MessageId::AUDIO_FOCUS) => payload
                .first()
                .and_then(|byte| AudioFocus::from_byte(*byte))
                .map(Self::AudioFocus)
                .unwrap_or_else(|| Self::Unknown {
                    id,
                    payload: payload.to_vec(),
                }),
            Some(MessageId::INSETS) if payload.len() >= 16 => {
                let mut floats = [0.0f32; 4];
                // `as_chunks` also compiles on MSRV 1.96 and satisfies the
                // `chunks_exact_to_as_chunks` lint on newer toolchains.
                for (dst, chunk) in floats.iter_mut().zip(payload.as_chunks::<4>().0) {
                    *dst = f32::from_le_bytes(*chunk);
                }
                Self::Insets(floats)
            }
            Some(MessageId::BACK_PRESS) => Self::BackPress,
            Some(MessageId::STORAGE_EVENT) => Self::StorageEvent(payload.to_vec()),
            Some(MessageId::AD_EVENT) => Self::AdEvent(payload.to_vec()),
            Some(MessageId::BILLING_RESULT) => Self::PurchaseResult(payload.to_vec()),
            Some(MessageId::GPGS_AUTH_RESULT) => Self::AuthResult(payload.to_vec()),
            Some(MessageId::GPGS_OP_RESULT) => Self::OpResult(payload.to_vec()),
            Some(MessageId::CONSENT_EVENT) => Self::ConsentEvent(payload.to_vec()),
            Some(MessageId::BANNER_EVENT) => Self::BannerEvent(payload.to_vec()),
            Some(MessageId::SCREENSHOT_RESULT) => Self::ScreenshotResult(payload.to_vec()),
            Some(MessageId::CLIPBOARD_RESULT) => Self::ClipboardResult(payload.to_vec()),
            Some(MessageId::IME_EVENT) => Self::ImeEvent(payload.to_vec()),
            _ => Self::Unknown {
                id,
                payload: payload.to_vec(),
            },
        }
    }
}

/// A command that must run on the Android UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiCommand {
    /// Open url variant.
    OpenUrl {
        /// Url.
        url: String,
    },
    /// Toast variant.
    Toast {
        /// Message.
        message: String,
    },
    /// Move the activity to the background (default back-press action).
    ExitToHome,
    /// Close the activity. The game must ask for this explicitly; Back alone
    /// never finishes the task.
    FinishActivity,
    /// Show interstitial ad variant.
    ShowInterstitialAd {
        /// Placement.
        placement: String,
    },
    /// Show rewarded ad variant.
    ShowRewardedAd {
        /// Placement.
        placement: String,
    },
    /// Purchase variant.
    Purchase {
        /// Product type.
        product_type: BillingProductType,
        /// SKU.
        sku: String,
    },
    /// Restore purchases variant.
    RestorePurchases,
    /// Sign in play games variant.
    SignInPlayGames,
    /// Show leaderboard variant.
    ShowLeaderboard {
        /// Board identifier.
        board_id: String,
    },
    /// Submit score variant.
    SubmitScore {
        /// Board identifier.
        board_id: String,
        /// Score.
        score: i64,
    },
    /// Handle screenshot variant.
    HandleScreenshot {
        /// File.
        file: String,
        /// Width.
        width: u32,
        /// Height.
        height: u32,
        /// Label.
        label: String,
        /// Action.
        action: String,
    },
    /// Read clipboard variant.
    ReadClipboard,
    /// Show ime variant.
    ShowIme {
        /// Initial.
        initial: String,
        /// Hint.
        hint: String,
        /// Maximum length.
        max_len: u32,
    },
    /// Hide ime variant.
    HideIme,
}

/// Routes [`UiCommand`]s to the platform's UI thread.
///
/// The Android implementation (`mp_android::AndroidPlatform`) wraps the
/// `AndroidApp` and uses the JNI `EngineShim.dispatch(int, byte[])` hop.
/// Tests use [`NoopPlatform`].
pub trait UiDispatcher {
    /// Dispatch.
    fn dispatch(&self, command: UiCommand);
}

/// Haptic feedback service. Always available; no Android SDK object is touched
/// on the game thread.
pub trait HapticService: Send + Sync {
    /// Play.
    fn play(&self, kind: HapticKind);

    /// Plays a hardware primitive at `intensity`, clamped to `0.0..=1.0`.
    ///
    /// The default maps the primitive onto the closest [`HapticKind`], so a
    /// platform that only knows the legacy constants keeps working. Android
    /// overrides this to compose the real `VibrationEffect` primitive.
    fn play_primitive(&self, primitive: HapticPrimitive, intensity: f32) {
        let strength = if intensity.is_finite() {
            intensity.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if strength <= 0.0 {
            return;
        }
        self.play(match primitive {
            HapticPrimitive::Tick => HapticKind::Light,
            HapticPrimitive::Click => HapticKind::Selection,
            HapticPrimitive::LowTick => HapticKind::Selection,
            HapticPrimitive::Thud => {
                if strength >= 0.75 {
                    HapticKind::Heavy
                } else {
                    HapticKind::Medium
                }
            }
            HapticPrimitive::HeavyImpact => HapticKind::Heavy,
        });
    }
}

/// Storage service.
///
/// `internal_data_dir` exposes the app-internal path. The key/value methods
/// use the encrypted store (`StorageCrypto.java`: AES-256-GCM with an
/// `AndroidKeyStore` key) and are asynchronous: each command's result arrives
/// once as [`PlatformEvent::StorageEvent`]. Decode it with
/// [`crate::decode_reply`].
///
/// A key whose ciphertext cannot be decrypted produces a `corrupted` reply. A
/// later [`StorageService::save`] or [`StorageService::delete`] for the same
/// key clears the flag, so the game recovers by writing the value again.
pub trait StorageService: Send + Sync {
    /// Internal data directory.
    fn internal_data_dir(&self) -> Option<PathBuf>;

    /// Read the encrypted value for `key`.
    fn read(&self, key: &str) {
        let _ = key;
    }

    /// Write `value` under `key`, replacing any existing value.
    fn save(&self, key: &str, value: &[u8]) {
        let _ = (key, value);
    }

    /// Delete `key`. Missing keys are not an error.
    fn delete(&self, key: &str) {
        let _ = key;
    }

    /// List every stored key.
    fn list(&self) {}

    /// Wait until every earlier write and delete has reached the disk. The
    /// reply arrives as a `StorageEvent` with `{"flushed":true}`.
    fn flush(&self) {}
}

/// Advertisement service. Only present when an ad feature is enabled.
pub trait AdService: Send + Sync {
    /// Load interstitial.
    fn load_interstitial(&self, placement: &str);
    /// Show interstitial.
    fn show_interstitial(&self, placement: &str);
    /// Load rewarded.
    fn load_rewarded(&self, placement: &str);
    /// Show rewarded.
    fn show_rewarded(&self, placement: &str);

    /// Load an App Open ad; showing remains an explicit game decision.
    fn load_app_open(&self, placement: &str);
    /// Show app open.
    fn show_app_open(&self, placement: &str);
    /// Load rewarded interstitial.
    fn load_rewarded_interstitial(&self, placement: &str);
    /// Show rewarded interstitial.
    fn show_rewarded_interstitial(&self, placement: &str);
    /// Load native.
    fn load_native(&self, placement: &str);
    /// Show a native card in physical `[x, y, width, height]` pixels.
    fn show_native(&self, placement: &str, rect: [i32; 4], dark: bool);
    /// Hide native.
    fn hide_native(&self);

    /// Ask UMP for fresh consent. The result arrives as
    /// [`PlatformEvent::ConsentEvent`].
    fn request_consent(&self) {}

    /// Read the current consent state without showing a form.
    fn consent_status(&self) {}

    /// Show the privacy options form so the player can change consent.
    fn show_privacy_options(&self) {}

    /// Load a banner for `placement` (bottom overlay). The load result and
    /// rendered height (physical px) arrive as `PlatformEvent::BannerEvent`.
    fn load_banner(&self, _placement: &str) {}

    /// Show the loaded banner at the bottom of the screen.
    fn show_banner(&self, _placement: &str) {}

    /// Hide the banner without destroying it (frees its screen space).
    fn hide_banner(&self) {}

    /// Destroy the banner, releasing its view and SDK resources.
    fn destroy_banner(&self) {}
}

/// Billing product type for Google Play Billing 8+ `ProductDetails` queries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BillingProductType {
    /// In app variant.
    InApp,
    /// Subscription variant.
    Subscription,
}

impl BillingProductType {
    /// Play Billing's `subs` product type (also named `Subscription`).
    #[allow(non_upper_case_globals)]
    pub const Subs: Self = Self::Subscription;

    /// Borrow as string.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InApp => "inapp",
            Self::Subscription => "subs",
        }
    }
}

/// Google Play Billing service. Only present when `billing-googleplay` is on.
pub trait BillingService: Send + Sync {
    /// Query products.
    fn query_products(&self, product_type: BillingProductType, product_ids: &[&str]);
    /// Purchase.
    fn purchase(&self, product_type: BillingProductType, product_id: &str);
    /// Restore.
    fn restore(&self);
    /// Acknowledge purchase.
    fn acknowledge_purchase(&self, token: &str);
    /// Consume purchase.
    fn consume_purchase(&self, token: &str);
}

/// What to do when a cloud save conflicts with a newer snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapshotConflictPolicy {
    /// Most recently modified variant.
    MostRecentlyModified,
    /// Longest playtime variant.
    LongestPlaytime,
    /// Android immediately returns `ok:false, error:manual_conflict_resolution_unsupported`
    /// before opening the slot.
    Manual,
}

impl SnapshotConflictPolicy {
    /// Borrow as string.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MostRecentlyModified => "most_recently_modified",
            Self::LongestPlaytime => "longest_playtime",
            Self::Manual => "manual",
        }
    }
}

/// Play Games Services v2 trait.
pub trait GameServices: Send + Sync {
    /// Request sign in.
    fn request_sign_in(&self);
    /// Unlock achievement.
    fn unlock_achievement(&self, id: &str);
    /// Increment achievement.
    fn increment_achievement(&self, id: &str, steps: u32);
    /// Show achievements UI.
    fn show_achievements_ui(&self);
    /// Submit score.
    fn submit_score(&self, leaderboard_id: &str, score: i64);
    /// Show leaderboard UI.
    fn show_leaderboard_ui(&self, leaderboard_id: Option<&str>);
    /// Submit event.
    fn submit_event(&self, event_id: &str, amount: u64);

    /// Open (and optionally create) a saved-game snapshot. The result arrives
    /// on `GPGS_OP_RESULT` with `{"op":"snapshot_open",...}`.
    fn snapshot_open(&self, name: &str, create: bool) {
        let _ = (name, create);
    }

    /// Read the bytes of a snapshot.
    fn snapshot_read(&self, name: &str) {
        let _ = name;
    }

    /// Write bytes to a snapshot and commit it with a conflict policy.
    fn snapshot_commit(&self, name: &str, value: &[u8], policy: SnapshotConflictPolicy) {
        let _ = (name, value, policy);
    }
}

/// Options each backend must provide to the engine.
pub trait PlatformServices: UiDispatcher + Send + Sync {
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

    /// Haptics are a core service and always present.
    fn haptics(&self) -> &dyn HapticService;

    /// App-internal storage path.
    fn storage(&self) -> &dyn StorageService;

    /// Ads adapter. `None` when no ad feature is compiled in.
    fn ads(&self) -> Option<&dyn AdService> {
        None
    }

    /// Billing adapter. `None` when `billing-googleplay` is off.
    fn billing(&self) -> Option<&dyn BillingService> {
        None
    }

    /// Play Games adapter. `None` when `play-games` is off.
    fn game_services(&self) -> Option<&dyn GameServices> {
        None
    }

    /// Drain one JVM-delivered event. `None` when empty or unsupported.
    fn poll_event(&self) -> Option<PlatformEvent> {
        None
    }
}

/// Central entry point used by game code. Keeps the "must be on the UI thread"
/// rule in one place instead of scattering it across features.
#[derive(Clone)]
pub struct EngineShim<P: PlatformServices> {
    platform: P,
}

impl<P: PlatformServices> EngineShim<P> {
    /// Create a new instance.
    pub fn new(platform: P) -> Self {
        Self { platform }
    }

    /// Platform.
    pub fn platform(&self) -> &P {
        &self.platform
    }

    /// Dispatch a UI-thread command. The concrete platform decides how to hop
    /// threads; Android uses the JNI `EngineShim.dispatch` call.
    pub fn dispatch(&self, command: UiCommand) {
        self.platform.dispatch(command);
    }

    /// Haptics.
    pub fn haptics(&self) -> &dyn HapticService {
        self.platform.haptics()
    }

    /// Storage.
    pub fn storage(&self) -> &dyn StorageService {
        self.platform.storage()
    }

    /// Read an encrypted value. The reply arrives as a `StorageEvent`.
    pub fn storage_read(&self, key: &str) {
        self.platform.storage().read(key);
    }

    /// Save an encrypted value. Clears a `corrupted` flag for the same key.
    pub fn storage_save(&self, key: &str, value: &[u8]) {
        self.platform.storage().save(key, value);
    }

    /// Delete an encrypted value. Clears a `corrupted` flag for the same key.
    pub fn storage_delete(&self, key: &str) {
        self.platform.storage().delete(key);
    }

    /// List every encrypted storage key.
    pub fn storage_list(&self) {
        self.platform.storage().list();
    }

    /// Flush every pending storage write to disk. The reply arrives as a
    /// `StorageEvent` with `{"flushed":true}`; call from `Pause` handlers
    /// so backgrounding never races in-flight writes.
    pub fn flush_storage(&self) {
        self.platform.storage().flush();
    }

    /// Ads.
    pub fn ads(&self) -> Option<&dyn AdService> {
        self.platform.ads()
    }

    /// Billing.
    pub fn billing(&self) -> Option<&dyn BillingService> {
        self.platform.billing()
    }

    /// Game services.
    pub fn game_services(&self) -> Option<&dyn GameServices> {
        self.platform.game_services()
    }

    /// Drain one platform event. Call at tick start.
    pub fn poll_event(&self) -> Option<PlatformEvent> {
        self.platform.poll_event()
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

impl HapticService for NoopPlatform {
    fn play(&self, kind: HapticKind) {
        log::info!("noop haptic: {kind:?}");
    }
}

impl StorageService for NoopPlatform {
    fn internal_data_dir(&self) -> Option<PathBuf> {
        None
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

    fn haptics(&self) -> &dyn HapticService {
        self
    }

    fn storage(&self) -> &dyn StorageService {
        self
    }
}

impl fmt::Display for UiCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UiCommand::OpenUrl { url } => write!(f, "OpenUrl({url})"),
            UiCommand::Toast { message } => write!(f, "Toast({message})"),
            UiCommand::ExitToHome => f.write_str("ExitToHome"),
            UiCommand::FinishActivity => f.write_str("FinishActivity"),
            UiCommand::ShowInterstitialAd { placement } => {
                write!(f, "ShowInterstitialAd({placement})")
            }
            UiCommand::ShowRewardedAd { placement } => {
                write!(f, "ShowRewardedAd({placement})")
            }
            UiCommand::Purchase { product_type, sku } => {
                write!(f, "Purchase({}:{sku})", product_type.as_str())
            }
            UiCommand::RestorePurchases => f.write_str("RestorePurchases"),
            UiCommand::SignInPlayGames => f.write_str("SignInPlayGames"),
            UiCommand::ShowLeaderboard { board_id } => {
                write!(f, "ShowLeaderboard({board_id})")
            }
            UiCommand::SubmitScore { board_id, score } => {
                write!(f, "SubmitScore({board_id}={score})")
            }
            UiCommand::HandleScreenshot { label, action, .. } => {
                write!(f, "HandleScreenshot({label}:{action})")
            }
            UiCommand::ReadClipboard => f.write_str("ReadClipboard"),
            UiCommand::ShowIme { max_len, .. } => write!(f, "ShowIme(max_len={max_len})"),
            UiCommand::HideIme => f.write_str("HideIme"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn all_ids() -> [MessageId; 30] {
        [
            MessageId::HAPTIC,
            MessageId::AUDIO_FOCUS,
            MessageId::INSETS,
            MessageId::OPEN_URL,
            MessageId::TOAST,
            MessageId::FINISH_ACTIVITY,
            MessageId::STORAGE_FLUSH,
            MessageId::AD_LOAD_INTERSTITIAL,
            MessageId::AD_SHOW_INTERSTITIAL,
            MessageId::AD_SHOW_REWARDED,
            MessageId::AD_LOAD_REWARDED,
            MessageId::AD_EVENT,
            MessageId::CONSENT_REQUEST,
            MessageId::CONSENT_STATUS,
            MessageId::CONSENT_PRIVACY_OPTIONS,
            MessageId::CONSENT_EVENT,
            MessageId::BILLING_QUERY_PRODUCTS,
            MessageId::BILLING_PURCHASE,
            MessageId::BILLING_RESTORE,
            MessageId::BILLING_ACKNOWLEDGE,
            MessageId::BILLING_CONSUME,
            MessageId::BILLING_RESULT,
            MessageId::GPGS_SIGN_IN,
            MessageId::GPGS_AUTH_RESULT,
            MessageId::GPGS_UNLOCK_ACHIEVEMENT,
            MessageId::GPGS_INCREMENT_ACHIEVEMENT,
            MessageId::GPGS_SNAPSHOT_OPEN,
            MessageId::GPGS_SNAPSHOT_READ,
            MessageId::GPGS_SNAPSHOT_COMMIT,
            MessageId::GPGS_OP_RESULT,
        ]
    }

    #[test]
    fn message_ids_are_unique_and_in_locked_ranges() {
        let ids = all_ids();
        for id in ids {
            assert!(
                id.raw() >= 0x0001 && id.raw() <= 0x003F,
                "out of range: {id:?}"
            );
            assert_eq!(MessageId::from_raw(id.raw()), Some(id));
        }
        for (i, a) in ids.iter().enumerate() {
            for b in &ids[i + 1..] {
                assert_ne!(a, b, "duplicate message id {a:?}");
            }
        }
        assert_eq!(MessageId::from_raw(0x0000), None);
        assert_eq!(MessageId::from_raw(0x0047), None);
    }

    #[test]
    fn unassigned_wire_ids_are_rejected() {
        for raw in [
            0,
            0x001D,
            0x001E,
            0x0025,
            0x002E,
            0x003B,
            0x003E,
            0x0047,
            u16::MAX,
        ] {
            assert_eq!(MessageId::from_raw(raw), None, "unassigned id {raw:#06x}");
        }
    }

    #[test]
    fn core_payloads_decode_without_allocation() {
        let focus = PlatformEvent::from_wire(MessageId::AUDIO_FOCUS.raw(), &[3]);
        assert_eq!(
            focus,
            PlatformEvent::AudioFocus(AudioFocus::LossTransientCanDuck)
        );

        let mut flat = Vec::new();
        for value in [1.0f32, 2.0, 3.0, 4.0] {
            flat.extend_from_slice(&value.to_le_bytes());
        }
        let event = PlatformEvent::from_wire(MessageId::INSETS.raw(), &flat);
        assert_eq!(event, PlatformEvent::Insets([1.0, 2.0, 3.0, 4.0]));
    }

    #[test]
    fn sdk_events_carry_json_bytes() {
        let json = br#"{"ok":true}"#;
        assert_eq!(
            PlatformEvent::from_wire(MessageId::AD_EVENT.raw(), json),
            PlatformEvent::AdEvent(json.to_vec())
        );
        assert_eq!(
            PlatformEvent::from_wire(MessageId::BILLING_RESULT.raw(), json),
            PlatformEvent::PurchaseResult(json.to_vec())
        );
        assert_eq!(
            PlatformEvent::from_wire(MessageId::GPGS_AUTH_RESULT.raw(), json),
            PlatformEvent::AuthResult(json.to_vec())
        );
        assert_eq!(
            PlatformEvent::from_wire(MessageId::GPGS_OP_RESULT.raw(), json),
            PlatformEvent::OpResult(json.to_vec())
        );
        assert_eq!(
            PlatformEvent::from_wire(MessageId::SCREENSHOT_RESULT.raw(), json),
            PlatformEvent::ScreenshotResult(json.to_vec())
        );
        assert_eq!(
            PlatformEvent::from_wire(MessageId::CLIPBOARD_RESULT.raw(), json),
            PlatformEvent::ClipboardResult(json.to_vec())
        );
        assert_eq!(
            PlatformEvent::from_wire(MessageId::IME_EVENT.raw(), json),
            PlatformEvent::ImeEvent(json.to_vec())
        );
    }

    #[test]
    fn haptic_and_audio_focus_round_trip() {
        for kind in [
            HapticKind::Light,
            HapticKind::Medium,
            HapticKind::Heavy,
            HapticKind::Selection,
        ] {
            assert_eq!(HapticKind::from_byte(kind.to_byte()), Some(kind));
        }
        assert_eq!(HapticKind::from_byte(9), None);
        for primitive in [
            HapticPrimitive::Tick,
            HapticPrimitive::Click,
            HapticPrimitive::LowTick,
            HapticPrimitive::Thud,
            HapticPrimitive::HeavyImpact,
        ] {
            assert_eq!(
                HapticPrimitive::from_byte(primitive.to_byte()),
                Some(primitive)
            );
        }
        assert_eq!(HapticPrimitive::from_byte(5), None);
        // HeavyImpact must stay id 4: the Android shim keys its scale clamp on it.
        assert_eq!(HapticPrimitive::HeavyImpact.to_byte(), 4);
        for focus in [
            AudioFocus::Gain,
            AudioFocus::Loss,
            AudioFocus::LossTransient,
            AudioFocus::LossTransientCanDuck,
            AudioFocus::LossPermanent,
        ] {
            assert_eq!(AudioFocus::from_byte(focus.to_byte()), Some(focus));
        }
    }

    #[derive(Clone, Default)]
    struct RecordingPlatform {
        log: Arc<Mutex<Vec<UiCommand>>>,
        events: Arc<Mutex<Vec<PlatformEvent>>>,
    }

    impl UiDispatcher for RecordingPlatform {
        fn dispatch(&self, command: UiCommand) {
            self.log.lock().unwrap().push(command);
        }
    }

    impl HapticService for RecordingPlatform {
        fn play(&self, kind: HapticKind) {
            self.events.lock().unwrap().push(PlatformEvent::Unknown {
                id: MessageId::HAPTIC.raw(),
                payload: vec![kind.to_byte()],
            });
        }
    }

    impl StorageService for RecordingPlatform {
        fn internal_data_dir(&self) -> Option<PathBuf> {
            Some(PathBuf::from("/data/data/test"))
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

        fn haptics(&self) -> &dyn HapticService {
            self
        }

        fn storage(&self) -> &dyn StorageService {
            self
        }

        fn poll_event(&self) -> Option<PlatformEvent> {
            self.events.lock().unwrap().pop()
        }
    }

    #[test]
    fn shim_forwards_commands_services_and_events() {
        let platform = RecordingPlatform::default();
        let log = platform.log.clone();
        let shim = EngineShim::new(platform);
        shim.dispatch(UiCommand::OpenUrl {
            url: "https://example.com".into(),
        });
        assert_eq!(log.lock().unwrap().len(), 1);

        shim.haptics().play(HapticKind::Heavy);
        assert_eq!(
            shim.poll_event(),
            Some(PlatformEvent::Unknown {
                id: MessageId::HAPTIC.raw(),
                payload: vec![HapticKind::Heavy.to_byte()],
            })
        );
        assert_eq!(
            shim.storage().internal_data_dir(),
            Some(PathBuf::from("/data/data/test"))
        );
        assert!(shim.ads().is_none());
        assert!(shim.billing().is_none());
        assert!(shim.game_services().is_none());
    }

    #[test]
    fn primitive_falls_back_to_the_closest_kind() {
        let platform = RecordingPlatform::default();
        let shim = EngineShim::new(platform);
        shim.haptics()
            .play_primitive(HapticPrimitive::HeavyImpact, 0.0);
        assert_eq!(shim.poll_event(), None);
        shim.haptics()
            .play_primitive(HapticPrimitive::HeavyImpact, 0.8);
        assert_eq!(
            shim.poll_event(),
            Some(PlatformEvent::Unknown {
                id: MessageId::HAPTIC.raw(),
                payload: vec![HapticKind::Heavy.to_byte()],
            })
        );
        shim.haptics().play_primitive(HapticPrimitive::Tick, 1.0);
        assert_eq!(
            shim.poll_event(),
            Some(PlatformEvent::Unknown {
                id: MessageId::HAPTIC.raw(),
                payload: vec![HapticKind::Light.to_byte()],
            })
        );
    }
}
