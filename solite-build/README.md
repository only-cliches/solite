# solite-build

`solite-build` compiles Solid JSX/TSX modules and their CSS imports for Solite. Use it from a Cargo build script to bundle the UI into your game binary, or install its optional CLI to scaffold and bundle UI projects.

## Ahead-of-time bundling

Add `solite-build` as a build dependency:

```toml
[build-dependencies]
solite-build = { version = "0.5.0", default-features = false }
```

Keep the UI source in a directory such as `ui/`. The entry module can import other TSX modules and CSS files:

```tsx
// ui/index.tsx
import "./styles.css";

export default function Hud() {
  return <div class="hud">Systems online</div>;
}
```

Bundle the source graph from your game's `build.rs`:

```rust
fn main() {
    solite_build::workflow::bundle_for_cargo("ui", "ui_bundle.rs")
        .expect("bundle Solite UI");
}
```

Mount the generated module from your game:

```rust
mod ui_bundle {
    include!(concat!(env!("OUT_DIR"), "/ui_bundle.rs"));
}

let (mut ui, events) = solite::Instance::new_from_virtual_files(
    config,
    ui_bundle::modules(),
)?;
```

The bundle contains the compiled JavaScript modules and imported CSS as `solite::VirtualSourceFile`s. `bundle_for_cargo` emits Cargo rebuild instructions for the source files it reads. The compiled UI is part of the executable, so the game does not need the TSX/CSS source directory or compiler at runtime.

## CLI

Install the CLI with its `cli` feature, then scaffold a starter project:

```sh
cargo install solite-build
solite-build init ui
```

The scaffold includes `index.tsx`, `styles.css`, `tsconfig.json`, `runtime.d.ts`, and example host integration files. The TypeScript config and declarations support editor completion and type checking.

To bundle a source project directly into a Rust file, run:

```sh
solite-build bundle ui ui_bundle.rs
```

For Cargo builds, prefer `bundle_for_cargo` so changes to imported source files trigger rebuilds automatically. The `cli` feature only enables the command-line executable; the library API works without it.

## Runtime compilation

To load TSX and CSS files from disk while the game runs, enable Solite's runtime compiler feature instead:

```toml
[dependencies]
solite = { version = "0.5.0", features = ["jsx-compiler"] }
```

This includes `solite-build` in the game binary and compiles source files at runtime. See the [Solite README](../README.md#optional-compile-jsxtsx-from-files-at-runtime) for the `SourceProject::mount_live` example and tradeoffs.

## Requirements

`solite-build` requires Rust 1.95 or newer. The crate is licensed under MIT.
