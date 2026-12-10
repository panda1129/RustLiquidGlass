# Rust 液态玻璃 · Kotlin Compose

应用 ID 为 `dev.rustliquidglass.compose.sample`，可与 View 样例同时安装。需要 Android 7.0（API 24）和 OpenGL ES 3.0，支持 `arm64-v8a`、`armeabi-v7a` 和 `x86_64`。[0.2.3 试用包](https://github.com/panda1129/RustLiquidGlass/releases/tag/v0.2.3)

## 构建与安装

从本目录运行 `powershell -ExecutionPolicy Bypass -File .\build.ps1`。脚本使用 `%LOCALAPPDATA%\RustGlassAndroid` 下的 JDK 21、SDK API 36 和 Build Tools 36.0.0，首次构建会下载 Gradle 8.13 和 Android/Compose 依赖。

生成文件为 `app/build/outputs/apk/debug/app-debug.apk`。在授权设备上打开 APK 安装，或由设备操作者运行 `adb install -r app/build/outputs/apk/debug/app-debug.apk`。打开「液态玻璃 Compose」。

## 验收步骤

1. 从页面中部上下滚动。观察彩色卡片及其斜线经过底栏时，玻璃内的背景随内容滚动，玻璃外仍显示 Compose 原页面。
2. 点击「探索」「收藏」「动态」「首页」。标题、列表内容、卡片配色和底栏选中项随标签切换。
3. 打开「玻璃设置」，可调整染色不透明度（0–100%）、模糊（0–24 dp）或开关「沉浸光感」。点「完成」返回，在当前标签的不同位置按住并横拖，观察触点附近的轮廓反光。
4. 将应用切到后台再返回，继续滚动并切换标签。

## 接入代码

- `MainActivity.kt` 中，Compose 页面和底部 176 dp 的 `AndroidView` 共用同一个安全区域，玻璃标签通过选择回调更新 Compose 页面。玻璃的 Surface 在窗口内容上方，透明像素可露出页面。
- `ComposeBackdrop.kt` 只录制页面兄弟图层。第二个 GraphicsLayer 按玻璃 View 的实际像素宽高裁剪页面底部，并在截图前降为半分辨率。截图转成从上到下的紧密 RGBA8，在 UI 线程调用 `submitBackdropRgba`。滚动期间合并更新，约每 32 ms 最多读取一次。
- Gradle 的 `sourceSets` 直接编译根项目的 `LiquidGlassView.java`。构建从 `../dist/RustLiquidGlass-0.2.3.apk` 提取三个 ABI 的 `librust_liquid_glass.so`，因此无需重编 Rust 或安装 NDK。
