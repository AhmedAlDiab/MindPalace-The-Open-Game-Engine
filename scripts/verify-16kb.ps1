# 16 KB page-size / packaging gate.
#
# Verifies, fail-closed:
#   * every inspected arm64-v8a ELF's LOAD segments report an Align that is a
#     power-of-two multiple of 0x4000, read from the Align column (a FileSiz of
#     0x4000 with Align 0x1000 is a failure, so substring matching is never
#     used);
#   * the `lib/arm64-v8a/*.so` entries inside an APK/AAB are aligned;
#   * the APK passes `zipalign -c -P 16 4`;
#   * the base arm64-v8a APK is under 5,000,000 B and 5.0 MiB.
#
# -Example is optional. Pass -Apk and/or -Aab to audit any project (including
# a fresh `mp new` scaffold) without the engine's example names. Use
# -SkipSizeGate for feature APKs whose size is expected to exceed the base
# ceiling, and -SoOnly to inspect a single shared object only.

param(
    [string]$Example = "",
    [string]$So = "",
    [string]$Apk = "",
    [string]$Aab = "",
    [switch]$SkipSizeGate,
    [switch]$SoOnly
)

$ErrorActionPreference = "Stop"

if ($SoOnly -and -not $So) {
    throw "-SoOnly requires -So <path>."
}

# Parse the LOAD segment's final whitespace-delimited field (the Align column).
# Any power-of-two multiple of 16 KB satisfies a 16 KB page size: linkers emit
# 0x10000 for large segments, and the Rust gate accepts the same superset.
function Test-16KbAligned([string]$line) {
    $fields = @($line.Trim() -split '\s+' | Where-Object { $_ -ne "" })
    if ($fields.Count -eq 0) { return $false }
    $align = $fields[$fields.Count - 1]
    if ($align -match '^0[xX]([0-9a-fA-F]+)$') {
        $value = [Convert]::ToInt64($matches[1], 16)
        return ($value -ge 0x4000 -and ($value % 0x4000) -eq 0 -and ($value -band ($value - 1)) -eq 0)
    }
    if ($align -match '^\d+$') {
        $value = [Int64]$align
        return ($value -ge 16384 -and ($value % 16384) -eq 0 -and ($value -band ($value - 1)) -eq 0)
    }
    return $false
}

$onWindows = ($env:OS -eq "Windows_NT") -or ($IsWindows -eq $true)
$onMac = ($IsMacOS -eq $true)
$hostTriple = if ($onWindows) { "windows-x86_64" } elseif ($onMac) { "darwin-x86_64" } else { "linux-x86_64" }
$exeSuffix = if ($onWindows) { ".exe" } else { "" }
$defaultSdk = if ($onWindows) { Join-Path $env:LOCALAPPDATA "Android/Sdk" } elseif ($onMac) { Join-Path $HOME "Library/Android/sdk" } else { Join-Path $HOME "Android/Sdk" }
$tempRoot = if ($env:TEMP) { $env:TEMP } else { [IO.Path]::GetTempPath() }

$repo = Split-Path -Parent $PSScriptRoot
$sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { $defaultSdk }
$ndk = if ($env:ANDROID_NDK_HOME) { $env:ANDROID_NDK_HOME } else { Join-Path $sdk "ndk/28.2.13676358" }
$readelf = Join-Path $ndk "toolchains/llvm/prebuilt/${hostTriple}/bin/llvm-readelf${exeSuffix}"

if (-not (Test-Path $readelf)) {
    throw "llvm-readelf not found at $readelf. Set ANDROID_NDK_HOME."
}

if (-not $Example -and -not $So -and -not $Apk -and -not $Aab) {
    throw "Pass -Example, -So, -Apk or -Aab. Refusing to audit nothing."
}

$failed = $false
function Fail([string]$Msg) {
    $script:failed = $true
    Write-Host "FAIL: $Msg" -ForegroundColor Red
}
function Pass([string]$Msg) {
    Write-Host "PASS: $Msg" -ForegroundColor Green
}

function Test-LoadSegments([string]$Path, [string]$Label) {
    $lines = & $readelf -lW $Path
    $loadLines = @($lines | Where-Object { $_ -match "^\s*LOAD" })
    if ($loadLines.Count -eq 0) {
        Fail "$Label has no LOAD segments"
        return
    }
    $bad = @($loadLines | Where-Object { -not (Test-16KbAligned $_) })
    Write-Host ("{0}: {1} LOAD segments, {2} misaligned" -f $Label, $loadLines.Count, $bad.Count)
    if ($bad.Count -gt 0) {
        foreach ($line in $bad) { Write-Host "  $($line.Trim())" -ForegroundColor DarkRed }
        Fail "$Label has misaligned LOAD segments"
    } else {
        Pass "$Label LOAD segments report Align >= 0x4000 (power-of-two multiple)"
    }
}

