# Feature-gating gate: proves that SDK classes and manifest entries are
# compiled out of the base APK and present only in their feature APK.
#
# DEX class descriptors are MUTF-8 (ASCII-compatible) strings inside
# classes*.dex; the binary AndroidManifest.xml string pool is UTF-16LE.
# Both encodings are scanned so the check needs no apkanalyzer.

param(
    [string]$Apk = "",
    # M8: scan an .aab instead of an .apk. Inside an .aab the DEX entries live
    # at base/dex/*.dex and the manifest is base/manifest/AndroidManifest.xml
    # in protobuf form (UTF-8 strings, not AXML/UTF-16LE).
    [string]$Aab = "",
    [ValidateSet("none", "admob", "levelplay", "billing", "playgames")]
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
    # every build with ads off. The dotted form is used because R8 rewrites
    # the UMP classes to short obfuscated names (no `com/google/android/ump`
    # descriptor survives in the release dex); the dotted dotted name
    # survives inside an enum-error message string.
    ump       = "com.google.android.ump.ConsentInformation"
}
# Manifest string-pool markers (permissions + meta-data/provider names).
# LevelPlay 9.x takes the app key in code, so the SDK's own manifest
# providers are the manifest-side marker.
$manifestMarkers = @{
    admob     = @("com.google.android.gms.ads.APPLICATION_ID")
    levelplay = @("com.ironsource.lifecycle.LevelPlayActivityLifecycleProvider", "com.ironsource.sdk.ApplicationKey")
    billing   = @("com.android.vending.BILLING")
    playgames = @("com.google.android.gms.games.APP_ID")
}

function Get-EntryBytes {
    param([System.IO.Compression.ZipArchive]$Archive, [string]$NamePattern)
    $bytes = [System.Collections.Generic.List[byte]]::new()
    foreach ($entry in $Archive.Entries) {
        if ($entry.FullName -match $NamePattern) {
            $stream = $entry.Open()
            try {
                $buffer = New-Object byte[] 65536
                while (($read = $stream.Read($buffer, 0, $buffer.Length)) -gt 0) {
                    for ($i = 0; $i -lt $read; $i++) { $bytes.Add($buffer[$i]) }
                }
            } finally {
                $stream.Dispose()
            }
        }
    }
    return $bytes.ToArray()
}

function Test-Marker {
    param([byte[]]$Haystack, [string]$Marker)
    $utf8 = [System.Text.Encoding]::UTF8.GetBytes($Marker)
    $utf16 = [System.Text.Encoding]::Unicode.GetBytes($Marker)
    foreach ($needle in @($utf8, $utf16)) {
        if ($needle.Length -gt $Haystack.Length) { continue }
        for ($i = 0; $i -le $Haystack.Length - $needle.Length; $i++) {
            $match = $true
            for ($j = 0; $j -lt $needle.Length; $j++) {
                if ($Haystack[$i + $j] -ne $needle[$j]) { $match = $false; break }
            }
            if ($match) { return $true }
        }
    }
    return $false
}

$archive = [System.IO.Compression.ZipFile]::OpenRead((Resolve-Path $Artifact).Path)
try {
    if ($Aab) {
        $dexBytes = Get-EntryBytes -Archive $archive -NamePattern "^base/dex/.*\.dex$"
        $manifestBytes = Get-EntryBytes -Archive $archive -NamePattern "^base/manifest/AndroidManifest\.xml$"
    } else {
        $dexBytes = Get-EntryBytes -Archive $archive -NamePattern "^classes.*\.dex$"
        $manifestBytes = Get-EntryBytes -Archive $archive -NamePattern "^AndroidManifest\.xml$"
    }
} finally {
    $archive.Dispose()
}

Write-Host "== feature gating: $Artifact (expect $Expect) =="
$failed = $false

$present = @{}
foreach ($key in $dexMarkers.Keys) {
    $present[$key] = (Test-Marker -Haystack $dexBytes -Marker $dexMarkers[$key])
    Write-Host ("dex     {0,-10} {1}" -f $key, $(if ($present[$key]) { "PRESENT" } else { "absent" }))
}
foreach ($key in $manifestMarkers.Keys) {
    $hit = $false
    foreach ($marker in $manifestMarkers[$key]) {
        if (Test-Marker -Haystack $manifestBytes -Marker $marker) { $hit = $true; break }
    }
    Write-Host ("manifest {0,-9} {1}" -f $key, $(if ($hit) { "PRESENT" } else { "absent" }))
    if ($hit) { $present[$key] = $true }
}

if ($Expect -eq "none") {
    foreach ($key in $present.Keys) {
        if ($present[$key]) {
            Write-Host "FAIL: base APK contains SDK marker for '$key'" -ForegroundColor Red
            $failed = $true
        }
    }
    if (-not $failed) {
        Write-Host "PASS: base APK contains no AdMob/LevelPlay/Billing/GPGS classes or manifest entries" -ForegroundColor Green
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
        # UMP is a companion of both ad features, not a feature of its own.
        $companion = $key -eq "ump" -and ($Expect -eq "admob" -or $Expect -eq "levelplay")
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
