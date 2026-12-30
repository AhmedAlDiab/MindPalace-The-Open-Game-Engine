//! Host request delivery shared by platform hosts and CPU tests.
use mp_platform::{EngineShim, PlatformServices};
pub use mp_runtime::host_requests::drain_storage;
use mp_runtime::{BillingRequest, GameApp, GamesRequest, HapticRequest, StorageRequest};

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

/// Forward Billing and Play Games platform events into bounded runtime queues.
pub fn deliver_service_event(app: &mut GameApp, event: &mp_platform::PlatformEvent) {
    match event {
        mp_platform::PlatformEvent::PurchaseResult(payload) => {
            app.push_billing_reply(mp_platform::decode_billing_reply(payload));
        }
        mp_platform::PlatformEvent::AuthResult(payload) => {
            app.push_auth_reply(mp_platform::decode_auth_reply(payload));
        }
        mp_platform::PlatformEvent::OpResult(payload) => {
            app.push_gpgs_op_reply(mp_platform::decode_gpgs_op_reply(payload));
        }
        mp_platform::PlatformEvent::ClipboardResult(payload) => {
            app.apply_clipboard_reply(mp_runtime::host_requests::ClipboardReply::from_wire_json(
                payload,
            ));
        }
        mp_platform::PlatformEvent::ImeEvent(payload) => {
            if let Some(ev) = mp_runtime::host_requests::ImeEvent::from_wire_json(payload) {
                app.push_ime_event(ev);
            }
        }
        _ => {}
    }
}

/// Drain platform.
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
    while app.take_clipboard_request() {
        shim.dispatch(mp_platform::UiCommand::ReadClipboard);
    }
    while let Some(req) = app.take_ime_request() {
        match req {
            mp_runtime::host_requests::ImeRequest::Show {
                initial,
                hint,
                max_len,
            } => shim.dispatch(mp_platform::UiCommand::ShowIme {
                initial,
                hint,
                max_len,
            }),
            mp_runtime::host_requests::ImeRequest::Hide => {
                shim.dispatch(mp_platform::UiCommand::HideIme);
            }
        }
    }
    for url in app.take_open_url_requests() {
        shim.dispatch(mp_platform::UiCommand::OpenUrl { url });
    }
    if app.take_exit_to_home_request() {
        shim.dispatch(mp_platform::UiCommand::ExitToHome);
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
    let billing = shim.billing();
    for request in app.drain_billing_requests() {
        let Some(billing) = billing else { continue };
        match request {
            BillingRequest::QueryProducts {
                product_type,
                product_ids,
            } => {
                let ids: Vec<&str> = product_ids.iter().map(String::as_str).collect();
                billing.query_products(product_type, &ids);
            }
            BillingRequest::Purchase {
                product_type,
                product_id,
            } => billing.purchase(product_type, &product_id),
            BillingRequest::Restore => billing.restore(),
            BillingRequest::Acknowledge { token } => billing.acknowledge_purchase(&token),
            BillingRequest::Consume { token } => billing.consume_purchase(&token),
        }
    }
    let dropped_games = app.dropped_games_request_count();
    if dropped_games > 0 {
        #[cfg(target_os = "android")]
        log::warn!("games_requests queue dropped {dropped_games} request(s)");
        #[cfg(not(target_os = "android"))]
        eprintln!("warning: games_requests queue dropped {dropped_games} request(s)");
    }
    let games = shim.game_services();
    for request in app.drain_games_requests() {
        let Some(games) = games else { continue };
        match request {
            GamesRequest::SignIn => games.request_sign_in(),
            GamesRequest::UnlockAchievement { id } => games.unlock_achievement(&id),
            GamesRequest::IncrementAchievement { id, steps } => {
                games.increment_achievement(&id, steps);
            }
            GamesRequest::ShowAchievements => games.show_achievements_ui(),
            GamesRequest::SubmitScore {
                leaderboard_id,
                score,
            } => games.submit_score(&leaderboard_id, score),
            GamesRequest::ShowLeaderboard { leaderboard_id } => {
                games.show_leaderboard_ui(leaderboard_id.as_deref());
            }
            GamesRequest::SubmitEvent { event_id, amount } => {
                games.submit_event(&event_id, amount);
            }
            GamesRequest::SnapshotOpen { name, create } => games.snapshot_open(&name, create),
            GamesRequest::SnapshotRead { name } => games.snapshot_read(&name),
            GamesRequest::SnapshotCommit {
                name,
                value,
                policy,
            } => games.snapshot_commit(&name, &value, policy),
        }
    }
}

/// Internal launch-gate storage probe key excluded from user-visible listings.
#[cfg(any(target_os = "android", test))]
pub(crate) const LAUNCH_PROBE_KEY: &str = "mp.launch.probe";

/// Exclude the internal launch probe key from `StorageReply::Keys`.
#[cfg(any(target_os = "android", test))]
pub(crate) fn strip_launch_probe_key(
    reply: mp_platform::StorageReply,
) -> mp_platform::StorageReply {
    match reply {
        mp_platform::StorageReply::Keys(mut keys) => {
            keys.retain(|k| k != LAUNCH_PROBE_KEY);
            mp_platform::StorageReply::Keys(keys)
        }
        other => other,
    }
}

/// Run an offscreen format-swapped render closure while propagating rebuild errors.
#[cfg(test)]
pub(crate) fn format_swap_error_check<E: std::fmt::Display>(
    rebuild_target: Result<(), E>,
    work: impl FnOnce() -> Result<Vec<u8>, String>,
    rebuild_restore: impl FnOnce() -> Result<(), E>,
) -> Result<Vec<u8>, String> {
    rebuild_target.map_err(|e| format!("screenshot format rebuild failed: {e}"))?;
    let work_res = work();
    let restore_res = rebuild_restore();
    let pixels = work_res?;
    restore_res.map_err(|e| format!("screenshot format restore failed: {e}"))?;
    Ok(pixels)
}

#[cfg(test)]
#[path = "services_tests.rs"]
mod tests;
