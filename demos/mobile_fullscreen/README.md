# Mobile Fullscreen Viewport Demo

This demo ports Solite's driving game to a fullscreen mobile host. It also
shows the mobile contract Solite expects for fullscreen apps:

- native host owns the Android/iOS surface and lifecycle
- native host reports physical surface size, scale, safe area, keyboard inset,
  color scheme, and text scale
- Rust collects those values in `FullscreenViewport`
- the render loop calls `Instance::sync_fullscreen_viewport`

The Rust core is checked on desktop. The iOS folder includes an XcodeGen project
that builds and launches the demo in the iOS Simulator. Android remains a
wrapper scaffold. This demo is intentionally not added to the workspace so
Linux CI does not try to build mobile targets.

## Files

- `src/lib.rs` — shared viewport feed, demo component, JNI/C ABI callbacks
- `src/mobile_winit.rs` — fullscreen winit/wgpu host, driving simulation,
  multitouch controls, and scene/HUD compositing
- `src/android.rs` — Android `android_main` entry point
- `src/ios.rs` — iOS `start_solite_mobile_fullscreen_demo` export
- `android/` — NativeActivity manifest, theme, and Kotlin inset reporter
- `ios/` — XcodeGen project, iOS app entry point, and Swift inset/keyboard/theme reporter

## Desktop

The same Rust game simulation, wgpu scene renderer, Solite HUD, and winit event
loop can also run as a resizable desktop window on macOS, Windows, and Linux.
Use the arrow keys or click and hold the on-screen buttons to steer, brake,
and accelerate. Press Escape or close the window to exit.

```sh
cargo run --manifest-path demos/mobile_fullscreen/Cargo.toml --features desktop
```

Add `--release` for an optimized build. The desktop target uses the shared winit
host directly, so the mobile app and desktop app stay on the same rendering and
gameplay path.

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

The mobile HUD shows speed, heading, and position over the driving scene. Solite
pointer controls steer, brake, and accelerate, including independent
simultaneous touches; arrow keys work when a keyboard is connected. The HUD and
controls respond to the live viewport dimensions, safe areas, and portrait or
landscape orientation. Solite renders its
transparent HUD over the game's 3D scene, which is drawn first into the same
host-owned surface. Android renders the ray-traced scene at up to 480 pixels on
its longest edge and scales it to the display; the HUD remains at full display
resolution.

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
ANDROID_SDK="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
ANDROID_NDK="${ANDROID_NDK_HOME:-$(find "$ANDROID_SDK/ndk" -mindepth 1 -maxdepth 1 -type d | sort | tail -n 1)}"
case "$(uname -s)-$(uname -m)" in
  Darwin-arm64)
    HOST_TAG=darwin-arm64
    [ -d "$ANDROID_NDK/toolchains/llvm/prebuilt/$HOST_TAG" ] || HOST_TAG=darwin-x86_64
    ;;
  Darwin-x86_64) HOST_TAG=darwin-x86_64 ;;
  Linux-x86_64) HOST_TAG=linux-x86_64 ;;
  Linux-aarch64) HOST_TAG=linux-aarch64 ;;
  *) echo "Unsupported NDK host: $(uname -s)-$(uname -m)" >&2; exit 1 ;;
esac
ANDROID_BIN="$ANDROID_NDK/toolchains/llvm/prebuilt/$HOST_TAG/bin"
ANDROID_SYSROOT="$ANDROID_NDK/toolchains/llvm/prebuilt/$HOST_TAG/sysroot"
CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$ANDROID_BIN/aarch64-linux-android24-clang" \
CC_aarch64_linux_android="$ANDROID_BIN/aarch64-linux-android24-clang" \
AR_aarch64_linux_android="$ANDROID_BIN/llvm-ar" \
BINDGEN_EXTRA_CLANG_ARGS="--target=aarch64-linux-android24 --sysroot=$ANDROID_SYSROOT" \
cargo build --manifest-path demos/mobile_fullscreen/Cargo.toml \
  --target aarch64-linux-android --release
```

The NDK can stay out of `PATH`; the command uses `ANDROID_HOME` or
`ANDROID_NDK_HOME` to find its LLVM toolchain. QuickJS bindings are generated
for the Android target during the build.

The Kotlin `SoliteActivity` publishes:

- `View.width` / `View.height` and density as surface size
- `WindowInsets.Type.systemBars()` and `displayCutout()` as safe area
- `WindowInsets.Type.ime()` as keyboard occlusion
- `Configuration.UI_MODE_NIGHT_*` as color scheme
- `Configuration.fontScale` as text scale

## iOS Simulator

The included XcodeGen project follows winit's static-library model and calls
the exported `start_solite_mobile_fullscreen_demo()` function from `main.m`.
The simulator build enables QuickJS binding generation because `rquickjs` does
not ship bindings for Rust's iOS Simulator target triple.

Install the simulator Rust target and XcodeGen, then generate and run the app:

```sh
rustup target add aarch64-apple-ios-sim
brew install xcodegen
cd demos/mobile_fullscreen/ios
xcodegen generate
xcodebuild -project SoliteMobileDemo.xcodeproj \
  -scheme SoliteMobileDemo -configuration Release \
  -destination 'platform=iOS Simulator,name=iPhone 17' \
  -derivedDataPath build/DerivedData build
open SoliteMobileDemo.xcodeproj
# In Xcode, select an iPhone Simulator and click Run.
```

To launch from the command line, boot an available iPhone simulator and install
the app built above:

```sh
SIMULATOR_ID="$(xcrun simctl list devices available | awk -F '[()]' '/iPhone 17 \(/ { print $2; exit }')"
xcrun simctl boot "$SIMULATOR_ID"
xcrun simctl install "$SIMULATOR_ID" \
  build/DerivedData/Build/Products/Release-iphonesimulator/SoliteMobileDemo.app
xcrun simctl launch "$SIMULATOR_ID" dev.solite.mobile-fullscreen-demo
```

The Xcode build phase compiles the Rust static library automatically. On iOS,
Solite uses its Skia renderer with system font discovery enabled, while the
drive game draws its scene with wgpu.
The included Swift host reports:

- `UIView.bounds * screen.scale` as surface size
- `UIView.safeAreaInsets * screen.scale` as safe area
- keyboard frame overlap as keyboard occlusion
- `UITraitCollection.userInterfaceStyle` as color scheme
- `preferredContentSizeCategory` as a text-scale hint

CoreSimulator's Metal adapter does not expose the indirect dispatch used by
Vello, so the iOS target uses Skia to render Solite's transparent HUD. The
driving scene remains a wgpu render pass behind that HUD.

## Local Verification

The portable Rust core can be checked on desktop:

```sh
cargo test --manifest-path demos/mobile_fullscreen/Cargo.toml --lib
```

Use **Keyboard demo** in the HUD to exercise native form and chat input, keyboard geometry, and the app overlay. See [mobile keyboard hosting](../../docs/MOBILE_KEYBOARD.md) for adapter integration and release checks.
