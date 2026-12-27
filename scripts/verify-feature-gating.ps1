# Feature-gating gate: proves that SDK classes and manifest entries are
# compiled out of the base APK and present only in their feature APK.
#
# DEX class descriptors are MUTF-8 (ASCII-compatible) strings inside
# classes*.dex; the binary AndroidManifest.xml string pool is UTF-16LE. Both
# encodings are scanned so the check needs no apkanalyzer.
#
# Fail-closed: an archive with no DEX or no manifest bytes is an error, never a
# vacuous pass for -Expect none. Scanning uses whole-buffer .NET string search
# (latin1 byte-preserving + UTF-16), so multi-MB DEX files finish in
# milliseconds instead of byte-by-byte loops.

param(
    [string]$Apk = "",
    # Scan an .aab instead of an .apk. Inside an .aab the DEX entries live at
    # base/dex/*.dex and the manifest is base/manifest/AndroidManifest.xml in
    # protobuf form (UTF-8 strings, not AXML/UTF-16LE).
    [string]$Aab = "",
    [ValidateSet("none", "admob", "levelplay", "billing", "playgames", "scripting")]
    [string]$Expect = "none"
)

if (($Apk -ne "") -eq ($Aab -ne "")) {
    throw "Pass exactly one of -Apk or -Aab."
}

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.IO.Compression.FileSystem

$Artifact = if ($Aab) { $Aab } else { $Apk }
if (-not (Test-Path $Artifact)) {
    throw "Artifact not found: $Artifact"
}

# SDK DEX markers (slash-separated class descriptors as stored in the dex).
# NOTE: LevelPlay 9.x bundles mediation adapters that *reference* public AdMob
# classes, so the AdMob marker must be an internal-only package that exists in
# play-services-ads but never in mediation-sdk's adapter references.
# LevelPlay 9.x (com.unity3d.ads-mediation:mediation-sdk) exposes the public
# API under com/unity3d/mediation and still bundles com/ironsource/* classes;
# com/unity3d/mediation is the marker unique to the Unity-published SDK.
$dexMarkers = @{
    admob     = "com/google/android/gms/ads/internal"
    levelplay = "com/unity3d/mediation"
    billing   = "com/android/billingclient"
    playgames = "com/google/android/gms/games"
    # User Messaging Platform ships with both ad features and is absent from
    # every build with ads off. Debug dex retains its class descriptor; R8
    # rewrites release classes, but the dotted type name survives in an
    # enum-error message string. Check both representations.
    ump       = @("com/google/android/ump/ConsentInformation", "com.google.android.ump.ConsentInformation")
}
# Manifest string-pool markers (permissions + meta-data/provider names).
# LevelPlay 9.x takes the app key in code, so the SDK's own manifest
# providers are the manifest-side marker.
$manifestMarkers = @{
    admob     = @("com.google.android.gms.ads.APPLICATION_ID")
    levelplay = @("com.ironsource.lifecycle.LevelPlayActivityProvider", "com.ironsource.lifecycle.LevelPlayActivityLifecycleProvider", "com.ironsource.sdk.ApplicationKey")
    billing   = @("com.android.vending.BILLING")
    playgames = @("com.google.android.gms.games.APP_ID")
}

# Read every matching entry into one buffer and expose it as latin1 (bytes are
# preserved 1:1, so UTF-8/ASCII markers match) plus an optional UTF-16 view.
function Get-EntryHaystack {
    param(
        [System.IO.Compression.ZipArchive]$Archive,
        [string]$NamePattern,
        [switch]$NeedUtf16
    )

    $ms = [System.IO.MemoryStream]::new()
    try {
        foreach ($entry in $Archive.Entries) {
            if ($entry.FullName -match $NamePattern) {
                $stream = $entry.Open()
                try { $stream.CopyTo($ms) } finally { $stream.Dispose() }
            }
        }
        $bytes = $ms.ToArray()
    } finally {
        $ms.Dispose()
    }

    $latin1 = if ($bytes.Length -gt 0) {
        [System.Text.Encoding]::GetEncoding(28591).GetString($bytes)
    } else { "" }

    $utf16 = ""
    if ($NeedUtf16 -and $bytes.Length -ge 2) {
        $even = if ($bytes.Length % 2 -eq 0) { $bytes } else { $bytes[0..($bytes.Length - 2)] }
        $utf16 = [System.Text.Encoding]::Unicode.GetString($even)
    }

    return [pscustomobject]@{
        Length = $bytes.Length
        Latin1 = $latin1
        Utf16  = $utf16
    }
}

function Test-Marker {
    param([pscustomobject]$Haystack, [string]$Marker)
    if ($Haystack.Latin1 -and $Haystack.Latin1.Contains($Marker)) { return $true }
    if ($Haystack.Utf16 -and $Haystack.Utf16.Contains($Marker)) { return $true }
    return $false
}

