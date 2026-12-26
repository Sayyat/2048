param(
    [Parameter(Mandatory)][string]$Adb,
    [Parameter(Mandatory)][string]$Serial
)
$ErrorActionPreference='Stop'
$projectRoot=Split-Path -Parent $PSScriptRoot
$timer=[Diagnostics.Stopwatch]::StartNew()
$lastMaximum=0; $lastMoves=-1; $lastPhase=''; $firstWinMoves=-1; $hasRun=$false; $lastHeartbeat=-30
$log=Join-Path $projectRoot '.tools\real-game-progress.jsonl'
while($timer.Elapsed.TotalMinutes -lt 45) {
    $raw=(& $Adb -s $Serial exec-out run-as kz.snake2048.assistant cat files/session-status.json 2>$null) -join ''
    try {$state=$raw | ConvertFrom-Json} catch {Start-Sleep -Seconds 1;continue}
    if($null -eq $state){Start-Sleep -Seconds 1;continue}
    if($state.running){$hasRun=$true}
    if($state.moves -ne $lastMoves -or $state.phase -ne $lastPhase){Add-Content -LiteralPath $log -Value $raw -Encoding utf8;$lastMoves=$state.moves;$lastPhase=$state.phase}
    if($state.maximum -gt $lastMaximum -or $timer.Elapsed.TotalSeconds-$lastHeartbeat -ge 30){
        Write-Output ("moves={0} max={1} undos={2} phase={3} elapsed_s={4}" -f $state.moves,$state.maximum,$state.undos,$state.phase,[int]$timer.Elapsed.TotalSeconds)
        $lastMaximum=$state.maximum;$lastHeartbeat=$timer.Elapsed.TotalSeconds
    }
    if($state.winSeen -and $firstWinMoves -lt 0){
        $firstWinMoves=[int]$state.moves
        Write-Output ("WIN observed at move {0}" -f $firstWinMoves)
        & $Adb -s $Serial shell screencap -p /sdcard/snake2048-win.png | Out-Null
        & $Adb -s $Serial pull /sdcard/snake2048-win.png (Join-Path $projectRoot 'docs\phone-real-2048-win.png') | Out-Null
    }
    if($state.winResumed -and $state.maximum -ge 2048 -and $state.moves -ge $firstWinMoves+2){
        & $Adb -s $Serial shell input tap 970 210 | Out-Null
        Start-Sleep -Milliseconds 400
        $final=(& $Adb -s $Serial exec-out run-as kz.snake2048.assistant cat files/session-status.json) -join ''
        Set-Content -LiteralPath (Join-Path $projectRoot 'docs\phone-real-2048-result.json') -Value $final -Encoding utf8
        & $Adb -s $Serial shell screencap -p /sdcard/snake2048-win.png | Out-Null
        & $Adb -s $Serial pull /sdcard/snake2048-win.png (Join-Path $projectRoot 'docs\phone-real-2048-resumed.png') | Out-Null
        Write-Output "PASS: real Androbaby 2048 win observed, dismissed, and two later moves completed."
        Write-Output $final
        exit 0
    }
    if($hasRun -and !$state.running){Write-Output "PAUSED: $raw";exit 2}
    if(!$hasRun -and $timer.Elapsed.TotalSeconds -gt 15){Write-Output "NOT STARTED: $raw";exit 3}
    Start-Sleep -Seconds 1
}
& $Adb -s $Serial shell input tap 970 210 | Out-Null
throw 'Observation limit reached; bot stopped.'
