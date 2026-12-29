# Android Packaging & Monetization

Install both native Rust targets before building either release split:

```sh
rustup target add aarch64-linux-android x86_64-linux-android
```

## 16 KB page-size compliance (Android 15+ requirement)

Every release native library is built with 16 KB ELF page alignment and the
APKs store them uncompressed and page-aligned:

- `4/4` `LOAD` segments report `Align 0x4000` (`llvm-readelf -lW`).
- `zipalign -c -P 16 4` passes for both ABI-split APKs.
- `useLegacyPackaging = false` in the example Gradle shells.
- Release profile: `lto = "fat"`, `codegen-units = 1`, `panic = "abort"`,
  `strip = "symbols"`, `opt-level = "z"`; the Android library is `cdylib`-only.
- Gate: prefer cross-OS `mp verify-artifacts --apk <apk> --aab <aab>` (and
  `mp verify-device` for on-device smoke checks). The optional repo PowerShell
  script `scripts/verify-16kb.ps1 -Apk <apk> -Aab <aab>` also audits any project
  (including a fresh `mp new` scaffold); it checks for any native ABI libraries,
  failing closed on empty/no-ABI APKs while emitting `INFO` for valid
  non-arm64 splits. `-Example m0_surface|m2_arcade|m4_hybrid_3d` still works
  for the in-repo examples, and `-SkipSizeGate` / `-SoOnly` cover feature APKs
  and single-library checks (exit non-zero on any violation).

`verify-16kb.ps1` verifies the stripped packaged `.so` hash against the
generated variant output. `mp build android` separately checks generated `.so`
`LOAD` alignment and `zipalign` while driving Gradle.

### Measured artifacts

Both M11.5.9 release builds reported `release_signing=debug-fallback` in JSON
after verification with `--allow-debug-signing`. These locally debug-signed
artifacts are unsuitable for publishing. Google Play requires a release key.

To reproduce the M11.5.9 measurements, explicitly select Android NDK
`28.2.13676358` with Rust `1.96.0`, `cargo-ndk` `4.1.2` and API level `27`.
Both `arm64-v8a` APKs passed `zipalign -c -P 16 4` with `4/4` ELF `LOAD`
segments at `0x4000`.

The M11.5.8 release builds used local debug signing for verification. Both
examples passed the API 36.1 emulator launch checks.

| Verified | Artifact | `arm64-v8a` APK | AAB | symbols |
|---|---|---|---|---|
| Verified | `m2_arcade` (base, M18.1) | **4,683,386 B** | — | — |
| Verified | `m2_arcade` (base, M11.5.9) | **4,572,370 B** | 9,003,116 B | 4,005,710 B |
| Verified | `m4_hybrid_3d` (M11.5.9) | **4,030,266 B** | 7,823,234 B | 3,423,728 B |
| 2026-12-14 | `m2_arcade` (base, M11.5.8) | **4,572,114 B** | 9,002,169 B | 4,005,534 B |
| 2026-12-14 | `m4_hybrid_3d` (M11.5.8) | **4,026,554 B** | 7,817,567 B | 3,421,018 B |
| 2026-12-14 | `m2_arcade` (base, M11.5.7) | **4,572,794 B** | 8,999,783 B | 4,004,390 B |
| 2026-12-14 | `m4_hybrid_3d` (M11.5.7) | **4,025,570 B** | 7,816,104 B | 3,420,287 B |
| 2026-12-13 | `m2_arcade` (base, M11.5.6) | **4,553,594 B** | 8,988,740 B | 4,000,022 B |
| 2026-12-13 | `m4_hybrid_3d` (M11.5.6) | **4,023,522 B** | 7,810,206 B | 3,417,659 B |
| 2026-12-13 | `m2_arcade` (base, M11.5.5) | **4,550,650 B** | — | — |
| 2026-12-13 | `m2_arcade` (base, M11.5.4) | **4,546,306 B** | — | — |
| 2026-12-13 | `m2_arcade` (base, M11.5) | **4,540,546 B** | — | 3,985,924 B |
| 2026-12-12 | `m2_arcade` (base, M11.2.1) | **4,513,410 B** | — | — |
| 2026-12-12 | `m2_arcade` (base, M10.5) | **4,491,522 B** | — | 3,930,521 B |
| 2026-12-11 | `m2_arcade` (base) | **4,484,226 B** | **8,595,520 B** | 3,901,723 B |
| 2026-12-11 | `m4_hybrid_3d` (base) | **4,031,850 B** | — | — |
| 2026-12-11 | fresh `mp new --template rust` (base) | **4,325,190 B** | — | 3,775,238 B |

