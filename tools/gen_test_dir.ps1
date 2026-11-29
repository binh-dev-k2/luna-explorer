param(
    [string]$TargetDir = (Join-Path $env:TEMP "luna-test-100k"),
    [int]$Count = 100000
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path -LiteralPath $TargetDir)) {
    [System.IO.Directory]::CreateDirectory($TargetDir) | Out-Null
}

$sw = [System.Diagnostics.Stopwatch]::StartNew()
for ($i = 0; $i -lt $Count; $i++) {
    $name = "file_{0:D6}.txt" -f $i
    $full = [System.IO.Path]::Combine($TargetDir, $name)
    [System.IO.File]::Create($full).Dispose()
}
$sw.Stop()

Write-Output ("Created {0} files in {1} ({2:N2} s)" -f $Count, $TargetDir, $sw.Elapsed.TotalSeconds)
