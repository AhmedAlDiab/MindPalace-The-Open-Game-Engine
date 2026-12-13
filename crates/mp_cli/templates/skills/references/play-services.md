# Play services reference

Enable in `mindpalace.toml`:
```toml
[features]
ads = true
ad_provider = "admob" # or "levelplay", mutually exclusive
billing = true
play_games = true
```
LevelPlay: `[ads.levelplay] adapters = ["unityads"]` enables adapter 5.17.0,
mediation-sdk 9.6.0; app key uses `resValue`. Base builds contain no SDK.

With `mp_runtime::prelude::*`, use `GameApp` through `PlayerHost`:
```rust
app.request_ad(AdRequest::RequestConsent);
app.request_ad(AdRequest::Load { kind: AdKind::Rewarded, placement: "unit".into() });
app.request_ad(AdRequest::Show { kind: AdKind::Rewarded, placement: "unit".into() });
```
Gate loads on `ConsentReply::Status { can_request_ads: true, .. }`.
Other variants: `ShowPrivacyOptions`, `ShowNative { placement,
canvas_rect: [f32;4], dark }`, `ShowNativePhysical { placement, rect_px: [i32;4],
dark }`, `HideBanner`, `DestroyBanner`, `HideNative`. `request_ad` returns false
at 16 requests; hosts use `drain_ad_requests()`.

Drain `take_ad_event() -> Option<AdEventReply>` and
`take_consent_event() -> Option<ConsentReply>` in exactly one system: destructive,
single-consumer FIFOs. Forward with `push_ad_event`/`push_consent_event` in custom
hosts. `ad_state(kind) -> AdState` and `consent_state() -> Option<&ConsentReply>`
read snapshots. `AdState`: Idle, Loaded, Shown, Closed, Hidden, Failed.
The 64-slot reply ring evicts oldest observations first; watch `dropped_ad_events()`.
Every load ends once in loaded/failed; full-screen shows end once in closed/failed
after optional shown. Failed replies carry placement and reason. UMP emits initial
status/error, then fresh status after form close. `ShowPrivacyOptions` reopens it.

`take_host_resumed()` consumes the foreground latch set by `push_host_resumed()`;
use for App Open. `surface_size() -> Option<[u32;2]>` retains last valid size;
custom hosts call `set_surface_size(Option<[u32;2]>)`. These are outside state_hash.
PlayerHost alone reserves banner clearance in `app.safe_area()`; read that for
layout. Never apply banner height again in gameplay.

AdMob 25.5.0: `AdKind::{Banner,Interstitial,Rewarded,AppOpen,RewardedInterstitial,Native}`.
LevelPlay fails the last three with `unsupported_format`; hide_native is silent.
Native rects clamp to content; `dark` selects style.
`canvas_rect_to_physical(rect, surface, canvas)` includes letterboxing;
`physical_to_canvas_scale`/`canvas_to_physical_scale` convert units. Invalid sizes
give zero; surface `[w,h]` is u32, canvas f32. Custom hosts use `shim.ads()` and
`decode_ad_event(&event)` for both channels. Replies retain reward_type/amount,
reason, height_px. Banner Loaded reserves zero; Shown reserves height;
Hidden/Destroyed releases it.

Billing via shim: `query_products(type, ids)`, `purchase(type, id)`, `restore()`.
`UiCommand::Purchase { product_type, sku }` uses `BillingProductType::{InApp,Subs}`.
`decode_billing_reply_with_source` separates updates/restores. Grant Purchased
idempotently; consume consumables after granting, acknowledge others within three
days (`acknowledge_purchase(token)`), checking `acknowledged` first.

GPGS: `request_sign_in`, `unlock_achievement(id)`, `increment_achievement(id, steps)`,
`submit_score(board, score)`, `submit_event(event, amount)`, `show_leaderboard_ui(board)`.
Cloud: `snapshot_open(name, create)`, `snapshot_read(name)`,
`snapshot_commit(name, bytes, SnapshotConflictPolicy::{MostRecentlyModified,LongestPlaytime,Manual})`.
Resolve `ok:false, conflict:true`, retry; decode with `decode_auth_reply`/
`decode_gpgs_op_reply`.
