#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."

# QuickJS needs an archiver that can index Wasm objects. Apple's ar drops them.
if [[ -z "${AR_wasm32_unknown_unknown:-}${TARGET_AR:-}${AR:-}" ]] &&
    ! printenv AR_wasm32-unknown-unknown >/dev/null; then
    if ! AR_wasm32_unknown_unknown="$(command -v llvm-ar)"; then
        rustc_bin="${RUSTC:-rustc}"
        llvm_tools="$("$rustc_bin" --print sysroot)/lib/rustlib/$("$rustc_bin" --print host-tuple)/bin"
        AR_wasm32_unknown_unknown="$llvm_tools/llvm-ar"
        if [[ ! -x "$AR_wasm32_unknown_unknown" ]]; then
            echo 'Install a WebAssembly-capable llvm-ar with rustup component add llvm-tools-preview, or put llvm-ar on PATH.' >&2
            exit 1
        fi
    fi
    export AR_wasm32_unknown_unknown
fi

target_dir="${CARGO_TARGET_DIR:-target}"
out="$target_dir/drive-web"
cargo build --locked --release --target wasm32-unknown-unknown -p solite-drive-game
wasm-bindgen --target web --no-typescript --out-dir "$out" --out-name drive \
    "$target_dir/wasm32-unknown-unknown/release/solite-drive-game.wasm"
cp demos/drive_game/index.html "$out/"
echo "Serve $out over HTTPS or on localhost."
