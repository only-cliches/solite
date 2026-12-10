# Solite

Solite is a lightweight alternative to embedding Chromium for game UI. Write a HUD, inventory, or menu in JSX/HTML and CSS, then draw it over your 3D scene with the same wgpu device your game already uses. Your game owns the window, input, and frame loop.

Supports **iOS, iPadOS, Android, Windows, macOS, and Linux**.

Accessible HTML5-style inputs and mouse and touch support make interactive controls and drag-and-drop UI feel at home in your game.

QuickJS runs the components, Blitz lays out the HTML and CSS, and Vello paints a transparent GPU texture. You can ship the UI and your own fonts inside the game executable. Super lightweight, Solite just adds **20 MB** to your binary size.

![Solite driving demo with a live HUD over a 3D road scene](demo.gif)

## Try the driving demo

Run the demo from the repository root.

```sh
cargo run -p solite-drive-game
```

Drive with the arrow keys. The speedometer reads from the Rust simulation, and dragging the speed-limit slider sends a new cap back to the car. You can edit the HUD’s TSX and CSS while the debug build is running. [Driving demo](demos/drive_game)

## Add a HUD to your game

Use Solite as a runtime dependency and its JSX/TSX compiler as a Cargo build dependency. This compiles the UI when you build the game and keeps the compiler out of the shipped executable.

```toml
[dependencies]
solite = { git = "https://github.com/only-cliches/solite" }

[build-dependencies]
solite-build = { git = "https://github.com/only-cliches/solite" }
```

Default-export the component Solite should mount from `ui/index.tsx`. It can import other components and stylesheets.

```tsx
import "./hud.css";

export default function Hud() {
  return (
    <div class="telemetry">
      <span>{() => Math.round(Number(globalThis.state.speedMph ?? 0))} mph</span>
      <button onClick={() => sendEvent("pause", "{}")}>Pause</button>
    </div>
  );
}
```

Give the panel a translucent background in `ui/hud.css`. The rest of the HUD stays transparent, so the road is visible around the panel and through its background.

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

Register a font on the mounted instance and refer to that family by name in CSS. Solite accepts TTF, OTF, WOFF, and WOFF2. A game with a font at `assets/Cockpit.otf` can embed it at compile time.

```rust
ui.register_font_bytes(
    "Cockpit",
    include_bytes!("../assets/Cockpit.otf").to_vec(),
    solite::FontFormat::Opentype,
);
```

```css
.telemetry { font-family: "Cockpit", sans-serif; }
```

Use `ui.register_font_from_path("Cockpit", path)?` for fonts you distribute as files. The default `with_system_fonts` feature also makes installed OS fonts available. [Custom font example](examples/custom_font.rs)

### Connect input, events, and state

- **Accessible controls and pointer interactions.** Use familiar HTML5-style text fields, sliders, checkboxes, radio buttons, and select menus, with form semantics exposed through AccessKit. Forward mouse and touch input for interactions such as dragging sliders, scrollbars, and custom UI elements. The optional `winit` bridge translates window events, and `a11y` connects the UI to screen readers. [Form controls](examples/kitchen_sink.rs) · [Accessibility and touch](examples/a11y_touch.rs)
- **Game events.** The HUD above reads `speedMph` from the reactive state store. Clicking Pause calls `sendEvent`. Drain the receiver returned at mount with `events.try_recv()` and handle the event named `"pause"` in your game. [HUD state and event handling](demos/drive_game/src/hud.rs)
- **Shared settings.** Register a Serde value with `ui.register_synced(name, value, mode)?`. Choose `SyncMode::Rust`, `SyncMode::Js`, or `SyncMode::Shared` to control who can write after initialization. Each tick publishes queued Rust values first, then validates and commits JS replacements for Rust to read before the next tick. Use the Rust handle’s `get`, `set`, and `on_change` methods or import `synced` from `solite-runtime` for reactive `get`, `set`, and `onChange` in JS.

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
| `bevy` | Composite a Solite overlay onto a Bevy 0.20 3D camera. |
| `capture` | Read the rendered texture back to a PNG, including from a headless instance. |

For Bevy, add `SolitePlugin` after `DefaultPlugins` and mark a 3D camera with `SoliteCamera`. The plugin composites after 3D post-processing and exposes HUD events as `SoliteEvent` messages. The Bevy adapter currently handles mouse, wheel, touch, and keyboard input. IME composition and screen-reader forwarding are still pending for Bevy. Run `cargo run -p solite-bevy-demo` to try it. [Bevy overlay example](demos/bevy_overlay/src/main.rs)

### Mobile fullscreen scaffold

[`demos/mobile_fullscreen`](demos/mobile_fullscreen) shows how Android and iOS
hosts feed fullscreen platform values into Solite: physical surface size, device
scale, safe-area insets, virtual keyboard occlusion, color scheme, and text
scale. The shared Rust core is checkable on desktop; the Android and iOS folders
are native wrapper scaffolds for Gradle/Xcode integration.

To scaffold a source tree from this checkout, run `cargo run -p solite-build --features cli -- init ui`. The CLI includes TypeScript declarations, CSS, and templates for live mounting and release bundles. The Solid 2 runtime ships prebuilt, and the Rust-based JSX compiler handles TSX without a Node.js build step. [Project templates](solite-build/templates)

Solite is in alpha. The core crate requires Rust 1.95+ and wgpu 30. The Bevy feature requires Rust 1.97.1+. [Examples](examples) · [Changelog](CHANGELOG.md) · [MIT license](LICENSE)
