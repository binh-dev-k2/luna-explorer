param(
  [Parameter(Mandatory = $true, ValueFromRemainingArguments = $true)]
  [string[]]$FileParts
)

$FilePath = ($FileParts -join ' ').Trim('"')
$ErrorActionPreference = 'Stop'

if ($env:LUNA_SIGN_EXE) {
  $customArgs = @()
  if ($env:LUNA_SIGN_ARGS) {
    $parsed = $env:LUNA_SIGN_ARGS | ConvertFrom-Json
    if ($parsed -is [System.Array]) {
      $customArgs = @($parsed | ForEach-Object { [string]$_ })
    } elseif ($null -ne $parsed) {
      $customArgs = @([string]$parsed)
    }
  }
  & $env:LUNA_SIGN_EXE @customArgs $FilePath
  exit $LASTEXITCODE
}

$thumbprint = $env:LUNA_SIGN_THUMBPRINT
$pfxPath = $env:LUNA_SIGN_PFX
if (-not $thumbprint -and -not $pfxPath) {
  Write-Host "[sign] No certificate env configured; skipping signing for $FilePath"
  exit 0
}

$signtool = (Get-Command signtool.exe -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Source)
if (-not $signtool) {
  $kits = "${env:ProgramFiles(x86)}\Windows Kits\10\bin"
  $signtool = Get-ChildItem $kits -Recurse -Filter signtool.exe -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -match '\\x64\\signtool\.exe$' } |
    Sort-Object FullName -Descending |
    Select-Object -First 1 -ExpandProperty FullName
}
if (-not $signtool) {
  Write-Error '[sign] Certificate configured but signtool.exe was not found.'
  exit 1
}

$timestampUrl = if ($env:LUNA_SIGN_TIMESTAMP_URL) { $env:LUNA_SIGN_TIMESTAMP_URL } else { 'http://timestamp.digicert.com' }
$signArgs = @('sign', '/fd', 'SHA256', '/tr', $timestampUrl, '/td', 'SHA256')
if ($thumbprint) {
  $signArgs += @('/sha1', $thumbprint)
} else {
  $signArgs += @('/f', $pfxPath)
  if ($env:LUNA_SIGN_PASSWORD) { $signArgs += @('/p', $env:LUNA_SIGN_PASSWORD) }
}
$signArgs += $FilePath

& $signtool @signArgs
exit $LASTEXITCODE
