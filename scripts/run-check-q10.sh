#!/usr/bin/env bash
# Build a test crate under checks/<name> for BB10, copy it to the Q10 and run it there.
# Usage: scripts/run-check-q10.sh <name> [args passed to the device binary]
# The crate's binary must be named <name>. Exit code is the device exit code.
# Run scripts/prepare-std.sh first so the patched rust-src is in place.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
NAME="${1:?usage: run-check-q10.sh <name> [args]}"
shift
HOST="${Q10_HOST:-169.254.0.1}"
KEY="${Q10_KEY:-$HOME/.ssh/bb10_q10}"
USER_NAME="${Q10_USER:-devuser}"
DEST="/tmp/$NAME"

case "$KEY" in
  "~/"*) KEY="$HOME/${KEY#~/}" ;;
esac

cargo +nightly build --release -Zbuild-std=std,panic_abort \
  --target "$ROOT/targets/armv7-unknown-nto-bb10.json" \
  --manifest-path "$ROOT/checks/$NAME/Cargo.toml"

TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/checks/$NAME/target}"
BIN="$TARGET_DIR/armv7-unknown-nto-bb10/release/$NAME"
[[ -f "$BIN" ]] || { echo "run-check-q10.sh: cargo did not produce $BIN" >&2; exit 1; }
mkdir -p "$ROOT/dist"
cp "$BIN" "$ROOT/dist/$NAME"

if [[ ! -r "$KEY" ]]; then
  echo "run-check-q10.sh: missing SSH key $KEY" >&2
  exit 1
fi

ssh_q10() {
  ssh -i "$KEY" -oIdentitiesOnly=yes -oBatchMode=yes -oConnectTimeout=8 \
    -oHostKeyAlgorithms=ssh-rsa -oPubkeyAcceptedAlgorithms=ssh-rsa \
    -oKexAlgorithms=diffie-hellman-group14-sha1,diffie-hellman-group1-sha1 \
    -c aes128-ctr -m hmac-sha1 \
    "${USER_NAME}@${HOST}" "$@"
}

if ! ssh_q10 'echo Q10_OK' >/dev/null; then
  echo "run-check-q10.sh: SSH to Q10 is down" >&2
  exit 1
fi

ssh_q10 "cat > '$DEST' && chmod 755 '$DEST'" < "$BIN"
ssh_q10 "'$DEST' $*; rc=\$?; rm -f '$DEST'; exit \$rc"
