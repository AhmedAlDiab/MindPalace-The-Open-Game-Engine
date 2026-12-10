param(
    [ValidateSet("m0_surface", "m2_arcade", "m4_hybrid_3d")]
    [string]$Example = "m0_surface",
    [string]$So = "",
    [string]$Apk = "",
    # M8: verify an .aab's base/lib/arm64-v8a/*.so LOAD alignment by
    # extracting them and running readelf, plus the protobuf manifest entry.
    # (AGP compresses .aab entries; bundletool aligns the generated APK, so
    # no compression/offset assertions are made on the bundle itself.)
    [string]$Aab = ""
)

$ErrorActionPreference = "Stop"

# Parse the LOAD segment's final whitespace-delimited field (the Align column).
# Substring matching is wrong: a segment can carry FileSiz 0x4000 yet have
# Align 0x1000.
function Test-16KbAligned([string]$line) {
    $fields = @($line.Trim() -split '\s+' | Where-Object { $_ -ne "" })
    if ($fields.Count -eq 0) { return $false }
    $align = $fields[$fields.Count - 1]
    if ($align -match '^0[xX]([0-9a-fA-F]+)$') {
        return ([Convert]::ToInt64($matches[1], 16) -eq 0x4000)
    }
    if ($align -match '^\d+$') {
        return ([Int64]$align -eq 16384)
    }
    return $false
}

$repo = Split-Path -Parent $PSScriptRoot
$sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { Join-Path $env:LOCALAPPDATA "Android/Sdk" }
$ndk = if ($env:ANDROID_NDK_HOME) { $env:ANDROID_NDK_HOME } else { Join-Path $sdk "ndk/28.2.13676358" }
$readelf = Join-Path $ndk "toolchains/llvm/prebuilt/windows-x86_64/bin/llvm-readelf.exe"

if (-not (Test-Path $readelf)) {
    throw "llvm-readelf not found at $readelf. Set ANDROID_NDK_HOME."
}

$jniRoot = Join-Path $repo "examples/$Example/android/app/src/main/jniLibs"
$libName = "lib$Example.so"
$targets = @()
if ($So) {
    if (-not (Test-Path $So)) { throw "Shared object not found: $So" }
    $targets = @(Get-Item $So)
} else {
    $targets = @(Get-ChildItem $jniRoot -Recurse -Filter $libName -ErrorAction SilentlyContinue |
        Sort-Object FullName)
}
if ($targets.Count -eq 0) {
    throw "No $libName found under $jniRoot. Run the release build first."
}

$apks = @()
if ($Apk) {
    if (-not (Test-Path $Apk)) { throw "APK not found: $Apk" }
    $apks = @(Get-Item $Apk)
} else {
    $apks = @(Get-ChildItem (Join-Path $repo "examples/$Example/android/app/build/outputs/apk/release") -Filter *.apk -ErrorAction SilentlyContinue |
        Sort-Object Name)
}

$failed = $false

foreach ($target in $targets) {
    $abi = Split-Path -Leaf (Split-Path -Parent $target.FullName)
    Write-Host "== 16 KB page alignment: $abi =="
    $lines = & $readelf -lW $target.FullName
    $loadLines = @($lines | Where-Object { $_ -match "^\s*LOAD" })
    if ($loadLines.Count -eq 0) {
        throw "No LOAD segments found in $($target.FullName)"
    }

    foreach ($line in $loadLines) {
        Write-Host $line.Trim()
        if (-not (Test-16KbAligned $line)) {
            Write-Host "FAIL: LOAD segment is not 16 KB aligned: $($line.Trim())" -ForegroundColor Red
            $failed = $true
        }
    }

    if (-not $failed) {
        Write-Host "PASS: all $($loadLines.Count) LOAD segments report Align 0x4000" -ForegroundColor Green
    }
    Write-Host ""
}

if ($failed) {
    exit 1
}

Write-Host "== native sizes =="
foreach ($target in $targets) {
    $abi = Split-Path -Leaf (Split-Path -Parent $target.FullName)
    Write-Host ("{0,-12} {1,10:n0} bytes  ({2:n2} MB)" -f $abi, $target.Length, ($target.Length / 1MB))
}
Write-Host ""

