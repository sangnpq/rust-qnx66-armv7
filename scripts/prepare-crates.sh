#!/usr/bin/env bash
# Prepare patched crates.io crates for BB10.
# For every patches/crates/<name>-<version>.patch: take the pristine crate source from the
# Cargo registry (fetching it if needed), copy it to .work/crates/<name>-<version> and apply
# the patch. .cargo/config.toml points [patch.crates-io] at those copies.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="$ROOT/.work/crates"
CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}"

registry_src() {
  # Print the registry source dir of crate $1 version $2, if present.
  local d
  for d in "$CARGO_HOME"/registry/src/*/"$1-$2"; do
    [[ -f "$d/Cargo.toml" ]] && { echo "$d"; return 0; }
  done
  return 1
}

fetch_crate() {
  # Fetch crate $1 version $2 from a temp dir outside this module, so the module's
  # .cargo/config.toml [patch] entries do not apply.
  local tmp
  tmp="$(mktemp -d)"
  mkdir -p "$tmp/src"
  printf '[package]\nname = "fetch"\nversion = "0.0.0"\nedition = "2021"\n[dependencies]\n%s = "=%s"\n[workspace]\n' \
    "$1" "$2" > "$tmp/Cargo.toml"
  : > "$tmp/src/lib.rs"
  (cd "$tmp" && cargo fetch -q)
  rm -rf "$tmp"
}

mkdir -p "$OUT"
shopt -s nullglob
for p in "$ROOT"/patches/crates/*.patch; do
  base="$(basename "$p" .patch)"        # e.g. mio-1.2.6
  name="${base%-*}"
  version="${base##*-}"
  src="$(registry_src "$name" "$version" || true)"
  if [[ -z "$src" ]]; then
    fetch_crate "$name" "$version"
    src="$(registry_src "$name" "$version")"
  fi
  rm -rf "$OUT/$base"
  cp -a "$src" "$OUT/$base"
  patch -p1 -s -d "$OUT/$base" < "$p"
  echo "prepare-crates.sh: patched $base at $OUT/$base"
done
