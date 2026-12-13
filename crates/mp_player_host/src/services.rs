//! Host request delivery shared by platform hosts and CPU tests.
use mp_platform::{EngineShim, PlatformServices};
pub use mp_runtime::host_requests::drain_storage;
use mp_runtime::{GameApp, HapticRequest, StorageRequest};

/// Dispatch outside GameApp::step; disabled providers consume requests safely.
pub fn drain_ads(app: &mut GameApp, ads: Option<&dyn mp_platform::AdService>) {
    use mp_platform::AdKind;
    use mp_runtime::AdRequest::*;
    let canvas = app.canvas_size();
    let surface = app.surface_size().unwrap_or([0, 0]);
    for request in app.drain_ad_requests() {
        let Some(ads) = ads else { continue };
        match request {
            RequestConsent => ads.request_consent(),
            ShowPrivacyOptions => ads.show_privacy_options(),
            Load { kind, placement } => match kind {
                AdKind::Banner => ads.load_banner(&placement),
                AdKind::Interstitial => ads.load_interstitial(&placement),
                AdKind::Rewarded => ads.load_rewarded(&placement),
                AdKind::AppOpen => ads.load_app_open(&placement),
                AdKind::RewardedInterstitial => ads.load_rewarded_interstitial(&placement),
                AdKind::Native => ads.load_native(&placement),
                AdKind::Unknown => {}
            },
            Show { kind, placement } => match kind {
                AdKind::Banner => ads.show_banner(&placement),
                AdKind::Interstitial => ads.show_interstitial(&placement),
                AdKind::Rewarded => ads.show_rewarded(&placement),
                AdKind::AppOpen => ads.show_app_open(&placement),
                AdKind::RewardedInterstitial => ads.show_rewarded_interstitial(&placement),
                AdKind::Native => ads.show_native(&placement, [0; 4], false),
                AdKind::Unknown => {}
            },
            HideBanner => ads.hide_banner(),
            DestroyBanner => ads.destroy_banner(),
            ShowNativePhysical {
                placement,
                rect_px,
                dark,
            } => ads.show_native(&placement, rect_px, dark),
            ShowNative {
                placement,
                canvas_rect,
                dark,
            } => {
                let rect = if surface.contains(&0) {
                    [0; 4]
                } else {
                    crate::canvas_rect_to_physical(
                        canvas_rect,
                        surface,
                        [canvas.0 as f32, canvas.1 as f32],
                    )
                };
                ads.show_native(&placement, rect, dark);
            }
            HideNative => ads.hide_native(),
        }
    }
}

/// Preserve banner inset handling in the host while delivering the unified reply.
pub fn deliver_ad_event(app: &mut GameApp, event: &mp_platform::PlatformEvent) {
    match event {
        mp_platform::PlatformEvent::AdEvent(_) | mp_platform::PlatformEvent::BannerEvent(_) => {
            if let Some(reply) = mp_platform::decode_ad_event(event) {
                app.push_ad_event(reply);
            }
        }
        mp_platform::PlatformEvent::ConsentEvent(payload) => {
            app.push_consent_event(mp_platform::decode_consent_reply(payload));
        }
        _ => {}
    }
}

pub fn drain_platform(app: &mut GameApp, shim: &EngineShim<impl PlatformServices>) {
    for request in app.take_haptics() {
        match request {
            HapticRequest::Kind(kind) => shim.haptics().play(kind),
            HapticRequest::Primitive {
                primitive,
                intensity,
            } => {
                shim.haptics().play_primitive(primitive, intensity);
            }
        }
    }
    for request in app.take_storage_requests() {
        match request {
            StorageRequest::Read { key } => shim.storage_read(&key),
            StorageRequest::Save { key, value } => shim.storage_save(&key, &value),
            StorageRequest::Delete { key } => shim.storage_delete(&key),
            StorageRequest::List => shim.storage().list(),
            StorageRequest::Flush => shim.storage().flush(),
        }
    }
}

#[cfg(test)]
#[path = "services_tests.rs"]
mod tests;
