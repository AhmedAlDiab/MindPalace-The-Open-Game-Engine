# Play services reference

Enable in `mindpalace.toml` (`mp build android` forwards the features):

```toml
[features]
ads = true
ad_provider = "admob"   # or "levelplay" (mutually exclusive)
billing = true
play_games = true
```

LevelPlay adapters are opt-in: `[ads.levelplay] adapters = ["unityads"]`.
Only `unityads` is allowed: adapter 5.17.0 + mediation-sdk 9.6.0. The app key
uses Gradle `resValue`; base builds include no adapter SDK. UMP request errors
still return consent status when `canRequestAds()` permits ads.
`[features] audio`/`complex_text` are deprecated, ignored and warn.

Decode `PlatformEvent` payloads with typed decoders (`mp_runtime::prelude::*`):

```rust
match event {
    PlatformEvent::ConsentEvent(p) => match decode_consent_reply(&p) {
        ConsentReply::Status { can_request_ads, .. } => { if can_request_ads { /* load ads */ } }
        ConsentReply::Error { message, code } => { /* log, continue */ }
        ConsentReply::Unknown => {}
    },
    PlatformEvent::BannerEvent(p) => match decode_banner_reply(&p) {
        BannerReply { event: BannerEventKind::Loaded, height_px, .. } => {
            bottom_clearance_px = height_px; // reserve HUD space above banner
        }
        _ => {}
    },
    PlatformEvent::AdEvent(p) => match decode_ad_reply(&p) {
        AdReply::Rewarded { placement, reward_type, amount } => { /* grant */ }
        AdReply::Dismissed { .. } => { /* interstitial closed */ }
        _ => {}
    },
    PlatformEvent::PurchaseResult(p) => match decode_billing_reply(&p) {
        BillingReply::Purchases { purchases, .. } => {
            for purchase in purchases {
                if purchase.state == PurchaseState::Purchased {
                    grant_once(&purchase.product_id);
                    if !purchase.acknowledged {
                        if let Some(billing) = self.shim.billing() {
                            billing.acknowledge_purchase(&purchase.purchase_token);
                        }
                    }
                }
            }
        }
        BillingReply::Products { products, .. } => { /* show the store UI */ }
        BillingReply::Error { detail, .. } => log::warn!("billing: {detail}"),
        BillingReply::Unknown => {}
    },
    _ => {}
}
```

Commands (via `EngineShim`/`shim.ads()`):

- Ads: `load_interstitial/show_interstitial`, `load_rewarded/show_rewarded`,
  `load_banner/show_banner/hide_banner/destroy_banner` (placement = ad unit id).
- Consent first: `request_consent()`, then gate ad loads on `can_request_ads`.
- Billing: `query_products(type, ids)`, `purchase(type, id)`, `restore()`.
  Consume a consumable after granting; acknowledge a one-off or subscription
  (`acknowledge_purchase(token)`) - Play refunds it after three days otherwise.
  `UiCommand::Purchase { product_type, sku }` takes `BillingProductType::InApp`/`Subs`;
  `decode_billing_reply_with_source` splits updates/restores.
- Billing reconnects after a Play Store update; grant `Purchases` idempotently
  (the same list arrives again).
- GPGS: `request_sign_in()`, `unlock_achievement(id)`,
  `increment_achievement(id, steps)`, `submit_score(board, score)`,
  `submit_event(event, amount)`, `show_leaderboard_ui(board)`.
- Cloud saves: `snapshot_open(name, create)`, `snapshot_read(name)`,
  `snapshot_commit(name, bytes, SnapshotConflictPolicy::{MostRecentlyModified, LongestPlaytime, Manual})`;
  conflict replies arrive with `ok:false, conflict:true` — resolve, then retry.
Decode sign-in via `decode_auth_reply`; saves via `decode_gpgs_op_reply`.

Banner: raise the bottom HUD by `height_px` on `Loaded`; release on `destroyed`.
