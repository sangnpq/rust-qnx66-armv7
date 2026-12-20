#!/usr/bin/env bash
# Build checks/tokio-tests (tokio 1.x full, on BB10-patched mio and socket2) and run it on the Q10.
# Usage: scripts/run-tokio-tests.sh [filter | --list]
exec "$(dirname "$0")/run-check-q10.sh" tokio-tests "$@"
