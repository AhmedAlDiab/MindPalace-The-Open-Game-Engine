mod android_java_harness;

fn adapter(feature: &str, name: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |dir: &str, package: &str| {
        std::fs::read_to_string(root.join(format!(
            "{dir}/android/app/src/features/{feature}/java/{package}{name}Adapter.java"
        )))
        .unwrap()
    };
    let source = read("templates", "");
    assert_eq!(
        source.replace("__PACKAGE__", "com.mindpalace.m2"),
        read("../../examples/m2_arcade", "com/mindpalace/m2/")
    );
    source.replace("\r\n", "\n")
}
fn rewards() -> String {
    adapter("admob", "AdMob")
}
#[test]
fn admob_reward_before_dismissal_emits_once() {
    for kind in ["rewarded", "rewarded_interstitial"] {
        assert!(rewards().contains(&format!("emitReward(\"{kind}\", placement")));
    }
}
#[test]
fn admob_reward_after_dismissal_emits_once() {
    assert!(!rewards().contains("lifecycle.reward("));
}
#[test]
fn admob_duplicate_reward_callbacks_emit_once() {
    assert_eq!(
        rewards()
            .matches("rewarded.compareAndSet(false, true)")
            .count(),
        2
    );
}
#[test]
fn admob_reused_placement_has_independent_show_tokens() {
    assert_eq!(
        rewards()
            .matches("final AtomicBoolean rewarded = new AtomicBoolean(false);")
            .count(),
        2
    );
}
#[test]
fn admob_destroyed_adapter_suppresses_late_reward() {
    assert_eq!(
        rewards()
            .matches("if (!destroyed && rewarded.compareAndSet")
            .count(),
        2
    );
}
fn snapshots() -> String {
    adapter("playgames", "PlayGames")
}
#[test]
fn snapshot_open_and_read_close_successful_handles() {
    let s = snapshots();
    assert!(s.contains("finally {\n                closeQuietly(client, owned);"));
    assert!(s.contains("client.discardAndClose(snapshot)"));
}
#[test]
fn snapshot_read_exception_closes_handle() {
    let s = snapshots();
    assert!(s.find("readFully()").unwrap() < s.find("closeQuietly(client, owned)").unwrap());
}
#[test]
fn snapshot_commit_write_false_discards_handle() {
    assert!(snapshots().contains("if (!owned.getSnapshotContents().writeBytes(value)) throw"));
}
#[test]
fn snapshot_commit_submission_exception_discards_handle() {
    assert!(
        snapshots()
            .contains("client.commitAndClose(owned, metadata);\n                    owned = null;")
    );
}
#[test]
fn snapshot_commit_transfer_does_not_double_close() {
    assert!(
        snapshots().contains("owned = null;\n                    submitted.addOnCompleteListener")
    );
}
#[test]
fn snapshot_conflict_and_destroyed_callbacks_release_handles() {
    let s = snapshots();
    assert!(s.contains("if (other != owned) closeQuietly(client, other)"));
    assert!(s.contains(
        "getConflictingSnapshot();\n                }\n                if (destroyed) return;"
    ));
}
#[test]
fn snapshot_commit_success_reports_name_field() {
    assert!(snapshots().contains("snapshotJson(\"snapshot_commit\", name, commit)"));
}
fn shim() -> &'static str {
    include_str!("../templates/android/app/src/main/java/EngineShim.java")
}
#[test]
fn release_haptic_marker_survives_r8_rules() {
    assert!(shim().contains("Log.w(\"MindPalace\", \"haptic kind="));
    assert!(!include_str!("../templates/android/app/proguard-rules.pro").contains("static int w("));
}
#[test]
fn open_url_accepts_only_supported_schemes() {
    assert_eq!(shim().matches("equalsIgnoreCase(scheme)").count(), 3);
}
#[test]
fn storage_list_sorts_decoded_keys() {
    assert!(
        include_str!("../templates/android/app/src/main/java/StorageCrypto.java")
            .contains("Arrays.sort(keys, 0, count)")
    );
}
#[test]
fn native_ready_initializes_once_before_sdk_dispatch() {
    let s = shim();
    assert!(s.find("FeatureRegistry.create").unwrap() < s.find("nativeReady = true").unwrap());
    for name in ["postAd(", "postGames(", "postBilling(", "postConsent("] {
        assert!(
            s.split(&format!("private void {name}"))
                .nth(1)
                .unwrap()
                .lines()
                .nth(1)
                .unwrap()
                .contains("ui.post")
        );
    }
}
#[test]
fn late_native_ready_after_destroy_is_ignored() {
    assert!(shim().contains("if (destroyed || nativeReady) return;"));
}
#[test]
fn focus_pause_resume_reuses_listener_without_duplicate_requests() {
    let s = shim();
    assert!(s.contains("if (focusRequest != null) return;"));
    assert_eq!(s.matches("abandonAudioFocusRequest").count(), 2);
}
#[test]
fn billing_empty_pricing_phase_list_does_not_throw() {
    let s = adapter("billing", "Billing");
    assert!(
        s.find("getPricingPhaseList().isEmpty()").unwrap()
            < s.find("getPricingPhaseList().get(0)").unwrap()
    );
}
#[test]
fn levelplay_hide_native_is_silent_noop() {
    assert!(adapter("levelplay", "LevelPlay").contains("hideNative() { }"));
}
#[test]
fn levelplay_banner_hide_show_toggles_auto_refresh() {
    let s = adapter("levelplay", "LevelPlay");
    for op in ["pauseAutoRefresh()", "resumeAutoRefresh()"] {
        assert!(s.contains(op));
    }
}
#[test]
fn levelplay_init_and_banner_callbacks_hop_to_ui_thread() {
    let s = adapter("levelplay", "LevelPlay");
    for cb in ["onInitSuccess(", "onInitFailed(", "onAdLoaded("] {
        for body in s.split(cb).skip(1) {
            assert!(body.lines().nth(1).unwrap().contains("runOnUiThread"));
        }
    }
}
#[test]
fn post_ad_exception_preserves_kind_and_banner_channel() {
    assert!(shim().contains("\"banner\".equals(kind) ? EventIds.BANNER_EVENT : EventIds.AD_EVENT"));
}
#[test]
fn post_storage_rejection_omits_empty_key_and_reports_list_failed() {
    assert!(shim().contains("STORAGE_LIST -> postStorage(true"));
    assert!(shim().contains("StorageCrypto.jsonError(requiredString("));
}
#[test]
fn proguard_keeps_current_storage_crypto_signatures() {
    let s = include_str!("../templates/android/app/proguard-rules.pro");
    assert!(s.contains("jsonError(java.lang.String, java.lang.Exception)"));
    assert!(!s.contains("public <init>(android.content.Context);"));
}
#[test]
fn android_audio_waits_for_focus_before_starting() {
    let s = include_str!("../../mp_audio/src/lib.rs");
    assert!(!s.contains("handle.backend.resume(\n"));
    assert!(include_str!("../../mp_android/src/android.rs").contains("if active && can_resume"));
}
#[test]
fn late_storage_completion_cannot_enter_replacement_session() {
    android_java_harness::run_scenario("shim_teardown_and_ready");
}

