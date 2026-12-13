#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."

target_dir="${CARGO_TARGET_DIR:-target}"
out="$target_dir/drive-web"
cargo build --locked --release --target wasm32-unknown-unknown -p solite-drive-game
wasm-bindgen --target web --no-typescript --out-dir "$out" --out-name drive \
    "$target_dir/wasm32-unknown-unknown/release/solite-drive-game.wasm"
cp demos/drive_game/index.html "$out/"
echo "Serve $out over HTTPS or on localhost."