if ($apks.Count -gt 0) {
    $buildTools = Get-ChildItem (Join-Path $sdk "build-tools") -Directory |
        Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
    $zipalign = Join-Path $buildTools.FullName "zipalign.exe"

    foreach ($apkFile in $apks) {
        Write-Host "== APK: $($apkFile.Name) =="
        $mb = [math]::Round($apkFile.Length / 1MB, 3)
        Write-Host ("{0,-45} {1,10:n0} bytes ({2} MB)" -f $apkFile.Name, $apkFile.Length, $mb)

        # The arm64 phone split must clear both a strict decimal 5,000,000 B
        # limit and the traditional 5.0 MiB limit. zipalign runs below.
        if ($apkFile.Name -match "arm64-v8a") {
            $decimalCeiling = 5000000
            $mibCeiling = 5 * 1MB
            Write-Host ("thresholds: < {0:n0} B (decimal) and < {1:n0} B (5.0 MiB)" -f $decimalCeiling, $mibCeiling)
            if ($apkFile.Length -ge $decimalCeiling) {
                $over = $apkFile.Length - $decimalCeiling
                Write-Host "FAIL: arm64-v8a APK is $over B over the 5,000,000 B ceiling." -ForegroundColor Red
                $failed = $true
            } elseif ($apkFile.Length -ge $mibCeiling) {
                $over = $apkFile.Length - $mibCeiling
                Write-Host "FAIL: arm64-v8a APK is $over B over the 5.0 MiB ceiling." -ForegroundColor Red
                $failed = $true
            } else {
                Write-Host ("PASS: arm64-v8a is {0:n0} B under decimal and {1:n0} B under 5.0 MiB" -f ($decimalCeiling - $apkFile.Length), ($mibCeiling - $apkFile.Length)) -ForegroundColor Green
            }
        } else {
            Write-Host "INFO: x86_64 size reported; the 5 MB gate applies to arm64-v8a."
        }

        if (Test-Path $zipalign) {
            Write-Host "== APK 16 KB zip alignment (zipalign -c -P 16 4) =="
            & $zipalign -c -P 16 4 $apkFile.FullName
            if ($LASTEXITCODE -ne 0) {
                Write-Host "FAIL: APK is not 16 KB zip-aligned." -ForegroundColor Red
                $failed = $true
            } else {
                Write-Host "PASS: native libraries are 16 KB zip-aligned and uncompressed" -ForegroundColor Green
            }
        }
        Write-Host ""
    }
} else {
    Write-Host "No APK found; skipping APK size and zip alignment."
}

if ($Aab) {
    if (-not (Test-Path $Aab)) { throw "AAB not found: $Aab" }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    Write-Host "== AAB: $Aab =="
    $archive = [System.IO.Compression.ZipFile]::OpenRead((Resolve-Path $Aab).Path)
    try {
        $manifest = $archive.GetEntry("base/manifest/AndroidManifest.xml")
        if (-not $manifest) {
            Write-Host "FAIL: base/manifest/AndroidManifest.xml missing from AAB" -ForegroundColor Red
            $failed = $true
        } else {
            Write-Host "PASS: base/manifest/AndroidManifest.xml present ($($manifest.Length) B)"
        }
        $tmpDir = Join-Path $env:TEMP "mp-aab-16kb"
        New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null
        $soEntries = @($archive.Entries | Where-Object { $_.FullName -match "^base/lib/arm64-v8a/.*\.so$" })
        if ($soEntries.Count -eq 0) {
            Write-Host "FAIL: no base/lib/arm64-v8a/*.so entries in AAB" -ForegroundColor Red
            $failed = $true
        }
        foreach ($entry in $soEntries) {
            $out = Join-Path $tmpDir ([IO.Path]::GetFileName($entry.FullName))
            $stream = $entry.Open()
            $file = [IO.File]::Create($out)
            $stream.CopyTo($file)
            $file.Close(); $stream.Dispose()
            $lines = & $readelf -lW $out
            $loadLines = @($lines | Where-Object { $_ -match "^\s*LOAD" })
            $bad = @($loadLines | Where-Object { -not (Test-16KbAligned $_) })
            Write-Host ("{0}: {1} LOAD segments, {2} misaligned" -f $entry.Name, $loadLines.Count, $bad.Count)
            if ($bad.Count -gt 0 -or $loadLines.Count -eq 0) {
                $failed = $true
                Write-Host "FAIL: AAB $($entry.FullName) has misaligned LOAD segments" -ForegroundColor Red
            }
        }
        if (-not $failed) {
            Write-Host "PASS: AAB arm64-v8a LOAD segments are 16 KB aligned (0x4000)" -ForegroundColor Green
        }
    } finally {
        $archive.Dispose()
    }
    Write-Host ""
}

if ($failed) {
    exit 1
}

