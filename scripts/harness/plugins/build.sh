#!/usr/bin/env bash
# Builds the fake plugins into scripts/harness/.build/*.oxid (one package per manifest: the payment one with
# and without supports_installments, the reader one with three sets of read capabilities, the cart
# reader and the fake ERP), with the toolchain of docs/PLUGINS_GUIDE.md ("Compiling the Example Plugin
# (Rust + Docker)"): rust:1.85-slim + wasm32.
# Needs docker and network access (for the crates). Safe to run again.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../../.." && pwd)"
OUT="$HERE/../.build"
mkdir -p "$OUT"

command -v docker >/dev/null || { echo "build.sh: docker not found" >&2; exit 2; }

# package-name:example-dir:manifest-file
for spec in harness-payment:plugin-harness-payment:manifest.json \
            harness-payment-installments:plugin-harness-payment:manifest.installments.json \
            harness-shipping:plugin-harness-shipping:manifest.json \
            harness-outbound:plugin-harness-outbound:manifest.json \
            harness-outbound-v2:plugin-harness-outbound:manifest.v2.json \
            harness-outbound-v3:plugin-harness-outbound:manifest.v3.json \
            harness-outbound-wildcard:plugin-harness-outbound:manifest.wildcard.json \
            harness-reader:plugin-harness-reader:manifest.json \
            harness-reader-carts:plugin-harness-reader:manifest.carts.json \
            harness-reader-denied:plugin-harness-reader:manifest.denied.json \
            harness-cart-reader:plugin-harness-cart-reader:manifest.json \
            harness-erp:plugin-harness-erp:manifest.json \
            harness-erp-nodata:plugin-harness-erp:manifest.nodata.json; do
  IFS=: read -r name example manifest <<<"$spec"
  dir="$ROOT/examples/$example"
  crate="${example//-/_}"
  target="$OUT/target-$example"
  mkdir -p "$target"
  echo "building $name ..."
  docker run --rm \
    -v "$dir:/work" -v "$target:/out" -e CARGO_TARGET_DIR=/out -w /work \
    rust:1.85-slim bash -c "
      rustup target add wasm32-unknown-unknown >/dev/null 2>&1 &&
      cargo build --release --target wasm32-unknown-unknown --quiet &&
      chown -R $(id -u):$(id -g) /out /work/Cargo.lock"
  python3 - "$dir/$manifest" "$target/wasm32-unknown-unknown/release/$crate.wasm" "$OUT/$name.oxid" <<'PY'
import sys, zipfile
manifest, wasm, out = sys.argv[1:4]
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    z.write(manifest, "manifest.json")
    z.write(wasm, "plugin.wasm")
PY
  echo "  -> $OUT/$name.oxid"
done
