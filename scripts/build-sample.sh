#!/usr/bin/env bash
# Build the sample Rust std binary for BB10.3.3 and write dist/hello-std.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

bash "$ROOT/scripts/prepare-std.sh"

# Reuse the step 04 target, linker, and build-std cargo config at the module root.
cargo +nightly build -Zbuild-std=std,panic_abort \
  --target "$ROOT/targets/armv7-unknown-nto-bb10.json" \
  --manifest-path "$ROOT/sample/Cargo.toml"

# Cargo writes under CARGO_TARGET_DIR when that env var is set; otherwise sample/target.
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/sample/target}"
BIN="$TARGET_DIR/armv7-unknown-nto-bb10/debug/hello-std"
if [[ ! -f "$BIN" ]]; then
  echo "build-sample.sh: cargo did not produce $BIN" >&2
  exit 1
fi

mkdir -p "$ROOT/dist"
cp "$BIN" "$ROOT/dist/hello-std"
chmod +x "$ROOT/dist/hello-std"

echo "build-sample.sh: wrote $ROOT/dist/hello-std"