$archive = [System.IO.Compression.ZipFile]::OpenRead((Resolve-Path $Artifact).Path)
try {
    if ($Aab) {
        $dex = Get-EntryHaystack -Archive $archive -NamePattern "^base/dex/.*\.dex$"
        $manifest = Get-EntryHaystack -Archive $archive -NamePattern "^base/manifest/AndroidManifest\.xml$" -NeedUtf16
        $native = Get-EntryHaystack -Archive $archive -NamePattern "^base/lib/.*/.*\.so$"
    } else {
        $dex = Get-EntryHaystack -Archive $archive -NamePattern "^classes.*\.dex$"
        $manifest = Get-EntryHaystack -Archive $archive -NamePattern "^AndroidManifest\.xml$" -NeedUtf16
        $native = Get-EntryHaystack -Archive $archive -NamePattern "^lib/.*/.*\.so$"
    }
} finally {
    $archive.Dispose()
}

Write-Host "== feature gating: $Artifact (expect $Expect) =="
Write-Host ("scanned dex {0:N0} B, manifest {1:N0} B" -f $dex.Length, $manifest.Length)

# Fail closed: scanning nothing must never look like "no SDK classes present".
if ($dex.Length -eq 0) {
    Write-Host "FAIL: no classes*.dex entries found in $Artifact (is this an APK/AAB?)" -ForegroundColor Red
    Write-Host "RESULT: FAIL" -ForegroundColor Red
    exit 1
}
if ($manifest.Length -eq 0) {
    Write-Host "FAIL: no AndroidManifest.xml found in $Artifact (is this an APK/AAB?)" -ForegroundColor Red
    Write-Host "RESULT: FAIL" -ForegroundColor Red
    exit 1
}

$failed = $false
$present = @{}
foreach ($key in $dexMarkers.Keys) {
    $present[$key] = $false
    foreach ($marker in @($dexMarkers[$key])) {
        if (Test-Marker -Haystack $dex -Marker $marker) {
            $present[$key] = $true
            break
        }
    }
    Write-Host ("dex      {0,-9} {1}" -f $key, $(if ($present[$key]) { "PRESENT" } else { "absent" }))
}
foreach ($key in $manifestMarkers.Keys) {
    $hit = $false
    foreach ($marker in $manifestMarkers[$key]) {
        if (Test-Marker -Haystack $manifest -Marker $marker) { $hit = $true; break }
    }
    Write-Host ("manifest {0,-9} {1}" -f $key, $(if ($hit) { "PRESENT" } else { "absent" }))
    if ($hit) { $present[$key] = $true }
}

$scriptingHit = $false
foreach ($marker in @("luau_", "mlua_", "lua_newstate")) {
    if (Test-Marker -Haystack $native -Marker $marker) {
        $scriptingHit = $true
        break
    }
}
Write-Host ("native   {0,-9} {1}" -f "scripting", $(if ($scriptingHit) { "PRESENT" } else { "absent" }))
$present["scripting"] = $scriptingHit

if ($Expect -eq "none") {
    foreach ($key in $present.Keys) {
        if ($present[$key]) {
            Write-Host "FAIL: base APK contains SDK marker for '$key'" -ForegroundColor Red
            $failed = $true
        }
    }
    if (-not $failed) {
        Write-Host "PASS: base APK contains no AdMob/LevelPlay/Billing/GPGS/Luau markers or manifest entries" -ForegroundColor Green
    }
} else {
    if ($Expect -eq "admob" -or $Expect -eq "levelplay") {
        if (-not $present["ump"]) {
            Write-Host "FAIL: expected UMP marker is absent from the '$Expect' APK" -ForegroundColor Red
            $failed = $true
        }
    }
    if (-not $present[$Expect]) {
        Write-Host "FAIL: expected SDK marker for '$Expect' is absent" -ForegroundColor Red
        $failed = $true
    }
    foreach ($key in $present.Keys) {
        # UMP is a companion of both ad features, and scripting is orthogonal to SDK gates.
        $companion = ($key -eq "ump" -and ($Expect -eq "admob" -or $Expect -eq "levelplay")) -or $key -eq "scripting"
        if ($key -ne $Expect -and -not $companion -and $present[$key]) {
            Write-Host "FAIL: '$Expect' APK also contains SDK marker for '$key'" -ForegroundColor Red
            $failed = $true
        }
    }
    if (-not $failed) {
        Write-Host "PASS: only '$Expect' SDK marker is present" -ForegroundColor Green
    }
}

if ($failed) {
    Write-Host "RESULT: FAIL" -ForegroundColor Red
    exit 1
}
Write-Host "RESULT: PASS" -ForegroundColor Green
exit 0
