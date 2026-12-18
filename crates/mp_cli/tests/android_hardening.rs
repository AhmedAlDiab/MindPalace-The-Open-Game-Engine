mod android_java_harness;

use std::path::Path;

fn template(relative: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("templates/android")
            .join(relative),
    )
    .unwrap_or_else(|error| panic!("read Android template {relative}: {error}"))
}

#[test]
fn backup_and_extraction_rules_exclude_secure_storage_in_every_shipped_shell() {
    for root in [
        "templates/android/app/src/main/res/xml",
        "../../examples/m2_arcade/android/app/src/main/res/xml",
        "../../examples/m4_hybrid_3d/android/app/src/main/res/xml",
    ] {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(root);
        let backup = std::fs::read_to_string(root.join("backup_rules.xml")).unwrap();
        let extraction = std::fs::read_to_string(root.join("data_extraction_rules.xml")).unwrap();
        assert!(backup.contains("path=\"secure/\""), "{root:?}");
        assert_eq!(
            extraction.matches("path=\"secure/\"").count(),
            2,
            "{root:?}"
        );
        assert!(!backup.contains("secure/."), "{root:?}");
        assert!(!extraction.contains("secure/."), "{root:?}");
    }
}

#[test]
fn lifecycle_completions_release_loads_and_clear_fullscreen_state() {
    let source = template("app/src/features/ads-common/java/AdLifecycle.java");
    let completion = source
        .split("if (\"loaded\".equals(event) || \"load_error\".equals(event))")
        .nth(1)
        .unwrap();
    assert!(
        completion.find("if (!text(placement").unwrap()
            < completion.find("loads.remove(kind)").unwrap()
    );
    let finish = source
        .split("void finishShow(String reason)")
        .nth(1)
        .unwrap();
    assert!(finish.contains("showingKind = null;"));
    assert!(finish.contains("showingPlacement = null;"));
    assert!(source.contains("if (!kind.equals(showingKind)"));
}

#[test]
fn native_card_rejects_small_clipped_rects_and_keeps_minimum_media_size() {
    let source = template("app/src/features/admob/java/AdMobAdapter.java");
    let show = source.split("private void showNativeNow").nth(1).unwrap();
    let clip = show.find("int right =").unwrap();
    let validate = show.find("widthDp < 120f || heightDp < 180f").unwrap();
    assert!(clip < validate);
    assert!(show[validate..].contains("native_rect_too_small"));
    assert!(show[validate..].contains("nativeCard(nativeAd, dark, heightDp)"));
    let card = source
        .split("private NativeAdView nativeCard")
        .nth(1)
        .unwrap();
    assert!(card.contains("LinearLayout.HORIZONTAL"));
    assert!(card.contains("setMinimumWidth(Math.round(120 * density))"));
    assert!(card.contains("setMinimumHeight(Math.round(120 * density))"));
    assert!(card.contains("heightDp < 280f"));
    assert!(card.contains("heightDp < 210f"));
    assert!(card.contains("heightDp < 240f"));
    assert!(card.contains("new LinearLayout.LayoutParams(-1, 0, 1)"));
}

#[test]
fn bridge_and_keystore_teardown_contracts_are_present_in_templates() {
    for path in [
        "app/src/main/java/BillingBridge.java",
        "app/src/main/java/GamesBridge.java",
        "app/src/main/java/ConsentBridge.java",
    ] {
        assert!(template(path).contains("void destroy();"), "{path}");
    }
    let shim = template("app/src/main/java/EngineShim.java");
    for bridge in ["billing.destroy()", "games.destroy()", "consent.destroy()"] {
        assert!(shim.contains(bridge), "EngineShim must call {bridge}");
    }
    assert!(shim.contains("if (destroyed) return;"));
    let billing = template("app/src/features/billing/java/BillingAdapter.java");
    assert!(billing.contains("destroyed = true;"));
    assert!(billing.contains("handler.removeCallbacks(reconnect)"));
    assert!(billing.contains("client.endConnection()"));
    let crypto = template("app/src/main/java/StorageCrypto.java");
    assert!(crypto.contains("private static final Object KEY_LOCK = new Object();"));
    assert!(crypto.contains("synchronized (KEY_LOCK)"));
}