function Test-ArchivedLibrary($entry, [string]$kind, [string]$expectedPath = "") {
    $dir = Join-Path $tempRoot ("mp-${kind}-16kb-" + [Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Path $dir | Out-Null
    try {
        $out = Join-Path $dir ([IO.Path]::GetFileName($entry.FullName))
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $out)
        Test-LoadSegments $out "${kind}:$($entry.FullName)"
        if ($expectedPath) {
            if (-not (Test-Path -LiteralPath $expectedPath -PathType Leaf)) {
                Fail "Packaged native library has no matching generated variant output: $expectedPath"
            } else {
                # AGP packages `llvm-strip --strip-unneeded` output, so compare
                # against a stripped copy of the generated variant library.
                $strip = Join-Path (Split-Path -Parent $readelf) "llvm-strip${exeSuffix}"
                if (-not (Test-Path -LiteralPath $strip -PathType Leaf)) {
                    Fail "llvm-strip not found at $strip; cannot verify packaged native library freshness"
                } else {
                    $stripped = Join-Path $dir "stripped.so"
                    Copy-Item -LiteralPath $expectedPath -Destination $stripped
                    & $strip --strip-unneeded $stripped
                    if ($LASTEXITCODE -ne 0) {
                        Fail "llvm-strip failed for generated variant output $expectedPath"
                    } else {
                        $packagedHash = (Get-FileHash -LiteralPath $out -Algorithm SHA256).Hash
                        $generatedHash = (Get-FileHash -LiteralPath $stripped -Algorithm SHA256).Hash
                        if ($packagedHash -ne $generatedHash) {
                            Fail "Packaged $($entry.FullName) differs from stripped generated variant output $expectedPath"
                        } else {
                            Pass "Packaged $($entry.FullName) matches stripped generated variant output"
                        }
                    }
                }
            }
        }
    } finally {
        Remove-Item -LiteralPath $dir -Recurse -Force
    }
}

# --- 1. Shared objects on disk (Example layout or an explicit -So) -----------
# `-SoOnly` runs this section and nothing else: it is the single-`.so` gate.
if ($So -or $Example) {
    $soTargets = @()
    if ($So) {
        if (-not (Test-Path $So)) { throw "Shared object not found: $So" }
        $soTargets = @(Get-Item $So)
    } elseif ($Example) {
        $jniRoot = Join-Path $repo "examples/$Example/android/app/build/generated/mpJniLibs/release"
        $libName = "lib$Example.so"
        $soTargets = @(Get-ChildItem $jniRoot -Recurse -Filter $libName -ErrorAction SilentlyContinue |
            Sort-Object FullName)
        if ($soTargets.Count -eq 0) {
            Fail "No $libName found under $jniRoot. Run the release build first."
        }
    }

    foreach ($target in $soTargets) {
        $abi = Split-Path -Leaf (Split-Path -Parent $target.FullName)
        Write-Host "== 16 KB page alignment: $abi ($(Split-Path -Leaf $target.FullName)) =="
        Test-LoadSegments $target.FullName $abi
        Write-Host ("{0,-12} {1,10:n0} bytes  ({2:n2} MB)" -f $abi, $target.Length, ($target.Length / 1MB))
        Write-Host ""
    }
}

# --- 2. APK checks -----------------------------------------------------------
if (-not $SoOnly) {
    $apks = @()
    if ($Apk) {
        if (-not (Test-Path $Apk)) { throw "APK not found: $Apk" }
        $apks = @(Get-Item $Apk)
    } elseif ($Example) {
        $apkDir = Join-Path $repo "examples/$Example/android/app/build/outputs/apk/release"
        $apks = @(Get-ChildItem $apkDir -Filter *.apk -ErrorAction SilentlyContinue | Sort-Object Name)
        if ($apks.Count -eq 0) {
            Fail "No APK under $apkDir. Run the release build first (assembleRelease); -SoOnly inspects only a shared object and is not a substitute for an APK."
        }
    }

    if ($apks.Count -gt 0) {
        $buildTools = Get-ChildItem (Join-Path $sdk "build-tools") -Directory -ErrorAction SilentlyContinue |
            Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
        $zipalign = if ($buildTools) { Join-Path $buildTools.FullName "zipalign${exeSuffix}" } else { "" }
        if (-not $zipalign -or -not (Test-Path $zipalign)) {
            Fail "zipalign${exeSuffix} not found under ${sdk}/build-tools; cannot certify an APK without it."
            $zipalign = ""
        }

        Add-Type -AssemblyName System.IO.Compression.FileSystem

        foreach ($apkFile in $apks) {
            Write-Host "== APK: $($apkFile.Name) =="
            Write-Host ("{0,-45} {1,10:n0} bytes ({2} MB)" -f $apkFile.Name, $apkFile.Length, [math]::Round($apkFile.Length / 1MB, 3))

            # 2a. lib/arm64-v8a/*.so alignment, straight out of the archive.
            $archive = [System.IO.Compression.ZipFile]::OpenRead($apkFile.FullName)
            try {
                $soEntries = @($archive.Entries | Where-Object { $_.FullName -match "^(lib/)?arm64-v8a/.*\.so$" })
                if ($soEntries.Count -eq 0) {
                    $otherAbiEntries = @($archive.Entries | Where-Object { $_.FullName -match "^(lib/)?(x86_64|armeabi-v7a|x86)/.*\.so$" })
                    if ($apkFile.Name -match "arm64-v8a") {
                        Fail "$($apkFile.Name) is an arm64-v8a split with no arm64-v8a/*.so entries"
                    } elseif ($otherAbiEntries.Count -eq 0) {
                        Fail "$($apkFile.Name) contains no native ABI .so entries at all (refusing to skip alignment gate)"
                    } else {
                        Write-Host "INFO: no arm64-v8a libs in $($apkFile.Name) (non-arm64 split with $($otherAbiEntries.Count) other-ABI lib(s))"
                    }
                }
                foreach ($entry in $soEntries) {
                    $expected = ""
                    if ($Example) {
                        $parts = $entry.FullName -split "/"
                        if ($parts.Count -ge 3) {
                            $expected = Join-Path $jniRoot (Join-Path $parts[1] $parts[2])
                        }
                    }
                    Test-ArchivedLibrary $entry "apk" $expected
                }
            } finally {
                $archive.Dispose()
            }

            # 2b. Size ceiling (base arm64-v8a split only).
            if ($soEntries.Count -gt 0) {
                if ($SkipSizeGate) {
                    Write-Host "SKIPPED: size gate (-SkipSizeGate)" -ForegroundColor Yellow
                } else {
                    $decimalCeiling = 5000000
                    Write-Host ("threshold: < {0:n0} B (decimal)" -f $decimalCeiling)
                    if ($apkFile.Length -ge $decimalCeiling) {
                        Fail ("arm64-v8a APK is {0} B over the 5,000,000 B ceiling" -f ($apkFile.Length - $decimalCeiling))
                    } else {
                        Pass ("arm64-v8a is {0:n0} B under the 5,000,000 B decimal ceiling" -f ($decimalCeiling - $apkFile.Length))
                    }
                }
            } else {
                Write-Host "INFO: non-arm64 split reported; the size gate applies to arm64-v8a."
            }

            # 2c. Zip alignment.
            if ($zipalign) {
                Write-Host "== APK 16 KB zip alignment (zipalign -c -P 16 4) =="
                & $zipalign -c -P 16 4 $apkFile.FullName
                if ($LASTEXITCODE -ne 0) {
                    Fail "$($apkFile.Name) is not 16 KB zip-aligned"
                } else {
                    Pass "native libraries are 16 KB zip-aligned and uncompressed"
                }
            }
            Write-Host ""
        }
    }
}

# --- 3. AAB checks -----------------------------------------------------------
if ($Aab -and -not $SoOnly) {
    if (-not (Test-Path $Aab)) { throw "AAB not found: $Aab" }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    Write-Host "== AAB: $Aab =="
    $archive = [System.IO.Compression.ZipFile]::OpenRead((Resolve-Path $Aab).Path)
    try {
        $manifest = $archive.GetEntry("base/manifest/AndroidManifest.xml")
        if (-not $manifest) {
            Fail "base/manifest/AndroidManifest.xml missing from AAB"
        } else {
            Pass "base/manifest/AndroidManifest.xml present ($($manifest.Length) B)"
        }
        $soEntries = @($archive.Entries | Where-Object { $_.FullName -match "^base/lib/arm64-v8a/.*\.so$" })
        if ($soEntries.Count -eq 0) {
            Fail "no base/lib/arm64-v8a/*.so entries in AAB"
        }
        foreach ($entry in $soEntries) {
            $expected = ""
            if ($Example) {
                $parts = $entry.FullName -split "/"
                if ($parts.Count -ge 4) {
                    $generatedRoot = Join-Path $repo "examples/$Example/android/app/build/generated/mpJniLibs/release"
                    $expected = Join-Path $generatedRoot (Join-Path $parts[2] $parts[3])
                }
            }
            Test-ArchivedLibrary $entry "aab" $expected
        }
    } finally {
        $archive.Dispose()
    }
    Write-Host ""
}

if ($failed) {
    Write-Host "RESULT: FAIL" -ForegroundColor Red
    exit 1
}
Write-Host "RESULT: PASS" -ForegroundColor Green
exit 0
