//! `wasm32-unknown-unknown` JS interop for `window.MPPortal`.

use js_sys::{Function, Promise, Reflect};
use mp_platform::{AdKind, PlatformEvent};
use mp_runtime::AdRequest;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::Window;

use super::{
    PortalAdAction, PortalAdKind, PortalAdOutcome, map_load_request, map_show_request,
    missing_portal_reply, outcome_to_reply,
};
use crate::platform::BrowserPlatform;

fn convert_kind(kind: AdKind) -> PortalAdKind {
    match kind {
        AdKind::Banner => PortalAdKind::Banner,
        AdKind::Interstitial => PortalAdKind::Interstitial,
        AdKind::Rewarded => PortalAdKind::Rewarded,
        AdKind::AppOpen => PortalAdKind::AppOpen,
        AdKind::RewardedInterstitial => PortalAdKind::RewardedInterstitial,
        AdKind::Native => PortalAdKind::Native,
        AdKind::Unknown => PortalAdKind::Unknown,
    }
}

fn map_runtime_request(request: &AdRequest) -> PortalAdAction {
    match request {
        AdRequest::Show { kind, placement } => map_show_request(convert_kind(*kind), placement),
        AdRequest::Load { kind, placement } => map_load_request(convert_kind(*kind), placement),
        AdRequest::ShowNative { placement, .. }
        | AdRequest::ShowNativePhysical { placement, .. } => PortalAdAction::Unsupported {
            kind: PortalAdKind::Native,
            placement: placement.clone(),
            reason: "portal_unsupported_native_ad",
        },
        AdRequest::HideNative => PortalAdAction::Unsupported {
            kind: PortalAdKind::Native,
            placement: String::new(),
            reason: "portal_unsupported_native_ad",
        },
        AdRequest::HideBanner | AdRequest::DestroyBanner => PortalAdAction::Unsupported {
            kind: PortalAdKind::Banner,
            placement: String::new(),
            reason: "portal_unsupported_banner_ad",
        },
        AdRequest::RequestConsent | AdRequest::ShowPrivacyOptions => PortalAdAction::Unsupported {
            kind: PortalAdKind::Unknown,
            placement: String::new(),
            reason: "portal_unsupported_consent_request",
        },
    }
}

fn portal_object(window: &Window) -> Option<JsValue> {
    let value = Reflect::get(window.as_ref(), &JsValue::from_str("MPPortal")).ok()?;
    value.is_object().then_some(value)
}

fn call_void_hook(window: &Window, method: &str) {
    let Some(portal) = portal_object(window) else {
        return;
    };
    let Ok(func_val) = Reflect::get(&portal, &JsValue::from_str(method)) else {
        return;
    };
    let Ok(func) = func_val.dyn_into::<Function>() else {
        return;
    };
    let _ = func.call0(&portal);
}

fn enqueue_reply(platform: &BrowserPlatform, reply: &super::PortalAdReply) {
    platform.enqueue(PlatformEvent::AdEvent(reply.to_json_bytes()));
}

/// Invoke `window.MPPortal.gameplayStart()` when present.
pub(crate) fn call_gameplay_start(window: &Window) {
    call_void_hook(window, "gameplayStart");
}

/// Invoke `window.MPPortal.gameplayStop()` when present.
pub(crate) fn call_gameplay_stop(window: &Window) {
    call_void_hook(window, "gameplayStop");
}

/// Synchronize document visibility with portal gameplay lifecycle and clear held keys when hidden.
pub(crate) fn sync_portal_visibility(
    window: &Window,
    app: &mut mp_runtime::GameApp,
    portal_lifecycle: &mut super::PortalLifecycleState,
) {
    let hidden = window.document().map(|doc| doc.hidden()).unwrap_or(false);
    let lifecycle_action = if hidden {
        app.clear_keys();
        app.set_pointer_locked(false);
        portal_lifecycle.on_pause()
    } else {
        portal_lifecycle.on_resume()
    };
    match lifecycle_action {
        Some(super::PortalLifecycleAction::GameplayStart) => call_gameplay_start(window),
        Some(super::PortalLifecycleAction::GameplayStop) => call_gameplay_stop(window),
        None => {}
    }
}

