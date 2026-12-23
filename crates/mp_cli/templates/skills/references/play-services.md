# Play services

In `mindpalace.toml`:
```toml
[features]
ads = true
ad_provider = "admob" # or "levelplay", not both
billing = true
play_games = true
```
`[ads.levelplay] adapters = ["unityads"]`: adapter 5.17.0, SDK 9.6.0;
app key via `resValue`. Base omits SDKs.

`GameApp` via `PlayerHost`, in stages:
```rust
app.request_ad(AdRequest::RequestConsent);
app.request_ad(AdRequest::Load { kind: AdKind::Rewarded, placement: "unit".into() });
app.request_ad(AdRequest::Show { kind: AdKind::Rewarded, placement: "unit".into() });
```
Gate loads on `ConsentReply::Status { can_request_ads: true, .. }`.
`ShowPrivacyOptions`, `ShowNative { placement, canvas_rect: [f32;4], dark }`,
`ShowNativePhysical { placement, rect_px: [i32;4], dark }`, `HideBanner DestroyBanner HideNative`.
`request_ad`: false at 16; `drain_ad_requests()`.

Drain `take_ad_event()`/`take_consent_event()` each tick. Hosts:
`push_ad_event`/`push_consent_event`, `shim.ads()`, `decode_ad_event(&event)`.
64 slots; oldest evicted (`dropped_ad_events()`). `consent_state()` (UMP status/error),
`ad_state(kind)`: show once Loaded; expect Closed/Failed.
Banner load failure: `load_error`, never `hidden`.

`push_host_resumed()`/`take_host_resumed()`, `set_surface_size`/`surface_size()` (not hashed).
Banner in `app.safe_area()`: Loaded 0, Shown reserves height, Hidden/Destroyed releases.

AdMob 25.5.0: `AdKind::{Banner,Interstitial,Rewarded,AppOpen,RewardedInterstitial,Native}`.
LevelPlay: last three `unsupported_format`. Native rects clamp.
`canvas_rect_to_physical(rect,surface,canvas)` includes letterboxing;
`physical_to_canvas_scale`/`canvas_to_physical_scale`.

Billing: `query_products(type,ids)`, `purchase(type,id)`, `restore()`.
`UiCommand::Purchase { product_type, sku }` uses `BillingProductType::{InApp,Subs}`.
`decode_billing_reply_with_source`: updates vs restores. Grant Purchased once;
then consume consumables or `acknowledge_purchase(token)` within 3 days unless `acknowledged`.

GPGS: `request_sign_in`, `unlock_achievement(id)`, `increment_achievement(id, steps)`,
`submit_score(board, score)`, `submit_event(event, amount)`, `show_leaderboard_ui(board)`.
Cloud: `snapshot_open(name, create)`, `snapshot_read(name)`,
`snapshot_commit(name, bytes, SnapshotConflictPolicy::{MostRecentlyModified,LongestPlaytime,Manual})`.
Manual: `error:manual_conflict_resolution_unsupported`; unknown: `error:unknown_conflict_policy`;
null: MostRecentlyModified. `decode_auth_reply decode_gpgs_op_reply`; retry `conflict:true`.
Hosts: `take_billing_reply take_auth_reply take_gpgs_op_reply`.

`mp_mobile_kit` (opt-in, 0-alloc): `AppFlow AdPacingPolicy AutoResumeSlot TutorialSequencer Fsrs6 GhostRecorder MultiAgentTrail DraftBag UndoStack HapticRamp`.
