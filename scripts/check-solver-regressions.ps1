param(
    [string]$Runner = '',
    [string[]]$Cases = @(),
    [string]$OutputDirectory = '.tools/solver-regressions'
)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
if (-not $Runner) { $Runner = Join-Path $projectRoot 'target/release/continuation-bench.exe' }
$Runner = (Resolve-Path -LiteralPath $Runner).Path
$manifest = Get-Content -LiteralPath (Join-Path $projectRoot 'docs/solver-regression-cases.json') -Raw | ConvertFrom-Json
$output = [IO.Path]::GetFullPath((Join-Path $projectRoot $OutputDirectory))
New-Item -ItemType Directory -Force $output | Out-Null
$results = @()
foreach ($case in $manifest.cases) {
    if ($Cases.Count -gt 0 -and $case.name -notin $Cases) { continue }
    $inputGame = Join-Path $projectRoot "docs/$($case.input)"
    $prefix = Join-Path $output $case.name
    & $Runner $inputGame $prefix 100000 | Set-Content -LiteralPath "$prefix.txt" -Encoding utf8
    if ($LASTEXITCODE -ne 0) { throw "Continuation crashed: $($case.name)" }
    & $Runner --replay $inputGame $prefix | Set-Content -LiteralPath "$prefix-replay.txt" -Encoding utf8
    if ($LASTEXITCODE -ne 0) { throw "RNG/Undo replay failed: $($case.name)" }
    $report = Get-Content -LiteralPath "$prefix-result.json" -Raw | ConvertFrom-Json
    $pass = $report.status -eq $case.expected -and $report.ideal_snake -and -not $report.sample_limit
    $results += [pscustomobject]@{ name=$case.name; pass=$pass; report=$report }
    Write-Output "$($case.name): $($report.status), ideal=$($report.ideal_snake), pass=$pass"
}
if ($results.Count -eq 0) { throw 'No regression cases selected' }
$results | ConvertTo-Json -Depth 20 | Set-Content -LiteralPath (Join-Path $output 'results.json') -Encoding utf8
if ($results.Where({ -not $_.pass }).Count -gt 0) { throw 'Solver regression: every selected case must finish the full ideal snake' }
