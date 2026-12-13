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