#[test]
fn compiled_java_billing_lifecycle_and_token_redaction() {
    android_java_harness::run_scenario("billing_lifecycle_and_redaction");
}

#[test]
fn compiled_java_playgames_responses_and_limits() {
    android_java_harness::run_scenario("playgames_responses_and_limits");
}

#[test]
fn compiled_java_ads_teardown_and_rewards() {
    android_java_harness::run_scenario("ads_teardown_and_rewards");
}

#[test]
fn subscription_purchase_uses_queried_offer_token() {
    let s = adapter("billing", "Billing");
    assert!(s.contains("launchPurchase(productType(productType), productId)"));
    assert!(s.contains("token = offer.getOfferToken()"));
    assert!(s.contains("params.setOfferToken(offer.token)"));
    assert!(s.contains("price = offer.getPricingPhases()"));
    assert!(s.contains(r#"productCache.get(productType + ":" + productId)"#));
}
#[test]
fn subscription_without_offer_rejects_before_launch() {
    let s = adapter("billing", "Billing");
    let flow = s.split("private void launchPurchase").nth(1).unwrap();
    assert!(
        flow.find("SUBS.equals(productType)").unwrap()
            < flow.find("subscription_offer_missing").unwrap()
    );
    assert!(
        flow.find("subscription_offer_missing").unwrap()
            < flow.find("client.launchBillingFlow").unwrap()
    );
    assert_eq!(flow.matches("setOfferToken(").count(), 1);
}

#[test]
fn manual_snapshot_commit_rejected_before_open() {
    let s = snapshots();
    let body = s.split("void snapshotCommit(").nth(1).unwrap();
    assert!(
        body.find("manual_conflict_resolution_unsupported").unwrap()
            < body.find("snapshot(\"snapshot_commit").unwrap()
    );
    assert!(!s.contains("RESOLUTION_POLICY_MANUAL"));
    assert!(s.contains("RESOLUTION_POLICY_LONGEST_PLAYTIME"));
    assert!(s.contains("RESOLUTION_POLICY_MOST_RECENTLY_MODIFIED"));
}

#[test]
fn visible_banner_replacement_releases_height_once() {
    for s in [rewards(), adapter("levelplay", "LevelPlay")] {
        assert!(s.contains("destroyBannerInternal(false);\n        bannerPlacement = placement;"));
        assert!(s.contains("!destroyed && placement != null && (explicit || bannerVisible())"));
        assert_eq!(
            s.matches(r#"emitBanner("destroyed", placement, 0, null)"#)
                .count(),
            1
        );
        assert_eq!(s.matches("destroyBannerInternal(true);").count(), 1);
    }
}

#[test]
fn post_ad_load_exception_releases_pending_kind() {
    let s = shim();
    let calls: Vec<_> = s
        .lines()
        .filter(|line| line.contains("-> postAd("))
        .collect();
    assert_eq!(calls.len(), 15);
    for line in calls {
        assert_eq!(
            line.contains(", true, bridge ->"),
            line.contains("AD_LOAD_")
        );
    }
    assert!(s.contains("if (loading && bridge.failLoad(kind)) return;"));
    for provider in [rewards(), adapter("levelplay", "LevelPlay")] {
        assert!(provider.contains(r#"return lifecycle.cancelLoad(kind, "sdk_exception");"#));
    }
}

#[test]
fn compiled_java_ad_mismatch_and_billing_concurrency() {
    android_java_harness::run_scenario("ad_mismatch_and_billing_concurrency");
}

#[test]
fn java_cold_launch_insets_before_frame_zero() {
    android_java_harness::run_scenario("cold_launch_insets");
}