#[test]
fn guarded_bridge_commands_report_exceptions() {
    let shim = template("app/src/main/java/EngineShim.java");
    assert!(shim.contains("!activityResumed || !nativeReady || hasAudioFocus"));
    for name in ["Ad", "Games", "Billing", "Consent"] {
        assert!(shim.contains(&format!("private volatile {name}Bridge")));
        assert!(shim.contains(&format!("{name} command failed")));
    }
    assert!(shim.contains("StorageCrypto.jsonError("));
    let level = template("app/src/features/levelplay/java/LevelPlayAdapter.java");
    assert_eq!(level.matches("ad != null && ad.isAdReady()").count(), 2);
    assert!(!level.contains(".get(placement).isAdReady()"));
    assert!(shim.contains("case EventIds.GPGS_SNAPSHOT_COMMIT -> postGames"));
    assert!(shim.contains("fromHex(optString(json, \"hex\"))"));
}

#[test]
fn example_android_shells_track_storage_and_event_contracts() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (relative, package) in [
        ("app/src/main/java/StorageCrypto.java", "com.mindpalace.m2"),
        (
            "app/src/features/ads-common/java/AdLifecycle.java",
            "com.mindpalace.m2",
        ),
        (
            "app/src/features/levelplay/java/LevelPlayAdapter.java",
            "com.mindpalace.m2",
        ),
        ("app/src/main/java/EngineShim.java", "com.mindpalace.m2"),
    ] {
        let template_source = template(relative).replace("__PACKAGE__", package);
        let shipped = std::fs::read_to_string(
            root.join("../../examples/m2_arcade/android")
                .join(relative)
                .parent()
                .unwrap()
                .join("com/mindpalace/m2")
                .join(relative.rsplit('/').next().unwrap()),
        )
        .unwrap();
        assert_eq!(shipped, template_source, "m2 shell drift: {relative}");
    }

    let m4 = root.join("../../examples/m4_hybrid_3d/android/app/src/main/java/com/mindpalace/m4");
    let activity = std::fs::read_to_string(m4.join("MainActivity.java")).unwrap();
    assert!(activity.contains("protected void onPause()"));
    assert!(activity.contains("engineShim.onActivityPause()"));
    let shim = std::fs::read_to_string(m4.join("EngineShim.java")).unwrap();
    assert!(shim.contains("activityResumed = false"));
    assert!(shim.contains("!activityResumed || !nativeReady || hasAudioFocus"));
    assert!(shim.contains("StorageCrypto.jsonError(requiredString(json, \"key\"), stopped)"));
    let ids = std::fs::read_to_string(m4.join("EventIds.java")).unwrap();
    for id in 0x0040..=0x0046 {
        assert!(
            ids.contains(&format!("0x{id:04X}")),
            "missing event id {id:#06X}"
        );
    }
    assert!(!shim.contains("AdBridge adBridge"));
    assert!(!shim.contains("BillingBridge billingBridge"));
}

#[test]
fn feature_manifests_declare_required_network_permissions_and_stay_in_sync() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for feature in ["admob", "levelplay", "playgames"] {
        let manifest = template(&format!("app/src/features/{feature}/AndroidManifest.xml"));
        assert!(
            manifest.contains("android.permission.INTERNET"),
            "{feature} manifest must declare INTERNET"
        );
    }
    for feature in ["levelplay", "playgames"] {
        let manifest = template(&format!("app/src/features/{feature}/AndroidManifest.xml"));
        assert!(
            manifest.contains("android.permission.ACCESS_NETWORK_STATE"),
            "{feature} manifest must declare ACCESS_NETWORK_STATE"
        );
    }
    assert!(
        template("app/src/features/playgames/AndroidManifest.xml")
            .contains("com.google.android.gms.games.APP_ID")
    );

    for feature in ["admob", "billing", "levelplay", "playgames"] {
        let relative = format!("app/src/features/{feature}/AndroidManifest.xml");
        let expected = template(&relative);
        let shipped = std::fs::read_to_string(
            root.join("../../examples/m2_arcade/android")
                .join(&relative),
        )
        .unwrap();
        assert_eq!(shipped, expected, "m2 feature manifest drift: {feature}");
    }

    for base in [
        "templates/android/app/src/main/AndroidManifest.xml",
        "../../examples/m0_surface/android/app/src/main/AndroidManifest.xml",
        "../../examples/m2_arcade/android/app/src/main/AndroidManifest.xml",
        "../../examples/m4_hybrid_3d/android/app/src/main/AndroidManifest.xml",
    ] {
        let manifest = std::fs::read_to_string(root.join(base)).unwrap();
        assert!(
            !manifest.contains("android.permission.INTERNET"),
            "base manifest must not declare INTERNET: {base}"
        );
        assert!(
            !manifest.contains("android.permission.ACCESS_NETWORK_STATE"),
            "base manifest must not declare ACCESS_NETWORK_STATE: {base}"
        );
    }
}

#[test]
fn compiled_java_shim_teardown_and_ready_contract() {
    android_java_harness::run_scenario("shim_teardown_and_ready");
}
