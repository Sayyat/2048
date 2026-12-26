param([string]$JavaHome=$env:JAVA_HOME)
$ErrorActionPreference='Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    if (-not $JavaHome) { throw 'Pass -JavaHome for a JDK 17+' }
    cargo build -p snake2048-android --locked
    if ($LASTEXITCODE -ne 0) { throw 'Host JNI build failed' }
    New-Item -ItemType Directory -Force .tools\jni-classes | Out-Null
    & "$JavaHome\bin\javac.exe" -d .tools\jni-classes android\app\src\main\java\kz\snake2048\assistant\NativeSolver.java scripts\JniSmoke.java
    if ($LASTEXITCODE -ne 0) { throw 'Java compilation failed' }
    & "$JavaHome\bin\java.exe" "-Djava.library.path=$(Join-Path (Get-Location) 'target\debug')" -cp .tools\jni-classes JniSmoke
    if ($LASTEXITCODE -ne 0) { throw 'JNI check failed' }
} finally { Pop-Location }
