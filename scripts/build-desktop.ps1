param([switch]$Release)
$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $cargoArgs = @('build', '-p', 'snake2048-desktop', '--locked')
    $profile = 'debug'
    if ($Release) { $cargoArgs += '--release'; $profile = 'release' }
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) { throw 'Desktop build failed' }
    New-Item -ItemType Directory -Force dist\windows | Out-Null
    Copy-Item -LiteralPath "target\$profile\snake2048-desktop.exe" -Destination dist\windows\Snake2048.exe
    Copy-Item -LiteralPath README.md -Destination dist\windows\README.md
} finally { Pop-Location }
