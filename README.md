# Rust Liquid Glass

基于 [Kyant0 的 AndroidLiquidGlass 2.0.2](https://github.com/Kyant0/AndroidLiquidGlass/tree/e09a0cb02de6d566c9de0070fcd3329d759ea005) 中的 `LiquidBottomTabs`，以 Rust 和 OpenGL ES 重写 Android 液态玻璃底栏。支持背景折射、拖动胶囊、触点反光、动态标签数量，以及独立调节染色和模糊。

An Android liquid-glass bottom tab bar based on Kyant0’s AndroidLiquidGlass, rewritten in Rust/GLES. Android Views and Jetpack Compose can host the same compiled component.

**项目采用 [Apache-2.0](LICENSE) 开源。** 这是个人项目，随缘维护，欢迎 fork 和修改。发布文件见 [Releases](https://github.com/panda1129/RustLiquidGlass/releases)。需要 Android 7.0（API 24）和 OpenGL ES 3.0，支持 arm64-v8a、armeabi-v7a 和 x86_64。

## 同机性能实测

2026 年 12 月 9 日，在 vivo V2244A（Android 14、Snapdragon 865、60 Hz）对比原版 AndroidLiquidGlass 2.0.2 的 Backdrop Catalog 与 Rust **0.1.7**。使用同一壁纸和四标签拖动轨迹。每版采样 32 次慢拖和 16 次快甩，关闭录屏。以下为 0.1.7 的性能基线。

| 指标 | 原版 | Rust 0.1.7 | 降幅 |
| --- | ---: | ---: | ---: |
| 慢拖 · 应用 CPU 时间 / 呈现帧 | 12.85 ms | 2.98 ms | **76.8%** |
| 慢拖 · 整机 GPU 忙时 / 呈现帧 | 4.95 ms | 2.85 ms | **42.5%** |
| 快甩 · 应用 CPU 时间 / 呈现帧 | 13.68 ms | 2.83 ms | **79.3%** |
| 快甩 · 整机 GPU 忙时 / 呈现帧 | 5.27 ms | 2.63 ms | **50.1%** |
| 热身后进程 PSS 中位数 | 115.96 MiB | 73.23 MiB | **36.8%** |
| 稳定慢拖 · P95 呈现间隔 | 16.668 ms | 16.665 ms | |
| 稳定慢拖 · P99 呈现间隔 | 16.694 ms | 16.692 ms | |
| 稳定慢拖 · 呈现间隔超过 25 ms | 0 / 999 | 0 / 984 | |

CPU 使用 Perfetto 累计应用线程运行时间。GPU 使用 Qualcomm KGSL 整机计数，包含系统合成。原版页面多显示一组静止的三标签底栏，因此表格反映两套示例的整体成本。两版在本轮均稳定维持约 60 Hz，帧间隔差异很小。功耗、电池续航、120 Hz 实机表现和触控到显示延迟暂无实测数据。

## Jetpack Compose 接入

已经接入 Kyant0 底栏的 Android Compose 应用，可以将底栏替换为本项目的预编译组件，复用现有页面和导航状态，再接上背景采样。

1. 将 `RustLiquidGlass-0.2.3.aar` 放进应用模块的 `libs/`，添加 Gradle 依赖 `implementation(files("libs/RustLiquidGlass-0.2.3.aar"))`。库使用 Java 17 字节码。
2. 用 `AndroidView` 承载 `dev.rustliquidglass.host.LiquidGlassView`。用 `setTabs` 提供标签，通过 `setOnSelectionChangedListener` 和 `setSelectedTab` 同步导航状态。
3. Compose 可用 `GraphicsLayer` 裁出底栏背后的页面，把从上到下紧密排列的不透明 RGBA8 传给 `submitBackdropRgba(width, height, pixels)`。Views 可用 `setBackdropSource` 和 `invalidateBackdrop`。
4. 随宿主生命周期转发 `onResume()` 和 `onPause()`。用 `setMaterial(tint, blurDp)` 调节染色和模糊，用 `setImmersiveLightEnabled` 切换交互光感。

示例在 vivo 上验证了 Compose 的背景合成和横拖切换。独立的 Compose 工程已使用预编译 AAR 构建通过。接入实际应用后，背景读回和上传成本取决于页面和采样策略。

## 从源码构建

需要 Rust（支持 Edition 2024）、JDK 21、Android SDK Platform 36、Build Tools 36.0.0 和 NDK r28c。当前打包脚本支持 Windows。

将工具放到同一个目录，或在调用脚本时用 `-ToolRoot` 指向自己的工具根目录。

| 目录（相对于工具根目录） | 内容 |
| --- | --- |
| `android-ndk-r28c/` | NDK r28c |
| `build-tools/android-16/` | Build Tools 36.0.0 |
| `platforms/android-36/` | SDK Platform 36 |
| `platform-tools/` | ADB，Compose 构建脚本会引用 |
| `jdk-21.0.13.1+2/` | JDK 21，Compose 构建脚本使用该目录名 |

```powershell
$glassTools = Join-Path $env:LOCALAPPDATA 'RustGlassAndroid'
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo test --locked
./scripts/build-android.ps1 -ToolRoot $glassTools
./compose-sample/build.ps1 -RustGlassAndroid $glassTools
```

Windows GNU 主机可向第一条构建脚本传 `-HostGnuBin`，指向包含 `dlltool.exe` 和 `as.exe` 的目录。先生成 `dist/RustLiquidGlass-0.2.3.apk`，再构建 Compose 示例，后者从前者提取三个 ABI 的 Rust 库并编译 Android 桥接层。[Compose 构建与验收](compose-sample/README.md) · [Android 接入](APP接入.md)

开源样例的 NativeActivity 壁纸与标签图案使用自制素材。性能表记录的是旧版使用相同壁纸的同机对照，详细口径见 [测试记录](docs/benchmark.md)。

![vivo 实机按压效果，左为 0.2.2，右为 0.2.3](docs/vivo-glass-comparison.png)

## 第三方署名

本项目基于 Kyant0 的 AndroidLiquidGlass，部分动画算法改写自 AndroidX。详见 [ATTRIBUTION.md](ATTRIBUTION.md)、[NOTICE](NOTICE) 和 [LICENSE](LICENSE)。
