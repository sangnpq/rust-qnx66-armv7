#!/usr/bin/env bash
# Run a BB10 toolchain command (bb10-cc, llvm-ar, ...) on the host if present, else in
# ghcr.io/xiazy/blackberry10-toolchain. $HOME is mounted at the same path, so build
# scripts' absolute paths under $HOME (Cargo registry, target dirs, this module) work as is.
set -euo pipefail

IMAGE="ghcr.io/xiazy/blackberry10-toolchain"
tool="$1"
shift

if command -v "$tool" >/dev/null 2>&1; then
  exec "$tool" "$@"
fi
if ! command -v docker >/dev/null 2>&1; then
  echo "bb10-tool.sh: $tool not found and docker is unavailable" >&2
  exit 1
fi
case "$PWD" in
  "$HOME"/*|"$HOME") ;;
  *) echo "bb10-tool.sh: working directory must be under \$HOME for the Docker fallback: $PWD" >&2; exit 1 ;;
esac

exec docker run --rm --platform linux/amd64 --network none \
  --user "$(id -u):$(id -g)" \
  -v "$HOME:$HOME" -w "$PWD" -e HOME="$HOME" \
  "$IMAGE" "$tool" "$@"
