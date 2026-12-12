# Android release reference

## Store metadata (`mindpalace.toml`)

```toml
[android]
app_name = "My Game"          # launcher label (falls back to [game]/project name)
version_code = 7              # integer >= 1 (Play increments)
version_name = "1.2.0"
orientation = "landscape"     # portrait | landscape | sensor (default: [game] or portrait)
icon_foreground = "assets/icon_fg.png"   # >= 48x48 PNG (512x512 recommended)
icon_background = "#1B1E28"              # #RRGGBB or a PNG path
```

`mp build android` syncs icons, retaining defaults if unset; validates all scenes
before Gradle. `--abi arm64-v8a|x86_64|all` selects
debug ABIs; release/AAB require `all`. Assets keep their `assets/` prefix.

Bare `mp doctor PATH` is rejected; use `--api-diff` or `--repair-shell`.
`--repair-shell --dry-run` lists changes. Fingerprints allow unedited upgrades;
`upgraded`/`user_modified` list paths; edits need `--force`.
Namespace, keystore and icons are preserved.

## Signing

Release signing uses complete `android/keystore.properties` or the
`MP_KEYSTORE_PATH`, `MP_KEYSTORE_PASSWORD`, `MP_KEY_ALIAS`, `MP_KEY_PASSWORD`
environment variables. Missing keys fail with exit `4` (`signing`); local tests
may opt in to the debug key with `--allow-debug-signing`.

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

`verify-release-artifacts` checks badging, signatures and symbols. Resolve the engine with
`mp doctor --record-engine-path <checkout>` once, or set `MINDPALACE_HOME`.
