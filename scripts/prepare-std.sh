#!/usr/bin/env bash
# Copy nightly rust-src, apply BB10 libc and std patches, and point cargo at the tree.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SYSROOT="$(rustc +nightly --print sysroot)"
SYSROOT_SRC="$SYSROOT/lib/rustlib/src/rust"
UPSTREAM="$ROOT/.work/rust-src-upstream"
PATCHED="$ROOT/.work/rust-src"
VERSION_FILE="$ROOT/.work/rust-src-upstream.version"
NIGHTLY_ID="$(rustc +nightly --version)"

mkdir -p "$ROOT/.work"

need_refresh=0
if [[ ! -d "$UPSTREAM/library" ]]; then
  need_refresh=1
elif [[ ! -f "$VERSION_FILE" ]] || [[ "$(cat "$VERSION_FILE")" != "$NIGHTLY_ID" ]]; then
  need_refresh=1
fi

if [[ "$need_refresh" -eq 1 ]]; then
  if [[ -L "$SYSROOT_SRC" ]]; then
    echo "prepare-std.sh: sysroot rust-src is a symlink and no matching upstream copy exists" >&2
    exit 1
  fi
  rm -rf "$UPSTREAM"
  cp -a "$SYSROOT_SRC" "$UPSTREAM"
  printf '%s\n' "$NIGHTLY_ID" > "$VERSION_FILE"
fi

rm -rf "$PATCHED"
cp -a "$UPSTREAM" "$PATCHED"

patch -p1 -d "$PATCHED" < "$ROOT/patches/libc-arm-nto.patch"
patch -p1 -d "$PATCHED" < "$ROOT/patches/std-bb10.patch"

# Cargo build-std reads library sources from $sysroot/lib/rustlib/src/rust.
if [[ -L "$SYSROOT_SRC" ]]; then
  ln -sfn "$PATCHED" "$SYSROOT_SRC"
elif [[ -d "$SYSROOT_SRC" ]]; then
  rm -rf "$SYSROOT_SRC"
  ln -sfn "$PATCHED" "$SYSROOT_SRC"
else
  mkdir -p "$(dirname "$SYSROOT_SRC")"
  ln -sfn "$PATCHED" "$SYSROOT_SRC"
fi

echo "prepare-std.sh: patched rust-src at $PATCHED"

# Patched crates.io crates (mio, ...) referenced by [patch.crates-io] in .cargo/config.toml.
bash "$ROOT/scripts/prepare-crates.sh"
