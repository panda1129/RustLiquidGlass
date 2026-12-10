import org.gradle.api.tasks.Sync

plugins {
    id("com.android.application") version "8.13.2"
    id("org.jetbrains.kotlin.android") version "2.2.21"
    id("org.jetbrains.kotlin.plugin.compose") version "2.2.21"
}

val hostApk = layout.projectDirectory.file("../../dist/RustLiquidGlass-0.2.3.apk")
val hostLibraries = layout.buildDirectory.dir("generated/hostJniLibs")
val extractHostLibraries by tasks.registering(Sync::class) {
    from({ zipTree(hostApk.asFile) }) {
        include("lib/*/librust_liquid_glass.so")
        eachFile { relativePath = RelativePath(true, *relativePath.segments.drop(1).toTypedArray()) }
        includeEmptyDirs = false
    }
    into(hostLibraries)
    doLast {
        check(destinationDir.listFiles()?.any { it.resolve("librust_liquid_glass.so").isFile } == true) {
            "No Rust JNI libraries found in ${hostApk.asFile}"
        }
    }
}

android {
    namespace = "dev.rustliquidglass.compose.sample"
    compileSdk = 36
    buildToolsVersion = "36.0.0"

    defaultConfig {
        applicationId = "dev.rustliquidglass.compose.sample"
        minSdk = 24
        targetSdk = 36
        versionCode = 4
        versionName = "0.2.3"
        ndk.abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64")
    }

    sourceSets.named("main") {
        java.srcDir("../../android/java")
        java.include("dev/rustliquidglass/host/LiquidGlassView.java")
        jniLibs.srcDir(hostLibraries)
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures.compose = true
    packaging.jniLibs.keepDebugSymbols += "**/librust_liquid_glass.so"
}

tasks.matching { it.name == "preBuild" }.configureEach {
    dependsOn(extractHostLibraries)
}

kotlin {
    compilerOptions.jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
}

dependencies {
    implementation(platform("androidx.compose:compose-bom:2025.10.01"))
    implementation("androidx.activity:activity-compose:1.11.0")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.9.4")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.ui:ui-graphics")
}
