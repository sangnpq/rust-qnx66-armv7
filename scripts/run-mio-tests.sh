#!/usr/bin/env bash
# Build checks/mio-tests (mio 1.x, patched for BB10) and run it on the Q10.
# Usage: scripts/run-mio-tests.sh [filter | --list]
exec "$(dirname "$0")/run-check-q10.sh" mio-tests "$@"
