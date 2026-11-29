# Builds a release of Luna and writes the files a GitHub release needs for auto-update:
#   dist\luna.exe      the app (also its own installer: luna.exe --install)
#   dist\latest.json   {"version", "url", "sha256"} read by Settings > Updates
#
# Upload both files as assets of a GitHub release; the app reads
# https://github.com/<owner>/<repo>/releases/latest/download/latest.json
#
# Usage (from the repo root): powershell -File tools\make-release.ps1 [-Repo owner/name]
param(
    [string]$Repo = "binh-dev-k2/luna-explorer"
)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    cargo build --release -p luna-app
    $version = (Select-String -Path "Cargo.toml" -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
    $dist = Join-Path $root "dist"
    New-Item -ItemType Directory -Force $dist | Out-Null
    $exe = Join-Path $dist "luna.exe"
    Copy-Item "target\release\luna.exe" $exe -Force
    # Sign before hashing (no-op unless LUNA_SIGN_* is configured; see tools\sign.ps1).
    & (Join-Path $PSScriptRoot "sign.ps1") $exe
    if ($LASTEXITCODE -ne 0) { throw "signing failed" }
    $hash = (Get-FileHash $exe -Algorithm SHA256).Hash.ToLower()
    $manifest = [ordered]@{
        version = $version
        url     = "https://github.com/$Repo/releases/download/v$version/luna.exe"
        sha256  = $hash
    }
    $manifest | ConvertTo-Json | Set-Content -Encoding utf8 (Join-Path $dist "latest.json")
    Write-Host "Luna $version -> $dist (tag the release v$version)"
}
finally {
    Pop-Location
}
