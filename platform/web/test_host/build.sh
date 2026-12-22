#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/../../.." && pwd)"
cd "$root"
if [[ -z "${AR_wasm32_unknown_unknown:-}" ]] && ! command -v llvm-ar >/dev/null; then
  export AR_wasm32_unknown_unknown="$(rustc --print sysroot)/lib/rustlib/$(rustc --print host-tuple)/bin/llvm-ar"
fi
out="$root/target/web-keyboard-test"
CARGO_TARGET_DIR="$root/target" cargo build --locked --release --target wasm32-unknown-unknown --manifest-path platform/web/test_host/Cargo.toml
mkdir -p "$out"
wasm-bindgen --target web --no-typescript --out-dir "$out" --out-name null_host "$root/target/wasm32-unknown-unknown/release/solite_null_host.wasm"
cp platform/web/test_host/index.html "$out/index.html"
echo "Serve $out over localhost."
