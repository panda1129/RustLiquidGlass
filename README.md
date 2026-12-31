# Rust Liquid Glass

基于 [Kyant0 的 AndroidLiquidGlass 2.0.2](https://github.com/Kyant0/AndroidLiquidGlass/tree/e09a0cb02de6d566c9de0070fcd3329d759ea005) 中的 `LiquidBottomTabs`，以 Rust 和 OpenGL ES 重写 Android 液态玻璃底栏。支持背景折射、拖动胶囊、触点反光、动态标签数量，以及独立调节染色和模糊。

An Android liquid-glass bottom tab bar based on Kyant0’s AndroidLiquidGlass, rewritten in Rust/GLES. Android Views and Jetpack Compose can host the same compiled component.

**项目采用 [Apache-2.0](LICENSE) 开源。** 这是个人项目，随缘维护，欢迎 fork 和修改。发布文件见 [Releases](https://github.com/panda1129/RustLiquidGlass/releases)。需要 Android 7.0（API 24）和 OpenGL ES 3.0，支持 arm64-v8a、armeabi-v7a 和 x86_64。

## 相比原版，CPU 侧效率提升约 372%，GPU 侧效率提升约 168%

**同机样例快甩实测，Rust 0.2.3 的 CPU 侧效率达到原版约 4.72 倍，GPU 侧效率达到约 2.68 倍。** 效率按单位 CPU 时间或 GPU 忙时的呈现帧数计算，等于每帧资源开销的倒数。效率提升百分比按（倍数 − 1）× 100% 计算。

**骁龙 870 老机型也能流畅运行 Rust 液态玻璃底栏。** 在 vivo S16 的稳定慢拖采样区间，Rust 示例保持约 60 FPS，P95 呈现间隔为 **16.662 ms**，989 个间隔中超过 25 ms 的次数为 **0**。

2026 年 12 月 10 日，在 vivo S16（V2244A、骁龙 870、Android 14、实际 60 Hz）对比原版 AndroidLiquidGlass 2.0.2 的 Backdrop Catalog 与 Rust **0.2.3**。两版使用同一壁纸、相同四标签手势坐标，按原版、Rust、Rust、原版的顺序重复两组。每版四轮，共 32 次慢拖、16 次快甩，关闭录屏。机型与处理器对应关系见 [vivo 官方参数](https://www.vivo.com.cn/vivo/param/s16)。

| 每帧资源开销 | 原版 | Rust 0.2.3 | Rust 效率 / 原版效率 | 效率提升 |
| --- | ---: | ---: | ---: | ---: |
| 快甩 · 应用累计 CPU 时间 / 呈现帧 | 13.134 ms | 2.783 ms | **4.72 倍** | **+371.9%** |
| 快甩 · 整机 GPU 忙时估计值 / 呈现帧 | 5.232 ms | 1.951 ms | **2.68 倍** | **+168.2%** |
| 慢拖 · 应用累计 CPU 时间 / 呈现帧 | 12.318 ms | 2.891 ms | **4.26 倍** | **+326.1%** |
| 慢拖 · 整机 GPU 忙时估计值 / 呈现帧 | 4.951 ms | 2.296 ms | **2.16 倍** | **+115.7%** |

预热后进程 PSS 内存中位数为原版 **111.75 MiB**、Rust **74.06 MiB**。

两版在稳定慢拖区间均约 60 FPS，原版同区间的 997 个间隔中超过 25 ms 的次数也为 0。CPU 按 Perfetto 累计应用各线程的运行时间，GPU 按 Qualcomm KGSL 整机计数估计忙时并包含系统合成。FPS、触控延迟和功耗分别使用独立测量指标。

本轮比较原版 Catalog 页面与 Rust NativeActivity 四标签样例的整页成本，原版页面另有一条静止三标签底栏。被测 Rust 使用保留原版壁纸的本地 0.2.3 构建，公开安装包使用自制素材。Compose 宿主接入后的性能、功耗、电池续航、120 Hz 和触控到显示延迟仍待实测。[0.2.3 完整测试报告与逐手势数据](docs/benchmark-v023.md) · [0.1.7 历史基线](docs/benchmark.md)

## Jetpack Compose 接入

已经接入 Kyant0 底栏的 Android Compose 应用，可以将底栏替换为本项目的预编译组件，复用现有页面和导航状态，再接上背景采样。

1. 将 `RustLiquidGlass-0.2.3.aar` 放进应用模块的 `libs/`，添加 Gradle 依赖 `implementation(files("libs/RustLiquidGlass-0.2.3.aar"))`。库使用 Java 17 字节码。
2. 用 `AndroidView` 承载 `dev.rustliquidglass.host.LiquidGlassView`。用 `setTabs` 提供标签，通过 `setOnSelectionChangedListener` 和 `setSelectedTab` 同步导航状态。
3. Compose 可用 `GraphicsLayer` 裁出底栏背后的页面，把从上到下紧密排列的不透明 RGBA8 传给 `submitBackdropRgba(width, height, pixels)`。Views 可用 `setBackdropSource` 和 `invalidateBackdrop`。Views 默认以 0.5 倍分辨率捕获背景，可用 `setBackdropScale` 在画质和上传开销之间调整。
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

开源样例的 NativeActivity 壁纸与标签图案使用自制素材。性能表记录的是本地同壁纸构建的同机对照，详细口径和 APK 标识见 [测试记录](docs/benchmark-v023.md)。

![vivo 实机按压效果，左为 0.2.2，右为 0.2.3](docs/vivo-glass-comparison.png)

## 第三方署名

本项目基于 Kyant0 的 AndroidLiquidGlass，部分动画算法改写自 AndroidX。详见 [ATTRIBUTION.md](ATTRIBUTION.md)、[NOTICE](NOTICE) 和 [LICENSE](LICENSE)。
