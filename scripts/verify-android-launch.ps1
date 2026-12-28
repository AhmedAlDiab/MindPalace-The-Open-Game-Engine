# Launch-gate for the Android example on an emulator or connected device.
#
# Installs a split APK, starts MainActivity, waits, then proves:
#   * the process is still alive (no asset/JNI/AAudio abort),
#   * logcat contains no fatal runtime/panic signature,
#   * the activity is resumed,
#   * the screenshot has real gameplay pixels and the ship is visible,
#   * an injected swipe moves the ship's warm engine pixels horizontally.
#
# The x86_64 split is used for the API 36.1 AVD; the arm64 split is used for a
# physical phone. Pass -Serial when more than one device is attached.

param(
    [Parameter(Mandatory = $true)]
    [string]$Apk,
    [string]$Serial = "",
    [string]$Package = "com.mindpalace.m2",
    [string]$Activity = ".MainActivity",
    [int]$WaitSeconds = 8,
    [double]$MinShipShift = 80.0,
    # M3: also prove the JNI bridge installed and a tap produced a haptic
    # dispatch through EngineShim.dispatch -> performHapticFeedback.
    [switch]$ExpectBridge,
    # M4: 3D-only app without gameplay input. Keeps the screenshot non-blank and
    # logcat fatal/JNI checks; skips only the ship-pixel and swipe assertions.
    [switch]$NoInput,
    # M6: press Back and prove the app reported it without dying.
    [switch]$TestBack,
    # M6: require the encrypted-storage probe line from the app log.
    [switch]$StorageProbe,
    [string]$CaptureDir = (Join-Path ([IO.Path]::GetTempPath()) "mindpalace-verify")
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing

$sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { Join-Path $env:LOCALAPPDATA "Android/Sdk" }
$adb = Join-Path $sdk "platform-tools/adb.exe"
if (-not (Test-Path $adb)) {
    $command = Get-Command adb -ErrorAction SilentlyContinue
    if ($command) {
        $adb = $command.Source
    }
}
if (-not $adb -or -not (Test-Path $adb)) {
    throw "adb not found. Set ANDROID_HOME or add platform-tools to PATH."
}
if (-not (Test-Path $Apk)) {
    throw "APK not found: $Apk"
}

if (-not $Serial) {
    $previousEap = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    $serials = @(& $adb devices 2>$null | Where-Object { $_ -match "^\S+\s+device$" } | ForEach-Object { ($_ -split "\s+")[0] })
    if ($serials.Count -eq 0) {
        # No USB device: boot the first AVD instead of skipping on-device
        # verification. Resolve emulator.exe next to adb's SDK.
        $emulator = Join-Path $sdk "emulator/emulator.exe"
        if (-not (Test-Path $emulator)) {
            $command = Get-Command emulator -ErrorAction SilentlyContinue
            if ($command) { $emulator = $command.Source }
        }
        $avds = @()
        if ($emulator -and (Test-Path $emulator)) {
            $avds = @(& $emulator -list-avds 2>$null | Where-Object { $_ -match "\S" } | ForEach-Object { $_.Trim() })
        }
        if ($avds.Count -gt 0) {
            $avdName = $avds[0]
            Write-Host "No device attached; booting AVD '$avdName' ..."
            Start-Process -FilePath $emulator -ArgumentList @("-avd", $avdName, "-no-window", "-no-audio") | Out-Null
            & $adb wait-for-device 2>$null | Out-Null
            $booted = $false
            for ($attempt = 0; $attempt -lt 60; $attempt++) {
                Start-Sleep -Seconds 3
                $bootState = (& $adb shell getprop sys.boot_completed 2>$null | Out-String).Trim()
                if ($bootState -eq "1") { $booted = $true; break }
            }
            if (-not $booted) {
                $ErrorActionPreference = $previousEap
                throw "AVD '$avdName' did not finish booting within 180s."
            }
            Write-Host "AVD '$avdName' booted."
            Start-Sleep -Seconds 2
            $serials = @(& $adb devices 2>$null | Where-Object { $_ -match "^\S+\s+device$" } | ForEach-Object { ($_ -split "\s+")[0] })
        }
    }
    $ErrorActionPreference = $previousEap
    if ($serials.Count -ne 1) {
        throw "Expected exactly one attached device, found $($serials.Count). Pass -Serial explicitly (no device attached and no bootable AVD found)."
    }
    $Serial = $serials[0]
}

function Invoke-Adb {
    # `adb pull`/`install` report progress on stderr; with
    # $ErrorActionPreference = "Stop" that would abort the gate. Capture both
    # streams as plain strings and rely on the exit code instead.
    $previous = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    $output = @(& $adb -s $Serial @args 2>&1 | ForEach-Object { "$_" })
    $code = $LASTEXITCODE
    $ErrorActionPreference = $previous
    if ($code -ne 0) {
        throw "adb $($args -join ' ') failed ($code): $($output -join ' ')"
    }
    return $output
}

function Save-Screenshot {
    param([string]$Path)
    $remote = "/data/local/tmp/mp-launch-$([Guid]::NewGuid().ToString('N')).png"
    try {
        Invoke-Adb shell screencap -p $remote | Out-Null
        Invoke-Adb pull $remote $Path | Out-Null
    } finally {
        Invoke-Adb shell rm -f $remote | Out-Null
    }
}

function Restore-GlobalSetting([string]$name, [string]$previous) {
    if ($previous -eq "null") {
        Invoke-Adb shell settings delete global $name | Out-Null
    } else {
        Invoke-Adb shell settings put global $name $previous | Out-Null
    }
}

function Read-Screencap {
    param([string]$Path)
    $bitmap = [System.Drawing.Bitmap]::FromFile($Path)
    try {
        $width = $bitmap.Width
        $height = $bitmap.Height
        $rect = New-Object System.Drawing.Rectangle 0, 0, $width, $height
        $data = $bitmap.LockBits(
            $rect,
            [System.Drawing.Imaging.ImageLockMode]::ReadOnly,
            [System.Drawing.Imaging.PixelFormat]::Format32bppArgb
        )
        try {
            $bytes = New-Object byte[] ($data.Stride * $height)
            [System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $bytes, 0, $bytes.Length)
        } finally {
            $bitmap.UnlockBits($data)
        }
    } finally {
        $bitmap.Dispose()
    }

    $backgroundIndex = $data.Stride * 0 + 0
    $bgB = $bytes[$backgroundIndex]
    $bgG = $bytes[$backgroundIndex + 1]
    $bgR = $bytes[$backgroundIndex + 2]
    $palette = New-Object 'System.Collections.Generic.HashSet[int]'
    $nonBackground = 0
    $engineCount = 0
    $engineX = 0.0
    $engineY = 0.0
    $lowerThird = [int]($height * 2 / 3)

    for ($y = 0; $y -lt $height; $y += 2) {
        $row = $y * $data.Stride
        for ($x = 0; $x -lt $width; $x += 2) {
            $i = $row + $x * 4
            $b = $bytes[$i]
            $g = $bytes[$i + 1]
            $r = $bytes[$i + 2]
            $dr = [int]$r - [int]$bgR
            $dg = [int]$g - [int]$bgG
            $db = [int]$b - [int]$bgB
            if (($dr * $dr + $dg * $dg + $db * $db) -gt 900) {
                $nonBackground++
                [void]$palette.Add(($r -shl 16) -bor ($g -shl 8) -bor $b)
            }
            if ($y -ge $lowerThird -and $r -gt 200 -and $g -lt 130 -and $b -lt 120) {
                $engineCount++
                $engineX += $x
                $engineY += $y
            }
        }
    }

    $centroid = if ($engineCount -gt 0) {
        [pscustomobject]@{ X = $engineX / $engineCount; Y = $engineY / $engineCount }
    } else {
        $null
    }
    return [pscustomobject]@{
        Width = $width
        Height = $height
        NonBackground = $nonBackground
        DistinctColours = $palette.Count
        EngineCount = $engineCount
        Engine = $centroid
    }
}

New-Item -ItemType Directory -Force -Path $CaptureDir | Out-Null
$stamp = [Guid]::NewGuid().ToString("N")
$beforePath = Join-Path $CaptureDir "android-launch-$stamp-before.png"
$afterPath = Join-Path $CaptureDir "android-launch-$stamp-after.png"
$failed = $false

Write-Host "== Android launch gate ==" 
Write-Host "serial  $Serial"
Write-Host "apk     $Apk"
# A sleeping/locked phone stops the window and swallows input; wake it first.
Invoke-Adb shell input keyevent 224 | Out-Null
Invoke-Adb shell wm dismiss-keyguard | Out-Null
Invoke-Adb install -r -d $Apk | Out-Null
# A headless SwiftShader AVD can raise a "System UI isn't responding" dialog
# that dims the app and hides ship colours. Suppress those system dialogs so
# screenshots reflect the game surface.
$oldDialogs = (Invoke-Adb shell settings get global hide_error_dialogs | Out-String).Trim()
$oldAnr = (Invoke-Adb shell settings get global anr_show_background | Out-String).Trim()
try {
    Invoke-Adb shell settings put global hide_error_dialogs 1 | Out-Null
    Invoke-Adb shell settings put global anr_show_background 0 | Out-Null
    Invoke-Adb shell am broadcast -a android.intent.action.CLOSE_SYSTEM_DIALOGS | Out-Null
    Invoke-Adb logcat -c | Out-Null
    Invoke-Adb shell am force-stop $Package | Out-Null
    $start = Invoke-Adb shell am start -W -n "$Package/$Activity"
    Write-Host ($start | Out-String).Trim()
    Start-Sleep -Seconds $WaitSeconds

    $gamePid = (Invoke-Adb shell pidof $Package | Out-String).Trim()
    if (-not $gamePid) {
        Write-Host "FAIL: process died after launch." -ForegroundColor Red
        $failed = $true
    } else {
        Write-Host "PASS: process alive (pid $gamePid)" -ForegroundColor Green
    }

    # Only this app's records matter: system/OS noise must never fail the gate.
    if (-not $gamePid) {
        $log = (Invoke-Adb logcat -d -v brief | Out-String)
    } else {
        $log = (Invoke-Adb logcat -d -v brief "--pid=$gamePid" | Out-String)
    }
    $fatalPatterns = @(
        "FATAL EXCEPTION",
        "AndroidRuntime",
        "Abort message",
        "Fatal signal",
        "SIGSEGV",
        "Rust panic",
        "panicked at"
    )
    $fatalHits = @($fatalPatterns | Where-Object { $log -match [regex]::Escape($_) })
    if ($fatalHits.Count -gt 0) {
        Write-Host "FAIL: fatal logcat signatures: $($fatalHits -join ', ')" -ForegroundColor Red
        $failed = $true
    } else {
        Write-Host "PASS: no fatal logcat signatures" -ForegroundColor Green
    }

    # Android 14+/One UI name the record differently depending on the build:
    # topResumedActivity=, mResumedActivity:, ResumedActivity:, or only mCurrentFocus.
    $activities = (Invoke-Adb shell dumpsys activity activities | Out-String)
    $windowDump = (Invoke-Adb shell dumpsys window | Out-String)
    $escaped = [regex]::Escape($Package)
    $resumedPatterns = @(
        "topResumedActivity=.*$escaped",
        "mResumedActivity:.*$escaped",
        "ResumedActivity:.*$escaped",
        "ResumedActivity.*$escaped"
    )
    $isResumed = @($resumedPatterns | Where-Object { $activities -match $_ }).Count -gt 0
    if (-not $isResumed -and $windowDump -match "mCurrentFocus=.*$escaped") {
        $isResumed = $true
    }
    if ($isResumed) {
        Write-Host "PASS: $Package is resumed" -ForegroundColor Green
    } else {
        Write-Host "FAIL: $Package is not the resumed activity." -ForegroundColor Red
        $failed = $true
    }

    Save-Screenshot -Path $beforePath
    $before = Read-Screencap -Path $beforePath
    Write-Host ("screen {0}x{1}; non-background {2}; colours {3}; engine pixels {4}" -f `
        $before.Width, $before.Height, $before.NonBackground, $before.DistinctColours, $before.EngineCount)
    if ($before.NonBackground -lt 3000 -or $before.DistinctColours -lt 8) {
        Write-Host "FAIL: screenshot looks blank." -ForegroundColor Red
        $failed = $true
    } elseif ($NoInput) {
        Write-Host "PASS: screenshot is non-blank (-NoInput: ship check skipped)" -ForegroundColor Green
    } elseif (-not $before.Engine) {
        Write-Host "FAIL: ship engine pixels not found in the lower third." -ForegroundColor Red
        $failed = $true
    } else {
        Write-Host "PASS: gameplay visible and ship detected" -ForegroundColor Green
    }

    $sizeText = (& $adb -s $Serial shell wm size | Out-String)
    if ($NoInput) {
        Write-Host "SKIP: swipe assertion (-NoInput)"
    } elseif ($sizeText -match "(\d+)x(\d+)") {
        $screenWidth = [int]$Matches[1]
        $screenHeight = [int]$Matches[2]
        $x1 = [int]($screenWidth * 0.50)
        $y1 = [int]($screenHeight * 0.83)
        $x2 = [int]($screenWidth * 0.76)
        $y2 = [int]($screenHeight * 0.79)
        Invoke-Adb shell input swipe $x1 $y1 $x2 $y2 300 | Out-Null
        Start-Sleep -Seconds 1
        Save-Screenshot -Path $afterPath
        $after = Read-Screencap -Path $afterPath
        if (-not $before.Engine -or -not $after.Engine) {
            Write-Host "FAIL: cannot compare ship position." -ForegroundColor Red
            $failed = $true
        } else {
            $shift = ([math]::Abs($after.Engine.X - $before.Engine.X)) * 1080.0 / $before.Width
            Write-Host ("ship centroid {0:n1} -> {1:n1} px (canvas shift {2:n1})" -f `
                $before.Engine.X, $after.Engine.X, $shift)
            if ($shift -lt $MinShipShift) {
                Write-Host "FAIL: swipe did not move the ship far enough." -ForegroundColor Red
                $failed = $true
            } else {
                Write-Host "PASS: swipe moved the ship" -ForegroundColor Green
            }
        }
    } else {
        Write-Host "FAIL: could not parse 'wm size'." -ForegroundColor Red
        $failed = $true
    }

    if ($ExpectBridge) {
        # The swipe above already generated touch-down events; give the haptic
        # dispatch a moment, then inspect the full log since launch.
        Start-Sleep -Seconds 1
        if (-not $gamePid) {
            $bridgeLog = (Invoke-Adb logcat -d -v brief | Out-String)
        } else {
            $bridgeLog = (Invoke-Adb logcat -d -v brief "--pid=$gamePid" | Out-String)
        }
        if ($bridgeLog -match "EngineShim bridge installed") {
            Write-Host "PASS: JNI bridge installed (dispatch + nativeOnEvent cached)" -ForegroundColor Green
        } else {
            Write-Host "FAIL: no 'EngineShim bridge installed' in logcat" -ForegroundColor Red
            $failed = $true
        }
        if ($bridgeLog -match "haptic kind=") {
            Write-Host "PASS: EngineShim.dispatch haptic observed after touch" -ForegroundColor Green
        } else {
            Write-Host "FAIL: no haptic dispatch observed after touch input" -ForegroundColor Red
            $failed = $true
        }
        $jniErrors = @($bridgeLog -split "`n" | Select-String -Pattern "UnsatisfiedLinkError", "JNI DETECTED ERROR", "JNI ERROR", "register_native_methods.*failed")
        if ($jniErrors.Count -gt 0) {
            Write-Host "FAIL: JNI errors in logcat:" -ForegroundColor Red
            $jniErrors | Select-Object -First 5 | ForEach-Object { Write-Host "  $($_.Line)" }
            $failed = $true
        } else {
            Write-Host "PASS: no UnsatisfiedLinkError / JNI DETECTED ERROR signatures" -ForegroundColor Green
        }
    }

    if ($StorageProbe) {
        if (-not $gamePid) {
            Write-Host "FAIL: storage probe needs a live process." -ForegroundColor Red
            $failed = $true
        } else {
            $probeLog = (Invoke-Adb logcat -d -v brief "--pid=$gamePid" | Out-String)
            if ($probeLog -match "storage probe ok") {
                Write-Host "PASS: storage probe ok (encrypted storage round-tripped)" -ForegroundColor Green
            } else {
                Write-Host "FAIL: no 'storage probe ok' in the app log" -ForegroundColor Red
                $failed = $true
            }
        }
    }

    if ($TestBack) {
        # Back must reach Rust, the process must survive, and the task must leave
        # the foreground. The app is relaunched afterwards so the device is usable.
        if (-not $gamePid) {
            Write-Host "FAIL: Back test needs a live process." -ForegroundColor Red
            $failed = $true
        } else {
            $backBefore = $gamePid
            Invoke-Adb shell input keyevent 4 | Out-Null
            Start-Sleep -Seconds 1
            $backPid = (Invoke-Adb shell pidof $Package | Out-String).Trim()
            $backLog = (Invoke-Adb logcat -d -v brief "--pid=$backBefore" | Out-String)
            if ($backLog -match "back press") {
                Write-Host "PASS: back press reached the engine" -ForegroundColor Green
            } else {
                Write-Host "FAIL: engine never logged 'back press'" -ForegroundColor Red
                $failed = $true
            }
            if ($backPid -eq $backBefore) {
                Write-Host "PASS: process survived Back (backgrounded, not killed)" -ForegroundColor Green
            } else {
                Write-Host "FAIL: process died or restarted on Back (pid '$backBefore' -> '$backPid')" -ForegroundColor Red
                $failed = $true
            }
            $backActivities = (Invoke-Adb shell dumpsys activity activities | Out-String)
            $backWindow = (Invoke-Adb shell dumpsys window | Out-String)
            $escapedPkg = [regex]::Escape($Package)
            $stillForeground = @($resumedPatterns | Where-Object { $backActivities -match $_ }).Count -gt 0 -or
                ($backWindow -match "mCurrentFocus=.*$escapedPkg")
            if (-not $stillForeground) {
                Write-Host "PASS: $Package left foreground after Back" -ForegroundColor Green
            } else {
                Write-Host "FAIL: $Package remained in foreground after Back" -ForegroundColor Red
                $failed = $true
            }
            Invoke-Adb shell am start -W -n "$Package/$Activity" | Out-Null
            Start-Sleep -Seconds 2
            $relaunchActivities = (Invoke-Adb shell dumpsys activity activities | Out-String)
            $relaunchWindow = (Invoke-Adb shell dumpsys window | Out-String)
            $relaunched = @($resumedPatterns | Where-Object { $relaunchActivities -match $_ }).Count -gt 0 -or
                ($relaunchWindow -match "mCurrentFocus=.*$escapedPkg")
            if ($relaunched) {
                Write-Host "PASS: $Package returned to foreground after relaunch" -ForegroundColor Green
            } else {
                Write-Host "FAIL: $Package did not return to foreground after relaunch" -ForegroundColor Red
                $failed = $true
            }
            $relaunchLog = (Invoke-Adb logcat -d -v brief "--pid=$backBefore" | Out-String)
            if ($relaunchLog -match "surface initialised|Resumed|WindowCreated") {
                Write-Host "PASS: lifecycle resume / surface recreation marker observed" -ForegroundColor Green
            } else {
                Write-Host "FAIL: missing lifecycle resume / surface recreation marker after relaunch" -ForegroundColor Red
                $failed = $true
            }
        }
    }

    Write-Host ""
    Write-Host "screenshots:"
    Write-Host "  $beforePath"
    Write-Host "  $afterPath"
    Write-Host ""
    Write-Host "logcat tail:"
    $log -split "`n" | Select-String -Pattern "MindPalace|AndroidRuntime|FATAL|panic|Abort|audio|surface" |
        Select-Object -Last 40 | ForEach-Object { Write-Host $_.Line }
} finally {
    try { Restore-GlobalSetting hide_error_dialogs $oldDialogs }
    finally { Restore-GlobalSetting anr_show_background $oldAnr }
}

if ($failed) {
    Write-Host ""
    Write-Host "RESULT: FAIL" -ForegroundColor Red
    exit 1
}
Write-Host ""
Write-Host "RESULT: PASS" -ForegroundColor Green
exit 0
