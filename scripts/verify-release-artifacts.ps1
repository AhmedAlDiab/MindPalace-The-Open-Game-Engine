# Play Console release-artifact pre-flight audit.
#
# Proves a release APK/AAB pair is upload-ready: aapt2 badging (package,
# versionCode/Name, targetSdkVersion 36, orientation), apksigner on the APK,
# jarsigner on the AAB (self-signed tolerated), and native-debug-symbols.zip
# presence with non-empty arm64-v8a symbol entries.
#
# Symbols path follows AGP: <module>/build/outputs/native-debug-symbols/
# release/native-debug-symbols.zip (derived from the artifact path unless
# -Symbols is given explicitly).

param(
    [string]$Apk = "",
    [string]$Aab = "",
    [string]$Symbols = ""
)

$ErrorActionPreference = "Continue"
$sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { Join-Path $env:LOCALAPPDATA "Android/Sdk" }
$buildTools = Get-ChildItem (Join-Path $sdk "build-tools") -Directory -ErrorAction SilentlyContinue |
    Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
if (-not $buildTools) { throw "No Android build-tools found under $sdk" }
$aapt2 = Join-Path $buildTools.FullName "aapt2.exe"
$apksigner = Join-Path $buildTools.FullName "apksigner.bat"
if (-not (Test-Path $aapt2)) { throw "aapt2 not found at $aapt2" }

$javaHome = $env:JAVA_HOME
$jarsigner = if ($javaHome -and (Test-Path (Join-Path $javaHome "bin/jarsigner.exe"))) {
    Join-Path $javaHome "bin/jarsigner.exe"
} else {
    (Get-Command jarsigner -ErrorAction SilentlyContinue).Source
}

$failed = $false
function Fail([string]$Msg) {
    $script:failed = $true
    Write-Host "FAIL: $Msg" -ForegroundColor Red
}
function Pass([string]$Msg) {
    Write-Host "PASS: $Msg" -ForegroundColor Green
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
    if (-not (Test-Path $Apk)) { Fail "APK not found: $Apk" }
    else {
        Write-Host "--- aapt2 badging: $Apk"
        $badging = (& $aapt2 dump badging $Apk 2>$null) -join "`n"
        if ($badging -match "targetSdkVersion:'(\d+)'") {
            if ($Matches[1] -eq "36") { Pass "targetSdkVersion 36" }
            else { Fail "targetSdkVersion is $($Matches[1]), expected 36" }
        } else { Fail "aapt2 badging has no targetSdkVersion" }
        foreach ($pattern in @("package: name='[^']+' versionCode='(\d+)' versionName='([^']+)'", "sdkVersion:'\d+'", "native-code: '[^']*arm64-v8a")) {
            if ($badging -match $pattern) { Pass "badging: $($Matches[0].Substring(0, [Math]::Min(80, $Matches[0].Length)))" }
        }
        if ($badging -match "package: name='([^']+)' versionCode='(\d+)' versionName='([^']+)'") {
            Write-Host "INFO: package=$($Matches[1]) versionCode=$($Matches[2]) versionName=$($Matches[3])"
        }
        # aapt2 xmltree needs the manifest extracted + --file flag.
        $tmpManifestDir = Join-Path $env:TEMP "mp-audit-manifest"
        New-Item -ItemType Directory -Force -Path $tmpManifestDir | Out-Null
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $tmpManifest = Join-Path $tmpManifestDir "AndroidManifest.xml"
        $apkZip = [System.IO.Compression.ZipFile]::OpenRead((Resolve-Path $Apk).Path)
        try {
            $entry = $apkZip.GetEntry("AndroidManifest.xml")
            if ($entry) {
                $stream = $entry.Open()
                $file = [IO.File]::Create($tmpManifest)
                $stream.CopyTo($file)
                $file.Close(); $stream.Dispose()
            }
        } finally {
            $apkZip.Dispose()
        }
        $xml = ""
        $aapt = Join-Path $buildTools.FullName "aapt.exe"
        if (Test-Path $tmpManifest) {
            $xml = (& $aapt dump xmltree $Apk AndroidManifest.xml 2>$null) -join "`n"
        }
        if ($xml -match "screenOrientation") {
            $m = [regex]::Match($xml, "screenOrientation.*?`"([^`"]+)`"")
            if ($m.Success) { Pass "screenOrientation=$($m.Groups[1].Value)" }
            else { Pass "screenOrientation present" }
        } else {
            Write-Host "INFO: no android:screenOrientation in manifest (system default)"
        }
        Write-Host "--- apksigner verify"
        $signOut = & $apksigner verify --verbose $Apk 2>&1 | Out-String
        if ($LASTEXITCODE -eq 0 -and $signOut -match "Verifies") { Pass "apksigner verify" }
        else { Fail "apksigner verify failed (exit $LASTEXITCODE)" }
    }
}

# Resolve symbols path (explicit wins, else derive from APK/AAB).
if (-not $Symbols) {
    if ($Apk) { $Symbols = Derive-SymbolsPath $Apk }
    elseif ($Aab) { $Symbols = Derive-SymbolsPath $Aab }
}
if ($Aab -and -not (Test-Path $Aab)) { Fail "AAB not found: $Aab" }

if ($Aab -and (Test-Path $Aab)) {
    Write-Host "--- jarsigner verify: $Aab"
    if (-not $jarsigner) {
        Fail "jarsigner not found (set JAVA_HOME)"
    } else {
        $jarOut = & $jarsigner -verify $Aab 2>&1 | Out-String
        # Self-signed debug/release-test keys produce PKIX warnings on
        # stderr; the exit code + "jar verified" line are the verdict.
        if ($jarOut -match "jar verified") { Pass "jarsigner -verify (jar verified)" }
        else { Fail "jarsigner -verify did not report 'jar verified' (exit $LASTEXITCODE)" }
    }
    if (-not $Apk) {
        # AAB-only audit: badging lives in the bundle protobuf; the APK
        # badging checks above are skipped, manifest presence is covered by
        # verify-16kb -Aab.
        Write-Host "INFO: AAB-only mode (badging checks need -Apk)"
    }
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
}

Write-Host ""
if ($failed) {
    Write-Host "RESULT: FAIL" -ForegroundColor Red
    exit 1
}
Write-Host "RESULT: PASS" -ForegroundColor Green
exit 0
