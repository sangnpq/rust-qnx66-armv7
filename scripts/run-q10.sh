#!/usr/bin/env bash
# Copy dist/hello-std to a BB10.3.3 Q10, run it, and print device stdout.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="$ROOT/dist/hello-std"
HOST="${Q10_HOST:-169.254.0.1}"
KEY="${Q10_KEY:-$HOME/.ssh/bb10_q10}"
USER_NAME="${Q10_USER:-devuser}"
DEST="/tmp/hello-std"

# Expand a leading ~/ in Q10_KEY.
case "$KEY" in
  "~/"*) KEY="$HOME/${KEY#~/}" ;;
esac

if [[ ! -f "$BIN" ]]; then
  echo "run-q10.sh: missing $BIN" >&2
  exit 1
fi

if [[ ! -r "$KEY" ]]; then
  echo "run-q10.sh: missing SSH key $KEY" >&2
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
  echo "run-q10.sh: SSH to Q10 is down" >&2
  exit 1
fi

# Q10 may lack scp; copy the binary over the SSH session stdin.
ssh_q10 "cat > '$DEST' && chmod 755 '$DEST'" < "$BIN"

# Print device stdout on the host. Success is rust-std-bb10: ok and exit 0.
ssh_q10 "'$DEST'"
