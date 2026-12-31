# Rust 液态玻璃底栏接入

[0.2.3 安装包](https://github.com/panda1129/RustLiquidGlass/releases/tag/v0.2.3) · [Android 组件](android/java/dev/rustliquidglass/host/LiquidGlassView.java) · [Views 示例](android/java/dev/rustliquidglass/host/HostDemoActivity.java) · [Rust JNI](src/host.rs)

## Android Views

把 `LiquidGlassView.java` 连同目标 ABI 的 `librust_liquid_glass.so` 放入应用。标准 Gradle 应用使用 `src/main/jniLibs/<abi>/` 存放预编译库。组件需要 Android API 24 和 OpenGL ES 3.0。调用公开方法时使用 UI 线程。旧示例和组件共用渲染器、手势与弹簧实现。

把底栏放在与页面同一窗口、靠底部的区域。示例在 `FrameLayout` 中先放页面，再放 176 dp 高的底栏 View。软件背景源是覆盖同一区域的独立、不透明页面子树，避免把玻璃本身录入背景。GL Surface 位于 Activity 自己的 Views 上方，常规页面内遮罩、浮层和转场要在目标 App 中验收合成层级。

```java
glass.setTabs(Arrays.asList(
        new LiquidGlassView.Tab("首页", homeIcon),
        new LiquidGlassView.Tab("探索", exploreIcon),
        new LiquidGlassView.Tab("收藏", savedIcon)
), selectedIndex);
glass.setOnSelectionChangedListener(this::navigateToTab);
glass.setBackdropSource(pageView);
glass.setBackdropScale(0.5f);
glass.setMaterial(0.32f, 12f);
```

在页面滚动、布局或内容变更后调用 `glass.invalidateBackdrop()`。Activity 恢复和暂停时分别转发 `onResume()` 和 `onPause()`。

| 接口 | 行为 |
| --- | --- |
| `setTabs(tabs, selectedIndex)` | 1–16 项，每项由文字和单色 Drawable 图标组成。在运行时替换列表时由调用方给出有效选中项。窄屏需验收文字和触控尺寸 |
| `setSelectedTab(index)` | 从导航状态驱动底栏，调用本身不触发用户选择回调 |
| `setOnSelectionChangedListener(listener)` | 处理点选、拖动或无障碍选择带来的标签变化 |
| `setMaterial(tint, blurDp)` | 染色比例 0–1，模糊 0–24 dp。降低染色会保留更多背景颜色。0 dp 模糊保留背景细节及折射，同时跳过背景模糊 pass |
| `setImmersiveLightEnabled(enabled)` | 默认开启斜面高光和随触点移动的轮廓反射。关闭后使用 0.2.0 光感 |
| `setBackdropScale(scale)` | 软件 View 背景捕获比例，范围 0.25–1。默认 0.5，适合带模糊的底栏，追求无模糊细节时可调高 |
| `submitBackdropRgba(width, height, pixels)` | 接收从上到下紧密排列的、不透明 RGBA8。像素覆盖与玻璃 View 相同的坐标范围，可降采样。提交会复制数据，并切换为调用方负责更新背景 |

开启 R8 压缩的宿主需保留 JNI 绑定类名与 native 方法名。

```proguard
-keep class dev.rustliquidglass.host.LiquidGlassView {
    native <methods>;
}
```

## Kotlin Compose

[Compose APK](https://github.com/panda1129/RustLiquidGlass/releases/tag/v0.2.3) · [构建说明](compose-sample/README.md) · [页面和导航接线](compose-sample/app/src/main/kotlin/dev/rustliquidglass/compose/sample/MainActivity.kt) · [背景裁剪与提交](compose-sample/app/src/main/kotlin/dev/rustliquidglass/compose/sample/ComposeBackdrop.kt)

用 `AndroidView` 承载 `LiquidGlassView`，把选中项对应到你自己的导航状态。示例用两个 GraphicsLayer 录制页面并裁出玻璃背后的部分，按半分辨率读回后调用 `submitBackdropRgba`。滚动期间合并待处理的背景更新。此示例采用位图读回路径，背景的细节和更新延迟取决于裁剪分辨率和采样频率。

## 背景来源与性能

软件 Canvas 路径适用于能绘制到 Bitmap 的 Android View 内容。独立 Surface 的视频、相机和受保护画面需要宿主提供对应的像素来源。具有硬件专用绘制内容的页面要先验证软件捕获效果。颜色和模糊可以分别调整。即使没有染色和模糊，两层玻璃仍保留折射、边缘和选中状态。

采样内容与采样频率由宿主控制。静态页面可复用上传后的背景。持续滚动时，这次的接入路径包含页面绘制或读回、CPU 像素复制、新纹理上传及系统合成。接真实 App 后，应在同一设备和页面分别测滚动与静态背景上的拖动，再判断 CPU、GPU 开销和功耗。
