param(
    [string]$ToolRoot = (Join-Path $env:LOCALAPPDATA 'RustGlassAndroid'),
    [string]$HostGnuBin
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$ndkBin = Join-Path $ToolRoot 'android-ndk-r28c/toolchains/llvm/prebuilt/windows-x86_64/bin'
$build = Join-Path $ToolRoot 'build-tools/android-16'
$api = Join-Path $ToolRoot 'platforms/android-36/android.jar'
$java = Get-ChildItem "$ToolRoot/jdk*/bin/java.exe" | Select-Object -First 1
if (-not $java) { throw 'JDK 21 not found in ToolRoot' }
$env:JAVA_HOME = $java.Directory.Parent.FullName
$env:Path = "$($java.DirectoryName);$env:Path"
if ($HostGnuBin) {
    $env:Path = "$HostGnuBin;$env:Path"
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = 'rust-lld'
}
$env:CARGO_TARGET_DIR = Join-Path $ToolRoot 'target'
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = Join-Path $ndkBin 'aarch64-linux-android24-clang.cmd'
$env:CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER = Join-Path $ndkBin 'x86_64-linux-android24-clang.cmd'
$env:CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER = Join-Path $ndkBin 'armv7a-linux-androideabi24-clang.cmd'
$targets = [ordered]@{
    'aarch64-linux-android' = 'arm64-v8a'
    'armv7-linux-androideabi' = 'armeabi-v7a'
    'x86_64-linux-android' = 'x86_64'
}
foreach ($target in $targets.Keys) {
    cargo build --locked --manifest-path (Join-Path $repo 'Cargo.toml') --target $target --release
    if ($LASTEXITCODE -ne 0) { throw "Android build failed for $target" }
}

$stage = Join-Path $ToolRoot ('apk-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage | Out-Null
$unsigned = Join-Path $stage 'unsigned.apk'
$aligned = Join-Path $stage 'aligned.apk'
$manifest = Join-Path $repo 'android/AndroidManifest.xml'
$version = ([xml](Get-Content -Raw -LiteralPath $manifest)).DocumentElement.GetAttribute('versionName', 'http://schemas.android.com/apk/res/android')
$apkName = "RustLiquidGlass-$version.apk"
$apk = Join-Path $stage $apkName
& "$build/aapt2.exe" link -I $api --manifest $manifest -o $unsigned
if ($LASTEXITCODE -ne 0) { throw 'aapt2 failed' }

$classes = Join-Path $stage 'classes'
New-Item -ItemType Directory -Path $classes | Out-Null
$sources = @(Get-ChildItem (Join-Path $repo 'android/java') -Recurse -Filter '*.java' |
    ForEach-Object { $_.FullName })
& "$env:JAVA_HOME/bin/javac.exe" --release 17 -encoding UTF-8 -classpath $api -d $classes @sources
if ($LASTEXITCODE -ne 0) { throw 'Android Java compilation failed' }
$bytecode = @(Get-ChildItem $classes -Recurse -Filter '*.class' | ForEach-Object { $_.FullName })
& "$build/d8.bat" --lib $api --min-api 24 --output $stage @bytecode
if ($LASTEXITCODE -ne 0) { throw 'DEX build failed' }

Add-Type -AssemblyName System.IO.Compression
$zip = [IO.Compression.ZipFile]::Open($unsigned, [IO.Compression.ZipArchiveMode]::Update)
try {
    [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
        $zip, (Join-Path $stage 'classes.dex'), 'classes.dex')
    foreach ($target in $targets.Keys) {
        $library = Join-Path $env:CARGO_TARGET_DIR "$target/release/librust_liquid_glass.so"
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
            $zip, $library, "lib/$($targets[$target])/librust_liquid_glass.so",
            [IO.Compression.CompressionLevel]::NoCompression
        )
    }
    foreach ($entry in 'LICENSE', 'ATTRIBUTION.md') {
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, (Join-Path $repo $entry), "assets/$entry")
    }
} finally {
    $zip.Dispose()
}
& "$build/zipalign.exe" -P 16 -f 4 $unsigned $aligned
if ($LASTEXITCODE -ne 0) { throw 'zipalign failed' }

$key = Join-Path $ToolRoot 'rust-glass-debug.jks'
if (-not (Test-Path -LiteralPath $key)) {
    & "$env:JAVA_HOME/bin/keytool.exe" -genkeypair -keystore $key -storepass android -keypass android -alias androiddebugkey -dname 'CN=Rust Liquid Glass Debug' -keyalg RSA -keysize 2048 -validity 3650
    if ($LASTEXITCODE -ne 0) { throw 'Debug key generation failed' }
}
& "$build/apksigner.bat" sign --ks $key --ks-key-alias androiddebugkey --ks-pass pass:android --out $apk $aligned
if ($LASTEXITCODE -ne 0) { throw 'APK signing failed' }
& "$build/apksigner.bat" verify --verbose $apk
if ($LASTEXITCODE -ne 0) { throw 'APK signature verification failed' }
& "$build/zipalign.exe" -c -P 16 4 $apk
if ($LASTEXITCODE -ne 0) { throw 'APK alignment verification failed' }
& "$build/aapt2.exe" dump badging $apk | Select-String 'package:|sdkVersion|targetSdkVersion|native-code'
if ($LASTEXITCODE -ne 0) { throw 'APK manifest inspection failed' }
$dist = Join-Path $repo 'dist'
New-Item -ItemType Directory -Force -Path $dist | Out-Null
Copy-Item -LiteralPath $apk -Destination $dist -Force
Get-FileHash -LiteralPath (Join-Path $dist $apkName) -Algorithm SHA256
