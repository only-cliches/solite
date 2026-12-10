# Mobile Fullscreen Viewport Demo

This demo shows the mobile contract Solite expects for fullscreen apps:

- native host owns the Android/iOS surface and lifecycle
- native host reports physical surface size, scale, safe area, keyboard inset,
  color scheme, and text scale
- Rust collects those values in `FullscreenViewport`
- the render loop calls `Instance::sync_fullscreen_viewport`

The Rust core is checked on desktop. Android and iOS files are scaffolds for a
real mobile app wrapper; they are intentionally not added to the workspace so
Linux CI does not try to build mobile targets.

## Files

- `src/lib.rs` — shared viewport feed, demo component, JNI/C ABI callbacks
- `src/mobile_winit.rs` — target-gated fullscreen winit/wgpu Solite host
- `src/android.rs` — Android `android_main` entry point
- `src/ios.rs` — iOS `start_solite_mobile_fullscreen_demo` export
- `android/` — NativeActivity manifest, theme, and Kotlin inset reporter
- `ios/` — Swift inset/keyboard/theme reporter

## Shared Flow

Native code calls these Rust exports whenever platform values change:

```text
solite_mobile_set_surface(width_px, height_px, scale)
solite_mobile_set_safe_area(top_px, right_px, bottom_px, left_px)
solite_mobile_set_keyboard_inset(bottom_px)
solite_mobile_set_dark_mode(enabled)
solite_mobile_set_text_scale(scale)
```

The Rust render loop then does:

```rust
apply_pending_platform_values(demo.viewport_mut());
let changed = instance.sync_fullscreen_viewport(demo.viewport_mut());
demo.sync_state(instance.state());
```

The demo stylesheet uses the root variables Solite now exposes, including
`--solite-safe-area-inset-*`, `--solite-keyboard-inset-bottom`, and
`--solite-usable-height`.

## Android

The Android scaffold uses `NativeActivity` plus winit's Android entry point.
Winit 0.30 uses `android-activity = 0.6` internally, so the demo enables
`winit`'s `android-native-activity` feature instead of depending on
`android-activity` directly.

Minimum pieces for a runnable wrapper:

1. Add `android/AndroidManifest.xml`, `android/src/main/res`, and
   `android/src/main/kotlin` to an Android Gradle project.
2. Configure the Rust cdylib output as the native library for the app.
3. Build the Rust library for Android with an NDK linker configured.

Example target build:

```sh
rustup target add aarch64-linux-android
cargo build --manifest-path demos/mobile_fullscreen/Cargo.toml \
  --target aarch64-linux-android --release
```

The Kotlin `SoliteActivity` publishes:

- `View.width` / `View.height` and density as surface size
- `WindowInsets.Type.systemBars()` and `displayCutout()` as safe area
- `WindowInsets.Type.ime()` as keyboard occlusion
- `Configuration.UI_MODE_NIGHT_*` as color scheme
- `Configuration.fontScale` as text scale

## iOS

The iOS scaffold follows winit's static-library model: build the Rust crate for
an iOS target, link the resulting static library into an Xcode app, and call the
exported `start_solite_mobile_fullscreen_demo()` function from the app entry.

Example target build:

```sh
rustup target add aarch64-apple-ios
cargo build --manifest-path demos/mobile_fullscreen/Cargo.toml \
  --target aarch64-apple-ios --release
```

Add `ios/SoliteMobileDemoHost.swift` to the Xcode app to publish:

- `UIView.bounds * screen.scale` as surface size
- `UIView.safeAreaInsets * screen.scale` as safe area
- keyboard frame overlap as keyboard occlusion
- `UITraitCollection.userInterfaceStyle` as color scheme
- `preferredContentSizeCategory` as a text-scale hint

## Local Verification

The portable Rust core can be checked on desktop:

```sh
cargo test --manifest-path demos/mobile_fullscreen/Cargo.toml --lib
```
