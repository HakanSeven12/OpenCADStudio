#!/bin/sh
set -eu

cargo build --locked --release --target wasm32-unknown-unknown --package ocs_web_worker
# On Windows, Trunk passes an extended-length path (\\?\C:\...) that MSYS sh
# tools cannot handle; strip the prefix so local web builds work there too.
# CI (Linux) paths never carry the prefix and pass through unchanged.
staging=$(printf '%s\n' "${TRUNK_STAGING_DIR:?}" | sed 's|^\\\\?\\||')
worker_out="${staging:?}/worker_pkg"
mkdir -p "$worker_out"
wasm-bindgen \
  --target web \
  --out-dir "$worker_out" \
  --out-name ocs_web_worker \
  "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/ocs_web_worker.wasm"

# Stamp the SHA-256 hash of Trunk's generated inline module bootstrapper into
# the app shell's Content-Security-Policy meta tag.
if command -v python3 >/dev/null 2>&1; then
  python3 scripts/stamp-web-csp.py "${staging:?}/index.html"
else
  python scripts/stamp-web-csp.py "${staging:?}/index.html"
fi
