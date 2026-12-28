# Play Console release-artifact pre-flight audit.
#
# Proves a release APK/AAB is upload-ready: aapt2 badging (package,
# versionCode/Name, targetSdkVersion 36, arm64-v8a native code), apksigner on
# the APK, jarsigner on the AAB (self-signed tolerated), and
# native-debug-symbols.zip presence with non-empty arm64-v8a symbol entries.
#
# Fail-closed: at least one of -Apk/-Aab must be supplied, every badging field
# must match, and -Strict turns any skipped check into a failure.
#
# Symbols path follows AGP: <module>/build/outputs/native-debug-symbols/
# release/native-debug-symbols.zip (derived from the artifact path unless
# -Symbols is given explicitly).

param(
    [string]$Apk = "",
    [string]$Aab = "",
    [string]$Symbols = "",
    [string]$ExpectedCertSha256 = "",
    [switch]$Strict
)

$ErrorActionPreference = "Continue"

if ([string]::IsNullOrWhiteSpace($Apk) -and [string]::IsNullOrWhiteSpace($Aab)) {
    Write-Host "FAIL: pass at least one of -Apk or -Aab (an audit of nothing is not a pass)." -ForegroundColor Red
    Write-Host "RESULT: FAIL" -ForegroundColor Red
    exit 1
}

$sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { Join-Path $env:LOCALAPPDATA "Android/Sdk" }
$buildTools = Get-ChildItem (Join-Path $sdk "build-tools") -Directory -ErrorAction SilentlyContinue |
    Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
if (-not $buildTools) { throw "No Android build-tools found under $sdk" }
$aapt2 = Join-Path $buildTools.FullName "aapt2.exe"
$apksigner = Join-Path $buildTools.FullName "apksigner.bat"
if (-not (Test-Path $aapt2)) { throw "aapt2 not found at $aapt2" }

# Locate jarsigner: JAVA_HOME, then PATH (including next to `java.exe`), then
# the usual JDK/Android Studio install roots. Returns "" when truly absent.
function Find-Jarsigner {
    $candidates = @()
    if ($env:JAVA_HOME) { $candidates += (Join-Path $env:JAVA_HOME "bin/jarsigner.exe") }
    $onPath = (Get-Command jarsigner -ErrorAction SilentlyContinue).Source
    if ($onPath) { $candidates += $onPath }
    $java = (Get-Command java -ErrorAction SilentlyContinue).Source
    if ($java) { $candidates += (Join-Path (Split-Path $java -Parent) "jarsigner.exe") }
    foreach ($root in @(
        "C:\Program Files\Java",
        "C:\Program Files\Android\Android Studio\jbr",
        (Join-Path $env:LOCALAPPDATA "Programs\Android Studio\jbr")
    )) {
        if (-not $root -or -not (Test-Path $root)) { continue }
        $candidates += (Join-Path $root "bin/jarsigner.exe")
        $candidates += @(Get-ChildItem $root -Directory -ErrorAction SilentlyContinue |
            Sort-Object Name -Descending |
            ForEach-Object { Join-Path $_.FullName "bin/jarsigner.exe" })
    }
    foreach ($candidate in $candidates) {
        if ($candidate -and (Test-Path $candidate)) { return $candidate }
    }
    return ""
}

$jarsigner = Find-Jarsigner

$failed = $false
function Fail([string]$Msg) {
    $script:failed = $true
    Write-Host "FAIL: $Msg" -ForegroundColor Red
}
function Pass([string]$Msg) {
    Write-Host "PASS: $Msg" -ForegroundColor Green
}
function Skip([string]$Msg) {
    # Omitted artifacts are reported, never silently dropped. -Strict fails.
    if ($Strict) { Fail "SKIPPED (strict): $Msg" }
    else { Write-Host "SKIPPED: $Msg" -ForegroundColor Yellow }
}

function Derive-SymbolsPath([string]$ArtifactPath) {
    # .../android/app/build/outputs/{apk,bundle}/release/<file> ->
    # .../android/app/build/outputs/native-debug-symbols/release/native-debug-symbols.zip
    $releaseDir = Split-Path $ArtifactPath -Parent          # .../outputs/<kind>/release
    $outputs = Split-Path (Split-Path $releaseDir -Parent) -Parent
    return (Join-Path $outputs "native-debug-symbols/release/native-debug-symbols.zip")
}

Write-Host "== Play Store release audit =="

