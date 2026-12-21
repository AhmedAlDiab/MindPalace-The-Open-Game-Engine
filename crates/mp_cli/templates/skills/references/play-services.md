# Play services reference

In `mindpalace.toml`:
```toml
[features]
ads = true
ad_provider = "admob" # or "levelplay", mutually exclusive
billing = true
play_games = true
```
LevelPlay: `[ads.levelplay] adapters = ["unityads"]`: adapter 5.17.0,
SDK 9.6.0; app key via `resValue`. Base builds omit SDKs.

With `mp_runtime::prelude::*`, use `GameApp` via `PlayerHost`:
```rust
app.request_ad(AdRequest::RequestConsent);
app.request_ad(AdRequest::Load { kind: AdKind::Rewarded, placement: "unit".into() });
app.request_ad(AdRequest::Show { kind: AdKind::Rewarded, placement: "unit".into() });
```
Gate loads on `ConsentReply::Status { can_request_ads: true, .. }`.
Also: `ShowPrivacyOptions`, `ShowNative { placement,
canvas_rect: [f32;4], dark }`, `ShowNativePhysical { placement, rect_px: [i32;4],
dark }`, `HideBanner`, `DestroyBanner`, `HideNative`. `request_ad` returns false
at 16 requests; hosts use `drain_ad_requests()`.

Drain `take_ad_event() -> Option<AdEventReply>` and
`take_consent_event() -> Option<ConsentReply>` once/tick (FIFOs).
Custom hosts: `push_ad_event`/`push_consent_event`.
`ad_state(kind) -> AdState` (`Idle,Loaded,Shown,Closed,Hidden,Failed`), `consent_state()`.
64-slot ring evicts oldest (`dropped_ad_events()`).
Loads end loaded/failed; shows end closed/failed. UMP emits status/error.
`ShowPrivacyOptions` reopens form.

`take_host_resumed()` consumes `push_host_resumed()`.
`surface_size() -> Option<[u32;2]>`; hosts call `set_surface_size(...)` (outside state_hash).
PlayerHost reserves banner height in `app.safe_area()`. Never double-add it.

AdMob 25.5.0: `AdKind::{Banner,Interstitial,Rewarded,AppOpen,RewardedInterstitial,Native}`.
LevelPlay fails the last three (`unsupported_format`). Native rects clamp; `dark` styles.
`canvas_rect_to_physical(rect, surface, canvas)` includes letterboxing;
`physical_to_canvas_scale`/`canvas_to_physical_scale` convert units.
Custom hosts use `shim.ads()` and `decode_ad_event(&event)`.
Banner Loaded reserves 0; Shown reserves height; Hidden/Destroyed releases it.

Billing via shim: `query_products(type, ids)`, `purchase(type, id)`, `restore()`.
`UiCommand::Purchase { product_type, sku }` uses `BillingProductType::{InApp,Subs}`.
`decode_billing_reply_with_source` separates updates/restores. Grant Purchased
idempotently; consume consumables after granting, acknowledge others within three
days (`acknowledge_purchase(token)`), checking `acknowledged` first.

GPGS: `request_sign_in`, `unlock_achievement(id)`, `increment_achievement(id, steps)`,
`submit_score(board, score)`, `submit_event(event, amount)`, `show_leaderboard_ui(board)`.
Cloud: `snapshot_open(name, create)`, `snapshot_read(name)`,
`snapshot_commit(name, bytes, SnapshotConflictPolicy::{MostRecentlyModified,LongestPlaytime,Manual})`.
Manual returns `error:manual_conflict_resolution_unsupported`; unknown policies
return `error:unknown_conflict_policy`; null defaults to MostRecentlyModified.
Decode via `decode_auth_reply`/`decode_gpgs_op_reply`; retry `conflict:true`.
Hosts queue into `take_billing_reply`/`take_auth_reply`/`take_gpgs_op_reply`.
Banner load failures emit `load_error` only (never `hidden`).
