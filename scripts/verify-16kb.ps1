param(
    [string]$So = "",
    [string]$Apk = ""
)

$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
$sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { Join-Path $env:LOCALAPPDATA "Android/Sdk" }
$ndk = if ($env:ANDROID_NDK_HOME) { $env:ANDROID_NDK_HOME } else { Join-Path $sdk "ndk/28.2.13676358" }
$readelf = Join-Path $ndk "toolchains/llvm/prebuilt/windows-x86_64/bin/llvm-readelf.exe"

if (-not (Test-Path $readelf)) {
    throw "llvm-readelf not found at $readelf. Set ANDROID_NDK_HOME."
}

$jniRoot = Join-Path $repo "examples/m0_surface/android/app/src/main/jniLibs"
$targets = @()
if ($So) {
    if (-not (Test-Path $So)) { throw "Shared object not found: $So" }
    $targets = @(Get-Item $So)
} else {
    $targets = @(Get-ChildItem $jniRoot -Recurse -Filter libm0_surface.so -ErrorAction SilentlyContinue |
        Sort-Object FullName)
}
if ($targets.Count -eq 0) {
    throw "No libm0_surface.so found under $jniRoot. Run the release build first."
}

$apks = @()
if ($Apk) {
    if (-not (Test-Path $Apk)) { throw "APK not found: $Apk" }
    $apks = @(Get-Item $Apk)
} else {
    $apks = @(Get-ChildItem (Join-Path $repo "examples/m0_surface/android/app/build/outputs/apk/release") -Filter *.apk -ErrorAction SilentlyContinue |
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
        if ($line -notmatch "0x4000") {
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

        if ($mb -ge 5.0) {
            Write-Host "FAIL: APK is not strictly under the 5 MB ceiling." -ForegroundColor Red
            $failed = $true
        } else {
            Write-Host "PASS: under the 5 MB ceiling" -ForegroundColor Green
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

if ($failed) {
    exit 1
}

