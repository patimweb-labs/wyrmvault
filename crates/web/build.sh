#!/usr/bin/env bash
# Baut den Teil für den Browser neu: crates/server/seite/vault.js und vault_bg.wasm.gz.
# Braucht das Rust-Ziel wasm32-unknown-unknown und wasm-bindgen-cli 0.2.131.
set -euo pipefail
cd "$(dirname "$0")/../.."
bindgen=${WASM_BINDGEN:-wasm-bindgen}
"$bindgen" --version | grep -qx 'wasm-bindgen 0.2.131'
# Pfade dieses Rechners gehören nicht in die Datei. Zufall kommt vom Browser.
sep=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=/home$sep--remap-path-prefix=$PWD=/wyrmvault$sep--cfg${sep}getrandom_backend=\"wasm_js\"$sep-Ctarget-feature=+simd128"
cargo build --locked -p wyrmvault-web --profile web --target wasm32-unknown-unknown
target=$(cargo metadata --format-version 1 --no-deps --locked | sed 's/.*"target_directory":"\([^"]*\)".*/\1/')
out=$(mktemp -d)
trap 'rm -r "$out"' EXIT
"$bindgen" --target web --no-typescript --remove-name-section --remove-producers-section --out-name vault --out-dir "$out" \
    "$target/wasm32-unknown-unknown/web/wyrmvault_web.wasm"
mv "$out/vault.js" crates/server/seite/vault.js
gzip -9nc "$out/vault_bg.wasm" > crates/server/seite/vault_bg.wasm.gz
