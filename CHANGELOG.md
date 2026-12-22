# Changelog

User-facing changes are recorded here. Version 0.1.0 summarizes the repository
history before this changelog was introduced; the repository has no release tags.

## 0.5.0 Dec 22, 2026

### Changed

- Add a browser text-input adapter for WASM hosts, with mobile keyboard focus,
  composition, selection and visual viewport reporting.

- Repaint only the caret region on repeated blinks over a stable document.
- Limit concurrent Vello submissions for instances that share a GPU device
  handle when the group has up to 32 painters.
- Reduce CPU work for state patches, typed events, scrolling, image loading,
  virtual lists and text editing. Caret blinking no longer requires layout.
- Reuse the output texture view and expose `Instance::document_revision()`
  so native hosts can skip unchanged editor and accessibility updates.
  See [performance measurements](docs/PERFORMANCE.md#release-measurements).
- Replace the raw host and UI event APIs with typed Rust enums and a TypeScript
  event bridge. See the [event migration guide](docs/MIGRATION.md#typed-events-in-041).
- Upgrade the vendored Blitz engine to 0.3.0-beta.8. Solite now requires Rust
  1.96 or later. Rust APIs that accept or return DOM node IDs use
  `solite::NodeId`, which includes the node's generation.
- Install a `Clipboard` via `Instance::set_clipboard` to enable paste in
  Solite editors. Blitz shell providers use an asynchronous clipboard API.

### Added

- Expose the mobile fullscreen demo's controls to VoiceOver on iOS and iPadOS
  and to TalkBack on Android through AccessKit.
- Add surface-local native keyboard frames, focus sessions for asynchronous IME
  edits, and Solid helpers for keyboard avoidance and chat scroll anchoring.
- Add native editor, toolbar, form, and chat examples to the mobile fullscreen demo.

### Fixed

- Fix double scaling on high-density displays and a duplicate-symbol linker
  error in the iOS demo.
- Keep iOS editor updates in order when native typing overlaps a redraw.
- Close the software keyboard when the iOS demo’s Done button clears focus.
- Preserve the iPad split keyboard across editor redraws.
- Keep the keyboard demo’s editor visible in landscape on iOS and Android.
- Show the Android demo’s keyboard toolbar above the game surface.

- Count overlapping keyboard and safe-area insets once and reveal the focused
  caret inside its scrollport.

- Apply Bevy dashboard button actions in the frame that receives the click
  and update world UI textures before that frame is drawn.

- Reduce the world dashboard's input-to-display delay by limiting queued frames.

- Prefer immediate presentation in the world dashboard when supported.

- Smooth world-space UI text and thin lines as panels shrink on screen, and
  antialias panel edges in the dashboard demo.
- Keep macOS demo and example windows rendering while they move or resize.

- Show a hand cursor over buttons and an I-beam over text fields, including in
  the Bevy world dashboard and the browser driving demo. App CSS can override
  either default.

## 0.4.0 Dec 15, 2026

### Fixed

- Use a WebAssembly-capable archiver when building the browser driving demo so
  QuickJS links on macOS.

- Restore shell clipboard support for text editors and connect the editor demo
  to the system clipboard. Add Cut, Copy, Paste, and Select All to native
  right-click menus in the macOS and Windows editor demos.

- Make WASD move a visible drone in the world dashboard and reduce picking work
  by coalescing consecutive mouse moves before raycasting.

- Detect live-reload changes when the source directory is reached through a
  symlink or a relative path.

- Open the native macOS text-editing menu at the right-click position.

- Build the crates.io package with the published Blitz dependency while
  preserving keyboard and pointer `:focus-visible` behavior.

### Changed

- Link to the browser driving game at the top of the [README](README.md).

- Summarize Solite’s features above the driving demo in the [README](README.md#features).

- Keep IME forwarding optional for custom winit targets and forward text input
  through the driving HUD.

- **Breaking** — Pointer, mouse, touch, wheel and keyboard dispatch return
  `Result<InputResult, InputError>` synchronously. Native painting stays asynchronous.
- **Breaking** — Pointer clicks activate on release over the original control.
  Use `onPointerDown` for immediate actions. See the [migration guide](MIGRATION.md).

### Added

- Add multitouch driving controls and a fullscreen toggle to the browser demo.

- Host the [browser driving demo](https://only-cliches.github.io/solite/) on GitHub Pages and rebuild it when changes land on `main`.

- Route rays and mesh UV hits into world-space UI with per-surface scaling,
  texture sharing and pointer capture. The optional `bevy-world` feature adds
  mesh materials, camera-aware picking, entity state and HUD routing. See the
  [interactive dashboard](WORLD.md).

- Explore hierarchical and tabular data with `TreeView` and `DataGrid`,
  including lazy branches, sorting, filtering, column resizing, selection,
  editable cell templates and accessible row positions.

- Render large collections with `VirtualList` and `VirtualGrid`, measured rows,
  stable scroll anchors, controller navigation and node layout subscriptions.
  See [Virtualized collections](COLLECTIONS.md).

- Edit single-line and multiline text with grapheme-aware selection, wrapping,
  undo, clipboard services, IME composition and accessibility actions.
  See [Editing text](EDITING.md) for the demo and platform adapters.

- Route independent mouse, touch and pen input with per-pointer capture,
  cancellation, local coordinates, event propagation and consumption.
- Query the resolved UI with `hit_test` and validate element handles across updates.

- Navigate menus with directional focus, scoped wrapping, autofocus, modal trapping
  and focus restoration. The optional `gamepad` feature supports desktop, browser
  and Bevy controller input. See the [navigation guide](NAVIGATION.md).
- Support `wasm32-unknown-unknown` with WebGPU. Solite paints into a host-composited
  texture on the calling thread, with bundled UI modules, a Fira Mono fallback,
  and asynchronous HTTP resources.
- Run the driving demo in a browser with the same Rust simulation, 3D scene,
  and interactive HUD as the desktop version.

## 0.3.1 Dec 11, 2016

### Changed

- Readme and documentation clean up.

## 0.3.0 Dec 11, 2016

### Added

- Show hover and pressed feedback on the mobile driving demo's controls.

### Fixed

- Keep the mobile driving demo's HUD at the window size until native surface
  metrics arrive, so the HUD stays visible in desktop mode.
- Align the mobile driving demo's mouse and touch hit areas with its visible
  steering, brake, and GO buttons. Keep the simulation running while controls
  are held and update the HUD's live telemetry text.
- Update the driving demo's button feedback at input time, composite the
  latest HUD paint after acquiring the surface frame, and keep quick taps visible.
- Have `WinitBridge` sample held mouse input on macOS before drawing, so
  controls can respond when window events arrive late. Expose the same input
  handling to hosts with their own hit testing, including the mobile driving demo.
- Load the Android demo's JNI callbacks and report the view's surface size
  after layout, including when the view is resized.
- Use Vulkan for the Android driving demo so the HUD has compute shader support.
- Follow the phone's physical orientation in the Android driving demo.
- Keep the Android driving demo's display awake while it runs.
- Reduce the driving demos' ray tracing and HUD refresh cost, and render the
  Android scene at up to 480 pixels on its longest edge while keeping the HUD
  at full resolution.

## 0.3.0 Dec 11, 2026

### Changed

- **Breaking:** Run each `Instance`'s QuickJS runtime, DOM, layout, and UI
  painting on a dedicated worker thread by default. Tick and input dispatch
  queue work, while `render()` returns the latest completed view. `render()`
  now returns an owned `TextureView`, and `texture()` returns an `Arc<Texture>`
  so the current GPU output can be shared safely with the host. Values passed
  to `Instance::register_synced` must now be `Send + 'static`. Hosts
  reconfiguring a wgpu surface on the same device can bracket that operation
  with `Instance::pause_painting()` and `resume_painting()`.

### Added

- Add `Instance::set_redraw_callback()` so event driven hosts can request a
  redraw after the worker publishes a paint. Use it in the winit examples.
- Run the mobile fullscreen driving demo as a resizable macOS, Windows, or Linux
  desktop window using the same game, renderer, HUD, and winit host.
- Add an XcodeGen project to build and run the mobile fullscreen demo in the
  iOS Simulator.
- Generate QuickJS bindings for Android and iOS targets when building the
  mobile fullscreen demo.
- Port the driving game's simulation and 3D scene to the mobile fullscreen
  demo, with multitouch driving controls and an orientation-aware transparent
  HUD.
- Show live steering, brake, and throttle meters in the mobile fullscreen
  driving HUD.
- Enable system font discovery in the mobile demo so Skia-rendered iOS HUD
  text is shaped into visible glyphs.
- Request the mobile demo's GPU limits from the selected adapter so it starts
  on iOS-class hardware.
- Update the mobile demo's reactive effect to use Solid 2's getter/callback
  form.
- Use Skia for Solite's iOS rendering path so the demo can render on iOS Metal
  devices and simulators without Vello's unsupported indirect dispatch.

### Fixed

- Keep pending JavaScript jobs moving between host ticks, batch input before
  painting, and shut down paused workers when their instance is dropped.
- Keep concurrent state writes ordered and skip redundant updates to
  unchanged values.
- Preserve viewport settings across resizes and reuse textures when their
  physical dimensions stay the same.
- Fetch remote resources outside the UI worker and repaint when they arrive.
- Advance the CSS animation clock and keep painting active transitions on the
  instance worker, fixing driving HUD meter fills that stayed empty after
  their values changed from zero.
- Apply JSX inline style objects as CSS declarations instead of stringifying
  them, restoring dynamic fill widths for the driving game's meters and gauges.
- Include the JavaScript exception message when a component fails to mount.
- Refresh the driving game's HUD texture view each frame so completed worker
  paints update the steering, throttle, and brake meters between HUD ticks.
- Increase contrast on the driving game's idle meter tracks so the bars remain
  visible when their values are zero.

## 0.2.0 Dec 10, 2026

### Added

- Add a fullscreen viewport environment for mobile hosts, including safe-area
  insets, keyboard occlusion, color scheme, orientation, and text scaling, with
  Android and iOS integration scaffolds.
- Add `Instance::register_synced` for sharing Serde values with JavaScript.
  Choose Rust, JS, or shared write authority and subscribe to changes on either
  side. Pending Rust values publish at tick start, and valid JS writes commit
  back to Rust at tick end.
- Add `InstanceConfig::new` with defaults and convenience methods for stylesheets,
  scale factor, and initial state.
- Add `Instance::render_draw` to paint and prepare a positioned texture draw.
- Add the optional `bevy` feature with a 3D overlay plugin, input forwarding,
  state and event access, and a bounded overlay example.
- Add `Instance::resize_with_scale_factor` for window DPI changes.
- Add a README example showing how to embed a game font and use it in CSS.
- Document runtime JSX/TSX and CSS imports, including scaffolded TypeScript
  editor support.
- Add crates.io CLI installation and UI scaffolding steps to the README Quickstart.
- Add a standalone README for the `solite-build` crate and its CLI.
- Explain in the README that Solite includes its own Rust-based JSX/TSX
  compiler and bundler.

### Changed

- Set the core crate's minimum Rust version to 1.87 to match wgpu 30; `solite-build` requires Rust 1.95.
- Set `solite-build` to version 0.2.0 alongside Solite's upcoming crates.io
  release.
- Vendor Solid's JSX compiler core in `solite-build` to remove its Git dependency for crates.io releases.
- Enable the `solite-build` CLI by default for simpler installation; library
  dependencies can disable default features.
- Rewrite the README around embedding a game HUD, including transparent
  compositing, custom fonts, and measured release binary growth with and
  without the JSX compiler.
- Report form labels, control bounds, password roles, and select popup state
  through AccessKit. Honor disabled and read-only controls and make select
  expand and collapse actions idempotent.
- Keep disabled or hidden controls out of tab navigation, support clearing
  boolean form attributes, and preserve selected text after invalid numeric edits.
- Fix a Blitz style invalidation panic when form attributes change before the
  first layout.
- Mount the UI entry module's default-exported component automatically. Remove
  app-level `render()` calls and the `solite-runtime` render export. The entry
  module may import other modules as usual.
- Upgrade the Solid runtime to Solid 2 and use Solid's Rust JSX compiler.
- Upgrade wgpu to 30 and Vello to 0.12, matching the wgpu major version used by
  MECO. Hosts must use compatible wgpu 30 device and texture types.
- Update the vendored Blitz crates from 0.3.0-alpha.4 to 0.3.0-alpha.6.
- Update QuickJS and the JavaScript runtime for Solid 2's reactivity APIs.
- Make `jsx-compiler` opt-in. Enable it for runtime compilation or depend on
  `solite-build` separately in build scripts for precompiled bundles.
- Keep a clipped texture draw at its original scale when it extends beyond the
  target attachment.
- Allow compatible `image` 0.25 updates so host applications can keep their
  existing patch version.
- Remove the vendored JSX compiler snapshot, retaining the fixture inputs and
  their license under `tests/fixtures/solid_universal`.

## 0.1.0 (historical)

- Introduce Solite, an embedded Solid UI rendered with Blitz and Vello to a
  host-owned GPU texture.
- Add `solite-build` for JSX and TypeScript compilation, bundling, and project
  scaffolding, with live source reload and ahead-of-time workflows.
- Add input widgets, select menus, keyboard and pointer routing, accessibility,
  image and font loading, multiple surfaces, and PNG capture.
- Add high-DPI scaling, number input spinners, a driving demo, and examples.