/// Dispatch one runtime [`AdRequest`] through `window.MPPortal`, failing closed when absent.
pub(crate) fn dispatch_ad_request(
    window: &Window,
    request: &AdRequest,
    platform: &BrowserPlatform,
) {
    let action = map_runtime_request(request);
    let Some(portal) = portal_object(window) else {
        enqueue_reply(platform, &missing_portal_reply(&action));
        return;
    };
    match action {
        PortalAdAction::Preload { kind, placement } => {
            enqueue_reply(
                platform,
                &outcome_to_reply(PortalAdOutcome::Loaded { kind, placement }),
            );
        }
        PortalAdAction::CommercialBreak { placement } => {
            let Ok(func_val) = Reflect::get(&portal, &JsValue::from_str("commercialBreak")) else {
                enqueue_reply(
                    platform,
                    &missing_portal_reply(&PortalAdAction::CommercialBreak { placement }),
                );
                return;
            };
            let Ok(func) = func_val.dyn_into::<Function>() else {
                enqueue_reply(
                    platform,
                    &missing_portal_reply(&PortalAdAction::CommercialBreak { placement }),
                );
                return;
            };
            let platform = platform.clone();
            spawn_local(async move {
                let outcome = match func.call0(&portal) {
                    Ok(ret) if ret.is_instance_of::<Promise>() => {
                        let promise: Promise = ret.unchecked_into();
                        match JsFuture::from(promise).await {
                            Ok(_) => PortalAdOutcome::CommercialCompleted { placement },
                            Err(_) => PortalAdOutcome::Unavailable {
                                kind: PortalAdKind::Interstitial,
                                placement,
                                reason: "portal_ad_rejected",
                            },
                        }
                    }
                    Ok(_) => PortalAdOutcome::CommercialCompleted { placement },
                    Err(_) => PortalAdOutcome::Unavailable {
                        kind: PortalAdKind::Interstitial,
                        placement,
                        reason: "portal_ad_error",
                    },
                };
                enqueue_reply(&platform, &outcome_to_reply(outcome));
            });
        }
        PortalAdAction::RewardedBreak { kind, placement } => {
            let Ok(func_val) = Reflect::get(&portal, &JsValue::from_str("rewardedBreak")) else {
                enqueue_reply(
                    platform,
                    &missing_portal_reply(&PortalAdAction::RewardedBreak { kind, placement }),
                );
                return;
            };
            let Ok(func) = func_val.dyn_into::<Function>() else {
                enqueue_reply(
                    platform,
                    &missing_portal_reply(&PortalAdAction::RewardedBreak { kind, placement }),
                );
                return;
            };
            let platform = platform.clone();
            spawn_local(async move {
                let outcome = match func.call0(&portal) {
                    Ok(ret) if ret.is_instance_of::<Promise>() => {
                        let promise: Promise = ret.unchecked_into();
                        match JsFuture::from(promise).await {
                            Ok(val) if val.as_bool() == Some(true) => {
                                PortalAdOutcome::RewardedGranted { kind, placement }
                            }
                            Ok(_) => PortalAdOutcome::RewardedSkipped { kind, placement },
                            Err(_) => PortalAdOutcome::Unavailable {
                                kind,
                                placement,
                                reason: "portal_ad_rejected",
                            },
                        }
                    }
                    Ok(val) if val.as_bool() == Some(true) => {
                        PortalAdOutcome::RewardedGranted { kind, placement }
                    }
                    Ok(_) => PortalAdOutcome::RewardedSkipped { kind, placement },
                    Err(_) => PortalAdOutcome::Unavailable {
                        kind,
                        placement,
                        reason: "portal_ad_error",
                    },
                };
                enqueue_reply(&platform, &outcome_to_reply(outcome));
            });
        }
        other @ PortalAdAction::Unsupported { .. } => {
            enqueue_reply(platform, &missing_portal_reply(&other));
        }
    }
}
