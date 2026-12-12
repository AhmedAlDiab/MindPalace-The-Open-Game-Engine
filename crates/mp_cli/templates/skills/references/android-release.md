# Android release reference

## Store metadata (`mindpalace.toml`, all optional)

```toml
[android]
app_name = "My Game"          # launcher label (falls back to [game]/project name)
version_code = 7              # integer >= 1 (Play increments)
version_name = "1.2.0"
orientation = "landscape"     # portrait | landscape | sensor (default: [game] or portrait)
icon_foreground = "assets/icon_fg.png"   # >= 48x48 PNG (512x512 recommended)
icon_background = "#1B1E28"              # #RRGGBB or a PNG path
```

Icons are synced by `mp build android` (adaptive icon + legacy PNG);
unconfigured projects keep the pre-seeded default icon, so
`gradlew assembleRelease` also works standalone.

## Signing

Release builds use `android/keystore.properties` when complete
(`storeFile`, `storePassword`, `keyAlias`, `keyPassword`), else env vars
`MP_KEYSTORE_PATH` / `MP_KEYSTORE_PASSWORD` / `MP_KEY_ALIAS` /
`MP_KEY_PASSWORD`. Missing credentials fail the release build (exit `4`,
`error_class: "signing"`). For a local test only, pass `--allow-debug-signing`
(`-PmpAllowDebugSigning=true` with Gradle) to opt in to the debug keystore.

## Build + upload artifacts

```powershell
mp build android --release --apk --aab --json .
# -> { ok, apk_path, aab_bytes, symbols_path, version_code, version_name, ... }
```

- Upload the `.aab` (`outputs/bundle/release/`) to Play Console.
- Also upload `outputs/native-debug-symbols/release/native-debug-symbols.zip`
  (same release page) for native crash symbolication.
- On failure, stdout carries `{ok:false, log_path, error_excerpt}` — read
  the excerpt first, the full log only if needed.

## Pre-flight audit (before uploading)

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify-16kb.ps1 -Apk <apk> -Aab <aab>
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify-feature-gating.ps1 -Apk <apk> -Expect none
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify-release-artifacts.ps1 -Apk <apk> -Aab <aab>
```

`verify-release-artifacts` checks aapt2 badging (package, versionCode/Name,
targetSdkVersion 36, orientation), `apksigner`, `jarsigner`, and the
symbols zip. Standalone installs: resolve the engine with
`mp doctor --record-engine-path <checkout>` once, or set `MINDPALACE_HOME`.
