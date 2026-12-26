# Lightweight installer for prebuilt MindPalace `mp.exe` (Windows x64).
$ErrorActionPreference = "Stop"

$repo = if ($env:MP_REPO) { $env:MP_REPO } else { "AhmedAlDiab/MindPalace-The-Open-Game-Engine" }
$version = if ($env:MP_VERSION) { $env:MP_VERSION } else { "latest" }
$installDir = if ($env:MP_INSTALL_DIR) { $env:MP_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA "MindPalace\bin" }

if ($version -eq "latest") {
  $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$repo/releases/latest" -UseBasicParsing
  $tag = $release.tag_name
  $baseUrl = "https://github.com/$repo/releases/latest/download"
} else {
  $tag = $version
  $baseUrl = "https://github.com/$repo/releases/download/$tag"
}

if ([string]::IsNullOrWhiteSpace($tag)) {
  throw "Could not resolve release tag from $repo"
}

$archive = "mp-$tag-windows-x64.zip"
$tmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("mp-install-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null

try {
  $archivePath = Join-Path $tmpDir $archive
  $sumsPath = Join-Path $tmpDir "SHA256SUMS.txt"

  Write-Host "Downloading $archive from $repo..."
  Invoke-WebRequest -Uri "$baseUrl/$archive" -OutFile $archivePath -UseBasicParsing
  Invoke-WebRequest -Uri "$baseUrl/SHA256SUMS.txt" -OutFile $sumsPath -UseBasicParsing

  $sumLine = Get-Content -LiteralPath $sumsPath | Where-Object { $_ -like "*  $archive" } | Select-Object -First 1
  if (-not $sumLine) {
    throw "Checksum for $archive not found in SHA256SUMS.txt"
  }
  $expected = ($sumLine -split "\s+")[0].ToLowerInvariant()
  $actual = (Get-FileHash -LiteralPath $archivePath -Algorithm SHA256).Hash.ToLowerInvariant()
  if ($expected -ne $actual) {
    throw "SHA-256 mismatch for $archive: expected $expected, got $actual"
  }

  $extractDir = Join-Path $tmpDir "extract"
  Expand-Archive -LiteralPath $archivePath -DestinationPath $extractDir -Force
  $srcExe = Join-Path $extractDir "mp.exe"
  if (-not (Test-Path -LiteralPath $srcExe)) {
    throw "Archive did not contain mp.exe"
  }

  New-Item -ItemType Directory -Force -Path $installDir | Out-Null
  $dstExe = Join-Path $installDir "mp.exe"
  Copy-Item -LiteralPath $srcExe -Destination $dstExe -Force

  $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
  if (-not $userPath -or -not ($userPath.Split(";") -contains $installDir)) {
    $newPath = if ($userPath) { "$userPath;$installDir" } else { $installDir }
    [Environment]::SetEnvironmentVariable("Path", $newPath, "User")
    Write-Host "Added $installDir to User PATH (restart your shell to pick it up)."
  }

  Write-Host "Installed mp.exe to $dstExe"
  & $dstExe --version
} finally {
  Remove-Item -LiteralPath $tmpDir -Recurse -Force -ErrorAction SilentlyContinue
}