if ($Apk) {
    if (-not (Test-Path $Apk)) {
        Fail "APK not found: $Apk"
    } else {
        Write-Host "--- aapt2 badging: $Apk"
        $badging = (& $aapt2 dump badging $Apk 2>$null) -join "`n"

        if ($badging -match "package: name='([^']+)' versionCode='(\d+)' versionName='([^']+)'") {
            Pass "package=$($Matches[1]) versionCode=$($Matches[2]) versionName=$($Matches[3])"
        } else {
            Fail "aapt2 badging has no package/versionCode/versionName line"
        }

        if ($badging -match "targetSdkVersion:'(\d+)'") {
            if ($Matches[1] -eq "36") { Pass "targetSdkVersion 36" }
            else { Fail "targetSdkVersion is $($Matches[1]), expected 36" }
        } else {
            Fail "aapt2 badging has no targetSdkVersion"
        }

        if ($badging -match "native-code: '([^']*arm64-v8a[^']*)'") {
            Pass "native-code includes arm64-v8a"
        } else {
            Fail "aapt2 badging has no arm64-v8a native-code entry"
        }

        Write-Host "--- apksigner verify"
        $signOut = & $apksigner verify --verbose --print-certs $Apk 2>&1 | Out-String
        if ($LASTEXITCODE -eq 0 -and $signOut -match "Verifies") {
            if ($signOut -match "CN=Android Debug") {
                Fail "APK is signed with Android Debug certificate (not upload-ready)"
            } else {
                Pass "apksigner verify (non-debug cert)"
            }
            if ($ExpectedCertSha256) {
                $want = ($ExpectedCertSha256 -replace ":", "").ToLowerInvariant()
                $certMatch = [regex]::Match($signOut, "SHA-256 digest:\s*([0-9a-fA-F:]+)")
                if (-not $certMatch.Success) {
                    Fail "could not extract APK signing certificate SHA-256"
                } else {
                    $got = ($certMatch.Groups[1].Value -replace ":", "").ToLowerInvariant()
                    if ($got -eq $want) { Pass "APK signing certificate SHA-256 matches expected" }
                    else { Fail "APK signing cert SHA-256 mismatch: got $got, expected $want" }
                }
            }
        }
        else { Fail "apksigner verify failed (exit $LASTEXITCODE)" }
    }
} else {
    Skip "APK checks (badging, apksigner) - no -Apk supplied"
}

if ($Aab) {
    if (-not (Test-Path $Aab)) {
        Fail "AAB not found: $Aab"
    } else {
        Write-Host "--- jarsigner verify: $Aab"
        if (-not $jarsigner) {
            Fail "jarsigner not found (set JAVA_HOME)"
        } else {
            $jarOut = & $jarsigner -verify -verbose -certs $Aab 2>&1 | Out-String
            $jarExit = $LASTEXITCODE
            if ($jarExit -eq 0 -and $jarOut -match "jar verified") {
                if ($jarOut -match "CN=Android Debug") {
                    Fail "AAB is signed with Android Debug certificate (not upload-ready)"
                } else {
                    Pass "jarsigner -verify (exit 0, jar verified, non-debug cert)"
                }
                if ($ExpectedCertSha256) {
                    $keytool = Join-Path (Split-Path $jarsigner -Parent) "keytool.exe"
                    if (-not (Test-Path $keytool)) {
                        $ktCmd = Get-Command keytool -ErrorAction SilentlyContinue
                        if ($ktCmd) { $keytool = $ktCmd.Source }
                    }
                    if (-not $keytool -or -not (Test-Path $keytool)) {
                        Fail "keytool not found to verify AAB certificate SHA-256"
                    } else {
                        $ktOut = & $keytool -printcert -jarfile $Aab 2>&1 | Out-String
                        $want = ($ExpectedCertSha256 -replace ":", "").ToLowerInvariant()
                        $certMatch = [regex]::Match($ktOut, "SHA256:\s*([0-9a-fA-F:]+)")
                        if ($LASTEXITCODE -ne 0 -or -not $certMatch.Success) {
                            Fail "could not extract AAB signing certificate SHA-256"
                        } else {
                            $got = ($certMatch.Groups[1].Value -replace ":", "").ToLowerInvariant()
                            if ($got -eq $want) { Pass "AAB signing certificate SHA-256 matches expected" }
                            else { Fail "AAB signing cert SHA-256 mismatch: got $got, expected $want" }
                        }
                    }
                }
            } else {
                Fail "jarsigner -verify failed (exit $jarExit)"
            }
        }
    }
} else {
    Skip "AAB signature check (jarsigner) - no -Aab supplied"
}

# Resolve symbols path (explicit wins, else derive from APK/AAB).
if (-not $Symbols) {
    if ($Apk) { $Symbols = Derive-SymbolsPath $Apk }
    elseif ($Aab) { $Symbols = Derive-SymbolsPath $Aab }
}

if ($Symbols) {
    Write-Host "--- native-debug-symbols: $Symbols"
    if (-not (Test-Path $Symbols)) {
        Fail "native-debug-symbols.zip not found (expected AGP path outputs/native-debug-symbols/release/)"
    } else {
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $zip = [System.IO.Compression.ZipFile]::OpenRead((Resolve-Path $Symbols).Path)
        try {
            $entries = @($zip.Entries | Where-Object { $_.FullName -match "^arm64-v8a/.*\.so" })
            $total = ($entries | Measure-Object Length -Sum).Sum
            if ($entries.Count -gt 0 -and $total -gt 0) {
                Pass "symbols zip has $($entries.Count) arm64-v8a entries ($total B)"
            } else {
                Fail "symbols zip has no non-empty arm64-v8a/*.so entries"
            }
        } finally {
            $zip.Dispose()
        }
    }
} else {
    Skip "native-debug-symbols check - no -Symbols and no artifact to derive it from"
}

Write-Host ""
if ($failed) {
    Write-Host "RESULT: FAIL" -ForegroundColor Red
    exit 1
}
Write-Host "RESULT: PASS" -ForegroundColor Green
exit 0
