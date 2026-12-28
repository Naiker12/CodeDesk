# Copyright (c) 2026 Naiker Codes
# SPDX-License-Identifier: AGPL-3.0-only
param([ValidateSet('dev', 'release')][string]$Profile = 'dev')
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    if (!(Test-Path (Join-Path $env:JAVA_HOME 'bin/java.exe'))) {
        throw 'Configura JAVA_HOME con un JDK 17 instalado.'
    }
    if (!$env:ANDROID_NDK_HOME) {
        $env:ANDROID_NDK_HOME = Join-Path $env:ANDROID_HOME 'ndk/27.1.12297006'
    }
    if (!(Get-Command cargo-ndk -ErrorAction SilentlyContinue)) {
        $localTools = Join-Path (Get-Location) 'target/android-tools/bin'
        if (Test-Path (Join-Path $localTools 'cargo-ndk.exe')) { $env:PATH = "$localTools;$env:PATH" }
        else { throw 'Instala cargo-ndk: cargo install cargo-ndk --version 4.1.2 --locked' }
    }
    $buildArgs = @('ndk', '-t', 'arm64-v8a', '--platform', '24', '-o', 'target/android-core/jniLibs',
        'build', '--locked', '-p', 'codedesk-mobile-core', '--lib', '--target-dir', 'target/android-core-build')
    if ($Profile -eq 'release') { $buildArgs += '--release' }
    & cargo @buildArgs
    if ($LASTEXITCODE -ne 0) { throw 'Falló la compilación Rust para Android.' }
    & cargo run --locked -p codedesk-mobile-core --features bindgen --bin codedesk-uniffi-bindgen --target-dir target/android-core-build -- generate target/android-core/jniLibs/arm64-v8a/libcodedesk_mobile_core.so --language kotlin --out-dir target/android-core/kotlin --no-format --metadata-no-deps
    if ($LASTEXITCODE -ne 0) { throw 'Falló la generación Kotlin.' }
    & ./apps/android/gradlew.bat -p apps/android :app:assembleDebug :app:assembleDebugAndroidTest :app:testDebugUnitTest :app:lintDebug --console=plain
    if ($LASTEXITCODE -ne 0) { throw 'Falló la verificación Android.' }
    Write-Output 'APK: apps/android/app/build/outputs/apk/debug/app-debug.apk'
} finally { Pop-Location }
