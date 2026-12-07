# Builds a release of Luna (all 3 binaries + standalone GUI installer) and writes the GitHub release assets:
#   dist\luna.exe             signed standalone app (backward-compatible asset for v0.1.0 updater)
#   dist\luna-<version>.zip   contains signed luna.exe, luna-admin.exe, luna-launcher.exe
#   dist\LunaSetup.exe        standalone single-file GUI installer (embeds luna-<version>.zip)
#   dist\latest.json          {"version", "url", "sha256", "package_url", "package_sha256"}
#
# Upload all three files as assets of a GitHub release; the app reads
# https://github.com/<owner>/<repo>/releases/latest/download/latest.json
#
# Usage (from the repo root): powershell -File tools\make-release.ps1 [-Repo owner/name]
param(
    [string]$Repo = "binh-dev-k2/luna-explorer"
)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
Add-Type -AssemblyName System.IO.Compression.FileSystem
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    cargo build --release -p luna-app -p luna-admin -p luna-launcher
    if ($LASTEXITCODE -ne 0) { throw "cargo release build failed" }

    $version = (Select-String -Path "Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
    $dist = Join-Path $root "dist"
    New-Item -ItemType Directory -Force $dist | Out-Null
    Get-ChildItem $dist -Filter "luna*.exe" -ErrorAction SilentlyContinue | Remove-Item -Force
    Get-ChildItem $dist -Filter "luna-*.zip" -ErrorAction SilentlyContinue | Remove-Item -Force

    $stage = Join-Path $dist ".stage-$PID"
    if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
    New-Item -ItemType Directory -Force $stage | Out-Null
    try {
        $bins = @("luna.exe", "luna-admin.exe", "luna-launcher.exe")
        $sign = Join-Path $PSScriptRoot "sign.ps1"
        foreach ($name in $bins) {
            $src = Join-Path "target\release" $name
            if (-not (Test-Path $src)) { throw "missing release binary: $src" }
            $dst = Join-Path $stage $name
            Copy-Item $src $dst -Force
            # Sign before hashing/archiving (no-op unless LUNA_SIGN_* is configured; see tools\sign.ps1).
            & $sign $dst
            if ($LASTEXITCODE -ne 0) { throw "signing failed for $name" }
        }

        $standaloneExe = Join-Path $dist "luna.exe"
        Copy-Item (Join-Path $stage "luna.exe") $standaloneExe -Force

        $zipName = "luna-$version.zip"
        $zipPath = Join-Path $dist $zipName
        if (Test-Path $zipPath) { Remove-Item $zipPath -Force }
        [System.IO.Compression.ZipFile]::CreateFromDirectory(
            $stage,
            $zipPath,
            [System.IO.Compression.CompressionLevel]::Optimal,
            $false
        )

        # Build standalone LunaSetup.exe with the freshly zipped release payload embedded.
        $env:LUNA_SETUP_PAYLOAD = $zipPath
        try {
            cargo build --release -p luna-setup
            if ($LASTEXITCODE -ne 0) { throw "cargo release build failed for luna-setup" }
        }
        finally {
            Remove-Item Env:LUNA_SETUP_PAYLOAD -ErrorAction SilentlyContinue
        }
        $setupSrc = Join-Path "target\release" "luna-setup.exe"
        if (-not (Test-Path $setupSrc)) { throw "missing release binary: $setupSrc" }
        $setupExe = Join-Path $dist "LunaSetup.exe"
        Copy-Item $setupSrc $setupExe -Force
        & $sign $setupExe
        if ($LASTEXITCODE -ne 0) { throw "signing failed for LunaSetup.exe" }
    }
    finally {
        if (Test-Path $stage) { Remove-Item $stage -Recurse -Force -ErrorAction SilentlyContinue }
    }

    $exeHash = (Get-FileHash $standaloneExe -Algorithm SHA256).Hash.ToLower()
    $zipHash = (Get-FileHash $zipPath -Algorithm SHA256).Hash.ToLower()
    $manifest = [ordered]@{
        version        = $version
        url            = "https://github.com/$Repo/releases/download/v$version/luna.exe"
        sha256         = $exeHash
        package_url    = "https://github.com/$Repo/releases/download/v$version/$zipName"
        package_sha256 = $zipHash
    }
    $manifest | ConvertTo-Json | Set-Content -Encoding utf8 (Join-Path $dist "latest.json")
    Write-Host "Luna $version -> $dist\$zipName + luna.exe (tag the release v$version)"
}
finally {
    Pop-Location
}