Every APK above reports `4/4` `LOAD` segments at `Align 0x4000`, passes
`zipalign -c -P 16 4`, and meets the 5,000,000 B size ceiling (the separate
M18.1 opt-in scripting `m2_arcade` APK measured `5,763,905 B`, `< 6,000,000 B`,
not subject to the base size gate). The M11.2.1
base APK also passes `verify-feature-gating.ps1 -Expect none`. The M10.7 and
M10.5 base APKs also passed `verify-feature-gating.ps1 -Expect none`; the M10.5
release DEX check confirmed retained `Log.w` and `Log.e` calls.

For the base release launch check, prefer cross-OS
`mp verify-device --apk <apk> --test-back` (optional repo PowerShell script:
`scripts/verify-android-launch.ps1 -Apk <apk> -TestBack -StorageProbe`).
The optional `-ExpectBridge` check also requires the info-level haptic trace;
use it with debug APKs, because release minification removes that trace.

## Base APK size gate

`mp build android --release` on a **base** project fails with exit `4` when the
`arm64-v8a` APK is missing or fails the strict
`< 5,000,000 B (~4.77 MiB)` ceiling. An `x86_64`-only base release APK
(`--abi x86_64`) is exempt and reports `size_gate.applied: false`. The CLI
clears previous outputs for the requested variant before invoking Gradle. A
base `--aab` build also assembles a companion APK with `-PmpSplits=true` for
measurement. The bundle uses `-PmpSplits=false`. Only the ARM64 APK is subject
to the byte ceiling. The verification script checks for ARM64 libraries inside
the archive even when the APK has been renamed.

The gate applies to the **base engine APK only**: a build with the default
(minimal) asset set and every optional SDK off (`[features]` all `false`, so
AdMob, LevelPlay, Play Billing and Play Games are compiled out). Feature builds
report their sizes informationally (`applied: false`) so monetization SDKs can
exceed the ceiling deliberately. The gate result is included in the `--json`
report (`size_gate` object).

## Release signing gate

A release APK or AAB must carry a real key. A debug-signed release cannot be
uploaded to Play Console and, on a device, cannot replace an earlier release
because the certificate differs, so `mp build android --release` fails closed
before Gradle runs:

- exit `4`, `error_class: "signing"`, `release_signing: "debug-fallback"`, and
  a hint naming both ways to configure a key: `android/keystore.properties`
  (`storeFile`, `storePassword`, `keyAlias`, `keyPassword`, see
  `keystore.properties.example`) or `MP_KEYSTORE_PATH`,
  `MP_KEYSTORE_PASSWORD`, `MP_KEY_ALIAS` and `MP_KEY_PASSWORD`. Passwords are
  never read by `mp`, only by Gradle.
- `--allow-debug-signing` is the explicit opt-in for a local size / 16 KB
  check. The build then prints a warning and the JSON report keeps
  `release_signing: "debug-fallback"`; use it only for the local release-smoke
  checks, never for a store upload. The CLI forwards the opt-in to Gradle as
  `-PmpAllowDebugSigning=true`. Use that property for direct local Gradle
  release builds without a release keystore. Local `--allow-debug-signing` builds also accept the Google sample AdMob app id, Play Games app id and LevelPlay app key (`85460dcd`); store releases still reject all three.

## Build failures

