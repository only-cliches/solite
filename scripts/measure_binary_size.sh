#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
tmpdir="$(mktemp -d "${TMPDIR:-/tmp}/solite-size-XXXXXX")"
trap 'rm -rf "$tmpdir"' EXIT
mkdir -p "$tmpdir/src"
cat >"$tmpdir/Cargo.toml" <<EOF_MANIFEST
[package]
name = "solite-size-probe"
version = "0.1.0"
edition = "2024"

[features]
core = ["dep:solite"]
compiler = ["core", "solite/jsx-compiler"]

[dependencies]
solite = { path = "$repo_root", optional = true }
wgpu = "30.0.1"
pollster = "0.4"
EOF_MANIFEST
cat >"$tmpdir/src/main.rs" <<'EOF_PROBE'
use std::sync::Arc;

fn main() {
    let gpu = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(gpu.request_adapter(&wgpu::RequestAdapterOptions::default())).unwrap();
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
    let device = Arc::new(device);
    let queue = Arc::new(queue);

    #[cfg(feature = "core")]
    {
        let source = "export default function App() { return __sol_createElement('div'); }";
        #[cfg(feature = "compiler")]
        let source = &solite::compile_component_source(std::path::Path::new("app.jsx"), source).unwrap();
        let config = solite::InstanceConfig::new(device.clone(), queue.clone(), 64, 64);
        let (mut ui, _) = solite::Instance::new(config, source).unwrap();
        ui.tick();
        std::hint::black_box(ui.render());
    }
    std::hint::black_box((gpu, device, queue));
}
EOF_PROBE

target_dir="${CARGO_TARGET_DIR:-$tmpdir/target}"
export CARGO_TARGET_DIR="$target_dir"

for variant in baseline core compiler; do
    case "$variant" in
        baseline) cargo build --release --manifest-path "$tmpdir/Cargo.toml" ;;
        *) cargo build --release --manifest-path "$tmpdir/Cargo.toml" --features "$variant" ;;
    esac
    cp "$target_dir/release/solite-size-probe" "$tmpdir/$variant"
    strip "$tmpdir/$variant"
done

baseline=$(stat -c %s "$tmpdir/baseline")
core=$(stat -c %s "$tmpdir/core")
compiler=$(stat -c %s "$tmpdir/compiler")
awk -v b="$baseline" -v c="$core" -v j="$compiler" 'BEGIN {
    printf "Stripped release binaries (MiB; 1 MiB = 1,048,576 bytes)\n";
    printf "  wgpu baseline:        %10d bytes  %6.2f MiB\n", b, b / 1048576;
    printf "  Solite:               %10d bytes  %6.2f MiB  (+%.2f MiB)\n", c, c / 1048576, (c-b) / 1048576;
    printf "  Solite + compiler:    %10d bytes  %6.2f MiB  (+%.2f MiB)\n", j, j / 1048576, (j-b) / 1048576;
    printf "  compiler increment:   %10d bytes  %6.2f MiB\n", j-c, (j-c) / 1048576;
}'
