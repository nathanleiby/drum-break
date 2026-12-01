#!/usr/bin/env bash
# Builds the web version into dist/: wasm-bindgen output plus web/index.html.
# usage: ./build-wasm.sh [--release]
# Needs: rustup target add wasm32-unknown-unknown; cargo install wasm-bindgen-cli
# (its version must match the wasm-bindgen crate in Cargo.lock).
set -e

PROFILE=debug
CARGO_FLAGS=()
if [ "$1" == "--release" ]; then
	PROFILE=release
	CARGO_FLAGS=(--release)
fi

cargo build "${CARGO_FLAGS[@]}" --target wasm32-unknown-unknown
rm -rf dist
mkdir -p dist
wasm-bindgen "target/wasm32-unknown-unknown/$PROFILE/drum-break.wasm" --out-dir dist --target web --no-typescript
cp web/index.html dist/
