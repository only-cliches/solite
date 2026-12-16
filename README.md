# Solite

**[Play the driving game in your browser](https://only-cliches.github.io/solite/)**

Solite is a lightweight alternative to embedding Chromium for game UI. Write a HUD, inventory, or menu in JSX/HTML and CSS, then draw it over your 3D scene with the same wgpu device your game already uses. Your game owns the window, input, and frame loop.

## Features

- **Rust toolchain.** Compile and bundle JSX, TSX, and CSS with Cargo, without Node.js or Bun. Reload edits while your game runs.
- **Bi-directional Reactive state.** Update from Rust and send UI events back to your game.
- **Overlays and [world-space UI](docs/WORLD.md).** Draw a HUD over the scene or put interactive controls on a 3D mesh in Bevy or your own engine.
- **Input.** Drag items with a mouse, touch, or pen and [navigate menus](docs/NAVIGATION.md) with a keyboard or controller.
- **Accessible controls.** Expose [text fields](docs/EDITING.md), sliders, checkboxes, and other HTML-style controls to screen readers through AccessKit.
- **[Virtualized collections](docs/COLLECTIONS.md).** Display large inventories, skill trees, and tables without rendering every item at once.
- **Cross-platform support.** Target Windows, macOS, Linux, iOS, iPadOS, Android, and [WebAssembly with WebGPU](#webassembly-with-webgpu).
- **[Small Binary size](#release-binary-size).** Precompiled UI added about 20 MiB to our Linux wgpu test application.

![Solite driving demo with a live HUD over a 3D road scene](demo.gif)

## Try the driving demo

Run the demo from the repository root.

```sh
cargo run -p solite-drive-game
```

Drive with the arrow keys. The speedometer reads from the Rust simulation, and dragging the speed-limit slider sends a new cap back to the car. You can edit the HUD’s TSX and CSS while the debug build is running. [Driving demo](demos/drive_game)

### WebAssembly with WebGPU

[Play the driving demo on GitHub Pages](https://only-cliches.github.io/solite/) to see the same Rust simulation, shaders, and TSX HUD share one canvas. You can also [build and serve it locally](demos/drive_game#build-locally).

For your own game, target `wasm32-unknown-unknown` and use the build script and `Instance::new_from_virtual_files` from the quickstart below. Initialize your WebGPU device asynchronously. Solite runs QuickJS, Blitz, and Vello inside the Wasm application. The browser DOM plays no part in UI layout, input hit testing, or rendering.

- **Composition.** Call `ui.tick()` and `ui.render()` on the host thread. The returned `wgpu::TextureView` can be sampled on 3D geometry or composited in any pass. For the overlay helper, call `ui.render_draw(...)` in place of `ui.render()`. Web rendering is synchronous, so cache the result between updates.
- **Input.** Forward events in logical pixels as on desktop. The optional `winit` bridge works on the web.
- **Fonts and assets.** The web build includes [Fira Mono](assets/FiraMono-LICENSE) for generic CSS font families. Register custom fonts and images from bytes. Set `InstanceConfig::base_url` to an absolute HTTP(S) URL to resolve relative remote resources. Browser Fetch permissions apply.
- **Native-only workflows.** Filesystem mounting, watching, and blocking GPU readback are unavailable in the browser. Use precompiled bundles and keep calling `tick()` for pending jobs, animation, and asynchronous resources.

## Quickstart: Add a HUD to your game

Install the `solite-build` CLI and scaffold the UI files:

```sh
cargo install solite-build
solite-build init ui
```

This creates `ui/index.tsx`, `ui/styles.css`, `ui/tsconfig.json`, and `ui/runtime.d.ts` for editor/type-checking support.

Use Solite as a runtime dependency and its JSX/TSX compiler as a Cargo build dependency. This compiles your JSX/CSS at build time and saves the files into your binary. For the optional workflow that links the compiler into your game and loads TSX/CSS files dynamically, see [runtime compilation](#optional-compile-jsxtsx-from-files-at-runtime) below.

```toml
[dependencies]
solite = "0.4.0"

[build-dependencies]
solite-build = { version = "0.4.0", default-features = false }
```

Replace the scaffolded `ui/index.tsx` with your component. It can import other components and stylesheets.

```tsx
import "./styles.css";

export default function Hud() {
  return (
    <div class="telemetry">
      <span>{() => Math.round(Number(globalThis.state.speedMph ?? 0))} mph</span>
      <button onClick={() => sendEvent("pause", "{}")}>Pause</button>
    </div>
  );
}
```

Give the panel a translucent background in `ui/styles.css`. The rest of the HUD stays transparent, so the road is visible around the panel and through its background.

```css
.telemetry {
  position: absolute;
  top: 16px;
  left: 16px;
  padding: 12px;
  color: white;
  background: rgba(12, 18, 24, 0.75);
}
```

Add a build script at the root of your game crate (`build.rs`).

```rust
fn main() {
    solite_build::workflow::bundle_for_cargo("ui", "hud.rs").expect("bundle HUD");
}
```

At startup, mount the bundle with your shared wgpu device and queue. Pass the window dimensions in logical pixels and its scale factor for high-DPI displays.

```rust
mod hud {
    include!(concat!(env!("OUT_DIR"), "/hud.rs"));
}

let config = solite::InstanceConfig::new(device.clone(), queue.clone(), width, height)
    .with_scale_factor(scale_factor);
let (mut ui, mut events) = solite::Instance::new_from_virtual_files(config, hud::modules())?;
let blit = solite::gpu::BlitContext::new(&device, target_format);
```

### Composite over a 3D scene

Draw the 3D scene first. Before presenting the frame, blend the HUD into the same color attachment. `LoadOp::Load` preserves the scene pixels already there. The UI texture stays on the GPU throughout the composite.

```rust
ui.state().set("speedMph", speed_mph.into());
ui.tick();

let draw = ui.render_draw(0, 0, frame_width, frame_height);
blit.encode_blit_to_view(
    &device, &mut encoder, &frame_view, frame_width, frame_height,
    &[draw], wgpu::LoadOp::Load,
);
```

The draw rectangle is in physical pixels. If the scene animates while the HUD stays still, keep the last draw and composite it each frame. Refresh it on the first frame, when the HUD needs painting (`ui.tick().needs_paint`), or when its size changes. The driving demo shows how to run the HUD and the scene at different refresh rates. [Frame loop](demos/drive_game/src/main.rs)

### Use your game’s fonts

Bundle a font with your game and register it on the mounted instance before the first render. This example assumes `src/main.rs` and `assets/Cockpit.otf`:

```rust
let font = include_bytes!("../assets/Cockpit.otf");
ui.register_font_bytes("Cockpit", font.to_vec(), solite::FontFormat::Opentype);
```

For example, use the registered family for a game's loading screen title:

```tsx
export default function LoadingScreen() {
  return (
    <main class="loading-screen">
      <h1>ORBITAL</h1>
      <p>All systems online</p>
    </main>
  );
}
```

Style the title with that family in your HUD stylesheet:

```css
.loading-screen h1 {
  font-family: "Cockpit", sans-serif;
  letter-spacing: 0.08em;
}
```

Solite accepts TTF, OTF, WOFF, and WOFF2. Use `ui.register_font_from_path("Cockpit", path)?` for a font distributed as a separate file. The default `with_system_fonts` feature also makes installed OS fonts available. [Custom font example](examples/custom_font.rs)

### Connect input, events, and state

Input dispatch returns `Result<InputResult, InputError>`. Check `consumed` before passing an event to gameplay. See the [0.4 migration guide](docs/MIGRATION.md) for pointer capture, multitouch, and release-based clicks.

- **Accessible controls and pointer interactions.** Use familiar HTML5-style text fields, sliders, checkboxes, radio buttons, and select menus, with form semantics exposed through AccessKit. Forward mouse and touch input for interactions such as dragging sliders, scrollbars, and custom UI elements. The optional `winit` bridge translates window events, and `a11y` connects the UI to screen readers. [Form controls](examples/kitchen_sink.rs) · [Accessibility and touch](examples/a11y_touch.rs)
- **Game events.** The HUD above reads `speedMph` from the reactive state store. Clicking Pause calls `sendEvent`. Drain the receiver returned at mount with `events.try_recv()` and handle the event named `"pause"` in your game. [HUD state and event handling](demos/drive_game/src/hud.rs)
- **Shared settings.** Register a Serde value with `ui.register_synced(name, value, mode)?`. Choose `SyncMode::Rust`, `SyncMode::Js`, or `SyncMode::Shared` to control who can write after initialization. Each tick publishes queued Rust values first, then validates and commits JS replacements for Rust to read before the next tick. Use the Rust handle’s `get`, `set`, and `on_change` methods or import `synced` from `solite-runtime` for reactive `get`, `set`, and `onChange` in JS.

See [Virtualized collections](docs/COLLECTIONS.md) for large lists, grids, trees, tables, measurement and scrolling.

See [Editing text](docs/EDITING.md) for single-line and multiline fields, host clipboard services and IME adapters.

See [Controller and keyboard navigation](docs/NAVIGATION.md) for the settings demo, directional focus, dialogs and optional gamepad polling.

## Release binary size

| What you ship | Stripped executable | Added to the wgpu host |
| --- | ---: | ---: |
| wgpu host alone | 4.15 MiB | — |
| Host + Solite with precompiled UI | 24.38 MiB | **20.23 MiB** |
| Host + Solite with runtime JSX/TSX compilation | 30.50 MiB | **26.35 MiB** |

Linking and using the compiler at runtime added **6.13 MiB** over the precompiled build. The probe initializes wgpu in all three builds and mounts, ticks, and renders a small UI in the Solite builds. Measurements used Linux x86-64, Rust 1.99.0, wgpu 30.0.2, Cargo’s default release profile, and Solite’s default features. Your game’s delta depends on shared dependencies, target, and linker settings. Run `./scripts/measure_binary_size.sh` on Linux to repeat the comparison. [Measurement script](scripts/measure_binary_size.sh)

## Integrations and tooling

| Cargo feature | When to enable it |
| --- | --- |
| `with_system_fonts` (default) | Resolve CSS font families against fonts installed on the system. |
| `jsx-compiler` | Compile JSX/TSX at runtime, including when using `SourceProject::mount_live` and watching the source directory during development. |
| `winit` | Forward winit window events to a Solite instance. |
| `a11y` | Connect a winit window to screen readers through AccessKit. Enables `winit`. |
| `gamepad` | Poll desktop or web gamepads and map controller input to navigation. |
| `bevy-world` | Bind interactive Solite textures to Bevy meshes and route camera and controller rays. |
| `bevy` | Composite a Solite overlay onto a Bevy 0.20 3D camera. |
| `capture` | Read the rendered texture back to a PNG, including from a headless instance. |

For Bevy, add `SolitePlugin` after `DefaultPlugins` and mark a 3D camera with `SoliteCamera`. The plugin composites after 3D post-processing and exposes HUD events as `SoliteEvent` messages. The overlay forwards mouse, wheel, touch, keyboard and IME events. Screen-reader forwarding is still pending for Bevy. Run `cargo run -p solite-bevy-demo` to try it. [Bevy overlay example](demos/bevy_overlay/src/main.rs)

For interactive meshes, see [World-space UI](docs/WORLD.md). Run the dashboard and settings example with `cargo run --release --example world_dashboard --features bevy-world-demo`. Custom engines can use `solite::world` without enabling Bevy.

### Mobile fullscreen and desktop driving demo

[`demos/mobile_fullscreen`](demos/mobile_fullscreen) shows how Android and iOS
hosts feed fullscreen platform values into Solite: physical surface size, device
scale, safe-area insets, virtual keyboard occlusion, color scheme, and text
scale. It also runs the same driving game, wgpu scene, and transparent Solite HUD
in a resizable macOS, Windows, or Linux window. Run it with
`cargo run --manifest-path demos/mobile_fullscreen/Cargo.toml --features desktop`.

The CLI includes TypeScript declarations, CSS, and templates for live mounting and release bundles. The Solid 2 runtime ships prebuilt, and the Rust-based JSX compiler handles TSX without a Node.js build step. [Project templates](solite-build/templates)

### Optional: compile JSX/TSX from files at runtime

By default, Solite compiles and embeds the JSX/TSX modules and CSS in your game binary. To load UI source files dynamically instead, enable the optional `jsx-compiler` feature as a regular dependency. This links `solite-build` into the game binary and reads TSX and CSS files from disk at runtime, so you can edit them after building the game without rebuilding. Keep the source files available at the configured path. Runtime compilation adds about 6 MB to the binary.

```toml
[dependencies]
solite = { version = "0.4.0", features = ["jsx-compiler"] }
```

Use the `ui/` files scaffolded in the Quickstart, or run `solite-build init ui` for a fresh source directory. The scaffold includes `index.tsx`, `styles.css`, `tsconfig.json`, and `runtime.d.ts` (plus example host files). The TypeScript config and declarations provide editor and type-checking support for Solite's runtime; the runtime compiler does not read them. Keep the UI source files on disk at the path passed to `SourceProject` so they can be edited after building the game.

The entry module can import JSX/TSX modules and CSS files:

```tsx
// ui/index.tsx
import "./styles.css";
import Status from "./components/status";

export default function Hud() {
  return <Status />;
}
```

```tsx
// ui/components/status.tsx
export default function Status() {
  return <div class="status">Systems online</div>;
}
```

```css
/* ui/styles.css */
.status { color: white; background: rgba(12, 18, 24, 0.75); padding: 12px; }
```

Mount from the directory to compile the entry module and its imports while the game runs. The [`SourceProject::mount_live` API](src/workflow.rs) also supports watcher-based development reloads.

```rust
use solite::workflow::SourceProject;

let project = SourceProject::new("ui");
let (mut ui, mut events) = project.mount_live(config)?;
```

Solite is in alpha. The core crate requires Rust 1.87+ and wgpu 30. The `jsx-compiler` feature and `solite-build` require Rust 1.95+; the Bevy feature requires Rust 1.97.1+. [Examples](examples) · [Changelog](CHANGELOG.md) · [MIT license](LICENSE)
