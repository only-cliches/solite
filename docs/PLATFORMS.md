# Platform support

Solite renders UI to a wgpu texture on Windows, macOS, Linux, iOS, iPadOS,
Android, and browsers with WebGPU. The host owns the window or canvas, forwards
input, drives the frame loop, and composites the texture. Follow the
[README quickstart](../README.md#quickstart-add-a-hud-to-your-game) for the
shared setup.

## Windows, macOS, and Linux

- Enable the `winit` feature to forward window events through `WinitBridge`.
  Pass layout and pointer coordinates in logical pixels and use the window's
  scale factor for the output texture. Call `sync_ime_window` after focus or
  caret changes so the OS can place its input method candidate window.
- Enable `a11y` to connect a winit window to platform screen readers through
  AccessKit. Install a host clipboard with `Instance::set_clipboard` for
  clipboard editing. The editor examples use the system clipboard and show
  native text context menus on macOS and Windows. See [Editing text](EDITING.md).
- On macOS, timer-driven winit hosts can use
  `next_pointer_poll_deadline` and `poll_pointer` to handle delayed mouse
  button events while the window is idle.
- The optional `gamepad` feature uses the native gamepad backend on desktop.
  On Linux, install the libudev development package when enabling it. The
  browser build uses the Gamepad API. See [Navigation](NAVIGATION.md#polling-and-bindings).

The [mobile fullscreen demo](../demos/mobile_fullscreen#desktop) also runs
as a resizable desktop window with
`cargo run --manifest-path demos/mobile_fullscreen/Cargo.toml --features desktop`.

## iOS, iPadOS, and Android

Publish physical drawable size, display scale, safe-area insets, color scheme,
and text scale from the native host. Use `FullscreenViewport` to convert
physical dimensions to logical units, then apply them with
`Instance::sync_fullscreen_viewport`. Send keyboard occlusion separately as
surface-local geometry through `set_keyboard_frame`. Hosts that only report
a bottom inset can use the scalar inset API. See
[Mobile keyboard hosting](MOBILE_KEYBOARD.md) for focus sessions, IME
composition, keyboard-aware layout, and device checks.

### GPU submission

Share the same `Arc<wgpu::Device>` across instances on a native Vello host
so their submissions use the same device schedule. The schedule limits
parallel submissions in groups of up to 32 painters. Larger groups keep
parallel submission. See [composition benchmarks](PERFORMANCE.md#stage-6--composition-and-damage).

### Reusing published state

The fullscreen demo compares `Instance::document_revision()` before requesting
editor or accessibility data. A caret blink can publish new pixels with the
same revision. Check after worker publication, refresh on adapter activation
or recreation, and always process pending edit acknowledgments and actions.
A revision can change even when the serialized editor stays identical.
Compare the editor fields before encoding them again.

### Screen readers

The fullscreen demo enables Solite's `a11y` feature and uses AccessKit's
native adapters to expose the same roles, labels, values, and actions to
VoiceOver on iOS and iPadOS and to TalkBack on Android 10 and later. The
adapters expose focus and activation separately so exploring controls with a
screen reader does not change the text input session. Keyboard accessories
remain native controls. Text entry goes through the native keyboard. The
virtual fields currently lack direct TalkBack set-text actions and a
VoiceOver handoff to the underlying UIKit text responder.

Custom hosts can use `Instance::accessibility_tree` after layout and send
requests back to `Instance::perform_accessibility_action` on the instance's
owning thread. Pass the tree in physical pixels to both adapters. The iOS
adapter converts positions to UIKit points using the host view's scale.
Attach the Android adapter to an app-owned view that covers the drawable
surface. The fullscreen demo uses AccessKit's embedded Android delegate
with its `NativeActivity` host.

### iOS and iPadOS

- The fullscreen demo uses an XcodeGen project that links a Rust static
  library. Its Apple Silicon simulator build targets `aarch64-apple-ios-sim`
  and generates QuickJS bindings at build time.
- Solite paints UI with Skia on this target and uploads the result to the
  host's wgpu texture. The host can still render the scene and composite the
  UI with wgpu. Opaque pixels skip alpha conversion. Stable caret blinks can
  reuse a cached region through a GPU texture copy. Other changes still upload
  the full surface. See [performance checks](PERFORMANCE.md#caret-damage).
- The Swift adapter uses UIKit for native text entry. The demo reads keyboard
  geometry from its view's keyboard layout guide so floating keyboards can
  report local occlusion without resizing the full window.

[Simulator build instructions](../demos/mobile_fullscreen#ios-simulator) ·
[Swift text input adapter](../platform/ios)

### Android

- The fullscreen demo uses `NativeActivity` and winit. Build the Rust
  `cdylib` with the Android NDK, then bundle it alongside the manifest,
  resources, and Kotlin host. The NDK linker and sysroot are also used to
  generate QuickJS bindings for the target.
- The fullscreen demo uses Vulkan for Vello's compute pipeline. For emulator
  testing, use an emulator build and system image that support Vulkan for
  the chosen virtual device.
- The Kotlin adapter forwards text through Android's `InputConnection`.
  Android 11 and later use IME insets and animation callbacks. Older
  versions use settled geometry from the visible window frame.

[Android build instructions](../demos/mobile_fullscreen#android) ·
[Kotlin text input adapter](../platform/android)

## WebAssembly with WebGPU

Use a WebGPU-capable browser. Target `wasm32-unknown-unknown`, precompile the
UI bundle with the [quickstart build script](../README.md#quickstart-add-a-hud-to-your-game),
and mount it with `Instance::new_from_virtual_files`. Initialize the WebGPU
device asynchronously. QuickJS, Blitz, and Vello run inside the Wasm
application and handle UI layout, hit testing, and rendering.

- **Composition.** Call `ui.tick()` and `ui.render()` on the browser host
  thread. Sample the returned `wgpu::TextureView` on 3D geometry or composite
  it in a render pass. Use `ui.render_draw(...)` for the overlay helper.
  Solite's render call is synchronous on Wasm, so reuse the texture between
  UI updates.
- **Input.** Forward events in logical pixels. The optional winit bridge
  works on the web. Create `solite::web_keyboard::WebKeyboard` with the
  canvas element and call `sync(&mut instance)` after forwarding pointer
  events and on each frame. Use `WebKeyboard::with_wake` to request a redraw
  when an idle host receives browser input or viewport changes. Call `sync`
  synchronously during the pointer gesture so mobile browsers can open the
  software keyboard. Drop the adapter when
  removing the surface. The adapter supplies text, composition, selection,
  input traits and keyboard overlap from the Virtual Keyboard API when
  available, falling back to `visualViewport`. It does not change the browser's
  keyboard overlay policy. Browser-resized canvases may already exclude the keyboard, resulting in
  zero reported overlap. Browser keyboard behavior and clipboard permissions
  depend on the browser and operating system. For an end-to-end check, open
  the local drive demo in Chromium with remote debugging on port 9224 and run
  `node platform/web/keyboard_e2e.mjs`. The adapter's browser input path was
  exercised on iPhone 17, iPad mini A17 Pro and iPad mini 6 simulators in
  portrait and landscape, and on Android 13 and 17 emulators. A separate
  [null-GPU test host](../platform/web/test_host/README.md) also exercises
  Solite hit testing and text entry on those five simulators and emulators in
  portrait and landscape, including taps outside the input. It does not verify
  rendered pixels. The full
  Solite demo passed the Chromium WebGPU test on desktop. Full demo testing
  on these mobile simulators is limited by unavailable WebGPU adapters.
  Android 17's Chrome 145 and a Chromium 162 snapshot both returned no
  adapter, including a compatibility-mode request in Chromium. WebKit's own simulator tests also document missing adapters in this
  configuration. [WebKit test change](https://chromium.googlesource.com/external/github.com/WebKit/webkit/+/f8a8c64b76c28b76b1feac1deba7b74e726b2afe)
- **Fonts and assets.** The web build includes
  [Fira Mono](../assets/FiraMono-LICENSE) for generic CSS font families.
  Register custom fonts and images from bytes. Set `InstanceConfig::base_url`
  to an absolute HTTP(S) URL to resolve relative resources. Browser Fetch
  permissions apply.
- **Files and readback.** Filesystem mounting, file watching, and blocking GPU
  readback are unavailable in the browser. Use precompiled bundles and keep
  calling `tick()` for pending jobs, animation, and asynchronous resources.

The driving demo shows a Rust simulation, shaders, and a Solite UI sharing one
WebGPU canvas. Its build guide lists the Clang, LLVM archiver, and
`wasm-bindgen` prerequisites. [Play the driving demo](https://only-cliches.github.io/solite/) ·
[Build and serve it locally](../demos/drive_game#build-locally)
