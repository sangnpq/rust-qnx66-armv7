#!/usr/bin/env bash
# Link a Rust BB10 binary through bb10-cc (NDK 10.3.1). Falls back to the toolchain image.
set -euo pipefail

IMAGE="ghcr.io/xiazy/blackberry10-toolchain"

# rustc's gnu-cc flavor asks for libgcc_s. BB10 links compiler builtins through bb10-cc.
filtered=()
for arg in "$@"; do
  case "$arg" in
    -lgcc_s|-lgcc) ;;
    *) filtered+=("$arg") ;;
  esac
done

if command -v bb10-cc >/dev/null 2>&1; then
  exec bb10-cc "${filtered[@]}" -lsocket
fi

if ! command -v docker >/dev/null 2>&1; then
  echo "bb10-linker.sh: bb10-cc not found and docker is unavailable" >&2
  exit 1
fi

# rustc passes host absolute paths for objects, rlibs, search paths, and the output binary.
mapped=()
for arg in "${filtered[@]}"; do
  if [[ "$arg" == /* ]]; then
    mapped+=("/host$arg")
  elif [[ "$arg" == -L/* ]]; then
    mapped+=("-L/host${arg#-L}")
  else
    mapped+=("$arg")
  fi
done

exec docker run --rm --platform linux/amd64 --network none \
  -v /:/host \
  -w "/host$PWD" \
  "$IMAGE" \
  bb10-cc "${mapped[@]}" -lsocket
