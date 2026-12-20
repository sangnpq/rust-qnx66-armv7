#!/usr/bin/env bash
# Compare sizes, offsets and constants between NDK 10.3.1 headers (bb10-cc) and the
# patched Rust libc built for armv7-unknown-nto-bb10. Exit 1 on any difference.
# Run scripts/prepare-std.sh first so the patched libc exists under .work/rust-src.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
IMAGE="ghcr.io/xiazy/blackberry10-toolchain"
WORK="$ROOT/.work/crosscheck"

rm -rf "$WORK"
python3 "$ROOT/checks/crosscheck/gen.py" "$WORK"

if command -v bb10-cc >/dev/null 2>&1; then
  bb10-cc -S -O1 "$WORK/probe.c" -o "$WORK/probe.s"
else
  docker run --rm --platform linux/amd64 --network none -v "$WORK:/p" -w /p \
    "$IMAGE" bb10-cc -S -O1 probe.c -o probe.s
fi

build_rust_probe() {
  CARGO_TARGET_DIR="$WORK/rs/target" cargo +nightly rustc --offline --release \
    --manifest-path "$WORK/rs/Cargo.toml" \
    --target "$ROOT/targets/armv7-unknown-nto-bb10.json" -- --emit asm
}

# Constants the Rust libc does not define fail the first build with "cannot find value".
# Collect them, emit them as MISSING, and build again. Any other error stops the check.
if ! build_rust_probe > "$WORK/rust-build.log" 2>&1; then
  missing="$(python3 "$ROOT/checks/crosscheck/rust_missing.py" < "$WORK/rust-build.log")"
  echo "crosscheck: not in Rust libc: $missing"
  # shellcheck disable=SC2086
  python3 "$ROOT/checks/crosscheck/gen.py" "$WORK" $missing
  build_rust_probe > "$WORK/rust-build.log" 2>&1 || { cat "$WORK/rust-build.log" >&2; exit 1; }
fi
RUST_ASM="$(find "$WORK/rs/target" -name 'layoutprobe-*.s' | head -1)"

python3 "$ROOT/checks/crosscheck/compare.py" "$WORK/probe.s" "$RUST_ASM"
