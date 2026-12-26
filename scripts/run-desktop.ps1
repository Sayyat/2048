param([switch]$Fullscreen)
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $desktopArgs = @('run', '-p', 'snake2048-desktop')
    if ($Fullscreen) { $desktopArgs += @('--', '--fullscreen') }
    & cargo @desktopArgs
    if ($LASTEXITCODE -ne 0) { throw 'Desktop launch failed' }
} finally { Pop-Location }
