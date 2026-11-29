#!/usr/bin/env bash
# Builds the browser version of Tarborn into target/web-dist/ (or $1):
# index.html, tarborn.js and the gzipped game, ready for any static host.
# Needs: rustup target add wasm32-unknown-unknown
#        cargo install wasm-bindgen-cli --version <the wasm-bindgen in Cargo.lock>
#        wasm-opt from binaryen (optional, makes the download much smaller)
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
out="$(realpath -m "${1:-$root/target/web-dist}")"
cd "$root"

cargo build -p tarborn --profile web --target wasm32-unknown-unknown
rm -rf "$out" && mkdir -p "$out"
wasm-bindgen --target web --no-typescript --out-dir "$out" --out-name tarborn \
  target/wasm32-unknown-unknown/web/tarborn.wasm
if command -v wasm-opt >/dev/null; then
  wasm-opt -Os --enable-bulk-memory --enable-nontrapping-float-to-int \
    --enable-sign-ext --enable-mutable-globals --enable-reference-types \
    "$out/tarborn_bg.wasm" -o "$out/tarborn_bg.wasm"
else
  echo "wasm-opt not found: skipping the size pass" >&2
fi
gzip -9 "$out/tarborn_bg.wasm" # the page unpacks it; see web/index.html
cp web/index.html "$out/"
echo "Built $out ($(du -sh "$out/tarborn_bg.wasm.gz" | cut -f1) download)"
echo "Play locally: python3 -m http.server -d \"$out\" 8000, then open http://localhost:8000"
