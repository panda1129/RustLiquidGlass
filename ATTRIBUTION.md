# Attribution

The refraction and chromatic-dispersion equations in `src/glass.frag` are
adapted from [AndroidLiquidGlass 2.0.2](https://github.com/Kyant0/AndroidLiquidGlass/tree/e09a0cb02de6d566c9de0070fcd3329d759ea005),
`backdrop/src/commonMain/kotlin/com/kyant/backdrop/internal/Shaders.kt`,
Copyright 2025 Kyant, under the Apache License, Version 2.0.

This source snapshot includes a generated wallpaper and a geometric tab mask.

The gesture and spring behavior in `src/glass.rs` follows the same release's
`LiquidBottomTabs.kt`, `DampedDragAnimation.kt`, `DragGestureInspector.kt`,
and `InteractiveHighlight.kt`.
`src/glass/animation.rs` adapts the AndroidX Compose spring simulation,
duration estimation, and LSQ2 velocity tracker. Copyright 2020 The Android
Open Source Project, Apache License, Version 2.0.
The Rust/GLES renderer reconstructs the visible panel and the separate
backdrop sampled by the moving capsule. See LICENSE for the Apache License,
Version 2.0.
