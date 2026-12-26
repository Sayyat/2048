param(
    [string]$Sdk = $env:ANDROID_HOME,
    [string]$JavaHome = $env:JAVA_HOME,
    [string]$Gradle = '',
    [switch]$Emulator
)
$ErrorActionPreference = 'Stop'
$projectRoot = Split-Path -Parent $PSScriptRoot
if (-not $Gradle) { $Gradle = Join-Path $projectRoot 'android\gradlew.bat' }
if (-not $Sdk -or -not (Test-Path -LiteralPath $Sdk)) { throw 'Set ANDROID_HOME or pass -Sdk (SDK 35, build-tools 35.0.0, NDK 26.3.11579264)' }
if ($JavaHome) { $env:JAVA_HOME = $JavaHome; $env:PATH = "$JavaHome\bin;$env:PATH" }
$env:ANDROID_HOME = $Sdk
$env:ANDROID_SDK_ROOT = $Sdk
$ndkBin = Join-Path $Sdk 'ndk\26.3.11579264\toolchains\llvm\prebuilt\windows-x86_64\bin'
if (-not (Test-Path -LiteralPath $ndkBin)) { throw 'Install Android NDK 26.3.11579264' }
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = Join-Path $ndkBin 'clang.exe'
$env:CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER = Join-Path $ndkBin 'clang.exe'
$env:CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER = Join-Path $ndkBin 'clang.exe'
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS = '-C link-arg=--target=aarch64-linux-android30 -C link-arg=-Wl,-z,max-page-size=16384'
$env:CARGO_TARGET_X86_64_LINUX_ANDROID_RUSTFLAGS = '-C link-arg=--target=x86_64-linux-android30 -C link-arg=-Wl,-z,max-page-size=16384'
$env:CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_RUSTFLAGS = '-C link-arg=--target=armv7a-linux-androideabi30 -C link-arg=-Wl,-z,max-page-size=16384'
$env:CC_aarch64_linux_android = Join-Path $ndkBin 'aarch64-linux-android30-clang.cmd'
$env:AR_aarch64_linux_android = Join-Path $ndkBin 'llvm-ar.exe'
$env:CC_x86_64_linux_android = Join-Path $ndkBin 'x86_64-linux-android30-clang.cmd'
$env:AR_x86_64_linux_android = Join-Path $ndkBin 'llvm-ar.exe'
$env:CC_armv7_linux_androideabi = Join-Path $ndkBin 'armv7a-linux-androideabi30-clang.cmd'
$env:AR_armv7_linux_androideabi = Join-Path $ndkBin 'llvm-ar.exe'
Push-Location $projectRoot
try {
    $targets = @(@{ Rust='aarch64-linux-android'; Abi='arm64-v8a' }, @{ Rust='armv7-linux-androideabi'; Abi='armeabi-v7a' })
    if ($Emulator) { $targets += @{ Rust='x86_64-linux-android'; Abi='x86_64' } }
    foreach ($entry in $targets) {
        rustup target add $entry.Rust
        if ($LASTEXITCODE -ne 0) { throw 'rustup target failed' }
        cargo build -p snake2048-android --release --target $entry.Rust --locked
        if ($LASTEXITCODE -ne 0) { throw 'Rust Android build failed' }
        $destination = Join-Path $projectRoot "android\app\src\main\jniLibs\$($entry.Abi)"
        New-Item -ItemType Directory -Force $destination | Out-Null
        Copy-Item -LiteralPath "target\$($entry.Rust)\release\libsnake2048_android.so" -Destination $destination
    }
    $gradleArgs = @('-p','android','--no-daemon','assembleDebug','testDebugUnitTest','lintDebug')
    if ($Emulator) { $gradleArgs += '-PsnakeEmulator' }
    & $Gradle @gradleArgs
    if ($LASTEXITCODE -ne 0) { throw 'Android Gradle validation failed' }
    New-Item -ItemType Directory -Force dist\android | Out-Null
    Copy-Item -LiteralPath android\app\build\outputs\apk\debug\app-debug.apk -Destination dist\android\Snake2048Assistant.apk
} finally { Pop-Location }
