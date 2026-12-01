#!/usr/bin/env bash
# Builds the web version and serves it on :4001 (needs basic-http-server).
set -e

./build-wasm.sh
basic-http-server -a 0.0.0.0:4001 dist/
