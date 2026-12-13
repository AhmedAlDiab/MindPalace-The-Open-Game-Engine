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
    _ => {}
}
```

Commands (via `EngineShim`/`shim.ads()`):

- Ads: `load_interstitial/show_interstitial`, `load_rewarded/show_rewarded`,
  `load_banner/show_banner/hide_banner/destroy_banner`, `load_app_open/show_app_open`,
  `load_rewarded_interstitial/show_rewarded_interstitial`, `load_native`,
  `show_native(placement, rect, dark)`, `hide_native()` (placement = ad unit id).
- Consent first: `request_consent()`, then gate ad loads on `can_request_ads`.
- Billing: `query_products(type, ids)`, `purchase(type, id)`, `restore()`.
  Consume a consumable after granting; acknowledge a one-off or subscription
  (`acknowledge_purchase(token)`) - Play refunds it after three days otherwise.
  `UiCommand::Purchase { product_type, sku }` takes `BillingProductType::InApp`/`Subs`;
  `decode_billing_reply_with_source` splits updates/restores.
- Billing reconnects after a Play Store update; grant `Purchases` idempotently
  (the same list arrives again).
  `decode_billing_reply(&payload)` yields `BillingReply::{Purchases,Products,Error,Unknown}`.
  Grant only `PurchaseState::Purchased`; check `acknowledged` before acknowledging.
- GPGS: `request_sign_in()`, `unlock_achievement(id)`,
  `increment_achievement(id, steps)`, `submit_score(board, score)`,
  `submit_event(event, amount)`, `show_leaderboard_ui(board)`.
- Cloud saves: `snapshot_open(name, create)`, `snapshot_read(name)`,
  `snapshot_commit(name, bytes, SnapshotConflictPolicy::{MostRecentlyModified, LongestPlaytime, Manual})`;
  conflict replies arrive with `ok:false, conflict:true` — resolve, then retry.
Decode sign-in via `decode_auth_reply`; saves via `decode_gpgs_op_reply`.

AdMob 25.5.0 supports all six formats. LevelPlay rejects the three new formats
with `failed`/`unsupported_format`. App Open shows explicitly while resumed;
the engine forwards resume/pause. Native Advanced uses a clamped physical
`[x,y,w,h]` overlay; `dark` selects styling. Hide conceals it; teardown releases it.

For both ad channels, `decode_ad_event(&event)` returns `AdEventReply` with
`AdKind::{Banner,Interstitial,Rewarded,AppOpen,RewardedInterstitial,Native}` and
`AdEventKind::{Loaded,Shown,Closed,Rewarded,Hidden,Destroyed,Clicked,Failed}`.
`reason` describes failures; `reward_type`/`amount` retain the rewarded format.
Banner `height_px` is physical bottom occupancy: zero on `Loaded`, reserve on
`Shown`, release on `Hidden`/`Destroyed`. The player converts insets automatically.
`physical_to_canvas_scale(surface, canvas)` gives canvas units per pixel;
`canvas_to_physical_scale` is its inverse. For a native card use
`canvas_rect_to_physical([x,y,w,h], surface, canvas)`; both sizes are `[w,h]`,
surface is `u32`, canvas is `f32`. Conversion includes centered letterboxing.
