# Rust Liquid Glass

基于 [Kyant0 的 AndroidLiquidGlass 2.0.2](https://github.com/Kyant0/AndroidLiquidGlass/tree/e09a0cb02de6d566c9de0070fcd3329d759ea005) 中的 `LiquidBottomTabs`，以 Rust 和 OpenGL ES 重写 Android 液态玻璃底栏。支持背景折射、拖动胶囊、触点反光、动态标签数量，以及独立调节染色和模糊。

An Android liquid-glass bottom tab bar based on Kyant0’s AndroidLiquidGlass, rewritten in Rust/GLES. Android Views and Jetpack Compose can host the same compiled component.

**项目目前闭源。** 预编译组件和演示安装包见 [Releases](https://github.com/panda1129/RustLiquidGlass/releases)。需要 Android 7.0（API 24）和 OpenGL ES 3.0，支持 arm64-v8a、armeabi-v7a 和 x86_64。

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

## 第三方署名

AndroidLiquidGlass 由 Kyant0 开发（Copyright 2025 Kyant）。折射与色散公式修改自上游着色器，手势和弹簧行为参考原版底栏，示例使用原 Catalog 壁纸及源于 `FlightIcon.kt` 的图标。弹簧模拟、时长估算和 LSQ2 速度估算改写自 AndroidX Compose（Copyright 2020 The Android Open Source Project）。上游相关部分适用 [Apache License 2.0](https://www.apache.org/licenses/LICENSE-2.0)，预编译组件附有许可文本和署名。演示标签使用栅格化的 Roboto 字形。
