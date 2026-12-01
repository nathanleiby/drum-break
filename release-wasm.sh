#!/usr/bin/env bash
# Rebuilds github_pages/ from a release web build. Commit it; Pages deploys on push.
set -e

./build-wasm.sh --release
rm -rf github_pages
cp -r dist github_pages
