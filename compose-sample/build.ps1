param([string] $RustGlassAndroid = (Join-Path $env:LOCALAPPDATA 'RustGlassAndroid'))

$ErrorActionPreference = 'Stop'
$sample = $PSScriptRoot
$sdk = Join-Path $sample '.sdk'
$tools = Join-Path $sample '.tools'
$gradle = Join-Path $tools 'gradle-8.13/bin/gradle.bat'
$jdk = Join-Path $RustGlassAndroid 'jdk-21.0.13.1+2'

if (!(Test-Path -LiteralPath (Join-Path $jdk 'bin/java.exe'))) {
    throw "JDK not found at $jdk"
}

New-Item -Force -ItemType Directory $tools, "$sdk/build-tools", "$sample/.tmp" | Out-Null
$sdkLinks = @{
    'platforms/android-36' = 'platforms/android-36'
    'platform-tools' = 'platform-tools'
    'build-tools/36.0.0' = 'build-tools/android-16'
}
foreach ($entry in $sdkLinks.GetEnumerator()) {
    $link = Join-Path $sdk $entry.Key
    $target = (Resolve-Path -LiteralPath (Join-Path $RustGlassAndroid $entry.Value)).Path
    if (!(Test-Path -LiteralPath $link)) {
        New-Item -Force -ItemType Directory (Split-Path $link) | Out-Null
        New-Item -ItemType Junction -Path $link -Target $target | Out-Null
    }
}

if (!(Test-Path -LiteralPath $gradle)) {
    $distribution = Join-Path $tools 'gradle-8.13-bin.zip'
    $checksum = '20f1b1176237254a6fc204d8434196fa11a4cfb387567519c61556e8710aed78'
    $urls = @(
        'https://downloads.gradle.org/distributions/gradle-8.13-bin.zip',
        'https://api.github.com/repos/gradle/gradle-distributions/releases/assets/232373824?download=1'
    )
    foreach ($url in $urls) {
        if ((Test-Path -LiteralPath $distribution) -and
            (Get-FileHash -LiteralPath $distribution -Algorithm SHA256).Hash -eq $checksum) {
            break
        }
        curl.exe --fail --silent --show-error --location --connect-timeout 10 --max-time 180 `
            --header 'Accept: application/octet-stream' --output $distribution $url
    }
    if (!(Test-Path -LiteralPath $distribution) -or
        (Get-FileHash -LiteralPath $distribution -Algorithm SHA256).Hash -ne $checksum) {
        throw 'Gradle 8.13 download did not match its published SHA-256'
    }
    Expand-Archive -LiteralPath $distribution -DestinationPath $tools -Force
}

$settings = @{
    JAVA_HOME = $jdk
    GRADLE_USER_HOME = (Join-Path $sample '.gradle-user-home')
    ANDROID_USER_HOME = (Join-Path $sample '.android')
    ANDROID_HOME = $sdk
    ANDROID_SDK_ROOT = $sdk
    TEMP = (Join-Path $sample '.tmp')
    TMP = (Join-Path $sample '.tmp')
}
$original = @{}
try {
    foreach ($entry in $settings.GetEnumerator()) {
        $original[$entry.Key] = [Environment]::GetEnvironmentVariable($entry.Key, 'Process')
        [Environment]::SetEnvironmentVariable($entry.Key, $entry.Value, 'Process')
    }
    & $gradle --project-dir $sample --no-daemon --console=plain :app:assembleDebug
    if ($LASTEXITCODE -ne 0) { throw "Gradle exited with code $LASTEXITCODE" }
    Get-Item -LiteralPath (Join-Path $sample 'app/build/outputs/apk/debug/app-debug.apk')
} finally {
    foreach ($entry in $original.GetEnumerator()) {
        [Environment]::SetEnvironmentVariable($entry.Key, $entry.Value, 'Process')
    }
}
