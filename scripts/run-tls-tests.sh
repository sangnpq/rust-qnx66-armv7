#!/usr/bin/env bash
# Build checks/tls-tests (ring + rustls + tokio-rustls, ring patched for BB10) and run it on the Q10.
# Usage: scripts/run-tls-tests.sh [filter | --list]
exec "$(dirname "$0")/run-check-q10.sh" tls-tests "$@"
