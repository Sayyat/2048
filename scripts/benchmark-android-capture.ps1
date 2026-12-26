param(
    [string]$Adb = 'adb',
    [string]$Serial = '',
    [ValidateSet('accessibility', 'projection', 'auto')][string]$Source = 'auto',
    [ValidateRange(2, 1000)][int]$Actions = 1000,
    [string]$Output = '.tools/android-projection/benchmark.json'
)
$ErrorActionPreference = 'Stop'
$device = @()
if ($Serial) { $device = @('-s', $Serial) }
$package = 'kz.snake2048.assistant'
function ReadPreferences {
    $raw = (& $Adb @device exec-out run-as $package cat shared_prefs/bot.xml) -join "`n"
    if ($LASTEXITCODE -ne 0) { throw 'Cannot read assistant settings' }
    $document = [xml]$raw
    $values = [ordered]@{}
    $document.map.ChildNodes | Sort-Object name | ForEach-Object {
        $values[$_.name] = "$($_.LocalName):$($_.value):$($_.InnerText)"
    }
    return ($values | ConvertTo-Json -Compress)
}
$original = ReadPreferences
& $Adb @device shell am start -W -n "$package/.MainActivity" | Out-Null
& $Adb @device shell run-as $package rm -f files/apex-speed-test.json
& $Adb @device shell am start -W -f 0x04000000 -n "$package/.FixtureActivity" --ez selfTest true --es scenario speed --ei speed 3 --ei benchmarkMoves $Actions --ez visualCache true --es captureSource $Source | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'Cannot start capture benchmark' }
$timer = [Diagnostics.Stopwatch]::StartNew()
$nextProgress = 30
$report = $null
while ($timer.Elapsed.TotalSeconds -lt ($Actions * 2 + 120)) {
    $raw = (& $Adb @device exec-out run-as $package cat files/apex-speed-test.json 2>$null) -join ''
    if ($LASTEXITCODE -eq 0) {
        try { $report = $raw | ConvertFrom-Json } catch { $report = $null }
        if ($report) { break }
    }
    if ($timer.Elapsed.TotalSeconds -ge $nextProgress) {
        $statusRaw = (& $Adb @device exec-out run-as $package cat files/session-status.json 2>$null) -join ''
        try {
            $status = $statusRaw | ConvertFrom-Json
            Write-Output "$Source : $($status.moves) swipes + $($status.undos) Undo / $Actions; $([math]::Round($timer.Elapsed.TotalSeconds)) s"
        } catch { Write-Output 'Waiting for capture benchmark' }
        $nextProgress += 30
    }
    Start-Sleep -Milliseconds 800
}
if (-not $report) { throw 'Capture benchmark timed out; inspect the fixture on the phone' }
$raw | Set-Content -LiteralPath $Output -Encoding utf8
if ($report.result -notlike 'PASS:*') { throw "Capture benchmark failed: $($report.result)" }
if (($report.moves + $report.undos) -ne $Actions) { throw 'Unexpected physical action count' }
if ($Source -ne 'auto' -and $report.performance.captureSource -and $report.performance.captureSource -ne $Source) {
    throw 'Unexpected capture backend'
}
if ((ReadPreferences) -ne $original) { throw 'Benchmark settings not restored' }
$span = $report.actionTimesMs[-1] - $report.actionTimesMs[0]
Write-Output "PASS: $Source / $Actions actions / $span ms; settings restored"
& $Adb @device shell am start -W -n "$package/.MainActivity" | Out-Null
