# Changelog

User-facing changes are recorded here. Version 0.1.0 summarizes the repository
history before this changelog was introduced; the repository has no release tags.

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
