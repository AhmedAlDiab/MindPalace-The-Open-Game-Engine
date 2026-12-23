# Android release (`mindpalace.toml`)

```toml
[android]
app_name = "My Game" # default [game]/project name
version_code = 7 # >=1; increment for Play
version_name = "1.2.0"
orientation = "landscape" # or sensor; default [game] or portrait
icon_foreground = "assets/icon_fg.png" # PNG >=48x48; prefer 512x512
icon_background = "#1B1E28" # #RRGGBB or PNG path
```

Build syncs icons (defaults if unset), validates scenes before Gradle.
`--abi arm64-v8a|x86_64|all`; `--aab` needs `all`.
`:app:verifyApk` gates `.so` ELF; keep `assets/` prefix.

`mp doctor PATH` needs `--api-diff` or `--repair-shell` (`--dry-run` previews
`upgraded`/`user_modified`). Edits need `--force`; namespace, keystore, icons stay.

Sign via complete `android/keystore.properties` or
`MP_KEYSTORE_PATH`, `MP_KEYSTORE_PASSWORD`, `MP_KEY_ALIAS`, `MP_KEY_PASSWORD`
env vars. Missing: exit `4` (`signing`); `--allow-debug-signing` for local tests only.

```powershell
mp build android --release --apk --aab --json .
# ok, apk_path, aab_bytes, symbols_path, version_code, version_name
```

Failure: `{ok:false, log_path, error_excerpt}` on stdout. Audit before Play upload
of `.aab` (`outputs/bundle/release/`) and `outputs/native-debug-symbols/release/native-debug-symbols.zip`:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify-16kb.ps1 -Apk <apk> -Aab <aab>
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify-feature-gating.ps1 -Apk <apk> -Expect none
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify-release-artifacts.ps1 -Apk <apk> -Aab <aab>
```

`verify-release-artifacts` checks badging, signatures, symbols. Engine:
`mp doctor --record-engine-path <checkout>` or `MINDPALACE_HOME`.
`host.json`: `quit_on_back=false` backgrounds on root Back (default).
Screenshots: `MediaStore` (API 29+), `FileProvider` share; no storage/network
permissions. `play_games` feature manifest: `INTERNET` + `ACCESS_NETWORK_STATE`.
