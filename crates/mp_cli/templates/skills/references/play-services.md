# Play services reference

Enable in `mindpalace.toml` (`mp build android` forwards the features):

```toml
[features]
ads = true
ad_provider = "admob"   # or "levelplay" (mutually exclusive)
billing = true
play_games = true
```

All replies arrive as `PlatformEvent` payloads; decode them with the
typed decoders (`mp_runtime::prelude::*`) — never hand-parse JSON:

```rust
match event {
    PlatformEvent::ConsentEvent(p) => match decode_consent_reply(&p) {
        ConsentReply::Status { can_request_ads, .. } if can_request_ads => { /* load ads */ }
        ConsentReply::Error { message, code } => { /* log, continue */ }
        ConsentReply::Unknown => {}
    },
    PlatformEvent::BannerEvent(p) => match decode_banner_reply(&p) {
        BannerReply { event: BannerEventKind::Loaded, height_px, .. } => {
            bottom_clearance_px = height_px; // reserve HUD space above banner
        }
        // Unified vocabulary from both providers: loaded, load_error,
        // shown, show_error, hidden, destroyed, clicked.
        BannerReply { event: BannerEventKind::ShowError, detail, .. } => {
            let _ = detail; // loaded but the SDK refused to display it
        }
        _ => {}
    },
    PlatformEvent::AdEvent(p) => match decode_ad_reply(&p) {
        AdReply::Rewarded { placement, reward_type, amount } => { /* grant */ }
        AdReply::Dismissed { .. } => { /* interstitial closed */ }
        _ => {}
    },
    PlatformEvent::PurchaseResult(p) => match decode_billing_reply(&p) {
        // The full set the player owns, re-sent after every reconnect:
        // grant idempotently, never "add one more unit per event".
        BillingReply::Purchases { purchases, .. } => {
            for purchase in purchases {
                if purchase.state == PurchaseState::Purchased {
                    grant_once(&purchase.product_id);
                    if !purchase.acknowledged {
                        // Unacknowledged > 3 days is refunded by Play.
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
    PlatformEvent::AuthResult(p) => match decode_auth_reply(&p) {
        AuthReply::SignedIn { player_id, display_name, .. } => { /* greet */ }
        AuthReply::SignedOut { .. } => {}
        AuthReply::Unknown => {}
    },
    PlatformEvent::OpResult(p) => match decode_gpgs_op_reply(&p) {
        GpgsOpReply { op, ok: true, data: Some(bytes), .. } if op == "snapshot_read" => { /* load save */ }
        _ => {}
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
  `UiCommand::Purchase { sku }` is in-app only; subscriptions need
  `billing.purchase(BillingProductType::Subscription, id)`.
- Billing reconnects by itself after a Play Store update (backoff, queued
  commands, owned purchases re-read), so the `Purchases` arm must grant
  idempotently: the same list arrives again.
- GPGS: `request_sign_in()`, `unlock_achievement(id)`,
  `increment_achievement(id, steps)`, `submit_score(board, score)`,
  `submit_event(event, amount)`, `show_leaderboard_ui(board)`.
- Cloud saves: `snapshot_open(name, create)`, `snapshot_read(name)`,
  `snapshot_commit(name, bytes, SnapshotConflictPolicy::{MostRecentlyModified, LongestPlaytime, Manual})`;
  conflict replies arrive with `ok:false, conflict:true` — resolve, then retry.

Banner clearance pattern: on `Loaded`, raise your bottom HUD by
`height_px`; on `destroyed`, release it. Never overlap the banner.