With `--json` Gradle writes to a per-build log directory (never shared, so a
second build cannot append to the first one's log) and the report carries
`log_path` plus an `error_excerpt` of at most 20 root-cause lines. The excerpt
is plain text: ANSI colour codes and `\r` progress rewrites are stripped, so it
can be pasted into a bug report as-is.

## Feature-gated SDK matrix

Builds validate the manifest, scene and assets before Gradle. `--abi
arm64-v8a|x86_64|all` selects APK ABIs for debug and release; `--aab` requires
`all`. Shells preserve the `assets/` prefix when syncing files into APK assets.

LevelPlay adapters are opt-in through `[ads.levelplay] adapters = ["unityads"]`.
The closed allowlist currently pins `unityads-adapter:5.17.0` with
`mediation-sdk:9.6.0`. Base builds contain no adapter dependencies. The app key
is emitted by Gradle `resValue("string", "levelplay_app_key", ...)` with
resource values enabled; packaged resources contain no literal placeholders.
On a UMP request error, existing `canRequestAds()` consent still permits ads.
Legacy `[features] audio` and `complex_text` remain accepted, ignored and
deprecated with a warning.

Switches live in `mindpalace.toml [features]` and map to Cargo features; the
base build compiles **all** SDK code out (`default = []`):

Ads and other services are strictly opt-in. With `[features] ads = false`
(the default), the base build has no ad SDK code, SDK dependencies, SDK classes
or SDK manifest permissions (for example, ad overlay `INTERNET`/network
permissions are merged only for an enabled ad provider):

| Manifest switch | Cargo feature | SDK dependency |
|---|---|---|
| `ads = true, ad_provider = "admob"` | `monetization-admob` (+ UMP consent) | `com.google.android.gms:play-services-ads:25.5.0` |
| `ads = true, ad_provider = "levelplay"` | `monetization-levelplay` | `com.unity3d.ads-mediation:mediation-sdk:9.6.0` (Maven Central) |
| `billing = true` | `billing-googleplay` | `com.android.billingclient:billing:9.1.0` |
| `play_games = true` | `play-games` (sign-in, achievements, leaderboards, events, snapshots) | `com.google.android.gms:play-services-games-v2:22.1.0` |

Feature builds are exempt from the size gate and report their measured size in
the `--json` report (`size_gate.applied: false`), so no size is recorded here:
only the table above is a current, dated measurement.

- `admob` and `levelplay` are **mutually exclusive** (XOR): the manifest
  validator and a `compile_error!` both reject enabling both (exit `1` /
  compile failure respectively).
- Every optional SDK needs its own id in `[android]`: `admob_app_id`
  (`ca-app-pub-<digits>~<digits>`), `levelplay_app_key`, `play_games_app_id`
  (6-20 digits). A missing or malformed id fails the build with exit `1` before
  Gradle runs; the ids are forwarded as `-PadmobAppId`, `-PlevelplayAppKey`
  and `-PplayGamesAppId`. Gradle release builds reject missing and sample
  values. Local `--allow-debug-signing` builds (direct Gradle:
  `-PmpAllowDebugSigning=true`) permit the Google AdMob, Play Games and
  LevelPlay sample IDs. Store releases still reject them.
- `android.min_sdk` must be at least **27** and `android.target_sdk` at least
  `min_sdk`; both are rejected with exit `1` otherwise. The same `min_sdk` is
  the `cargo-ndk` platform (`-PmpNdkPlatform`), so the manifest floor and the
  native build target can never drift apart.
- `scripts/verify-feature-gating.ps1 -Apk <apk> -Expect none|admob|levelplay|billing|playgames`
  scans `classes*.dex` (MUTF-8) and the binary `AndroidManifest.xml` (UTF-16)
  and asserts the base APK contains **no** SDK classes or manifest entries and
  each feature APK contains exactly its own markers. Its UMP check recognizes
  both debug class descriptors and R8-minified release strings.
- Feature Java sources, manifest overlays and ProGuard keeps originate in
  `crates/mp_cli/templates/android/` (the source of truth copied into
  `examples/*/android/` and scaffolded projects under `app/src/features/<flag>/`)
  and are wired in only when the matching `-PmpFeatures` flag is set by
  `mp build android`. The base
  build installs a no-op `ConsentBridge`; the real
  Google UMP adapter is compiled in only with an ad provider, so consent calls
  are safe in every build.
- **Consent is game-driven.** On launch or session start, before the first ad
  load, the game requests consent info with `AdRequest::RequestConsent`. UMP
  presents any required form, and the game drains `take_consent_event()` and
  awaits the fresh typed `ConsentReply::Status` emitted after that request/form
  flow (not just the earlier pre-form status). Only load or show ads while the
  latest `ConsentReply::Status { can_request_ads: true, .. }` permits it; a
  missing status, `can_request_ads: false`, or an error keeps ads off until
  eligibility is established. When `privacy_options_required` is true, expose
  `AdRequest::ShowPrivacyOptions`. Neither startup nor the engine requests
  consent automatically, and adapters do not enforce this policy at runtime.
  The game controls when consent permits loading ads.
- **No automatic SDK startup or ads.** AdMob and LevelPlay initialize on the
  first ad or banner load. Initialization is lazy and explicit: constructing an
  adapter does not initialize its ad SDK, and no ad loads or shows run
  automatically. LevelPlay holds loads until its asynchronous initialization
  succeeds; destroying a banner cancels its pending load.
- **Distribution policy.** Keep itch.io APKs and web builds ad-free by leaving
  the `ads` feature disabled for those and other non-Google-Play builds; use
  AdMob only on Google Play builds. This is project policy, not an
  engine-imposed store/channel check (the engine does not detect the
  distribution channel). Do not describe Play SDK-enabled builds as offline:
  enabled SDKs add their network dependencies and manifest permissions.
- **Play Families and audience.** Base builds are ad-free by default, but
  opting into `ads` does not set child-directed or under-age treatment, content
  rating or audience/declaration flags, and a UMP result does not confer
  compliance. Before shipping, review Play Console target audience and
  declarations plus the applicable current Google Play Families, consent, SDK
  and ad-treatment requirements for child and mixed audiences; keep ads off
  unless those checks and configuration are in place. Verify current Play
  policies; this is not legal advice.

## Banners & typed service replies (M8)

Subscription checkout uses the first usable offer from the product query.
The displayed price and purchase token come from the same offer. Query the
product again if no offer is available. One-time purchases omit the token.

Play Games rejects `SnapshotConflictPolicy::Manual` commits with
`manual_conflict_resolution_unsupported` before opening a snapshot. Unknown
non-null policies, including an empty string, fail with `unknown_conflict_policy`.
Absent or null policies default to `MostRecentlyModified`; automatic commits
also accept `LongestPlaytime`. Rejections arrive on `GPGS_OP_RESULT` with
`op: "snapshot_commit"`, the snapshot `name`, `ok: false` and `error`.
An unresolved SDK conflict reports `ok: false, conflict: true`; inspect the
reply before treating a save as committed. Choose an automatic policy for
commits. The snapshot message IDs are unchanged.

Android checks storage-save wire size before encoding and checks read values
before hex expansion. An oversized value reports `io` with
`payload_too_large` while retaining the affected key, so callers can identify
the failed operation without copying an oversized payload across JNI.

A failed load releases the ad slot for retry. Replacing a visible banner
reports its destruction once. LevelPlay ignores native hide requests silently.

- **Six AdMob formats** (25.5.0): banner, interstitial, rewarded, App Open,
  Rewarded Interstitial and Native Advanced. Use `shim.ads()` with
  `load_app_open/show_app_open`,
  `load_rewarded_interstitial/show_rewarded_interstitial`, and
  `load_native/show_native/hide_native` alongside the existing commands.
  LevelPlay 9.6.0 returns `failed` with `reason: "unsupported_format"` for the
  three new formats. Disabled ads add no provider dependencies.
- **App Open** shows only on an explicit request while the activity is resumed,
  with a matching loaded placement less than four hours old and no full-screen
  ad showing. Activity resume/pause is forwarded automatically by the engine.
  Rewarded Interstitial reports `reward_type` and numeric `amount` once per show.
- **Native Advanced**: `show_native(placement, [x, y, w, h], dark)` creates a
  programmatic card with headline, body, advertiser, icon, media, action button,
  ad disclosure and SDK AdChoices. Its physical pixel rectangle is clamped to
  the game content bounds; `dark` selects the palette. `shown` fires after layout.
  The clipped rectangle must be at least 120 dp wide and 180 dp tall; a smaller
  area fails with `native_rect_too_small`. The media view reserves at least
  120 dp square, while body, advertiser and call-to-action content collapse in
  shorter cards to preserve disclosure and media space.
  `hide_native()` releases the views and ad, reporting the loaded placement;
  load again before showing another card. Replacement and activity destruction
  also release resources. UI mutations run on the main thread; stale load
  callbacks are discarded. LevelPlay's unsupported `hide_native()` is silent.
  Visible banners pause/resume refresh with the host in both providers.
- **Coordinate conversion**: the runtime prelude and player host export
  `physical_to_canvas_scale(surface: [u32; 2], canvas: [f32; 2])` and its inverse
  `canvas_to_physical_scale`. Use
  `canvas_rect_to_physical([x, y, w, h], surface, canvas)` for native overlays;
  it includes the centered fitted-canvas offset and rounds edges outward.
  Invalid dimensions produce zero. For a 360×640 canvas on 1080×2400,
  `[10., 20., 100., 50.]` becomes `[30, 300, 300, 150]` physical pixels.
- **Unified replies**: `decode_ad_event(&event)` handles both `AdEvent` and
  `BannerEvent`, returning `AdEventReply` with typed `AdKind` and `AdEventKind`.
  It preserves placement, failure reason/detail, reward type/amount and banner
  `height_px` (total occupied bottom-container height in physical pixels,
  including the navigation/system bottom inset). Legacy `dismissed` maps to
  `Closed`; load/show errors map to `Failed`.
  Existing `decode_ad_reply` and `decode_banner_reply` remain available.
- **PlayerHost ad API**: queue `AdRequest::Load { kind, placement }` and
  `Show { kind, placement }` with the shared `AdKind`. Consent uses
  `RequestConsent`/`ShowPrivacyOptions`; native cards use `ShowNative` with a
  canvas rectangle or `ShowNativePhysical` with pixels. `request_ad` returns
  false when the 16-request queue is full. The host drains it automatically.
  `take_ad_event` and `take_consent_event` are destructive FIFO reads: one system
  must own each drain. `ad_state(kind)` and `consent_state()` read snapshots.
  The boxed 64-event ring evicts oldest observations before terminal replies;
  `dropped_ad_events()` saturates and terminal overflow logs a warning.
- **Terminal events**: each load emits exactly one loaded/failed; every full-screen
  show emits exactly one closed/failed after optional shown, or immediate failed.
  Failures carry non-empty placement and reason. LevelPlay's unsupported formats
  fail with `unsupported_format`; unsupported hideNative remains silent.
  UMP emits initial status/error and a fresh status after the form closes.
  Gate ads on `can_request_ads`, including the post-form status. Request
  consent on launch/session start before the first ad load and await that fresh
  typed `ConsentReply::Status`; missing, false or error status keeps ads off
  until eligibility is established, and `privacy_options_required` calls for
  exposing privacy options.
- **Resume and layout**: `take_host_resumed()` consumes the host foreground latch;
  use it to decide when to show App Open. `surface_size()` retains the last valid
  nonzero dimensions through teardown. PlayerHost alone reserves banner clearance;
  games read `app.safe_area()` and never apply banner height a second time.
- **Banner ads** (feature builds only): `load_banner/show_banner/hide_banner/destroy_banner`
  with placement = ad unit id. AdMob uses an anchored adaptive banner
  (width converted to dp); LevelPlay sets an adaptive size with a BANNER fallback.
  Both containers anchor at bottom center and pad above system bars/gestures.
  `BANNER_EVENT.height_px` (physical pixels, also surfaced as `height_px` by
  `decode_ad_event`) reports live visible bottom-container height: rendered
  banner + bottom system inset, with an ad-size fallback before layout. Hidden
  loads report zero; `shown` updates after layout/inset changes; hide/destroy
  release the occupancy. PlayerHost and custom hosts must use
  `safe_insets.bottom.max(banner_height_px)`, never add the two; custom HUDs
  must relayout on `height_px`/safe-area changes without adding height twice.
  Retain raw system insets separately so hiding the banner restores navigation
  clearance.
- **One banner vocabulary** across both providers: `loaded`, `load_error`,
  `shown`, `show_error`, `hidden`, `destroyed`, `clicked`. LevelPlay's
  display failure maps to `show_error` (it loaded but could not be presented);
  AdMob's `onAdOpened` maps to `shown`. Showing the container posts a height
  update; SDK display callbacks and later layouts refresh that same occupancy.
- **Rewarded payloads** carry explicit `reward_type` + numeric `amount`
  fields from both adapters; the legacy `detail` string (`"coins x25"`) is
  still emitted and still parsed as a fallback.
- **Typed decoders** (`mp_platform::replies`, in `mp_runtime::prelude`):
  `decode_ad_reply`, `decode_banner_reply`, `decode_consent_reply`,
  `decode_billing_reply`, `decode_auth_reply`, `decode_gpgs_op_reply`
  return small enums/structs — never parse wire JSON by hand.
  Cloud-save replies decode snapshot bytes into `GpgsOpReply.data`;
  conflicts arrive as `ok:false, conflict:true`.
- **Auto-save flush**: `EngineShim::flush_storage()` (call from `Pause`
  handlers) orders behind all queued writes via the single-thread executor.
- **Billing reconnects on its own**: Play Billing is a bound service, and after
  a Play Store update or a process kill every client call fails until
  `startConnection` is called again. `BillingAdapter` retries with backoff
  (0.5 s doubling, 30 s cap) and re-reads owned purchases when it is back.
  It queues at most 32 non-purchase commands while disconnected; overflow emits
  `billing_error` with `detail: "billing_queue_full"`. Purchase taps fail
  immediately with `purchase_error` and `detail: "billing_disconnected_retry"`;
  retry after reconnect. A non-OK `launchBillingFlow` result also emits
  `purchase_error` immediately. Every result carries numeric `responseCode`
  separately from diagnostic `detail`; a missing code decodes as `ERROR` (`6`).
  Consume results do not copy purchase tokens into `detail`.
  Treat a successful `BillingReply::Purchases` as
  the complete entitlement set and grant idempotently — it is delivered again
  after each reconnect.

## Play Console artifacts (M8)

Release builds emit `native-debug-symbols.zip` at
`app/build/outputs/native-debug-symbols/release/native-debug-symbols.zip`
(`ndk.debugSymbolLevel = "SYMBOL_TABLE"`); upload it alongside the `.aab`.
`mp build android --release --apk --aab --json` reports `apk_path`,
`aab_path`, `symbols_path` (+bytes) and `version_code`/`version_name`.
Audit cross-platform with
`mp verify-artifacts --apk <apk> --aab <aab> --expect-feature none` (optional
repo PowerShell scripts:
`scripts/verify-release-artifacts.ps1 -Apk <apk> -Aab <aab>` for aapt2 badging
incl. `targetSdkVersion 36`, `arm64-v8a` native code, apksigner / jarsigner,
symbol entries, plus `verify-16kb.ps1 -Aab` and
`verify-feature-gating.ps1 -Aab` for bundle-side gates). Pass `--strict` /
`-Strict` to turn any skipped check into a failure.

## Event-driven JNI bridge (`EngineShim`)

Pure-Java `EngineShim` is the single JNI endpoint:

- `android_on_create` (exported from the cdylib root so Fat LTO +
  `--gc-sections` cannot strip it) caches the `GameActivity` as a
  `Global<JObject>` and the `dispatch(I[B)V` `JMethodID`.
- `RegisterNatives` routes Java `nativeOnEvent(I[B)V` calls to separate paths
  for Back, audio focus, storage replies and a 256-slot SDK queue.
- Ad failures retain `load_error`, `show_error` or `init_error` on the wire.
  The unified API maps all three to `AdEventKind::Failed` and preserves
  `reason` and `detail`.
- Installing a new activity drains stale queued and priority events and resets
  session counters. Destruction blocks later JNI dispatch and adapter callbacks.
- The game thread drains the router at tick start. It never calls `FindClass`
  and never polls the JVM.
- Exported symbols verified `GLOBAL DEFAULT` via `llvm-readelf --dyn-syms`:
  `android_main`, `android_on_create`, `GameActivity_onCreate`,
  `Java_com_google_androidgamesdk_GameActivity_initializeNativeCode`,
  `_rust_glue_entry`.

## `MessageId` wire table (61 assigned IDs, `0x0001–0x004E`)

Shared between Rust (`mp_platform::MessageId`) and Java (`EventIds.java`):

| Range | IDs |
|---|---|
| Core `0x0001–0x000F` | `0x0001` HAPTIC · `0x0002` AUDIO_FOCUS · `0x0003` INSETS · `0x0004` OPEN_URL · `0x0005` TOAST · `0x0006` BACK_PRESS · `0x0007` STORAGE_EVENT · `0x0008` EXIT_TO_HOME · `0x0009` STORAGE_READ · `0x000A` STORAGE_WRITE · `0x000B` STORAGE_DELETE · `0x000C` STORAGE_LIST · `0x000D` FINISH_ACTIVITY · `0x000E` STORAGE_FLUSH · `0x000F` HAPTIC_PRIMITIVE |
| Ads `0x0010–0x001F` | `0x0010` AD_LOAD_INTERSTITIAL · `0x0011` AD_SHOW_INTERSTITIAL · `0x0012` AD_SHOW_REWARDED · `0x0013` AD_LOAD_REWARDED · `0x0014` CONSENT_REQUEST · `0x0015` CONSENT_STATUS · `0x0016` CONSENT_PRIVACY_OPTIONS · `0x0017` CONSENT_EVENT · `0x0018` AD_LOAD_BANNER · `0x0019` AD_SHOW_BANNER · `0x001A` AD_HIDE_BANNER · `0x001B` AD_DESTROY_BANNER · `0x001C` BANNER_EVENT · `0x001F` AD_EVENT |
| Billing `0x0020–0x002F` | `0x0020` BILLING_QUERY_PRODUCTS · `0x0021` BILLING_PURCHASE · `0x0022` BILLING_RESTORE · `0x0023` BILLING_ACKNOWLEDGE · `0x0024` BILLING_CONSUME · `0x002F` BILLING_RESULT |
| Extended ads `0x0040–0x0046` | App Open load/show, Rewarded Interstitial load/show, Native load/show/hide |
| Screenshots `0x0048–0x0049` | `0x0048` SCREENSHOT_HANDLE (engine to JVM: encode, save and/or share a captured RGBA buffer) · `0x0049` SCREENSHOT_RESULT (JVM to engine: UTF-8 JSON save/share result) |
| Input bridge `0x004A–0x004E` | `0x004A` CLIPBOARD_READ (foreground-only, zero permissions, never logged) · `0x004B` CLIPBOARD_RESULT · `0x004C` IME_SHOW · `0x004D` IME_HIDE · `0x004E` IME_EVENT (`text`/`submit`/`cancel`) |
| Play Games v2 `0x0030–0x003F` | `0x0030` GPGS_SIGN_IN · `0x0031` GPGS_AUTH_RESULT · `0x0032` GPGS_UNLOCK_ACHIEVEMENT · `0x0033` GPGS_INCREMENT_ACHIEVEMENT · `0x0034` GPGS_SHOW_ACHIEVEMENTS · `0x0035` GPGS_SUBMIT_SCORE · `0x0036` GPGS_SHOW_LEADERBOARD · `0x0037` GPGS_SUBMIT_EVENT · `0x0038` GPGS_SNAPSHOT_OPEN · `0x0039` GPGS_SNAPSHOT_READ · `0x003A` GPGS_SNAPSHOT_COMMIT · `0x003F` GPGS_OP_RESULT (all snapshot results) |

## Back press and encrypted storage

Back presses coalesce while pending. Audio focus keeps the latest state,
including temporary loss with ducking. The host requests focus only while
resumed. On native readiness at launch, resume and window focus, `EngineShim`
checks `AudioManager.isMusicActive()` before requesting audio focus: when
external media is active (for example YouTube or Spotify), it does not request
focus, emits `FOCUS_LOSS`, and keeps game audio paused (AAudio paused) instead
of stealing playback. If audio focus is not held, window focus schedules one
delayed 250 ms recheck; it is not a continuous monitor and does not guarantee
audio resumes automatically whenever external playback stops. Storage replies
use a separate FIFO so a burst of SDK callbacks
cannot evict a completion. File operations are serialized across instances.
Handle `io` separately from `corrupted` so a temporary read failure does
not cause a saved game to be discarded.

- **Tactile haptics:** `HapticService::play_primitive(HapticPrimitive, intensity)`
  sends `HAPTIC_PRIMITIVE (0x000F)` with a two-byte payload
  `[primitive, round(intensity * 255)]`. `EngineShim.performHapticPrimitive`
  builds an API 30+ `VibrationEffect.Composition` (with per-primitive scale)
  and falls back to `VibrationEffect.createOneShot` on older devices; the
  `PRIMITIVE_CLICK` scale on the heavy-impact id is clamped with
  `Math.max(scale, 0.05f)`. The shell manifest declares `android.permission.VIBRATE`.
- `MainActivity.onBackPressed()` calls `EngineShim.onBackPressed()`, which
  emits `BACK_PRESS (0x0006)`. The game decides what happens; the player host
  answers with `EXIT_TO_HOME (0x0008)` and Java calls
  `Activity.moveTaskToBack(true)`. A game that owns its own back stack handles
  the event instead.
- `mp_host.json` may set `quit_on_back` (default `false`). `back_action(has_modal, quit_on_back)` resolves Back as: an open modal always dismisses, otherwise `quit_on_back: true` finishes the activity (`FINISH_ACTIVITY`) and `false` moves the task to the background (`EXIT_TO_HOME` / `moveTaskToBack`), so the default leaves the game resumable.
- `StorageService::{read, save, delete, list}` send `0x0009–0x000C` and the
  result arrives as one `STORAGE_EVENT (0x0007)` per command. Payloads are
  UTF-8 JSON; values cross the bridge as lower-case hex:

  ```json
  {"key":"slot1","hex":"00ff"}
  {"key":"slot1","missing":true}
  {"key":"slot1","ok":true}
  {"key":"slot1","ok":true,"deleted":true}
  {"keys":["slot1","slot2"]}
  {"key":"slot1","error":"corrupted"}
  {"key":"slot1","error":"unsupported"}
  {"key":"slot1","error":"io","detail":"disk unavailable"}
  {"error":"list_failed"}
  {"key":"slot1","error":"bad_payload"}
  {"error":"bad_payload"}
  ```

  The eleven shapes above plus `flushed` are decoded by
  `mp_platform::storage::decode_reply` into `StorageReply::{Value, Missing,
  Written, Deleted, Keys, Corrupted, ListFailed, BadPayload, Failed, Flushed}`.
  `list_failed` means the directory could not be read; it names no key and is
  never reported as `corrupted`. `bad_payload` means the command was rejected
  before it reached the store (missing key, missing or odd-length `hex`); the
  `key` field is present when the command named one. `unsupported` and `io`
  replies become `Failed`, distinct from malformed input and corrupted data.

- `StorageCrypto.java` is the cipher: AES-256-GCM with a key in the
  `AndroidKeyStore` (`PURPOSE_ENCRYPT|PURPOSE_DECRYPT`,
  `setRandomizedEncryptionRequired(true)`, `GCMParameterSpec(128, iv)`,
  `AES/GCM/NoPadding`). Each value is one `AtomicFile` in `files/secure/`:
  `[0x01][12-byte IV][ciphertext + 16-byte tag]`. No
  `androidx.security:security-crypto` dependency is used.
- A value that cannot be decrypted answers `{"key":...,"error":"corrupted"}`
  and the key is marked corrupted. A later `save` or `delete` for that key
  clears the mark (`StorageState` in `mp_platform::storage`), so a game
  recovers by writing the value again.
- Keys are validated on the Rust side: 1–64 bytes of `[A-Za-z0-9._-]`, no
  leading `.`, no `..`. Backup rules exclude `files/secure/` because the
  keystore key never leaves the device.

## In-game screenshots

Games request a capture from Rust and the host performs it; the base shell needs
zero storage permissions and zero network permissions.

- `app.request_screenshot(ScreenshotRequest::save(label))` (also `share` and
  `new(label, hide_ui, ScreenshotAction)`) pushes onto a bounded queue
  (`MAX_SCREENSHOT_REQUESTS = 4`, `MAX_SCREENSHOT_REPLIES = 4`); the host drains
  it after the frame, captures RGBA offscreen, then pushes a `ScreenshotCapture`
  and a `ScreenshotReply`. Read them with `app.take_screenshot()` and
  `app.screenshot_replies()`. `ScreenshotAction::{MemoryOnly, Save, Share,
  SaveAndShare}` selects what the host does; idle queues allocate nothing.
- Android routes the request through `SCREENSHOT_HANDLE (0x0048)`.
  `ScreenshotHelper.handle` validates that the raw file sits under the app's
  `files`/`cache` directory and that the expected RGBA size is at most 128 MB,
  encodes PNG, then saves through scoped `MediaStore` on API 29+ (app-specific
  pictures directory on API 27–28) and/or shares through a
  `androidx.core.content.FileProvider` (`<applicationId>.fileprovider`, exposing
  `cache/screenshots`). The result returns as `SCREENSHOT_RESULT (0x0049)` and
  decodes into `PlatformEvent::ScreenshotResult`. The raw temp file is always
  deleted, and a path outside app storage answers `path_outside_app_storage`.
- The desktop preview binds `F12` to `ScreenshotRequest::save("preview")` and
  writes `screenshots/preview_<tick>.png` through
  `mp_desktop::screenshot::{sanitize_label, output_path, save_png}`. Labels are
  sanitized to `[A-Za-z0-9_-]` before they reach a filename.

## Lifecycle & stress gates

- Prefer cross-OS `mp verify-device --apk <apk> --package <id> [--serial <s>] [--expect-bridge] [--test-back] [--lock-cycles 50]`.
  Optional repo PowerShell scripts remain available for local Windows checks:
  `scripts/verify-android-launch.ps1 -Apk <apk> -Package <id> [-Serial <s>] [-ExpectBridge] [-NoInput]`
  installs the APK, asserts the process is alive + resumed, scans logcat for
  fatal signatures, captures a screenshot and checks it is non-blank (with
  `-NoInput` the input-driven ship assertion is skipped), and
  `scripts/stress-lock-unlock.ps1 -Package <id> -Cycles 50` locks/unlocks the
  device 50× and fails on any PID change or fatal logcat line; verified
  `STRESS PASSED` with clean `surface terminated; device retained` →
  `surface initialised 1080x2400` each cycle.
- **JNI & service bridge hardening (M12.3):** `EngineShim.emitNative` guards
  native event delivery with `nativeLock` + `ACTIVE_SESSION` across teardown,
  `BillingAdapter` and `PlayGamesAdapter` validate inputs, preserve cached
  product offers across failed queries, surface non-null cancel/error details,
  never log `purchaseToken`, and route `PurchaseResult`/`AuthResult`/`OpResult`
  through the bounded reliable completion FIFO and `mp_runtime` service queues.
