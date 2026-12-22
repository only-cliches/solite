# Solite

**Build native app interfaces with Rust, TSX/JSX, and CSS.**

Solite renders desktop and mobile app interfaces, game HUDs, and interactive 3D panels directly through wgpu. Use it for a full application window or embed it in an existing renderer. Your app owns the window, input, and frame loop.

![Solite driving demo with a live HUD over a 3D road scene](demo.gif)

**[Play the driving demo in your browser](https://only-cliches.github.io/solite/)**

## Features

- **Cross-platform support.** Target Windows, macOS, Linux, iOS, iPadOS, Android, and browsers with WebGPU. [Platform support](docs/PLATFORMS.md)
- **Rust toolchain.** Compile and bundle JSX, TSX, and CSS with Cargo, without Node.js or Bun. Reload edits instantly while your game runs.
- **Embedded images.** Bundle image assets with your app and load them from memory in `<img>` elements. [Image example](examples/images.rs)
- **Reactive state and typed events.** Share state and send typed messages between Rust and TypeScript. [Event bridge](docs/EVENTS.md)
- **UI composition.** Render multiple independent UI instances in the same frame. Place each anywhere in the window or on a mesh in your 3D scene. [World-space UI guide](docs/WORLD.md)
- **Input.** Drag items with a mouse, touch, or pen and [navigate menus](docs/NAVIGATION.md) with a keyboard or controller.
- **Mobile keyboard support.** Text inputs and text areas use the native software keyboard on iOS, iPadOS, and Android, with IME composition, keyboard-aware caret scrolling, and Previous, Next, and Done controls. [Mobile keyboard integration](docs/MOBILE_KEYBOARD.md)
- **Accessible controls.** Expose text fields, sliders, checkboxes, and other HTML-style controls to screen readers through AccessKit. The native demo integrates with VoiceOver and TalkBack. [Platform support](docs/PLATFORMS.md)
- **[Virtualized collections](docs/COLLECTIONS.md).** Display large inventories, skill trees, and tables without rendering every item at once.
- **[Small Binary size](#release-binary-size).** The library only adds ~20-26 MB to application binaries, dependong in features.


## Quickstart: Add a HUD to your game

Install the `solite-build` CLI and scaffold the UI files:

```sh
cargo install solite-build
solite-build init ui
```

This creates `ui/index.tsx`, `ui/styles.css`, `ui/tsconfig.json`, and `ui/runtime.d.ts` for editor/type-checking support.

Use Solite as a runtime dependency and its JSX/TSX compiler as a Cargo build dependency. This compiles your JSX/CSS at build time and saves the files into your binary. For the optional workflow that links the compiler into your game and loads JSX/CSS files dynamically, see [runtime compilation](#optional-compile-jsxtsx-from-files-at-runtime) below.

```toml
[dependencies]
solite = "0.5.0"

[build-dependencies]
solite-build = { version = "0.5.0", default-features = false }
```

Replace the scaffolded `ui/index.tsx` with your component. It can import other components and stylesheets.

```tsx
import { createEventBridge } from "solite-runtime";
import "./styles.css";

const events = createEventBridge<{ name: "pause" }>();

export default function Hud() {
  return (
    <div class="telemetry">
      <span>{() => Math.round(Number(globalThis.state.speedMph ?? 0))} mph</span>
      <button onClick={() => events.emit({ name: "pause" })}>Pause</button>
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

### Use your app’s fonts

Bundle a font with your app and register it on the mounted instance before the first render. This example assumes `src/main.rs` and `assets/Cockpit.otf`:

```rust
let font = include_bytes!("../assets/Cockpit.otf");
ui.register_font_bytes("Cockpit", font.to_vec(), solite::FontFormat::Opentype);
```

For example, use the registered family for a app's loading screen title:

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
- **Host and UI events.** Drain the receiver returned at mount with `events.try_recv()` and decode each event into your Rust enum. Use `dispatch_host_event` to send a typed event back to the UI. [Event bridge](docs/EVENTS.md)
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

See [Platform support](docs/PLATFORMS.md) for desktop, mobile, and WebAssembly host setup and demo build instructions.

The CLI includes TypeScript declarations, CSS, and templates for live mounting and release bundles. The Solid 2 runtime ships prebuilt, and the Rust-based JSX compiler handles TSX without a Node.js build step. [Project templates](solite-build/templates)

### Optional: compile JSX/TSX from files at runtime

By default, Solite compiles and embeds the JSX/TSX modules and CSS in your game binary. To load UI source files dynamically instead, enable the optional `jsx-compiler` feature as a regular dependency. This links `solite-build` into the game binary and reads TSX and CSS files from disk at runtime, so you can edit them after building the game without rebuilding. Keep the source files available at the configured path. Runtime compilation adds about 6 MB to the binary.

```toml
[dependencies]
solite = { version = "0.5.0", features = ["jsx-compiler"] }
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

Solite is in alpha. The core crate requires Rust 1.96+ and wgpu 30. The standalone `solite-build` crate requires Rust 1.95+; the Bevy feature requires Rust 1.97.1+. [Examples](examples) · [Changelog](CHANGELOG.md) · [MIT license](LICENSE)


There are quite a few documented examples of larger game companies copying a smaller developer's game, leveraging their distribution, marketing budget, or existing player base, and ultimately becoming more commercially successful than the original.

I'd distinguish between direct clones and games that merely popularized an existing genre. Minecraft, for example, was heavily inspired by Infiniminer, but evolved into something substantially different.

## **1. Direct clones and commercially successful copies**

These are the closest examples to the Ketchapp situation.

| Original game  | Commercial copy | Company behind copy | Year | Outcome                                                                                                      |
| -------------- | --------------- | ------------------- | ---- | ------------------------------------------------------------------------------------------------------------ |
| Threes! / 2048 | 2048            | Ketchapp            | 2014 | Became one of the biggest mobile games of 2014.                                                              |
| Donut County   | Hole.io         | Voodoo              | 2018 | Reached #1 on the App Store before the original was even released.                                           |
| Farm Town      | FarmVille       | Zynga               | 2009 | Became a dominant Facebook game and spawned a major franchise.                                               |
| Mob Wars       | Mafia Wars      | Zynga               | 2008 | Became a flagship Zynga game. The original developer sued and reportedly received a $7–9 million settlement. |

These cases have been extensively covered by gaming publications and academic research.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://www.engadget.com\&sz=32)

Engadget+3



**Hole.io is a particularly egregious example.** The original developer had spent approximately six years developing Donut County. Voodoo released its free alternative two months before the original launched, and it became the fifth most downloaded free iPhone game of 2018.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://gamesbeat.com\&sz=32)

GamesBeat+1



| Original game                 | Commercial copy           | Company behind copy       | Year | Outcome                                                                                                                             |
| ----------------------------- | ------------------------- | ------------------------- | ---- | ----------------------------------------------------------------------------------------------------------------------------------- |
| Puzz Loop                     | Zuma                      | PopCap                    | 2003 | Sold 17 million copies by 2010.                                                                                                     |
| Restaurant City               | Café World                | Zynga                     | 2009 | Reached approximately 32 million monthly active users within its first month. Comparative lifetime revenue is unverified.           |
| Dota Auto Chess               | Teamfight Tactics         | Riot Games                | 2019 | Achieved 3.6 times the original's first-week mobile downloads.                                                                      |
| PUBG                          | Fortnite Battle Royale    | Epic Games                | 2017 | Generated over $9 billion in revenue during 2018 and 2019 alone, surpassing PUBG in mainstream popularity.                          |
| Defense of the Ancients       | League of Legends         | Riot Games                | 2009 | Reached 100 million monthly active players by 2016 and became one of the world's largest esports franchises.                        |
| Bejeweled                     | Candy Crush Saga          | King                      | 2012 | Surpassed $20 billion in lifetime revenue by 2023, substantially exceeding Bejeweled's commercial success.                          |
| H1Z1: King of the Kill        | PUBG                      | Bluehole                  | 2017 | Surpassed 75 million paid copies before becoming free-to-play, achieving a record 3.25 million concurrent Steam players.            |
| DayZ                          | H1Z1                      | Sony Online Entertainment | 2015 | Sold over one million copies within two months. However, it failed to maintain long-term market dominance over DayZ.                |
| PlayerUnknown's Battlegrounds | Free Fire                 | Garena / 111dots Studio   | 2017 | Became the world's most downloaded mobile game for three consecutive years, from 2019 through 2021.                                 |
| League of Legends             | Mobile Legends: Bang Bang | Moonton                   | 2016 | Surpassed one billion downloads by 2020 and established mobile MOBA dominance in Southeast Asia.                                    |

**Important qualifications:** H1Z1 did not ultimately outperform DayZ, Mojang was not a larger company when Minecraft launched, and Mobile Legends primarily dominated the mobile market rather than displacing League of Legends outright. Several entries represent gameplay imitation rather than blatant cloning.

The historical figures above are approximate and have not been independently reverified for this revision.
