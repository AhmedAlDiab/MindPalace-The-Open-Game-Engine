param(
    [string]$Serial = "",
    [int]$Cycles = 50,
    [int]$GapMs = 1500,
    [string]$Package = "com.mindpalace.m0",
    [string]$Apk = "",
    [switch]$SkipLaunch
)

$ErrorActionPreference = "Stop"

$adb = "adb"
if (-not (Get-Command adb -ErrorAction SilentlyContinue)) {
    $sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { Join-Path $env:LOCALAPPDATA "Android/Sdk" }
    $candidate = Join-Path $sdk "platform-tools/adb.exe"
    if (Test-Path $candidate) {
        $adb = $candidate
    } else {
        throw "adb not found on PATH and not under $sdk/platform-tools."
    }
}

function Invoke-Adb {
    if ($Serial) {
        & $adb -s $Serial @args
    } else {
        & $adb @args
    }
    if ($LASTEXITCODE -ne 0) {
        throw "adb failed with exit code $LASTEXITCODE"
    }
}

function Get-AppPid {
    # `pidof` exits 1 when nothing matches; that is a valid probe result.
    if ($Serial) {
        $out = & $adb -s $Serial shell pidof $Package 2>$null
    } else {
        $out = & $adb shell pidof $Package 2>$null
    }
    return (($out | Out-String).Trim())
}

Write-Host "== MindPalace M0 lock/unlock stress =="
Write-Host "cycles=$Cycles gap=${GapMs}ms package=$Package"

$devices = Invoke-Adb devices
$online = @($devices | Select-Object -Skip 1 | Where-Object { $_ -match "\sdevice$" })
if ($online.Count -eq 0) {
    throw "No adb device online. Start an emulator or attach a phone and retry."
}
Write-Host ($online -join [Environment]::NewLine)

if ($Apk) {
    Write-Host "Installing $Apk"
    Invoke-Adb install -r -d $Apk
}

Invoke-Adb shell input keyevent KEYCODE_WAKEUP | Out-Null
Invoke-Adb logcat -c
if (-not $SkipLaunch) {
    Invoke-Adb shell am force-stop $Package
    Invoke-Adb shell monkey -p $Package -c android.intent.category.LAUNCHER 1 | Out-Null
    Start-Sleep -Milliseconds 2000
}

$pidBefore = Get-AppPid
if (-not $pidBefore) {
    throw "$Package is not running; launch it once before running the stress loop."
}
Write-Host "baseline pid=$pidBefore"

$failures = 0
$started = Get-Date

for ($i = 1; $i -le $Cycles; $i++) {
    # Power toggles screen off -> on, which destroys and recreates the
    # GameActivity window surface without killing the process.
    Invoke-Adb shell input keyevent KEYCODE_POWER | Out-Null
    Start-Sleep -Milliseconds 700

    Invoke-Adb shell input keyevent KEYCODE_WAKEUP | Out-Null
    Start-Sleep -Milliseconds 300
    # Dismiss the keyguard. Menu is enough on an emulator; the swipe is a
    # best-effort fallback for devices with a secure lock screen disabled.
    Invoke-Adb shell input keyevent KEYCODE_MENU | Out-Null
    Invoke-Adb shell input swipe 540 1600 540 500 120 | Out-Null
    Start-Sleep -Milliseconds $GapMs

    $currentPid = Get-AppPid
    if (-not $currentPid) {
        $failures++
        Write-Host "cycle $i/$Cycles : PROCESS DIED" -ForegroundColor Red
        break
    }
    if (($i % 5) -eq 0 -or $i -eq $Cycles) {
        Write-Host ("cycle {0}/{1} : pid={2}" -f $i, $Cycles, $currentPid)
    }
}

$elapsed = (Get-Date) - $started
$pidAfter = Get-AppPid

Write-Host ""
Write-Host "== result =="
Write-Host ("cycles attempted : {0}" -f $Cycles)
Write-Host ("elapsed          : {0:n1}s" -f $elapsed.TotalSeconds)
Write-Host ("pid before/after : {0} / {1}" -f $pidBefore, $pidAfter)
Write-Host ("pid changed      : {0}" -f ($pidBefore -ne $pidAfter))
if ([string]::IsNullOrEmpty($pidAfter) -or $pidBefore -ne $pidAfter) {
    Write-Host ("PID mismatch across lock/unlock cycles: before={0} after={1}" -f $pidBefore, $pidAfter) -ForegroundColor Red
    $failures++
}

try {
    $crashes = @(Invoke-Adb logcat -d -b crash)
} catch {
    # Some devices do not expose a dedicated crash buffer to adb shell.
    # The regular AndroidRuntime log below is still required.
    Write-Warning "Crash buffer unavailable: $_. Checking the main log."
    $crashes = @()
}
$fatal = Invoke-Adb logcat -d -s AndroidRuntime:E MindPalace:V
if ($crashes -match "FATAL EXCEPTION" -or $fatal -match "FATAL EXCEPTION") {
    Write-Host "Crash detected in logcat:" -ForegroundColor Red
    Write-Host ($crashes + $fatal)
    $failures++
}

$mpLog = Invoke-Adb logcat -d -s MindPalace:V
$mpLogText = ($mpLog | Out-String)
if ($mpLogText -match "surface initialised") {
    Write-Host "PASS: surface initialised marker observed" -ForegroundColor Green
} else {
    Write-Host "FAIL: missing 'surface initialised' marker in MindPalace log" -ForegroundColor Red
    $failures++
}
if ($mpLogText -match "surface terminated; device retained") {
    Write-Host "PASS: surface terminated marker observed" -ForegroundColor Green
} else {
    Write-Host "FAIL: missing 'surface terminated; device retained' marker in MindPalace log" -ForegroundColor Red
    $failures++
}
if ($Package -eq "com.mindpalace.m0") {
    if ($mpLogText -match "m0 lifecycle: Resumed") {
        Write-Host "PASS: m0 lifecycle Resumed marker observed" -ForegroundColor Green
    } else {
        Write-Host "FAIL: missing 'm0 lifecycle: Resumed' marker in MindPalace log" -ForegroundColor Red
        $failures++
    }
    if ($mpLogText -match "m0 frame ") {
        Write-Host "PASS: m0 frame marker observed" -ForegroundColor Green
    } else {
        Write-Host "FAIL: missing 'm0 frame ' marker in MindPalace log" -ForegroundColor Red
        $failures++
    }
}

if ($failures -gt 0) {
    Write-Host "STRESS FAILED ($failures failure(s))" -ForegroundColor Red
    exit 1
}

Write-Host "STRESS PASSED: $Cycles lock/unlock cycles survived" -ForegroundColor Green
Write-Host "Log excerpt (MindPalace):"
$mpLog | Select-Object -Last 20
